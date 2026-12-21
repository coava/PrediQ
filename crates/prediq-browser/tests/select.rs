use prediq::{Field, Literal, Select, Strategy, attr, el};
use prediq_browser::{Browser, Error};
use serde_json::json;

#[test]
#[ignore = "launches headless Chrome"]
fn atomic_outputs() -> Result<(), Error> {
    let page = Browser::chrome(true)?;
    page.navigate("data:text/html,<button data-id='1'>Edit</button><button data-id='2'>Edit</button><input type=password value=secret><input type=file>")?;
    let record = Select::record([("label", Field::Text {}), ("id", attr("data-id"))]);
    let report = page.explain_selection(&el("button").select(record.clone()).then(|v| v))?;
    assert_eq!(report["rows_projected"], 2);
    assert_eq!(report["host_transforms"], 2);
    assert_eq!(report["browser_requests"], 1);
    assert!(report["snapshot_bytes"].as_u64().unwrap() > 0);
    assert!(!report.to_string().contains("Edit"));
    let values = page.find_all(el("button").select(record.clone()))?;
    assert_eq!(values[0].to_string(), r#"{"label":"Edit","id":"1"}"#);
    let numeric = Select::record([
        ("name", Field::Text {}),
        ("2", attr("data-id")),
        ("1", attr("missing")),
    ]);
    let first = page.find(el("button").attr("data-id", "1").select(numeric))?;
    assert_eq!(first.to_string(), r#"{"name":"Edit","2":"1","1":null}"#);
    assert_eq!(
        json!(values),
        json!([{"label":"Edit","id":"1"},{"label":"Edit","id":"2"}])
    );
    assert_eq!(page.last_capture(), Some(Strategy::Projection));
    let eligible = el("button")
        .reads([attr("data-id")])
        .filter(|d| d["data-id"] == Literal::String("2".into()));
    assert_eq!(
        page.find(eligible.clone().select(record.clone()))?
            .to_string(),
        r#"{"label":"Edit","id":"2"}"#
    );
    assert_eq!(
        page.find(eligible.select(record).then(|v| v["id"].clone()))?,
        "2"
    );
    assert_eq!(page.last_capture(), Some(Strategy::Projection));
    let invalid = el("button")
        .reads([attr("data-id")])
        .filter(|d| d.contains_key("text"));
    assert_eq!(
        page.find_all(invalid.select(Field::Text {}))
            .unwrap_err()
            .code(),
        "PredicateError"
    );
    assert_eq!(
        page.find(
            el("button")
                .select(Field::Text {})
                .then(|_| panic!("must not run"))
        )
        .unwrap_err()
        .code(),
        "AmbiguousMatch"
    );
    assert_eq!(
        page.find_all(el("input").select(Field::Value {}))?,
        vec![json!(null), json!(null)]
    );
    assert_eq!(
        page.find_all(el("button").select_callback(|e| json!(e.text())))?,
        vec![json!("Edit"), json!("Edit")]
    );
    assert_eq!(page.last_capture(), Some(Strategy::FullSnapshot));
    assert_eq!(
        page.find_all(el("button").select_callback(|_| json!([])))
            .unwrap_err()
            .code(),
        "ProjectionError"
    );
    Ok(())
}
