//! Run with a URL and optionally a new output directory. No page actions.
use prediq::{Limits, Operation, Request, Snapshot, el};
use prediq_browser::Browser;
use std::{env, fs, path::PathBuf, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let url = args
        .next()
        .ok_or("usage: record URL [new-output-directory]")?;
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("HTTP(S) URL required".into());
    }
    let temp = tempfile::tempdir()?;
    let folder = match args.next() {
        Some(path) => {
            let p = PathBuf::from(path);
            fs::create_dir(&p)?;
            p
        }
        None => temp.path().to_owned(),
    };
    let browser = Browser::chrome(true)?;
    browser.navigate(&url)?;
    browser.find_for(el("body"), Duration::from_secs(10))?;
    let links = el("a").attribute("href").exists();
    let query = browser.request(Operation::FindAll, &links).to_json()?;
    let report = browser.explain(&links)?;
    let snapshot = browser.capture()?;
    let answer = snapshot.replay(&query)?;
    snapshot.save(folder.join("snapshot.json"))?;
    fs::write(folder.join("query.json"), &query)?;
    fs::write(
        folder.join("answer.json"),
        serde_json::to_string_pretty(&answer)?,
    )?;
    fs::write(
        folder.join("explain.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    let loaded = Snapshot::load(folder.join("snapshot.json"), Limits::default())?;
    let saved_query = fs::read_to_string(folder.join("query.json"))?;
    let saved_answer = serde_json::from_str(&fs::read_to_string(folder.join("answer.json"))?)?;
    assert_eq!(Request::from_json(&saved_query)?.to_json()?, query);
    assert_eq!(loaded.to_json(), snapshot.to_json());
    assert!(loaded.check_answer(&saved_query, &saved_answer)?);
    println!(
        "{} | {} | live links {} | recorded IDs {} | exact replay passed",
        url,
        browser.title()?,
        report["steps"][0]["matches"],
        answer["outcome"]["ids"].as_array().unwrap().len()
    );
    Ok(())
}
