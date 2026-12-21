//! Why PrediQ: refund the right customer's order.
//!
//! cargo run --example why
//!
//! Offline: the page below is a saved snapshot, so no browser is needed.
//! Two customers share the name "Alex Smith". A locator that takes the first
//! match refunds the wrong one. PrediQ refuses to guess, says which step was
//! ambiguous, and lets a business rule written in Rust take part in the search.
use prediq::{Error, Limits, Literal, Page, Snapshot, Step, button, cell, row};

const ORDERS: &str = r#"[
 {"id":"orders","tag":"table","text":"Alex Smith alex@north.test $40.00 Refund Alex Smith alex.smith@south.test $250.00 Refund Pat Kim pat@east.test $120.00 Refund"},
 {"id":"r1","tag":"tr","parent":"orders","attributes":{"data-cents":"4000"},"text":"Alex Smith alex@north.test $40.00 Refund"},
 {"id":"r1-name","tag":"td","parent":"r1","text":"Alex Smith"},
 {"id":"r1-email","tag":"td","parent":"r1","text":"alex@north.test"},
 {"id":"r1-total","tag":"td","parent":"r1","text":"$40.00"},
 {"id":"r1-action","tag":"td","parent":"r1","text":"Refund"},
 {"id":"r1-refund","tag":"button","parent":"r1-action","text":"Refund"},
 {"id":"r2","tag":"tr","parent":"orders","attributes":{"data-cents":"25000"},"text":"Alex Smith alex.smith@south.test $250.00 Refund"},
 {"id":"r2-name","tag":"td","parent":"r2","text":"Alex Smith"},
 {"id":"r2-email","tag":"td","parent":"r2","text":"alex.smith@south.test"},
 {"id":"r2-total","tag":"td","parent":"r2","text":"$250.00"},
 {"id":"r2-action","tag":"td","parent":"r2","text":"Refund"},
 {"id":"r2-refund","tag":"button","parent":"r2-action","text":"Refund"},
 {"id":"r3","tag":"tr","parent":"orders","attributes":{"data-cents":"12000"},"text":"Pat Kim pat@east.test $120.00 Refund"},
 {"id":"r3-name","tag":"td","parent":"r3","text":"Pat Kim"},
 {"id":"r3-email","tag":"td","parent":"r3","text":"pat@east.test"},
 {"id":"r3-total","tag":"td","parent":"r3","text":"$120.00"},
 {"id":"r3-action","tag":"td","parent":"r3","text":"Refund"},
 {"id":"r3-refund","tag":"button","parent":"r3-action","text":"Refund"}
]"#;

/// An ordinary Rust business rule: refunds above $100 need a manager.
fn needs_manager(cents: &str) -> bool {
    cents.parse::<u64>().is_ok_and(|c| c > 10_000)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let snapshot = Snapshot::from_json(ORDERS, Limits::default())?;
    let page = Page::new(&snapshot);

    println!("1. Refund Alex Smith's order, found by name.");
    println!("   XPath  //tr[td='Alex Smith']//button[.='Refund'] matches 2 buttons;");
    println!("   find_element takes the first and refunds the wrong Alex.");
    let by_name = row().has_cell(cell().text("Alex Smith"));
    match page.within(by_name.clone()).find(button("Refund")) {
        Err(Error::AmbiguousMatch(Step::Scope(0))) => {
            let report = page.within(by_name).explain(button("Refund"))?;
            let rows = report.steps[0].matches;
            println!(
                "   PrediQ AmbiguousMatch: the row scope matched {rows} rows. Nothing clicked."
            );
        }
        other => return Err(format!("expected ambiguity, got {other:?}").into()),
    }

    println!("\n2. Same task, scoped by the customer's email instead.");
    let by_email = row().has_cell(cell().text("alex.smith@south.test"));
    let refund = page.within(by_email).find(button("Refund"))?;
    println!("   PrediQ found exactly one: {refund}");

    println!("\n3. Business rule in Rust: which refunds need a manager?");
    let big = row()
        .reads([prediq::attr("data-cents")])
        .filter(|f| matches!(&f["data-cents"], Literal::String(c) if needs_manager(c)));
    let all = page.find_all(button("Refund").in_row(big.clone()))?;
    println!("   find_all: {}", all.join(", "));
    match page.find(button("Refund").in_row(big)) {
        Err(Error::AmbiguousMatch(_)) => {
            println!(
                "   find:     AmbiguousMatch. Two orders qualify, so PrediQ will not pick one."
            )
        }
        other => return Err(format!("expected ambiguity, got {other:?}").into()),
    }
    Ok(())
}
