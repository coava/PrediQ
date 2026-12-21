//! Offline answers for projected query-v2 requests (spec section 2.7): an answer
//! stores identities and values, and both must match.
use prediq_core::{Limits, Snapshot};
use serde_json::{Value, json};

const CUSTOMERS: &str = include_str!("../../../conformance/customers.json");

fn snapshot() -> Snapshot {
    Snapshot::from_json(CUSTOMERS, Limits::default()).unwrap()
}

#[test]
fn customers_canonical_bytes_keep_the_original_digest() {
    let s = snapshot();
    assert_eq!(s.to_json().len(), 1356);
    assert_eq!(
        s.fingerprint(),
        "sha256:c5f7342713c56cb944a4c07b41817e8b0eccacdcef824c35399905a50b871777"
    );
}

#[test]
fn projected_records_require_declared_order_even_after_json_round_trip() {
    let s = snapshot();
    let mut select = json!({"kind":"record","fields":[
        {"key":"name","source":{"field":"text"}},
        {"key":"href","source":{"field":"attr","name":"href"}},
        {"key":"enabled","source":{"field":"enabled"}}
    ]});
    let query = emails(select.clone());
    let raw = s.replay(&query).unwrap().to_string();
    let answer: Value = serde_json::from_str(&raw).unwrap();
    let rows = &answer["outcome"]["values"];
    assert_eq!(
        rows[0].to_string(),
        r#"{"name":"pat@example.test","href":null,"enabled":true}"#
    );
    assert!(s.check_answer(&query, &answer).unwrap());

    // Changing only the order of the submitted query or one saved row fails.
    select["fields"].as_array_mut().unwrap().swap(0, 1);
    assert!(!s.check_answer(&emails(select), &answer).unwrap());
    let mut changed = answer.clone();
    changed["outcome"]["values"][1] =
        json!({"href":null,"name":"alex@example.test","enabled":true});
    assert_eq!(changed, answer); // ordinary map equality misses this
    assert!(!s.check_answer(&query, &changed).unwrap());
    for (key, wrong) in [
        ("href", json!("")),
        ("enabled", json!("true")),
        ("enabled", json!(1)),
    ] {
        let mut changed = answer.clone();
        changed["outcome"]["values"][0][key] = wrong;
        assert!(!s.check_answer(&query, &changed).unwrap());
    }
    let mut metadata = answer;
    metadata.as_object_mut().unwrap().sort_keys();
    let outcome = metadata["outcome"].as_object_mut().unwrap();
    let code = outcome.shift_remove("code").unwrap();
    outcome.insert("code".into(), code);
    assert!(s.check_answer(&query, &metadata).unwrap());
}

fn emails(select: Value) -> String {
    json!({
        "version": 2, "operation": "find_all", "scopes": [],
        "predicate": {"op":"and","args":[
            {"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"td"}},
            {"op":"contains","left":{"field":"text"},"value":"@"}]},
        "select": select
    })
    .to_string()
}

fn record() -> Value {
    json!({"kind":"record","fields":[
        {"key":"email","source":{"field":"text"}},
        {"key":"tag","source":{"field":"tag"}}]})
}

fn edit_in(row: &str) -> String {
    json!({
        "version": 2, "operation": "find",
        "scopes": [{"op":"and","args":[
            {"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"tr"}},
            {"op":"any","relation":"descendants","predicate":
                {"op":"eq","left":{"field":"text"},"right":{"type":"string","value":row}}}]}],
        "predicate": {"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Edit"}},
        "select": {"kind":"scalar","source":{"field":"text"}}
    })
    .to_string()
}

#[test]
fn projected_replay_records_identities_and_values_in_order() {
    let s = snapshot();
    let answer = s.replay(&emails(record())).unwrap();
    assert_eq!(answer["operation"], "find_all");
    assert_eq!(
        answer["outcome"],
        json!({"code":"Projected","ids":["pat-email","alex-email"],"values":[
            {"email":"pat@example.test","tag":"td"},
            {"email":"alex@example.test","tag":"td"}]})
    );
    // Field order is part of the answer.
    let keys: Vec<_> = answer["outcome"]["values"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, ["email", "tag"]);
    assert!(s.check_answer(&emails(record()), &answer).unwrap());
}

#[test]
fn wrong_field_or_wrong_element_fails_even_with_equal_values() {
    let s = snapshot();
    let answer = s.replay(&edit_in("alex@example.test")).unwrap();
    assert_eq!(
        answer["outcome"],
        json!({"code":"Projected","ids":["alex-edit"],"values":["Edit"]})
    );
    // Same value "Edit", read from Pat's button: the identities differ.
    assert!(
        !s.check_answer(&edit_in("pat@example.test"), &answer)
            .unwrap()
    );

    // Right elements, wrong field.
    let texts = s
        .replay(&emails(json!({"kind":"scalar","source":{"field":"text"}})))
        .unwrap();
    let tags = emails(json!({"kind":"scalar","source":{"field":"tag"}}));
    assert!(!s.check_answer(&tags, &texts).unwrap());
}

#[test]
fn v1_and_v2_answers_do_not_cross() {
    let s = snapshot();
    let projected = s.replay(&edit_in("alex@example.test")).unwrap();
    let v1 = include_str!("../../../conformance/alex.query.json");
    assert!(!s.check_answer(v1, &projected).unwrap());

    let v1_answer: Value =
        serde_json::from_str(include_str!("../../../conformance/alex.answer.json")).unwrap();
    assert!(
        !s.check_answer(&edit_in("alex@example.test"), &v1_answer)
            .unwrap()
    );
    assert!(s.check_answer(v1, &v1_answer).unwrap());
}

#[test]
fn unresolved_projection_reports_the_failure_without_values() {
    let s = snapshot();
    let ambiguous = json!({
        "version": 2, "operation": "find", "scopes": [],
        "predicate": {"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Edit"}},
        "select": {"kind":"scalar","source":{"field":"text"}}
    })
    .to_string();
    let outcome = &s.replay(&ambiguous).unwrap()["outcome"];
    assert_eq!(outcome["code"], "AmbiguousMatch");
    assert!(outcome.get("values").is_none());
}
