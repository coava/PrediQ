use prediq::*;
use serde_json::json;

#[test]
fn projection_wire_is_strict_and_separate() {
    let q = el("td").select(Select::record([
        ("Name", Field::Text {}),
        ("Id", attr("data-id")),
    ]));
    let raw = q.to_json(Operation::FindAll).unwrap();
    assert_eq!(
        ProjectedRequest::from_json(&raw)
            .unwrap()
            .to_json()
            .unwrap(),
        raw
    );
    assert!(Request::from_json(&raw).is_err());
    assert!(q.to_json(Operation::Count).is_err());
    assert!(ProjectedRequest::from_json(&raw.replace("\"Id\"", "\"Name\"")).is_err());
    assert!(ProjectedRequest::from_json(&raw.replace("data-id", "bad name")).is_err());
    assert!(q.then(|_| json!("test")).to_json(Operation::Find).is_err());
}

#[test]
fn snapshot_projection_respects_scope_and_null() {
    let s=Snapshot::from_json(r#"[{"id":"r","tag":"div"},{"id":"x","tag":"b","parent":"r","text":"A"},{"id":"y","tag":"b","parent":"r","text":"A","attributes":{"data-id":""}}]"#,Limits::default()).unwrap();
    let p = Page::new(&s).within(el("div"));
    let q = el("b").select(Select::record([
        ("name", Field::Text {}),
        ("id", attr("data-id")),
    ]));
    let result = p.find_all(q).unwrap();
    assert_eq!(result[0].to_string(), r#"{"name":"A","id":null}"#);
    assert_eq!(result[1].to_string(), r#"{"name":"A","id":""}"#);
    assert_eq!(
        p.find(el("b").select_callback(|_| panic!("must not run")))
            .unwrap_err()
            .code(),
        "AmbiguousMatch"
    );
    assert_eq!(
        p.find_all(el("b").select_callback(|_| json!([])))
            .unwrap_err()
            .code(),
        "ProjectionError"
    );
    assert_eq!(
        json!(result),
        json!([{"name":"A","id":null},{"name":"A","id":""}])
    );
}
