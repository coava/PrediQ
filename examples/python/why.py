"""Replay the same orders snapshot as the Rust walkthrough."""
from pathlib import Path

from prediq import AmbiguousMatch, Page, Snapshot, attr, button, cell, row

source = Path(__file__).resolve().parents[1].joinpath("why.rs").read_text(encoding="utf-8")
orders = Snapshot(source.split('const ORDERS: &str = r#"', 1)[1].split('"#;', 1)[0])
page = Page(orders)
refund = button("Refund")


def needs_manager(cents):
    return cents is not None and cents.isdecimal() and int(cents) > 10_000


print("1. Refund Alex Smith's order, found by name.")
print("   XPath  //tr[td='Alex Smith']//button[.='Refund'] matches 2 buttons;")
print("   find_element takes the first and refunds the wrong Alex.")
by_name = row().has_cell(cell().text("Alex Smith"))
try:
    page.within(by_name).find(refund)
except AmbiguousMatch as error:
    assert error.step == 0
    count = page.within(by_name).explain(refund)["steps"][0]["matches"]
    print(f"   PrediQ AmbiguousMatch: the row scope matched {count} rows. Nothing clicked.")
else:
    raise AssertionError("Expected two customers")

print("\n2. Same task, scoped by the customer's email instead.")
by_email = row().has_cell(cell().text("alex.smith@south.test"))
identity = page.within(by_email).find(refund)
print(f"   PrediQ found exactly one: {identity}")

# Preserve the Rust transcript while evaluating the manager rule in Python.
print("\n3. Business rule in Python: which refunds need a manager?")
big = row().reads(attr("data-cents")).filter(lambda f: needs_manager(f["data-cents"]))
query = refund.in_row(big)
print("   find_all:", ", ".join(page.find_all(query)))
try:
    page.find(query)
except AmbiguousMatch:
    print("   find:     AmbiguousMatch. Two orders qualify, so PrediQ will not pick one.")
else:
    raise AssertionError("Expected two refunds")
