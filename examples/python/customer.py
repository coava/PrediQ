"""Open Alex's editor, save the city and verify both customers."""
import sys
from pathlib import Path

from prediq import Chrome, button, cell, el, row

fixture = Path(__file__).resolve().parents[2] / "conformance/customers.html"
with Chrome(headless="--headless" in sys.argv) as browser:
    page = browser.navigate(fixture.as_uri())
    customer = row().has_cell(cell().text("alex@example.test"))
    page.within(customer).find(button("Edit"), timeout=3).click()
    city = page.find(el("input").id("city"), timeout=3)
    city.fill("Salem")
    page.within(el("form")).find(el("input").reads("value").filter(lambda f: f["value"] == "Salem"))
    page.find(button("Save")).click()
    result = page.find(lambda e: e.attr("id") == "result").text
    if result != "alex@example.test | Salem | Portland | 1 | 1":
        raise AssertionError(result)
    print(f"Verified: {result}")
