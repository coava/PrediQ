use prediq::*;
use serde_json::{Value, json};

const CUSTOMERS: &str = include_str!("../../../conformance/customers.json");
fn fixture(edit: impl FnOnce(&mut Vec<Value>)) -> Snapshot {
    let mut records = serde_json::from_str(CUSTOMERS).unwrap();
    edit(&mut records);
    Snapshot::from_json(&serde_json::to_string(&records).unwrap(), Limits::default()).unwrap()
}

fn customer() -> Query {
    row().has_cell(cell().text("alex@example.test"))
}

fn check(snapshot: &Snapshot, expected: Result<&str>) {
    let page = Page::new(snapshot);
    let scope = page.within(customer());
    let typed = scope.find(button("Edit"));
    let projected = scope.find(
        button("Edit")
            .reads([attr("data-status")])
            .filter(|fields| fields["data-status"] == Literal::String("active".into())),
    );
    let hybrid = page
        .within(row().filter(|e| e.cells().any(|c| c.text() == Some("alex@example.test"))))
        .find(el("button").filter(|e| e.text() == Some("Edit")));
    let pure = page
        .within(|e: &ElementView| {
            e.tag() == Some("tr") && e.cells().any(|c| c.text() == Some("alex@example.test"))
        })
        .find(|e: &ElementView| e.tag() == Some("button") && e.text() == Some("Edit"));
    for result in [typed, projected, hybrid, pure] {
        assert_eq!(result, expected);
    }
}

#[test]
fn reordered_rows_moved_column_and_wrapped_label() {
    check(&fixture(|_| {}), Ok("alex-edit"));
    let changed = fixture(|records| {
        let email = records.remove(6);
        records[7]["text"] = json!("  Edit\n ");
        records.push(json!({"id":"label","parent":"alex-edit","tag":"span","text":"Edit"}));
        records.push(email);
        records[1..].rotate_left(4);
    });
    check(&changed, Ok("alex-edit"));
}

#[test]
fn ambiguous_scope_precedes_terminal_even_for_collections() {
    let s = fixture(|records| {
        records[2]["text"] = json!("alex@example.test");
        records.remove(4);
    });
    check(&s, Err(Error::AmbiguousMatch(Step::Scope(0))));
    let page = Page::new(&s).within(customer());
    assert_eq!(
        page.count(any_el()),
        Err(Error::AmbiguousMatch(Step::Scope(0)))
    );
    assert_eq!(
        page.exists(any_el()),
        Err(Error::AmbiguousMatch(Step::Scope(0)))
    );
    assert_eq!(
        page.find_all(any_el()),
        Err(Error::AmbiguousMatch(Step::Scope(0)))
    );
    let report = page
        .explain(|_: &ElementView| panic!("must not run"))
        .unwrap();
    assert_eq!(report.failing_scope(), Some(0));
    assert_eq!(report.steps.len(), 1);
    assert_eq!(report.steps[0].matches, 2);
    // Relationship filters do not require a unique owner.
    assert_eq!(
        Page::new(&s).find(button("Edit").in_row(customer())),
        Ok("alex-edit")
    );
}

#[test]
fn missing_scope_and_terminal_are_distinct() {
    let missing = fixture(|records| records[6]["text"] = json!("other"));
    check(&missing, Err(Error::NoMatch(Step::Scope(0))));
    let page = Page::new(&missing).within(customer());
    assert!(page.find_all(any_el()).unwrap().is_empty());
    assert!(!page.exists(any_el()).unwrap());
    assert_eq!(page.count(any_el()), Ok(0));
    check(
        &fixture(|records| records.truncate(8)),
        Err(Error::NoMatch(Step::Terminal)),
    );
}

#[test]
fn hidden_and_visible_duplicates() {
    for visible in [false, true] {
        let snapshot = fixture(|records| {
            let mut duplicate = records[8].clone();
            duplicate["id"] = json!("another");
            duplicate["visible"] = json!(visible);
            records.push(duplicate);
        });
        check(
            &snapshot,
            if visible {
                Err(Error::AmbiguousMatch(Step::Terminal))
            } else {
                Ok("alex-edit")
            },
        );
    }
}

#[test]
fn nested_table_is_excluded_from_scoped_row() {
    let snapshot = fixture(|records| {
        records.extend([
            json!({"id":"nested","tag":"table","parent":"alex-action"}),
            json!({"id":"inner","tag":"tr","parent":"nested"}),
            json!({"id":"inner-cell","tag":"td","parent":"inner","text":"other"}),
            json!({"id":"inner-edit","tag":"button","parent":"inner-cell","text":"Edit"}),
        ])
    });
    check(&snapshot, Ok("alex-edit"));
    let page = Page::new(&snapshot);
    assert_eq!(
        page.find(button("Edit").in_row(customer())),
        Ok("alex-edit")
    );
    assert_eq!(page.count(el("button")), Ok(3));
    assert_eq!(page.within(customer()).count(el("tr")), Ok(0));
}

#[test]
fn initial_root_is_inclusive_and_scopes_cannot_escape() {
    let s = fixture(|_| {});
    let page = Page::at(&s, "alex");
    assert_eq!(page.find(customer()), Ok("alex"));
    assert!(!page.exists(el("tr").inside(el("table"))).unwrap());
    let scope = page.within(customer());
    assert!(!scope.exists(row()).unwrap());
    assert_eq!(
        scope.find(|e: &ElementView| e.ancestors().count() == 2 && e.tag() == Some("button")),
        Ok("alex-edit")
    );
    assert_eq!(
        Page::at(&s, "unknown").count(any_el()),
        Err(Error::StaleScope)
    );
}
