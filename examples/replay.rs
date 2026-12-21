//! Evaluate a data-only proposal offline. Exit 1 for an incorrect answer, 2 for invalid input.
use prediq::{Error, Limits, Snapshot};
use serde_json::{Value, json};
use std::{env, fs, process::ExitCode};

fn run() -> Result<Value, Error> {
    let mut args = env::args().skip(1);
    let usage =
        || Error::InvalidQuery("usage: replay snapshot.json query.json [answer.json]".into());
    let read =
        |path: String| fs::read_to_string(path).map_err(|e| Error::SnapshotIo(e.to_string()));
    let snapshot = Snapshot::load(args.next().ok_or_else(usage)?, Limits::default())?;
    let query = read(args.next().ok_or_else(usage)?)?;
    if let Some(path) = args.next() {
        let answer = serde_json::from_str(&read(path)?).map_err(|_| Error::InvalidAnswer)?;
        let ok = snapshot.check_answer(&query, &answer)?;
        return Ok(json!({"version":1,"code":if ok{"AnswerMatched"}else{"AnswerMismatch"}}));
    }
    snapshot.replay(&query)
}
fn main() -> ExitCode {
    match run() {
        Ok(value) => {
            println!("{value}");
            if value["code"] == "AnswerMismatch" {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => {
            eprintln!("{}", error.to_json());
            ExitCode::from(2)
        }
    }
}
