//! Make hard training variants of mined development pages (spec section 8.2:
//! "vary wrappers, column order, duplicate labels, regenerated IDs").
//!
//! cargo run -p prediq-assist --example harden -- OUTDIR PAGEDIR... [--per-page N]
//!
//! For each task of a mined page, copy the block around the target (its nearest
//! ancestor with two or more children, at most three levels up) into another
//! region of the same page that has an id or a class. The copy is exact: same
//! tags, attributes and text, so no condition on the target or its descendants
//! can separate them. Only where they sit differs, as with the topic map that
//! Discourse renders twice. A variant is kept only when some named ancestor of
//! the original block looks like no ancestor of the copy, so a scope can still
//! find the target. The answer stays the original target.
//!
//! Each variant becomes a page folder OUTDIR/<page>-tNNN with snapshot.json,
//! tasks.jsonl and tasks/001.answer.json, the layout exp9-run-tasks.ps1 reads.
//! Pages from held-out sites (geostem, forum, gitea, wiki) are refused: variants
//! are training material, and spec section 8.1 keeps held-out cases out of it.
use prediq::{ElementView, Limits, Snapshot};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const HELD_OUT: [&str; 4] = ["geostem", "forum", "gitea", "wiki"];
const MAX_BLOCK: usize = 60;

/// What a query can see of one element, without its identity.
fn summary(e: ElementView<'_>) -> String {
    let mut attrs: Vec<String> = e
        .attributes()
        .iter()
        .filter(|(k, _)| k.as_str() != "style")
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    attrs.sort();
    format!("{}[{}]", e.tag().unwrap_or("?"), attrs.join(" "))
}

fn named(e: ElementView<'_>) -> bool {
    e.attr("id").is_some_and(|v| !v.trim().is_empty())
        || e.attr("class").is_some_and(|v| !v.trim().is_empty())
}

fn contains(outer: ElementView<'_>, inner: ElementView<'_>) -> bool {
    inner.identity() == outer.identity()
        || inner.ancestors().any(|a| a.identity() == outer.identity())
}

/// The block to copy: the target's nearest ancestor with two or more children.
fn block(target: ElementView<'_>) -> Option<ElementView<'_>> {
    let parent = target.parent()?;
    let pick = target
        .ancestors()
        .take(3)
        .find(|a| a.children().count() >= 2)
        .unwrap_or(parent);
    let size = pick.descendants().count() + 1;
    (!matches!(pick.tag(), Some("html" | "body" | "main")) && size <= MAX_BLOCK).then_some(pick)
}

/// True when a scope can still tell the original block from a copy placed in `dest`:
/// some named ancestor of the block, below their common ancestor, looks like no
/// ancestor of the copy.
fn separable(block: ElementView<'_>, dest: ElementView<'_>) -> bool {
    let dest_chain: Vec<ElementView<'_>> = std::iter::once(dest).chain(dest.ancestors()).collect();
    let common: HashSet<&str> = dest_chain.iter().map(|e| e.identity()).collect();
    let copy_side: HashSet<String> = dest_chain
        .iter()
        .take_while(|e| !contains(**e, block))
        .map(|e| summary(*e))
        .collect();
    block
        .ancestors()
        .take_while(|a| !common.contains(a.identity()))
        .any(|a| named(a) && !copy_side.contains(&summary(a)))
}

/// Where the copy goes: a visible named region that holds neither the block nor
/// anything of it. Landmarks first; the task id picks among equals, so variants vary.
fn destination<'a>(
    s: &'a Snapshot,
    block: ElementView<'a>,
    salt: usize,
) -> Option<ElementView<'a>> {
    let rank = |e: ElementView<'_>| match e.tag() {
        Some("footer" | "aside" | "header" | "nav") => 0,
        Some("section" | "article" | "form" | "ul") => 1,
        _ => 2,
    };
    let mut found: Vec<ElementView<'a>> = s
        .root()
        .descendants()
        .filter(|d| d.is_visible() && named(*d) && d.children().next().is_some())
        .filter(|d| {
            !matches!(
                d.tag(),
                Some("head" | "script" | "style" | "svg" | "path" | "template")
            )
        })
        .filter(|d| !contains(*d, block) && !contains(block, *d))
        .filter(|d| separable(block, *d))
        .collect();
    found.sort_by_key(|d| rank(*d));
    let best = rank(*found.first()?);
    let top: Vec<_> = found.into_iter().filter(|d| rank(*d) == best).collect();
    Some(top[salt % top.len()])
}

/// The page's nodes with a copy of `block` appended as the last child of `dest`.
fn with_copy(
    s: &Snapshot,
    block: ElementView<'_>,
    dest: ElementView<'_>,
) -> Result<Snapshot, String> {
    let saved: Value = serde_json::from_str(&s.to_json()).map_err(|e| e.to_string())?;
    let mut nodes: Vec<Value> = saved["nodes"].as_array().cloned().unwrap_or_default();
    let at: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n["id"].as_str().unwrap_or("").to_owned(), i))
        .collect();
    let start = at[block.identity()];
    let size = block.descendants().count() + 1;
    let mut taken: HashSet<String> = at.keys().cloned().collect();
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut copy = Vec::with_capacity(size);
    for node in &nodes[start..start + size] {
        let old = node["id"].as_str().unwrap_or("").to_owned();
        let mut id = format!("x{old}");
        while taken.contains(&id) {
            id.insert(0, 'x');
        }
        taken.insert(id.clone());
        renamed.insert(old, id.clone());
        let mut node = node.clone();
        node["id"] = json!(id);
        node["parent"] = match node["parent"].as_str() {
            _ if copy.is_empty() => json!(dest.identity()),
            Some(p) => json!(renamed.get(p).cloned().unwrap_or_else(|| p.to_owned())),
            None => Value::Null,
        };
        copy.push(node);
    }
    // Rendered text of the region and everything above it now includes the copy.
    let added = block.text().unwrap_or("").to_owned();
    for e in std::iter::once(dest).chain(dest.ancestors()) {
        let n = &mut nodes[at[e.identity()]];
        let text = format!("{} {added}", n["text"].as_str().unwrap_or(""));
        n["text"] = json!(text.trim());
    }
    let end = at[dest.identity()] + dest.descendants().count() + 1;
    nodes.splice(end..end, copy);
    let file = json!({"version": saved["version"], "root": saved["root"], "nodes": nodes});
    Snapshot::from_json(&file.to_string(), Limits::default()).map_err(|e| e.to_string())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut positional: Vec<String> = Vec::new();
    let mut per_page = 4usize;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--per-page" => per_page = args.next().ok_or("--per-page needs N")?.parse()?,
            _ => positional.push(arg),
        }
    }
    let Some((out, pages)) = positional.split_first() else {
        return Err("usage: harden OUTDIR PAGEDIR... [--per-page N]".into());
    };
    let out = PathBuf::from(out);
    let (mut made, mut skipped) = (0, 0);
    for page in pages.iter().map(Path::new) {
        let text = page.to_string_lossy().to_lowercase();
        if let Some(h) = HELD_OUT.iter().find(|h| text.contains(*h)) {
            return Err(format!("refusing held-out page ({h}): {}", page.display()).into());
        }
        let (Ok(snap_json), Ok(manifest)) = (
            fs::read_to_string(page.join("snapshot.json")),
            fs::read_to_string(page.join("tasks.jsonl")),
        ) else {
            continue;
        };
        let s = Snapshot::from_json(&snap_json, Limits::default())?;
        let name = format!(
            "{}-{}",
            page.parent()
                .and_then(|p| p.file_name())
                .map_or("".into(), |n| n.to_string_lossy()),
            page.file_name().map_or("".into(), |n| n.to_string_lossy())
        );
        let mut kept = 0;
        for (n, line) in manifest
            .lines()
            .filter(|l| !l.trim().is_empty())
            .enumerate()
        {
            if kept >= per_page {
                break;
            }
            let task: Value = serde_json::from_str(line)?;
            let answer: Value = serde_json::from_str(&fs::read_to_string(
                page.join(task["answer"].as_str().unwrap_or("")),
            )?)?;
            if answer["operation"] != "find" {
                continue;
            }
            let Some(target) = answer["outcome"]["ids"][0]
                .as_str()
                .and_then(|t| s.in_root(t))
            else {
                continue;
            };
            let Some(b) = block(target) else {
                skipped += 1;
                continue;
            };
            let Some(dest) = destination(&s, b, n) else {
                skipped += 1;
                continue;
            };
            let hard = match with_copy(&s, b, dest) {
                Ok(hard) => hard,
                Err(e) => {
                    eprintln!("{name} task {}: {e}", n + 1);
                    skipped += 1;
                    continue;
                }
            };
            let dir = out.join(format!("{name}-t{:03}", n + 1));
            fs::create_dir_all(dir.join("tasks"))?;
            fs::write(dir.join("snapshot.json"), hard.to_json())?;
            let answer = json!({
                "version": 1,
                "snapshot_id": hard.fingerprint(),
                "operation": "find",
                "outcome": {"code": "Matched", "ids": [target.identity()]},
            });
            fs::write(
                dir.join("tasks/001.answer.json"),
                serde_json::to_string_pretty(&answer)?,
            )?;
            let mut list = fs::File::create(dir.join("tasks.jsonl"))?;
            let repeats = task["repeats"].as_u64().unwrap_or(1) + 1;
            writeln!(
                list,
                "{}",
                json!({"answer": "tasks/001.answer.json", "id": target.identity(), "tag": task["tag"],
                       "label": task["label"], "repeats": repeats, "copied_into": summary(dest)})
            )?;
            kept += 1;
            made += 1;
        }
    }
    println!(
        "{made} hard variants written to {}; {skipped} tasks had no safe copy",
        out.display()
    );
    Ok(())
}
