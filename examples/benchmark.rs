//! Read-only CDP timing, independent of the scored fixture suite.
use prediq::el;
use prediq_browser::Browser;
use serde_json::json;
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let browser = Browser::chrome(true)?;
    let url = std::env::args().nth(1);
    browser.navigate(
        url.as_deref()
            .unwrap_or("data:text/html,<a href='/'>Home</a><a>Other</a>"),
    )?;
    browser.find_for(el("body"), Duration::from_secs(10))?;
    let query = el("a").attribute("href").exists();
    let cold = browser.explain(&query)?;
    let mut times = Vec::new();
    let mut counts = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        counts.push(browser.find_all(&query)?.len());
        times.push(start.elapsed().as_secs_f64() * 1000.);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "url":url,"first":cold,"warm":browser.explain(&query)?,
            "median_ms":(times[14]+times[15])/2., "p95_ms":times[28],
            "min_matches":counts.iter().min(),"max_matches":counts.iter().max()
        }))?
    );
    Ok(())
}
