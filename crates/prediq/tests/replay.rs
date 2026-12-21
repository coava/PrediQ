use prediq::*;
use serde_json::{Value, json};

const CUSTOMERS: &str = include_str!("../../../conformance/customers.json");
fn capture() -> Snapshot {
    Snapshot::from_json(CUSTOMERS, Limits::default()).unwrap()
}

#[test]
fn recorded_customer_identity_matches_a_different_typed_query() {
    let s = capture();
    let answer: Value =
        serde_json::from_str(include_str!("../../../conformance/alex.answer.json")).unwrap();
    let proposal = include_str!("../../../conformance/alex.query.json");
    assert!(s.check_answer(proposal, &answer).unwrap());
    assert!(
        !s.check_answer(
            &proposal.replace("alex@example.test", "pat@example.test"),
            &answer
        )
        .unwrap()
    );
    assert!(
        s.check_answer(
            &button("Edit")
                .in_row(row().has_cell(text("alex@example.test")))
                .to_json()
                .unwrap(),
            &answer
        )
        .unwrap()
    );
}

#[test]
fn every_portable_operator_and_operation_round_trips() {
    let s = capture();
    let page = Page::new(&s).within(row().has_cell(cell().text("alex@example.test")));
    let queries = [
        any_el(),
        el("div")
            .attr("data-x", "東京 \"'")
            .id("a")
            .text_contains("Ω")
            .has_class("foo")
            .class_contains("bar")
            .enabled()
            .visible()
            .nth_child(2)
            .nth_of_type(1),
        input()
            .attribute("name")
            .starts_with("test")
            .attribute("value")
            .contains("A"),
        any_of([link("x"), button("Edit"), dialog("x"), checkbox("x")]).and_(not_(text("Y"))),
        row()
            .has_cell(cell())
            .has_child(input())
            .has(any_el())
            .all(Relation::Siblings, any_el()),
        el("p")
            .parent(el("article"))
            .inside(el("body"))
            .preceded_by(el("a"))
            .followed_by(el("div"))
            .first_after(text("Anchor"))
            .in_row(row()),
        el("a")
            .attribute("href")
            .exists()
            .attribute("name")
            .in_(["a", "b"]),
    ];
    for q in queries {
        let encoded = q.to_json().unwrap();
        assert_eq!(
            Query::from_json(&encoded).unwrap().to_json().unwrap(),
            encoded
        );
        for op in [
            Operation::Find,
            Operation::FindAll,
            Operation::Exists,
            Operation::Count,
            Operation::Explain,
        ] {
            let wire = page.request(op, &q).to_json().unwrap();
            assert_eq!(Request::from_json(&wire).unwrap().to_json().unwrap(), wire);
            assert!(s.replay(&wire).is_ok());
        }
    }
    assert!(el("a").filter(|_| true).to_json().is_err());
}

#[test]
fn canonical_disk_format_and_snapshot_bound_answers() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("customers.json");
    let s = capture();
    s.save(&path).unwrap();
    let saved = Snapshot::load(&path, Limits::default()).unwrap();
    assert_eq!(saved.to_json(), s.to_json());
    let query = Page::new(&s)
        .within(row().has_cell(cell().text("alex@example.test")))
        .request(Operation::Find, button("Edit"))
        .to_json()
        .unwrap();
    let answer = s.replay(&query).unwrap();
    assert_eq!(answer["outcome"]["ids"], json!(["alex-edit"]));
    let equivalent = el("button")
        .in_row(row().has_cell(text("alex@example.test")))
        .to_json()
        .unwrap();
    assert!(saved.check_answer(&equivalent, &answer).unwrap());
    let wrong = equivalent.replace("alex@example.test", "pat@example.test");
    assert!(!saved.check_answer(&wrong, &answer).unwrap());
    let other =
        Snapshot::from_json(&CUSTOMERS.replace("active", "pending"), Limits::default()).unwrap();
    assert_eq!(
        other.check_answer(&query, &answer),
        Err(Error::SnapshotMismatch)
    );
    let all = Page::new(&s)
        .request(Operation::FindAll, button("Edit"))
        .to_json()
        .unwrap();
    let mut reversed = s.replay(&all).unwrap();
    reversed["outcome"]["ids"].as_array_mut().unwrap().reverse();
    assert!(!s.check_answer(&all, &reversed).unwrap());
}

#[test]
fn structured_errors_and_explain_have_codes_and_scope_context() {
    let s = capture();
    let page = Page::new(&s).within(row());
    let expected = json!({"version":1,"code":"AmbiguousMatch","step":{"kind":"scope","index":0}});
    let error = page.find(button("Edit")).unwrap_err();
    assert_eq!(serde_json::to_value(error).unwrap(), expected);
    let report = page.explain(button("Edit")).unwrap();
    let data: Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(data["code"], "AmbiguousMatch");
    assert_eq!(data["steps"][0]["matches"], 2);
    assert_eq!(data["steps"][0]["step"], expected["step"]);
    assert!(!report.to_json().contains("Edit"));
    let missing = button("absent").to_json().unwrap();
    let answer = s.replay(&missing).unwrap();
    assert_eq!(answer["outcome"]["code"], "NoMatch");
    assert!(s.check_answer(&missing, &answer).unwrap());
    assert!(
        s.replay(r#"{"version":1,"operation":"find","scopes":[],"predicate":{"op":"host"}}"#)
            .is_err()
    );
}

#[test]
fn malformed_snapshots_fail_and_sensitive_values_are_removed() {
    let snapshot=Snapshot::from_json(r#"[{"id":"0","tag":"input","attributes":{"type":"password","value":"private"},"value":"private"}]"#,Limits::default()).unwrap();
    let wire = snapshot.to_json();
    assert!(!wire.contains("private"));
    let mut v: Value = serde_json::from_str(&wire).unwrap();
    v["root"] = json!("missing");
    assert!(Snapshot::from_json(&v.to_string(), Limits::default()).is_err());
    v["root"] = json!("0");
    v["nodes"][0].as_object_mut().unwrap().remove("visible");
    assert!(Snapshot::from_json(&v.to_string(), Limits::default()).is_err());
    v["version"] = json!(99);
    assert!(matches!(
        Snapshot::from_json(&v.to_string(), Limits::default()),
        Err(Error::ProtocolMismatch(99))
    ));
}
