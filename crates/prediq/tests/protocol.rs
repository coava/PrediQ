use prediq::*;
use serde_json::{Value, json};

fn snapshot() -> Snapshot {
    Snapshot::from_json(
        r#"[{"id":"login","tag":"button","text":"Login"}]"#,
        Limits::default(),
    )
    .unwrap()
}

#[test]
fn section_2_7_round_trip() {
    let expected = json!({
        "version":1, "operation":"find", "scopes":[],
        "predicate":{"op":"and","args":[
            {"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"button"}},
            {"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Login"}}
        ]}
    });
    let s = snapshot();
    let request = Page::new(&s).request(Operation::Find, el("button").text("Login"));
    let wire = request.to_json().unwrap();
    assert_eq!(serde_json::from_str::<Value>(&wire).unwrap(), expected);
    let decoded = Request::from_json(&wire).unwrap();
    assert!(matches!(
        s.execute(None, &decoded).unwrap(),
        Outcome::One("login")
    ));
}

#[test]
fn reject_executable_or_unrecognized_input() {
    let s = snapshot();
    let page = Page::new(&s);
    for q in [
        page.request(Operation::Find, |_: &ElementView| true),
        page.request(Operation::Count, el("button").filter(|_| true)),
        page.within(row().reads([attr("data-id")]).filter(|_| true))
            .request(Operation::Find, any_el()),
    ] {
        assert!(q.to_json().is_err());
    }
    let mut request = json!({"version":1,"operation":"find","scopes":[]});
    for invalid in [
        json!({"op":"host","code":"run()"}),
        json!({"op":"and","args":[],"script":true}),
        json!({"op":"eval"}),
        json!({"op":"eq","left":{"field":"tag","extra":true},"right":{"type":"null"}}),
        json!({"op":"eq","left":{"field":"child_index"},"right":{"type":"integer","value":9007199254740992_i64}}),
    ] {
        request["predicate"] = invalid;
        assert!(
            Request::from_json(&request.to_string()).is_err(),
            "{request}"
        );
    }
    request["predicate"] = json!({"op":"and","args":[]});
    request["version"] = json!(2);
    assert!(matches!(
        Request::from_json(&request.to_string()),
        Err(Error::ProtocolMismatch(2))
    ));
}

#[test]
fn validate_limits_before_evaluation() {
    let s = snapshot();
    let page = Page::new(&s);
    let nested = (0..33).fold(any_el(), |q, _| not_(q));
    assert!(matches!(page.find(nested), Err(Error::InvalidQuery(_))));
    assert!(page.find(any_of((0..513).map(|_| any_el()))).is_err());
    assert!(Request::from_json(&" ".repeat(65537)).is_err());
}

#[test]
fn snapshot_limits_and_preorder_are_enforced() {
    let records = r#"[{"id":"root","tag":"body"},{"id":"x","tag":"span","parent":"root"}]"#;
    for limits in [
        Limits {
            nodes: 1,
            bytes: 1000,
        },
        Limits {
            nodes: 10,
            bytes: 5,
        },
    ] {
        assert!(matches!(
            Snapshot::from_json(records, limits),
            Err(Error::SnapshotLimit)
        ));
    }
    for bad in [
        "[]",
        r#"[{"id":"x","tag":"div"},{"id":"x","parent":"x","tag":"span"}]"#,
        r#"[{"id":"x","tag":"div"},{"id":"y","parent":"missing","tag":"span"}]"#,
        r#"[{"id":"x","tag":"div"},{"id":"a","parent":"x","tag":"span"},
        {"id":"b","parent":"x","tag":"span"},{"id":"c","parent":"a","tag":"span"}]"#,
    ] {
        assert!(matches!(
            Snapshot::from_json(bad, Limits::default()),
            Err(Error::InvalidSnapshot(_))
        ));
    }
}

#[test]
fn boundary_steps_directly_follow_a_scope() {
    const HOST: &str =
        r#"{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"x-a"}}"#;
    const ENTER: &str = r#"{"op":"enter","boundary":"shadow"}"#;
    let wire = |scopes: &str, predicate: &str| {
        Request::from_json(&format!(
            r#"{{"version":1,"operation":"find","scopes":[{scopes}],"predicate":{predicate}}}"#
        ))
    };
    let valid = wire(&format!("{HOST},{ENTER},{HOST},{ENTER}"), HOST).unwrap();
    assert_eq!(valid.entered(), 4);
    for (scopes, predicate) in [
        (ENTER.to_string(), HOST.to_string()),
        (format!("{HOST},{ENTER},{ENTER}"), HOST.into()),
        (HOST.into(), ENTER.into()),
        (HOST.into(), format!(r#"{{"op":"not","arg":{ENTER}}}"#)),
        (
            format!("{HOST},{}", ENTER.replace("shadow", "portal")),
            HOST.into(),
        ),
    ] {
        assert!(wire(&scopes, &predicate).is_err(), "{scopes} {predicate}");
    }
}

#[test]
fn snapshots_cannot_enter_boundaries() {
    let s = snapshot();
    for page in [
        Page::new(&s).within(any_el()).shadow(),
        Page::new(&s).within(any_el()).frame(),
    ] {
        assert!(matches!(
            page.find(any_el()),
            Err(Error::UnsupportedCapability(Step::Scope(1)))
        ));
    }
}
