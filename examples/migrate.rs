//! Turn existing XPath or CSS locators into verified PrediQ code (spec section 7.4,
//! "Locator migration").
//!
//! cargo run -p prediq-assist --example migrate -- --url URL --xpath EXPR [options]
//! cargo run -p prediq-assist --example migrate -- --url URL --css EXPR [options]
//! cargo run -p prediq-assist --example migrate -- --url URL --batch FILE [options]
//!
//! --all                    the locator means every match (find_all); default is one element
//! --provider local|openai  local is llama-server (default; page content stays on this
//!                          machine). openai reads OPENAI_API_KEY from the environment.
//! --model NAME             default gpt-6.3-astra for openai, the server's model for local
//! --url-llm URL            model server URL (local default http://127.0.0.1:8080/v1)
//! --attempts N             proposal attempts with feedback (default 3)
//! --lang csharp|rust|both  code to print (default csharp)
//! --log FILE               append each run (transcript, verdicts, settings) as a JSON line
//! --headed                 show the browser window
//!
//! Batch FILE: one locator per line; "css:" prefix for CSS, otherwise XPath; blank lines
//! and lines starting with # are skipped. All locators run against the same page. Each
//! result is printed as one JSON line; a summary goes to stderr.
//!
//! The source locator runs once, only to find which elements it means. The generated
//! code never uses it. Code is printed only for a query verified against those elements.
use prediq::{Operation, Request, el};
use prediq_assist::{Assistant, OpenAiCompatible, ProposerConfig, Task, Verdict};
use prediq_browser::{Browser, Source};
use serde_json::{Value, json};
use std::{io::Write, process::ExitCode, time::Duration};

struct Options {
    all: bool,
    lang: String,
    attempts: usize,
    log: Option<String>,
}

fn source_of(line: &str) -> Source {
    match line.strip_prefix("css:") {
        Some(css) => Source::Css(css.trim().to_owned()),
        None => Source::XPath(line.trim().to_owned()),
    }
}

fn describe(source: &Source) -> String {
    match source {
        Source::XPath(x) => format!("XPath: {x}"),
        Source::Css(c) => format!("CSS selector: {c}"),
    }
}

fn code_for(request: &Request, lang: &str) -> Result<Value, prediq::Error> {
    let mut out = serde_json::Map::new();
    if lang == "csharp" || lang == "both" {
        out.insert("csharp".into(), json!(prediq::codegen::csharp(request)?));
    }
    if lang == "rust" || lang == "both" {
        out.insert("rust".into(), json!(prediq::codegen::rust(request)?));
    }
    Ok(Value::Object(out))
}

/// Migrate one locator. Never fails on a per-locator problem: the result says what
/// happened, so a batch keeps going.
fn migrate_one(
    browser: &Browser,
    assistant: &Assistant<OpenAiCompatible>,
    source: &Source,
    opts: &Options,
) -> Value {
    let base = json!({"source": describe(source)});
    let with = |mut v: Value, extra: Value| {
        for (k, x) in extra.as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        v
    };
    let (snapshot, ids) = match browser.capture_with_source(source) {
        Ok(r) => r,
        Err(e) => return with(base, json!({"status":"error","message":e.to_string()})),
    };
    // Spec 7.4: settle what the locator means before asking any model.
    if ids.is_empty() {
        return with(
            base,
            json!({"status":"NoMatch","message":"the locator matches nothing on this page"}),
        );
    }
    // PrediQ lookups only ever return visible elements (spec section 3), live and
    // offline, so a hidden match can never be selected. Set hidden matches aside (often
    // a responsive duplicate, such as a collapsed mobile menu) and continue with the
    // visible ones; if none is visible, stop before spending model attempts.
    let matched = ids.len();
    let ids: Vec<String> = ids
        .into_iter()
        .filter(|id| snapshot.get(id).is_some_and(|e| e.is_visible()))
        .collect();
    let hidden = matched - ids.len();
    if ids.is_empty() {
        return with(
            base,
            json!({"status":"Hidden","matches":matched,"hidden":hidden,
                "message":format!("the locator matches {} (not rendered, or visibility: hidden); PrediQ only finds visible elements",
                    if matched == 1 { "only a hidden element".to_owned() } else { format!("{matched} elements, all hidden") })}),
        );
    }
    let base = if hidden > 0 {
        with(
            base,
            json!({"ignored_hidden":hidden,
                "note":format!("{hidden} hidden match(es) set aside; PrediQ only finds visible elements")}),
        )
    } else {
        base
    };
    if ids.len() > 1 && !opts.all {
        return with(
            base,
            json!({"status":"AmbiguousMatch","matches":ids.len(),
                "message":format!("the locator matches {} elements; rerun with --all if all of them are meant", ids.len())}),
        );
    }
    let operation = if opts.all {
        Operation::FindAll
    } else {
        Operation::Find
    };
    let task = match Task::new(&snapshot, operation, ids.clone(), Some(describe(source))) {
        Ok(t) => t,
        Err(e) => return with(base, json!({"status":"error","message":e.to_string()})),
    };
    let proposal = match assistant.propose(&task) {
        Ok(p) => p,
        Err(e) => return with(base, json!({"status":"error","message":e.to_string()})),
    };
    if let Some(path) = &opts.log {
        let line = serde_json::to_string(&proposal).unwrap_or_default();
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{line}");
        }
    }
    let attempts: Vec<Value> = proposal
        .attempts
        .iter()
        .map(|a| {
            let detail = match &a.verdict {
                Verdict::Invalid { message } => json!(message),
                Verdict::Ambiguous { matches, .. } | Verdict::WrongTarget { matches } => {
                    json!(format!("{} matches", matches.len()))
                }
                _ => Value::Null,
            };
            json!({"verdict": a.verdict.label(), "detail": detail})
        })
        .collect();
    let base = with(
        base,
        json!({"operation":operation,"targets":ids.len(),"attempts":attempts}),
    );
    let Some(query) = proposal.query else {
        return with(
            base,
            json!({"status":"NotVerified","message":"no proposal selected exactly these elements"}),
        );
    };
    let code = Request::from_json(&query).and_then(|r| code_for(&r, &opts.lang));
    match code {
        Ok(code) => with(
            base,
            json!({"status":"Verified","query":serde_json::from_str::<Value>(&query).unwrap_or(Value::Null),"code":code}),
        ),
        // A verified query the SDK cannot express: report it, never print wrong code.
        Err(e) => with(
            base,
            json!({"status":"NoCode","query":serde_json::from_str::<Value>(&query).unwrap_or(Value::Null),"message":e.to_string()}),
        ),
    }
}

fn run() -> Result<bool, Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (mut url, mut provider, mut model, mut llm_url) = (None, None, None, None);
    let mut sources = Vec::new();
    let mut batch = None;
    let mut headed = false;
    let mut opts = Options {
        all: false,
        lang: "csharp".into(),
        attempts: 3,
        log: None,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--url" => url = Some(value()?),
            "--xpath" => sources.push(Source::XPath(value()?)),
            "--css" => sources.push(Source::Css(value()?)),
            "--batch" => batch = Some(value()?),
            "--all" => opts.all = true,
            "--provider" => provider = Some(value()?),
            "--model" => model = Some(value()?),
            "--url-llm" => llm_url = Some(value()?),
            "--attempts" => opts.attempts = value()?.parse()?,
            "--lang" => opts.lang = value()?,
            "--log" => opts.log = Some(value()?),
            "--headed" => headed = true,
            other => {
                return Err(format!("unknown argument {other}; see examples/migrate.rs").into());
            }
        }
    }
    let url = url.ok_or("--url is required")?;
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("--url must be an http(s) URL".into());
    }
    if !["csharp", "rust", "both"].contains(&opts.lang.as_str()) {
        return Err("--lang must be csharp, rust or both".into());
    }
    if let Some(path) = &batch {
        for line in std::fs::read_to_string(path)?.lines() {
            let line = line.trim();
            if !line.is_empty() && !line.starts_with('#') {
                sources.push(source_of(line));
            }
        }
    }
    if sources.is_empty() {
        return Err("give --xpath, --css or --batch".into());
    }

    let mut config = match provider.as_deref().unwrap_or("local") {
        "local" => ProposerConfig::local(),
        "openai" => ProposerConfig::openai(model.clone().unwrap_or("gpt-6.3-astra".into()))?,
        other => return Err(format!("unknown provider {other}; use local or openai").into()),
    };
    if config.provider == "local" {
        if let Ok(env_url) = std::env::var("PREDIQ_LLM_URL") {
            config.base_url = env_url;
        }
        if let Some(m) = &model {
            config.model = m.clone();
        }
    }
    if let Some(u) = llm_url {
        config.base_url = u;
    }
    // Spec 7.4: name the provider before any page content leaves the machine.
    if config.provider == "local" {
        eprintln!(
            "model: {} at {} (page content stays on this machine)",
            config.model, config.base_url
        );
    } else {
        eprintln!(
            "model: {} via {}. Excerpts of {} around the target elements will be sent to {}.",
            config.model, config.base_url, url, config.provider
        );
    }

    let mut assistant = Assistant::new(OpenAiCompatible::new(config));
    assistant.max_attempts = opts.attempts;
    let browser = Browser::chrome(!headed)?;
    browser.navigate(&url)?;
    browser.find_for(el("body"), Duration::from_secs(10))?;

    let single = sources.len() == 1 && batch.is_none();
    let mut verified = 0;
    for source in &sources {
        let result = migrate_one(&browser, &assistant, source, &opts);
        let status = result["status"].as_str().unwrap_or("error").to_owned();
        if status == "Verified" {
            verified += 1;
        }
        if single {
            // Code on stdout, everything else on stderr, so the output can be piped.
            if let Some(note) = result["note"].as_str() {
                eprintln!("note: {note}");
            }
            for a in result["attempts"].as_array().into_iter().flatten() {
                eprintln!(
                    "attempt: {} {}",
                    a["verdict"].as_str().unwrap_or(""),
                    a["detail"].as_str().unwrap_or("")
                );
            }
            match status.as_str() {
                "Verified" => {
                    for (lang, code) in result["code"].as_object().into_iter().flatten() {
                        if opts.lang == "both" {
                            println!("// {lang}");
                        }
                        println!("{}", code.as_str().unwrap_or(""));
                    }
                }
                _ => eprintln!(
                    "{status}: {}",
                    result["message"].as_str().unwrap_or("see attempts above")
                ),
            }
        } else {
            println!("{}", serde_json::to_string(&result)?);
        }
    }
    if !single {
        eprintln!("{verified} of {} locators verified", sources.len());
    }
    Ok(verified == sources.len())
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
