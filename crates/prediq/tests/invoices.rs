use prediq::*;

const INVOICES: &str = include_str!("../../../conformance/invoices.json");

fn eligible(vendor: &str, cents: &str, limit: u64) -> bool {
    matches!(vendor, "ACME" | "NORTH")
        && cents.bytes().all(|c| c.is_ascii_digit())
        && cents.parse::<u64>().is_ok_and(|amount| amount > limit)
}

fn approval(limit: u64) -> Query {
    button("Approve").enabled().in_row(
        row()
            .attr("data-status", "pending")
            .reads([attr("data-vendor"), attr("data-cents")])
            .filter(move |f| match (&f["data-vendor"], &f["data-cents"]) {
                (Literal::String(v), Literal::String(c)) => eligible(v, c, limit),
                _ => false,
            }),
    )
}

#[test]
fn policy_is_checked_before_cardinality() {
    let s = Snapshot::from_json(INVOICES, Limits::default()).unwrap();
    let page = Page::new(&s);
    for (limit, expected) in [
        (1_000_000, Ok("eligible-action")),
        (1_000_001, Err(Error::NoMatch(Step::Terminal))),
        (999_999, Err(Error::AmbiguousMatch(Step::Terminal))),
    ] {
        let pure = move |e: &ElementView| {
            e.tag() == Some("button")
                && e.text() == Some("Approve")
                && e.is_enabled()
                && e.row().is_some_and(|r| {
                    r.attr("data-status") == Some("pending")
                        && eligible(
                            r.attr("data-vendor").unwrap_or_default(),
                            r.attr("data-cents").unwrap_or_default(),
                            limit,
                        )
                })
        };
        assert_eq!(page.find(approval(limit)), expected);
        assert_eq!(page.find(pure), expected);
    }
}

#[test]
fn projections_run_once_per_surviving_row() {
    let mut records: Vec<serde_json::Value> = serde_json::from_str(INVOICES).unwrap();
    records.push(serde_json::json!({"id":"duplicate","tag":"button","text":"Approve","parent":"eligible-cell"}));
    let s =
        Snapshot::from_json(&serde_json::to_string(&records).unwrap(), Limits::default()).unwrap();
    let page = Page::new(&s);
    let report = page.explain(approval(1_000_000)).unwrap();
    assert_eq!(report.steps[0].matches, 2);
    assert_eq!(report.steps[0].callbacks[0].strategy, Strategy::Projection);
    assert_eq!(report.steps[0].callbacks[0].calls, 3);
    let skipped = page
        .explain(el("select").filter(|_| panic!("unreachable")))
        .unwrap();
    assert_eq!(skipped.steps[0].callbacks[0].calls, 0);
}
