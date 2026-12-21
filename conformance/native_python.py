"""Run with the installed PrediQ wheel, Selenium, Playwright and Chrome."""
import asyncio
from pathlib import Path
import time
import unittest

from playwright import sync_api, async_api
from selenium import webdriver
from selenium.common.exceptions import StaleElementReferenceException
from selenium.webdriver.common.by import By
from selenium.webdriver.remote.webelement import WebElement
from selenium.webdriver.support.ui import WebDriverWait

from prediq import (AmbiguousMatch, BoundaryNotFound, NoMatch, SessionClosed, StaleScope, StaleSnapshot,
                    UnsupportedCapability, button, cell, el, row)
from prediq.playwright import prediq as playwright
from prediq.selenium import prediq as selenium

URL = Path(__file__).resolve().with_name("customers.html").as_uri()
BOUNDARIES = Path(__file__).resolve().with_name("boundaries.html").as_uri()
PAT = row().has_cell(cell().text("pat@example.test"))
CALLBACK = row().filter(lambda e: e.attr("data-cents") == "4000")
CUSTOMER = row().has_cell(cell().text("alex@example.test"))
EDIT = button("Edit")
ADD_FRAME = """const frame = document.createElement('iframe');
frame.id = 'child';
frame.srcdoc = '<main><button>Inner</button></main>';
document.body.append(frame);"""


def once(action):
    """Accept every candidate, and run the action during the first call only."""
    calls = []

    def check(_):
        calls.append(None)
        if len(calls) == 1:
            action()
        return True

    return check


class SeleniumLifecycleTests(unittest.TestCase):
    def setUp(self):
        options = webdriver.ChromeOptions()
        options.add_argument("--headless")
        self.driver = webdriver.Chrome(options=options)
        self.addCleanup(self.driver.quit)
        self.driver.get(URL)

    def test_shadow_roots(self):
        driver = self.driver
        driver.get(BOUNDARIES)
        log = driver.find_element(By.ID, "log")
        for source in (driver, driver.find_element(By.ID, "orders")):
            orders = selenium(source).within(el("my-orders")).shadow()
            self.assertEqual(orders.count(EDIT), 2)
            for scope, text in ((PAT, "pat"), (CALLBACK, "alex")):
                for target in (EDIT, EDIT.filter(lambda e: e.is_enabled)):
                    orders.within(scope).find(target).click()
                    self.assertEqual(log.text, text)
        with self.assertRaises(BoundaryNotFound):
            selenium(driver).within(el("my-closed")).shadow().find(EDIT)
        with self.assertRaises(UnsupportedCapability):
            selenium(driver).within(el("iframe")).frame()
        # Equal content in a replaced host is stale.
        driver.execute_script("""const host = document.createElement('x-a'); document.body.append(host);
            host.attachShadow({mode:'open'}).innerHTML = '<b>Same</b>';""")
        swap = """const old = document.querySelector('x-a'), next = document.createElement('x-a');
            next.attachShadow({mode:'open'}).append(...old.shadowRoot.childNodes); old.replaceWith(next);"""
        with self.assertRaises(StaleSnapshot):
            selenium(driver).within(el("x-a")).shadow().find(
                once(lambda: driver.execute_script(swap)))
        # The driver still selects frames, and a step works inside one.
        driver.switch_to.frame("payment")
        selenium(driver).within(el("pay-extra")).shadow().find(EDIT).click()
        driver.switch_to.default_content()
        self.assertEqual(log.text, "extra")

    def test_navigation(self):
        driver = self.driver
        search = selenium(driver).within(CUSTOMER)
        old = search.find(EDIT)
        # The reloaded document is identical, so only node identity can tell.
        with self.assertRaises(StaleSnapshot):
            search.find(EDIT.filter(once(driver.refresh)))
        with self.assertRaises(StaleSnapshot):
            search.find_all(EDIT.filter(once(driver.refresh)))
        with self.assertRaises(StaleElementReferenceException):
            old.click()
        # A timed query searches the new document and returns a usable element.
        search.find(EDIT.filter(once(driver.refresh)), timeout=10).click()
        self.assertEqual(driver.find_element(By.CSS_SELECTOR, "form p").text, "alex@example.test")

    def test_element_root_is_never_replaced(self):
        driver = self.driver
        root = driver.find_elements(By.CSS_SELECTOR, "tbody tr")[1]
        with self.assertRaises(StaleScope):
            selenium(root).find(EDIT.filter(once(driver.refresh)), timeout=5)
        for lookup in (selenium(root).find, selenium(root).find_all, selenium(root).exists):
            with self.subTest(lookup=lookup.__name__), self.assertRaises(StaleScope):
                lookup(EDIT)

    def test_frames(self):
        driver = self.driver
        table = selenium(driver.find_element(By.TAG_NAME, "table"))
        driver.execute_script(ADD_FRAME)
        frame = driver.find_element(By.ID, "child")
        driver.switch_to.frame(frame)
        inner = selenium(driver)
        target = inner.find(button("Inner"), timeout=10)
        self.assertFalse(inner.exists(EDIT))
        # A root in an unselected frame is an error, even inside a Selenium wait.
        with self.assertRaises(StaleScope):
            WebDriverWait(driver, 1).until(lambda _: table.find_all(EDIT))
        self.assertEqual(target.text, "Inner")  # The selection did not change.
        driver.switch_to.default_content()
        with self.assertRaises(StaleScope):
            selenium(target).find(button("Inner"), timeout=1)
        self.assertEqual(len(table.find_all(EDIT)), 2)
        self.assertFalse(selenium(driver).exists(button("Inner")))

    def test_removed_frame_never_falls_back_to_the_page(self):
        driver = self.driver
        driver.execute_script(ADD_FRAME)
        driver.switch_to.frame("child")
        inner = selenium(driver)
        inner.find(button("Inner"), timeout=10)
        driver.execute_script("parent.setTimeout(\"document.getElementById('child').remove()\", 0)")
        time.sleep(.5)
        # The page has Edit buttons, so searching it would not raise StaleScope.
        for lookup in (inner.find, inner.find_all):
            with self.subTest(lookup=lookup.__name__), self.assertRaises(StaleScope):
                lookup(EDIT)
        driver.switch_to.default_content()
        self.assertEqual(selenium(driver).count(EDIT), 2)

    def test_closed_window_and_session(self):
        driver = self.driver
        main = driver.current_window_handle
        driver.switch_to.new_window("tab")
        driver.get(URL)
        root = driver.find_element(By.TAG_NAME, "table")
        driver.close()
        for source in (driver, root):
            with self.subTest(source=type(source).__name__):
                with self.assertRaises(SessionClosed):
                    selenium(source).find(EDIT, timeout=5)
                with self.assertRaises(SessionClosed):
                    selenium(source).find_all(EDIT)
        driver.switch_to.window(main)
        self.assertEqual(selenium(driver).count(EDIT), 2)
        driver.quit()
        with self.assertRaises(SessionClosed) as caught:
            selenium(driver).find(EDIT, timeout=5)
        self.assertIsNotNone(caught.exception.__cause__)


class NativeTests(unittest.TestCase):
    def test_selenium(self):
        options = webdriver.ChromeOptions()
        options.add_argument("--headless")
        with webdriver.Chrome(options=options) as driver:
            driver.get(URL)
            page = selenium(driver)
            with self.assertRaises(AmbiguousMatch):
                page.find(EDIT)
            root = driver.find_elements(By.CSS_SELECTOR, "tbody tr")[1]
            scope = selenium(root)
            self.assertEqual(scope.find(row()), root)
            self.assertFalse(scope.exists(el("table")))
            edit = page.within(CUSTOMER).find(EDIT)
            self.assertIsInstance(edit, WebElement)
            self.assertEqual(edit, scope.find(lambda e: e.tag == "button"))
            self.assertEqual(edit, scope.find(EDIT.filter(lambda e: e.is_enabled)))
            self.assertEqual(scope.find_all(EDIT.select("text")), ["Edit"])
            edit.click()
            self.assertEqual(driver.find_element(By.CSS_SELECTOR, "form p").text, "alex@example.test")
            driver.execute_script("arguments[0].remove()", root)
            with self.assertRaises(StaleScope):
                scope.find(EDIT, timeout=1)

    def test_playwright(self):
        with sync_api.sync_playwright() as api:
            browser = api.chromium.launch(channel="chrome")
            page = browser.new_page()
            page.goto(URL)
            with self.assertRaises(AmbiguousMatch):
                playwright(page.locator("tbody tr")).find(EDIT)
            with self.assertRaises(AmbiguousMatch):
                playwright(page).find(EDIT)
            scope = playwright(page.locator("table"))
            self.assertEqual(playwright(page).count(EDIT.filter(lambda e: e.is_enabled)), 2)
            self.assertFalse(playwright(page).exists(button("Missing")))
            self.assertEqual(scope.find_all(el("body")), [])
            self.assertEqual(scope.find_all(el("table").select("tag")), ["table"])
            edit = scope.within(CUSTOMER).find(EDIT.filter(lambda e: e.is_enabled))
            self.assertIsInstance(edit, sync_api.ElementHandle)
            edit.click()
            edit.dispose()
            self.assertEqual(page.inner_text("form p"), "alex@example.test")
            browser.close()

    def test_async(self):
        asyncio.run(self.exercise_async())

    async def exercise_async(self):
        async with async_api.async_playwright() as api:
            browser = await api.chromium.launch(channel="chrome")
            page = await browser.new_page()
            await page.goto(URL)
            with self.assertRaises(NoMatch):
                await playwright(page).find(button("Missing"))
            scope = playwright(page.locator("table"))
            edit = await scope.within(CUSTOMER).find(EDIT)
            self.assertEqual(await playwright(page).count(EDIT.filter(lambda e: e.is_enabled)), 2)
            self.assertFalse(await playwright(page).exists(button("Missing")))
            self.assertIsInstance(edit, async_api.ElementHandle)
            await edit.click()
            await edit.dispose()
            self.assertEqual(await page.inner_text("form p"), "alex@example.test")
            await browser.close()


if __name__ == "__main__":
    unittest.main()
