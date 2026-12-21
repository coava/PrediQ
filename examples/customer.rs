use prediq::{Limits, Page, Result, Snapshot, button, cell, row};

fn main() -> Result<()> {
    let snapshot = Snapshot::from_json(
        include_str!("../conformance/customers.json"),
        Limits::default(),
    )?;
    let page = Page::new(&snapshot);
    let customer = page.within(row().has_cell(cell().text("alex@example.test")));
    let edit = customer.find(button("Edit"))?;
    println!("Snapshot identity: {edit}");
    Ok(())
}
