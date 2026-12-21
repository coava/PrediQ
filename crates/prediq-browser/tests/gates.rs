use prediq::{
    ElementView, Field, Limits, Literal, Page, Request, Snapshot, Step, Strategy, attr, el,
};
use prediq_browser::{Browser, Error};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

fn fixture(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance")
        .join(file)
}
fn cases() -> Value {
    serde_json::from_str(include_str!("../../../conformance/gates.json")).unwrap()
}

#[test]
fn snapshot_vectors_and_rejections() {
    for case in cases()["vectors"].as_array().unwrap() {
        let s = Snapshot::load(
            fixture(case["snapshot"].as_str().unwrap()),
            Limits::default(),
        )
        .unwrap();
        let text = case["text"].as_str().unwrap().to_owned();
        let page = Page::new(&s);
        let typed = el("button").text(&text);
        assert_eq!(json!(page.find_all(&typed).unwrap()), case["ids"]);
        let hybrid = el("button").filter({
            let text = text.clone();
            move |e| e.text() == Some(text.as_str())
        });
        assert_eq!(json!(page.find_all(hybrid).unwrap()), case["ids"]);
        assert_eq!(
            json!(
                page.find_all(move |e: &ElementView| e.tag() == Some("button")
                    && e.text() == Some(text.as_str()))
                    .unwrap()
            ),
            case["ids"]
        );
    }
    let s = Snapshot::load(fixture("customers.json"), Limits::default()).unwrap();
    let query = include_str!("../../../conformance/alex.query.json");
    assert!(
        s.check_answer(
            query,
            &serde_json::from_str(include_str!("../../../conformance/alex.answer.json")).unwrap()
        )
        .unwrap()
    );
    for (raw, code) in [
        (
            query.replace("\"version\": 1", "\"version\": 99"),
            "ProtocolMismatch",
        ),
        (query.replace("\"find\"", "\"click\""), "InvalidQuery"),
    ] {
        assert_eq!(Request::from_json(&raw).err().unwrap().code(), code);
    }
    assert_eq!(
        Snapshot::load(
            fixture("customers.json"),
            Limits {
                nodes: 2,
                ..Limits::default()
            }
        )
        .err()
        .unwrap()
        .code(),
        "SnapshotLimit"
    );
}

#[test]
#[ignore = "launches installed Chromium"]
fn live_gates() -> Result<(), Error> {
    let page = Browser::chrome(true)?;
    let cases = cases();
    let label = cases["label"].as_str().unwrap();
    let url = format!(
        "data:text/html;charset=utf-8,{}",
        include_str!("../../../conformance/gates.html")
    );
    page.navigate(&url)?;
    let typed = el("button").text(label);
    let all = page.find_all(&typed)?;
    let check = |hits: Vec<prediq_browser::Element>, expected: &Value| -> Result<(), Error> {
        let ids = expected.as_array().unwrap();
        assert_eq!(hits.len(), ids.len());
        for (hit, id) in hits.iter().zip(ids) {
            assert!(
                hit.same_node(&page.find(el("button").attr("data-key", id.as_str().unwrap()))?)
            );
        }
        Ok(())
    };
    assert_eq!(page.last_capture(), None);
    assert_eq!(
        page.explain(&typed)?["steps"][0]["strategy"],
        "browser_predicate"
    );
    check(all, &cases["ordered"])?;
    let pure = |e: &ElementView| e.tag() == Some("button") && e.text() == Some("保存 Ω");
    let local = page.find_all(pure)?;
    assert_eq!(page.last_capture(), Some(Strategy::FullSnapshot));
    assert_eq!(page.explain(pure)?["capture"], "full_snapshot");
    check(local, &cases["ordered"])?;
    let bounded = page.find_all(el("button").filter(|e| e.text() == Some("保存 Ω")))?;
    assert_eq!(page.last_capture(), Some(Strategy::CandidateView));
    check(bounded, &cases["ordered"])?;
    let projected = page.find_all(
        typed
            .clone()
            .reads([attr("data-note")])
            .filter(|f| f["data-note"] == Literal::Null),
    )?;
    assert_eq!(page.last_capture(), Some(Strategy::Projection));
    check(projected, &cases["missingNote"])?;
    check(
        page.find_all(|e: &ElementView| pure_label(e) && e.attr("data-note").is_none())?,
        &cases["missingNote"],
    )?;
    let owner = page.within(el("tr").id("owner"));
    let old = owner.find(&typed)?;
    assert!(
        old.same_node(&page.find(el("button").attr("data-key", cases["owner"].as_str().unwrap()))?)
    );
    let scoped = page.within(|e: &ElementView| e.attr("id") == Some("owner"));
    assert!(scoped.find(pure)?.same_node(&old));
    assert!(matches!(
        page.within(el("tr")).find_all(&typed),
        Err(Error::Query(prediq::Error::AmbiguousMatch(Step::Scope(0))))
    ));
    assert!(matches!(
        page.find(&typed),
        Err(Error::Query(prediq::Error::AmbiguousMatch(Step::Terminal)))
    ));
    assert!(page.find_all(el("footer"))?.is_empty());
    assert!(matches!(
        page.find(el("footer")),
        Err(Error::Query(prediq::Error::NoMatch(_)))
    ));
    assert!(matches!(
        page.find_for(el("footer"), Duration::from_millis(120)),
        Err(Error::Timeout)
    ));
    let wanted = std::rc::Rc::new(std::cell::Cell::new("q7"));
    let key = wanted.clone();
    let reused = typed
        .clone()
        .filter(move |e| e.attr("data-key") == Some(key.get()));
    for id in ["q7", "x2"] {
        wanted.set(id);
        let hit = page.find(&reused)?;
        assert!(hit.same_node(
            &page.find(move |e: &ElementView| pure_label(e) && e.attr("data-key") == Some(id))?
        ));
        assert!(hit.same_node(&page.find(el("button").attr("data-key", id))?));
    }
    let guarded = page.find_all(|e: &ElementView| {
        e.tag() == Some("button")
            && e.attr("data-note").is_some()
            && e.attr("data-note").unwrap().is_empty()
    })?;
    assert_eq!(guarded.len(), 1);
    assert!(!page.capture()?.to_json().contains("private-marker"));
    assert!(
        !page
            .explain(el("button").text("private-marker"))?
            .to_string()
            .contains("private-marker")
    );
    assert_eq!(
        page.find_all(el("input").select(Field::Value {}))?,
        vec![Value::Null, Value::Null]
    );
    page.find(el("button").id("replace"))?.click()?;
    assert!(matches!(old.click(), Err(Error::StaleSnapshot)));
    page.navigate(
        "data:text/html,<body><script>document.body.innerHTML='<i></i>'.repeat(100001)</script>",
    )?;
    assert_eq!(page.capture().err().unwrap().code(), "SnapshotLimit");
    Ok(())
}
fn pure_label(e: &ElementView) -> bool {
    e.tag() == Some("button") && e.text() == Some("保存 Ω")
}
