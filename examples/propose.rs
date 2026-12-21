//! Ask a language model for a query that selects a recorded answer.
//!
//! cargo run --example propose -- SNAPSHOT ANSWER [options]
//! cargo run --example propose -- --provider openai --list-models
//!
//! --provider local|openai|nvidia  local is llama-server (default). openai and nvidia
//!                                 read OPENAI_API_KEY or NVIDIA_API_KEY from the
//!                                 environment and need --model.
//! --model NAME  --url URL  --temperature T  --attempts N  --hint TEXT
//! --verbose     print the prompt, each answer and each feedback message
//! --log FILE    append the whole run (transcript, verdicts, settings) as one JSON line
//! --list-models print the provider's model names and exit
//!
//! Progress goes to stderr. Only a verified query is printed to stdout.
//! API keys are never accepted as arguments, printed or logged.
use prediq::{Limits, Snapshot};
use prediq_assist::{Assistant, OpenAiCompatible, ProposerConfig, Task, Verdict};
use std::{process::ExitCode, time::Instant};

fn run() -> Result<bool, Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut positional = Vec::new();
    let (mut hint, mut log) = (None, None);
    let (mut provider, mut model, mut url, mut temperature) = (None, None, None, None);
    let mut attempts = 3;
    let (mut verbose, mut list_models) = (false, false);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--provider" => provider = Some(value()?),
            "--model" => model = Some(value()?),
            "--url" => url = Some(value()?),
            "--temperature" => temperature = Some(value()?.parse::<f64>()?),
            "--attempts" => attempts = value()?.parse()?,
            "--hint" => hint = Some(value()?),
            "--log" => log = Some(value()?),
            "--verbose" => verbose = true,
            "--list-models" => list_models = true,
            _ => positional.push(arg),
        }
    }
    let need_model = || model.clone().ok_or("--model is required for this provider");
    let mut config = match provider.as_deref().unwrap_or("local") {
        "local" => ProposerConfig::local(),
        "openai" if list_models => ProposerConfig::openai("")?,
        "nvidia" if list_models => ProposerConfig::nvidia("")?,
        "openai" => ProposerConfig::openai(need_model()?)?,
        "nvidia" => ProposerConfig::nvidia(need_model()?)?,
        other => return Err(format!("unknown provider {other}").into()),
    };
    if config.provider == "local" {
        if let Ok(env_url) = std::env::var("PREDIQ_LLM_URL") {
            config.base_url = env_url;
        }
        if let Some(m) = &model {
            config.model = m.clone();
        }
    }
    if let Some(u) = url {
        config.base_url = u;
    }
    if temperature.is_some() {
        config.temperature = temperature;
    }
    if list_models {
        for name in OpenAiCompatible::new(config).list_models()? {
            println!("{name}");
        }
        return Ok(true);
    }

    let [snapshot_path, answer_path] = positional.as_slice() else {
        return Err("usage: propose SNAPSHOT ANSWER [options]; see examples/propose.rs".into());
    };
    let snapshot = Snapshot::load(snapshot_path, Limits::default())?;
    let answer = serde_json::from_str(&std::fs::read_to_string(answer_path)?)?;
    let task = Task::from_answer(&snapshot, &answer, hint)?;
    eprintln!(
        "{} model {} at {}",
        config.provider, config.model, config.base_url
    );

    let mut assistant = Assistant::new(OpenAiCompatible::new(config));
    assistant.max_attempts = attempts;
    let started = Instant::now();
    let proposal = assistant.propose(&task)?;
    if let Some(path) = &log {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        writeln!(file, "{}", serde_json::to_string(&proposal)?)?;
    }
    if verbose {
        eprintln!("prompt:\n{}", proposal.transcript[1].content);
    }
    for (i, attempt) in proposal.attempts.iter().enumerate() {
        let detail = match &attempt.verdict {
            Verdict::Invalid { message } => format!(": {message}"),
            Verdict::Ambiguous { matches, .. } | Verdict::WrongTarget { matches } => {
                format!(": {} matches", matches.len())
            }
            _ => String::new(),
        };
        eprintln!("attempt {}: {}{detail}", i + 1, attempt.verdict.label());
        if verbose {
            eprintln!(
                "  {}",
                attempt.response.split_whitespace().collect::<String>()
            );
            if let Some(note) = &attempt.feedback {
                eprintln!("  feedback: {}", note.replace('\n', "\n    "));
            }
        }
    }
    eprintln!("{:.1}s", started.elapsed().as_secs_f64());
    let Some(query) = proposal.query else {
        eprintln!("no verified query");
        return Ok(false);
    };
    // Independent final check through the same path as `make verify`.
    assert!(snapshot.check_answer(&query, &answer)?);
    println!("{query}");
    Ok(true)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
