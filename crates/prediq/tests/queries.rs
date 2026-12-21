use prediq::*;

fn fixture() -> Snapshot {
    Snapshot::from_json(r#"[
        {"id":"root","tag":"main"},
        {"id":"heading","parent":"root","tag":"h4","text":"  計画  \n  A  ","visible":false},
        {"id":"break","parent":"root","tag":"br"},
        {"id":"label","parent":"root","tag":"span","text":"Plan","attributes":{"id":"dup","class":"active red"}},
        {"id":"tag","parent":"root","tag":"span","text":"Plan","attributes":{"id":"dup","class":"inactive"}},
        {"id":"empty","parent":"root","tag":"a","text":"Plan","attributes":{"href":""}},
        {"id":"missing","parent":"root","tag":"a","text":"Plan"},
        {"id":"button","parent":"root","tag":"BUTTON","text":"Save","enabled":false,"attributes":{"aria-label":"Commit"}},
        {"id":"role","parent":"root","tag":"div","attributes":{"role":"button","aria-label":"Save"}},
        {"id":"secret","parent":"root","tag":"input","value":"hidden","attributes":{"type":"PASSWORD","value":"hidden"}},
        {"id":"file","parent":"root","tag":"input","value":"hidden","attributes":{"type":"file","value":"hidden"}},
        {"id":"hidden","parent":"root","tag":"input","attributes":{"type":"hidden"}}
    ]"#, Limits::default()).unwrap()
}

#[test]
fn structural_navigation_preserves_hidden_nodes_and_order() {
    let s = fixture();
    let page = Page::new(&s);
    assert_eq!(
        page.find(el("span").first_after(text("計画 A"))),
        Ok("label")
    );
    assert_eq!(page.find(el("span").nth_child(3)), Ok("label"));
    assert_eq!(page.find(el("span").nth_of_type(2)), Ok("tag"));
    assert_eq!(page.find(el("br").followed_by(el("span"))), Ok("break"));
    assert_eq!(page.count(el("span").preceded_by(el("h4"))), Ok(2));
    assert_eq!(page.count(el("h4")), Ok(0));
    assert_eq!(
        page.count(any_el().all(Relation::Children, el("ignored"))),
        Ok(9)
    );
    assert_eq!(page.count(any_el().has_child(el("ignored"))), Ok(0));
    assert_eq!(
        page.find(|e: &ElementView| {
            e.tag() == Some("br")
                && e.previous_siblings().next().unwrap().text() == Some("計画 A")
                && e.next_siblings().next().unwrap().identity() == "label"
        }),
        Ok("break")
    );
}

#[test]
fn exact_tokens_substrings_and_alternatives() {
    let s = fixture();
    let page = Page::new(&s);
    assert_eq!(
        page.find(any_el().id("dup")),
        Err(Error::AmbiguousMatch(Step::Terminal))
    );
    assert_eq!(page.count(any_el().class_contains("active")), Ok(2));
    assert_eq!(page.find(any_el().has_class("active")), Ok("label"));
    assert_eq!(
        page.find(el("span").and_(not_(any_el().has_class("active")))),
        Ok("tag")
    );
    assert_eq!(
        page.find_all(any_of([el("a"), el("span"), el("a")]).text("Plan"))
            .unwrap(),
        ["label", "tag", "empty", "missing"]
    );
    assert_eq!(
        page.find(el("span").attribute("class").starts_with("in")),
        Ok("tag")
    );
    assert_eq!(
        page.find(el("a").attribute("href").in_(["", "http"])),
        Ok("empty")
    );
    assert_eq!(page.find(link("Plan")), Ok("empty"));
    assert_eq!(page.count(text("' or 1=1")), Ok(0));
}

#[test]
fn semantic_name_and_enabled_state_are_independent() {
    let s = fixture();
    let page = Page::new(&s);
    assert_eq!(page.find(button("Save")), Ok("role"));
    assert_eq!(page.find(button("Commit")), Ok("button"));
    assert_eq!(page.count(button("Commit").enabled()), Ok(0));
    assert_eq!(page.find(el("button").text("Save")), Ok("button"));
}

#[test]
fn projected_fields_are_explicit_and_protected_values_are_absent() {
    let s = fixture();
    let page = Page::new(&s);
    assert_eq!(page.count(input()), Ok(2));
    assert_eq!(
        page.count(
            input()
                .reads([Field::Value {}, attr("unknown")])
                .filter(|f| {
                    f.len() == 2 && f["value"] == Literal::Null && f["unknown"] == Literal::Null
                })
        ),
        Ok(2)
    );
    assert_eq!(
        page.count(|e: &ElementView| e.tag() == Some("input")
            && e.value().is_none()
            && e.attr("value").is_none()),
        Ok(2)
    );
    assert_eq!(
        page.find(
            el("a")
                .reads([attr("href")])
                .filter(|f| f["href"] == Literal::Null)
        ),
        Ok("missing")
    );
    assert!(matches!(
        page.count(
            input()
                .reads([Field::Value {}, attr("value")])
                .filter(|_| true)
        ),
        Err(Error::InvalidQuery(_))
    ));
}

#[test]
fn reads_reject_invalid_declarations_before_search() {
    let s = fixture();
    let page = Page::new(&s).within(el("absent"));
    for fields in [
        vec![],
        vec![attr("")],
        vec![attr("data x")],
        vec![attr("CLASS")],
        vec![attr("class"), attr("class")],
        vec![Field::Text {}, attr("text")],
    ] {
        let invalid = el("missing").reads(fields).filter(|_| true);
        assert!(
            matches!(page.find(invalid),Err(Error::InvalidQuery(message)) if message.contains("reads"))
        );
    }
}

#[test]
fn undeclared_access_cannot_be_hidden_by_lookup_defaults() {
    let s = fixture();
    let page = Page::new(&s);
    let q = el("a").reads([attr("href")]);
    let result = page.find(q.filter(|f| f.get("typo").is_none()));
    assert!(
        matches!(result, Err(Error::PredicateError{step:Step::Terminal,candidate,cause})
        if candidate=="empty" && cause.contains("typo"))
    );
    let scoped = page.within(
        el("span")
            .reads([Field::Text {}])
            .filter(|f| f["typo"] == Literal::Null),
    );
    assert!(
        matches!(scoped.count(any_el()),Err(Error::PredicateError{step:Step::Scope(0),cause,..}) if cause.contains("typo"))
    );
    let unused = el("a")
        .reads([attr("href"), Field::Text {}])
        .filter(|f| f["href"] == Literal::String(String::new()));
    assert_eq!(page.find(unused), Ok("empty"));
}

#[test]
fn callbacks_are_guarded_and_errors_distinguishable() {
    let s = fixture();
    let page = Page::new(&s);
    assert_eq!(
        page.count(any_el().filter(|_| panic!("must not run")).text("Unknown")),
        Ok(0)
    );
    assert!(matches!(page.find(el("button").filter(|_| panic!("oops"))),
        Err(Error::PredicateError { candidate, cause, .. }) if candidate=="button" && cause=="oops"));
    assert!(matches!(
        page.find(el("br").filter(|e| e.siblings().any(|_| true))),
        Err(Error::PredicateError { .. })
    ));
    assert_eq!(
        page.find(|e: &ElementView| e.tag() == Some("br") && e.siblings().any(|_| true)),
        Ok("break")
    );
}

#[test]
fn explain_reports_observed_work_without_literals() {
    let s = fixture();
    let page = Page::new(&s);
    let report = page
        .explain(
            el("span")
                .reads([attr("class")])
                .filter(|f| f["class"] == Literal::String("inactive".into())),
        )
        .unwrap();
    assert_eq!(report.backend, "snapshot");
    assert_eq!(report.steps[0].matches, 1);
    assert_eq!(report.steps[0].callbacks[0].calls, 2);
    assert_eq!(report.steps[0].callbacks[0].strategy, Strategy::Projection);
    assert!(!format!("{report:?}").contains("inactive"));
    let report = page.explain(|_: &ElementView| true).unwrap();
    assert_eq!(
        report.steps[0].callbacks[0].strategy,
        Strategy::FullSnapshot
    );
    assert_eq!(
        report.steps[0].callbacks[0].calls,
        report.steps[0].candidates
    );
}
