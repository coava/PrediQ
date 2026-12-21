//! Turn propose run logs into a supervised fine-tuning dataset (learning notes 9, 9a, 12).
//!
//! cargo run -p prediq-assist --example sft -- OUT.jsonl DIR... [--mode final|repair]
//!     [--providers openai,local] [--exclude PATTERN]... [--hard TAG]
//!
//! Reads every runs-*.jsonl under each DIR. A run is kept only when:
//! - it was verified, and replaying its query on the snapshot.json in the same folder
//!   still gives exactly the recorded targets (stale or wrong labels never get in);
//! - its provider is allowed (default openai and local; NVIDIA trial output is
//!   evaluation-only and is refused even when listed, spec section 9);
//! - its path matches no held-out pattern (always geostem, forum, gitea and wiki, spec section 8.1,
//!   plus any --exclude patterns).
//!
//! Each output line is {"messages":[...],"metadata":{...}} in the common chat format.
//! --mode final keeps the system prompt, the task and the verified reply. --mode repair
//! keeps the whole conversation; failed replies get "weight":0 so a trainer learns
//! from the feedback without imitating the mistakes. Identical labels are written once.
//!
//! --hard TAG keeps only the tasks that the model logged as runs-TAG.jsonl in the same
//! folder did not verify on its first attempt (for example --hard local-q4sft1-e1):
//! the hardest tasks for that model, from every allowed provider.
//!
//! metadata.family names the page an example comes from, `site/page`. Hard variants
//! made by the harden example (`hard/<site>-<page>-tNNN`) belong to their source
//! page's family, so a trainer that splits validation by family never validates on a
//! variant of a page it trained on.
use prediq::{Limits, Operation, Snapshot};
use prediq_assist::{Task, verify};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn run_logs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            run_logs(&path, out);
        } else if name.starts_with("runs-") && name.ends_with(".jsonl") {
            out.push(path);
        }
    }
}

/// `site/page` for a run log at .../site/page/runs-*.jsonl; a hard variant at
/// .../hard/site-page-tNNN/ joins the family of the page it was made from.
fn family(log: &Path) -> String {
    let page = log.parent();
    let name = |p: Option<&Path>| {
        p.and_then(|p| p.file_name())
            .map_or(String::new(), |n| n.to_string_lossy().into_owned())
    };
    let (dir, site) = (name(page), name(page.and_then(Path::parent)));
    match dir.rsplit_once("-t") {
        Some((source, n))
            if site == "hard" && n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()) =>
        {
            source.replacen('-', "/", 1)
        }
        _ => format!("{site}/{dir}"),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut positional = Vec::new();
    let mut mode = "final".to_owned();
    let mut providers: Vec<String> = vec!["openai".into(), "local".into()];
    let mut exclude: Vec<String> = vec![
        "geostem".into(),
        "forum".into(),
        "gitea".into(),
        "wiki".into(),
    ];
    let mut hard: Option<String> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mode" => mode = args.next().ok_or("--mode needs final or repair")?,
            "--providers" => {
                providers = args
                    .next()
                    .ok_or("--providers needs a list")?
                    .split(',')
                    .map(str::to_owned)
                    .collect()
            }
            // Adds to the held-out defaults; they can never be switched off here.
            "--exclude" => exclude.push(args.next().ok_or("--exclude needs a pattern")?),
            "--hard" => hard = Some(args.next().ok_or("--hard needs a run tag")?),
            _ => positional.push(arg),
        }
    }
    if !matches!(mode.as_str(), "final" | "repair") {
        return Err("--mode must be final or repair".into());
    }
    if providers.iter().any(|p| p == "nvidia") {
        eprintln!("refusing provider nvidia: trial output is for evaluation only");
        providers.retain(|p| p != "nvidia");
    }
    let Some((out_path, dirs)) = positional.split_first() else {
        return Err("usage: sft OUT.jsonl DIR... [--mode final|repair] [--providers a,b] [--exclude PATTERN]".into());
    };

    let mut logs = Vec::new();
    for dir in dirs {
        run_logs(Path::new(dir), &mut logs);
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut out = fs::File::create(out_path)?;
    for log in &logs {
        let path_text = log.to_string_lossy().to_lowercase();
        let runs = fs::read_to_string(log)?;
        let lines = runs.lines().filter(|l| !l.trim().is_empty());
        if let Some(p) = exclude
            .iter()
            .find(|p| path_text.contains(&p.to_lowercase()))
        {
            *counts.entry("skipped: held out").or_default() += lines.count();
            eprintln!("held out ({p}): {}", log.display());
            continue;
        }
        let snapshot_path = log.with_file_name("snapshot.json");
        let snapshot = Snapshot::load(&snapshot_path, Limits::default())?;
        // Targets this folder's reference model missed on its first attempt.
        let missed: Option<HashSet<String>> = hard.as_ref().map(|tag| {
            fs::read_to_string(log.with_file_name(format!("runs-{tag}.jsonl")))
                .unwrap_or_default()
                .lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .filter(|r| r["attempts"][0]["verdict"]["verdict"] != "verified")
                .map(|r| r["record"]["targets"].to_string())
                .collect()
        });
        let family = family(log);
        for line in lines {
            let run: Value = serde_json::from_str(line)?;
            let record = &run["record"];
            let provider = record["proposer"]["provider"].as_str().unwrap_or("local");
            let skip = |why| -> Option<&'static str> { Some(why) };
            let reason = if run["query"].is_null() {
                skip("skipped: not verified")
            } else if !providers.iter().any(|p| p == provider) {
                skip("skipped: provider not allowed")
            } else if record["snapshot_id"] != snapshot.fingerprint() {
                skip("skipped: snapshot changed")
            } else if record["schema_version"] != 1 {
                skip("skipped: extraction (not yet supported)")
            } else if missed
                .as_ref()
                .is_some_and(|m| !m.contains(&record["targets"].to_string()))
            {
                skip("skipped: not hard for the reference model")
            } else {
                None
            };
            if let Some(reason) = reason {
                *counts.entry(reason).or_default() += 1;
                continue;
            }
            // Re-verify the label against the snapshot before trusting it.
            let operation: Operation = serde_json::from_value(record["operation"].clone())?;
            let targets: Vec<String> = serde_json::from_value(record["targets"].clone())?;
            let transcript = run["transcript"]
                .as_array()
                .ok_or("run has no transcript")?;
            let reply = transcript
                .last()
                .and_then(|m| m["content"].as_str())
                .ok_or("transcript has no final reply")?;
            let task = Task::new(&snapshot, operation, targets.clone(), None)?;
            if !verify(&task, reply).is_verified() {
                *counts.entry("skipped: failed re-verification").or_default() += 1;
                continue;
            }
            let key = (
                record["snapshot_id"].to_string(),
                targets.join(","),
                run["query"].to_string(),
                mode.clone(),
            );
            if !seen.insert(key) {
                *counts.entry("skipped: duplicate label").or_default() += 1;
                continue;
            }
            let messages: Vec<Value> = if mode == "final" {
                vec![
                    transcript[0].clone(),
                    transcript[1].clone(),
                    json!({"role": "assistant", "content": reply}),
                ]
            } else {
                let last = transcript.len() - 1;
                transcript
                    .iter()
                    .enumerate()
                    .map(|(i, m)| {
                        let mut m = m.clone();
                        if m["role"] == "assistant" {
                            m["weight"] = json!(if i == last { 1 } else { 0 });
                        }
                        m
                    })
                    .collect()
            };
            let example = json!({
                "messages": messages,
                "metadata": {
                    "provider": provider,
                    "model": record["proposer"]["model"],
                    "snapshot_id": record["snapshot_id"],
                    "operation": record["operation"],
                    "attempts": run["attempts"].as_array().map_or(0, Vec::len),
                    "source": log.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()),
                    "family": family,
                }
            });
            writeln!(out, "{example}")?;
            *counts.entry("written").or_default() += 1;
        }
    }
    println!("{} run logs read -> {out_path}", logs.len());
    for (what, n) in counts {
        println!("  {what}: {n}");
    }
    Ok(())
}
