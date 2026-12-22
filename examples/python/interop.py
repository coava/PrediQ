"""Run with Chrome, the local PrediQ wheel, Selenium and Playwright."""
from decimal import Decimal
from pathlib import Path

from playwright.sync_api import expect, sync_playwright
from selenium import webdriver
from selenium.webdriver.common.by import By

from prediq import AmbiguousMatch, NoMatch, attr, button, cell, row
from prediq.playwright import prediq as playwright, register
from prediq.selenium import prediq as selenium

URL = Path(__file__).resolve().parents[2].joinpath("conformance/approval.html").as_uri()
rates = {"USD": Decimal("1"), "EUR": Decimal("1.10"), "JPY": Decimal("0.007")}
limits = {"Gold": 300, "Silver": 400, "Platinum": 500}


def requires_approval(amount, currency, tier):
    return Decimal(amount) * rates[currency] > limits[tier]


pending = (
    row().has_cell(cell().text("Alex Smith"))
    .attr("data-status", "pending")
    .any("descendants", button("Refund"))
)
fields = attr("data-amount"), attr("data-currency"), attr("data-tier")
eligible = pending.reads(*fields).filter(
    lambda f: requires_approval(f["data-amount"], f["data-currency"], f["data-tier"])
)
refund = button("Refund")


def use_selenium(driver):
    selenium(driver).within(eligible).find(refund).click()
    assert driver.find_element(By.TAG_NAME, "output").text == "Silver"


def use_playwright(pw):
    # Portable predicates can be used in a live assertion.
    silver = pending.attr("data-tier", "Silver")
    expect(playwright(pw).within(silver).locator(refund)).to_be_visible()
    # The decision to click comes from the Python policy.
    handle = playwright(pw).within(eligible).find(refund)
    try:
        handle.click()
    finally:
        handle.dispose()
    expect(pw.locator("output")).to_have_text("Silver")


def check_policy(search, evaluate):
    # Raising Gold to $301 makes both orders eligible. Reducing both leaves none.
    for gold, eur, expected in [(301, 400, AmbiguousMatch), (250, 300, NoMatch)]:
        evaluate(f"""() => {{
            document.querySelector('[data-tier="Gold"]').dataset.amount = '{gold}';
            document.querySelector('[data-tier="Silver"]').dataset.amount = '{eur}';
        }}""")
        try:
            search.within(eligible).find(refund)
        except expected as error:
            assert error.step == 0
        else:
            raise AssertionError(f"Expected {expected.__name__} at the row step")
    # Gold exceeds its limit but has no button. Only Silver remains eligible.
    evaluate("""() => {
        const gold = document.querySelector('[data-tier="Gold"]');
        gold.dataset.amount = '301';
        gold.querySelector('button').remove();
        document.querySelector('[data-tier="Silver"]').dataset.amount = '400';
    }""")
    assert evaluate("() => document.querySelector('output').textContent") == "Silver"


if __name__ == "__main__":
    options = webdriver.ChromeOptions()
    options.add_argument("--headless")
    with webdriver.Chrome(options=options) as driver:
        driver.get(URL)
        use_selenium(driver)
        check_policy(selenium(driver), lambda js: driver.execute_script(f"return ({js})()"))
        assert selenium(driver).within(eligible).find(refund).is_displayed()
        print("Selenium selected Silver and rejected ambiguous and missing orders.")

    with sync_playwright() as api:
        register(api)
        browser = api.chromium.launch(channel="chrome")
        pw = browser.new_page()
        pw.goto(URL)
        use_playwright(pw)
        check_policy(playwright(pw), pw.evaluate)
        handle = playwright(pw).within(eligible).find(refund)
        try:
            assert handle.is_visible()
        finally:
            handle.dispose()
        print("Playwright selected Silver and rejected ambiguous and missing orders.")
        browser.close()
