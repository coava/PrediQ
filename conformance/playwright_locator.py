"""Run with the installed PrediQ wheel, Playwright and Chrome.

Each scenario runs unchanged against the sync and async Playwright APIs.
"""
import asyncio
from contextlib import contextmanager
import inspect
from pathlib import Path
import unittest
from unittest import mock

from playwright import async_api, sync_api

from prediq import (AmbiguousMatch, BoundaryNotFound, NoMatch, PredicateError, SessionClosed, StaleScope, StaleSnapshot,
                    UnsupportedCapability, button, cell, el, row)
from prediq.playwright import prediq, register

URL = Path(__file__).resolve().with_name("customers.html").as_uri()
CUSTOMER = row().has_cell(cell().text("alex@example.test"))
EDIT = button("Edit")
PAGE = """<script>
window.clicks = [];
document.addEventListener("click", e => clicks.push(e.target.id), true);
</script><table><tbody></tbody></table>"""
SET_ROWS = "html => { document.querySelector('tbody').innerHTML = html; }"
SET_ROWS_LATER = "html => { setTimeout(() => { document.querySelector('tbody').innerHTML = html; }, 300); }"


def edit(identity, attributes=""):
    return f'<button id="{identity}" {attributes}>Edit</button>'


def customer(content="", attributes=""):
    return f"<tr {attributes}><td>alex@example.test</td><td>{content}</td></tr>"


def callback(_):
    raise AssertionError("An unsupported callback must never run")


async def done(result):
    return await result if inspect.isawaitable(result) else result


def drive(scenario):
    """Run a scenario whose Playwright calls all complete synchronously."""
    try:
        scenario.send(None)
    except StopIteration:
        return
    raise AssertionError("The sync API suspended")


def patch_after(cls, name, after):
    """Await after(self, result) between a Playwright call and its caller."""
    original = getattr(cls, name)

    def call(self, *args, **kwargs):
        result = original(self, *args, **kwargs)
        if not inspect.isawaitable(result):
            drive(settle(self, result))
            return result

        async def run():
            value = await result
            await settle(self, value)
            return value

        return run()

    async def settle(self, value):
        await done(after(self, value))

    return mock.patch.object(cls, name, call)


def after_first(cls, name, action):
    """Change the page at an exact point of the first lookup attempt only."""
    fired = []

    def after(*_):
        if not fired:
            fired.append(True)
            return action()

    return patch_after(cls, name, after)


@contextmanager
def track_handles(api, fail_capture_dispose=False):
    """Yield a function that returns the handles which are still held."""
    created, disposed = [], set()

    def record(_, result):
        created.extend(result if isinstance(result, list) else [result])

    def release(handle, _):
        disposed.add(id(handle))
        if fail_capture_dispose and not isinstance(handle, api.ElementHandle):
            raise RuntimeError("dispose failed")

    with (patch_after(api.Page, "evaluate_handle", record),
          patch_after(api.JSHandle, "evaluate_handle", record),
          patch_after(api.Locator, "element_handles", record),
          patch_after(api.JSHandle, "dispose", release)):
        yield lambda: [h for h in created if id(h) not in disposed]
    assert created, "The lookup created no handles"


class LocatorTests(unittest.TestCase):
    def test_sync(self):
        with sync_api.sync_playwright() as playwright:
            register(playwright)
            browser = playwright.chromium.launch(channel="chrome")
            drive(self.scenarios(browser, sync_api))
            browser.close()

    def test_async(self):
        asyncio.run(self.exercise_async())

    async def exercise_async(self):
        async with async_api.async_playwright() as playwright:
            await register(playwright)
            browser = await playwright.chromium.launch(channel="chrome")
            await self.scenarios(browser, async_api)
            await browser.close()

    async def scenarios(self, browser, api):
        for scenario in (self.late_insertion, self.replacement, self.visibility,
                         self.ambiguity, self.navigation, self.unsupported,
                         self.pinned_navigation, self.pinned_identity, self.root_changes,
                         self.frames, self.shadow_roots, self.closed_page, self.handle_cleanup):
            with self.subTest(scenario=scenario.__name__):
                page = await done(browser.new_page())
                await done(page.set_content(PAGE))
                await scenario(page, api)
                await done(page.close())

    def locator(self, page, api):
        # Construction is synchronous in both APIs, so this is never awaited.
        result = prediq(page).within(CUSTOMER).locator(EDIT)
        self.assertIsInstance(result, api.Locator)
        return result

    async def assert_clicks(self, page, *expected):
        self.assertEqual(await done(page.evaluate("clicks")), list(expected))

    async def shadow_roots(self, page, api):
        await done(page.goto(Path(__file__).resolve().with_name("boundaries.html").as_uri()))
        log = api.expect(page.locator("#log"))
        pat = row().has_cell(cell().text("pat@example.test"))
        alex = row().filter(lambda e: e.attr("data-cents") == "4000")
        orders = prediq(page).within(el("my-orders")).shadow()
        await done(orders.within(pat).locator(EDIT).click())
        await done(log.to_have_text("pat"))
        # Pinned lookups start from a page or from a locator that names the host.
        for source in (page, page.locator("#orders")):
            root = prediq(source).within(el("my-orders")).shadow()
            self.assertEqual(await done(root.count(EDIT)), 2)
            for scope, text in ((alex, "alex"), (pat, "pat")):
                handle = await done(root.within(scope).find(EDIT))
                await done(handle.click())
                await done(handle.dispose())
                await done(log.to_have_text(text))
            with self.assertRaises(AmbiguousMatch) as failure:
                await done(root.within(row()).find(EDIT))
            self.assertEqual(failure.exception.step, 2)
        # Changes during the callback are reported at the step that failed.
        change = {
            "e => { const next = document.createElement('x-a'); next.textContent = 'x'; e.after(next); }": (AmbiguousMatch, 0),
            "e => { const next = document.createElement('x-a');"
            " next.attachShadow({mode:'closed'}).innerHTML = 'x'; e.replaceWith(next); }": (BoundaryNotFound, 1),
            "e => { const next = document.createElement('x-a'); next.attachShadow({mode:'open'})"
            ".append(...e.shadowRoot.childNodes); e.replaceWith(next); }": (StaleSnapshot, 2),
        }
        for script, (error, step) in change.items():
            await done(page.evaluate("""() => { document.querySelectorAll('x-a').forEach(e => e.remove());
                const host = document.createElement('x-a'); document.body.append(host);
                host.attachShadow({mode:'open'}).innerHTML = '<p><b>Same</b></p>'; }"""))
            search = prediq(page).within(el("x-a")).shadow()
            with after_first(api.JSHandle, "evaluate", lambda: page.locator("x-a").evaluate(script)):
                with self.assertRaises(error) as failure:
                    await done(search.find(el("b")))
            self.assertEqual(failure.exception.step, step)
        closed = prediq(page).within(el("my-closed")).shadow()
        await done(api.expect(closed.locator(EDIT)).to_have_count(0))
        with self.assertRaises(BoundaryNotFound):
            await done(closed.find(EDIT))
        with self.assertRaises(UnsupportedCapability):
            prediq(page).within(el("iframe")).frame()
        # A component that attaches its root late is awaited.
        await done(page.evaluate("""() => { const host = document.createElement('late-one');
            document.body.append(host); setTimeout(() => {
                host.attachShadow({mode:'open'}).innerHTML = '<b>Up</b>'; }, 200) }"""))
        await done(prediq(page).within(el("late-one")).shadow().locator(el("b")).click())

    async def late_insertion(self, page, api):
        target = self.locator(page, api)
        await done(api.expect(target).to_have_count(0))
        # The scope itself is late, and expect waits for it.
        await done(page.evaluate(SET_ROWS_LATER, customer(edit("first"))))
        await done(api.expect(target).to_be_visible())
        # The scope exists, the button is late, and click waits for it.
        await done(page.evaluate(SET_ROWS, customer()))
        await done(api.expect(target).to_have_count(0))
        await done(page.evaluate(SET_ROWS_LATER, customer(edit("second"))))
        await done(target.click())
        await self.assert_clicks(page, "second")

    async def replacement(self, page, api):
        target = self.locator(page, api)
        for identity in ("old", "new"):
            await done(page.evaluate(SET_ROWS, customer(edit(identity))))
            await done(api.expect(target).to_have_attribute("id", identity))
            await done(target.click())
        await self.assert_clicks(page, "old", "new")

    async def visibility(self, page, api):
        target = self.locator(page, api)
        # Neither a hidden owner nor a hidden button makes the match ambiguous.
        await done(page.evaluate(SET_ROWS, customer(edit("other"), "hidden") +
                                 customer(edit("a") + edit("b", "hidden"))))
        await done(target.click())
        await done(page.evaluate("() => { document.getElementById('a').hidden = true; }"))
        await done(api.expect(target).to_have_count(0))
        await done(page.evaluate("() => { document.getElementById('b').hidden = false; }"))
        await done(api.expect(target).to_be_visible())
        await done(target.click())
        await self.assert_clicks(page, "a", "b")

    async def ambiguity(self, page, api):
        target = self.locator(page, api)
        for step, html in (
            # Two owners and one button: a flattened selector would click it.
            (0, customer(edit("only")) + customer()),
            (1, customer(edit("a") + edit("b"))),
        ):
            with self.subTest(step=step):
                # The same locator is valid until the duplicate appears.
                await done(page.evaluate(SET_ROWS, customer(edit("unique"))))
                await done(api.expect(target).to_be_visible())
                await done(page.evaluate(SET_ROWS, html))
                with self.assertRaises(api.Error) as caught:
                    await done(target.click(timeout=3000))
                # Ambiguity fails at once instead of waiting for a timeout.
                self.assertNotIsInstance(caught.exception, api.TimeoutError)
                self.assertIn("AmbiguousMatch", str(caught.exception))
                self.assertIn(f"step {step}", str(caught.exception))
                with self.assertRaisesRegex(api.Error, f"AmbiguousMatch at step {step}"):
                    await done(target.count())
                await self.assert_clicks(page)

    async def navigation(self, page, api):
        # Quotes, selector separators and non-ASCII names must stay query data.
        label = '編集 >> "Edit" 🚀'
        target = prediq(page).locator(button(label))
        for identity in ("before", "after"):
            await done(page.goto("data:text/html,<button id=" + identity + "></button>"))
            await done(page.evaluate("text => document.querySelector('button').textContent = text", label))
            await done(api.expect(target).to_have_attribute("id", identity))

    async def unsupported(self, page, api):
        root = prediq(page)
        for name, search, query in (
            ("scope callback", root.within(CUSTOMER.filter(callback)), EDIT),
            ("nested scope callback", root.within(row().has_cell(cell().filter(callback))), EDIT),
            ("terminal callback", root.within(CUSTOMER), EDIT.filter(callback)),
            ("projection", root.within(CUSTOMER), EDIT.select("text")),
            ("locator root", prediq(page.locator("table")).within(CUSTOMER), EDIT),
        ):
            with self.subTest(case=name), self.assertRaises(UnsupportedCapability):
                search.locator(query)

    async def pinned_navigation(self, page, api):
        # The first JSHandle.evaluate reads the capture. Reloading right after it
        # leaves an identical document whose nodes are all different.
        await done(page.goto(URL))
        for source in (page, page.locator("table")):
            search = prediq(source).within(CUSTOMER)
            with self.subTest(source=type(source).__name__):
                for lookup in (search.find, search.find_all):
                    with after_first(api.JSHandle, "evaluate", page.reload):
                        with self.assertRaises(StaleSnapshot) as caught:
                            await done(lookup(EDIT))
                    self.assertEqual(caught.exception.step, 1)
                with after_first(api.JSHandle, "evaluate", page.reload):
                    handle = await done(search.find(EDIT, timeout=10))
                self.assertTrue(await done(handle.evaluate(
                    "e => e.isConnected && e.ownerDocument === document")))
                await done(handle.click())
                self.assertEqual(await done(page.inner_text("form p")), "alex@example.test")
                await done(handle.dispose())

    async def pinned_identity(self, page, api):
        await done(page.evaluate(SET_ROWS, customer(edit("same"))))
        search = prediq(page).within(CUSTOMER)
        old = await done(search.find(EDIT))
        replace = "() => { const e = document.getElementById('same'); e.replaceWith(e.cloneNode(true)); }"
        await done(page.evaluate(replace))
        new = await done(search.find(EDIT))
        self.assertFalse(await done(old.evaluate("e => e.isConnected")))
        self.assertFalse(await done(new.evaluate("(e, old) => e === old", old)))
        with after_first(api.JSHandle, "evaluate", lambda: page.evaluate(replace)):
            with self.assertRaises(StaleSnapshot):
                await done(search.find(EDIT))
        for handle in (old, new):
            await done(handle.dispose())

    async def root_changes(self, page, api):
        await done(page.evaluate(SET_ROWS, customer(edit("one"))))
        search = prediq(page.locator("table"))
        replace = "() => { const e = document.querySelector('table'); e.replaceWith(e.cloneNode(true)); }"
        # Even an empty collection must be checked against the same document.
        with after_first(api.JSHandle, "evaluate", lambda: page.evaluate(replace)):
            with self.assertRaises(StaleSnapshot):
                await done(search.find_all(button("Missing")))
        # Replace the root between resolving the locator and capturing the node.
        with after_first(api.Locator, "element_handles", lambda: page.evaluate(replace)):
            with self.assertRaises(StaleSnapshot):
                await done(search.find(EDIT))
        with after_first(api.Locator, "element_handles", lambda: page.evaluate(replace)):
            handle = await done(search.find(EDIT, timeout=10))
        self.assertTrue(await done(handle.evaluate("e => e.isConnected")))
        await done(handle.dispose())
        # A root removed after the capture must not turn a match into an empty list.
        rows = customer(edit("one"))
        for lookup in (search.find, search.find_all):
            with self.subTest(lookup=lookup.__name__):
                await done(page.set_content(PAGE))
                await done(page.evaluate(SET_ROWS, rows))
                with after_first(api.JSHandle, "evaluate", lambda: page.evaluate(
                        "() => { document.querySelector('table').remove(); }")):
                    with self.assertRaises(StaleSnapshot):
                        await done(lookup(EDIT))
        # A root that was absent from the start is still zero results.
        self.assertEqual(await done(search.find_all(EDIT)), [])
        with self.assertRaises(NoMatch):
            await done(search.find(EDIT))

    async def frames(self, page, api):
        await done(page.set_content(edit("outer") + '<iframe name="child" srcdoc="<main>'
                                    '<button id=inner>Edit</button></main>"></iframe>'))
        outer = await done(prediq(page).find(EDIT))
        self.assertEqual(await done(outer.get_attribute("id")), "outer")
        through_page = prediq(page.frame_locator("iframe").locator("main"))
        owned_by_frame = prediq(page.frame(name="child").locator("main"))
        for search in (through_page, owned_by_frame):
            inner = await done(search.find(EDIT))
            self.assertEqual(await done(inner.get_attribute("id")), "inner")
            await done(inner.dispose())
        await done(page.evaluate("() => { document.querySelector('iframe').remove(); }"))
        # The frame's own locator can never resolve again, so a wait stops at once.
        for lookup in (lambda: owned_by_frame.find(EDIT, timeout=5), lambda: owned_by_frame.find_all(EDIT)):
            with self.assertRaises(StaleScope):
                await done(lookup())
        with self.assertRaises(NoMatch):
            await done(through_page.find(EDIT))
        await done(outer.click())
        await done(outer.dispose())

    async def closed_page(self, page, api):
        await done(page.evaluate(SET_ROWS, customer(edit("one"))))
        search = prediq(page)
        rooted = prediq(page.locator("table"))
        with after_first(api.JSHandle, "evaluate", page.close):
            with self.assertRaises(SessionClosed) as caught:
                await done(search.find(EDIT, timeout=5))
        self.assertIsInstance(caught.exception.__cause__, api.Error)
        for lookup in (search.find, search.find_all, rooted.find, rooted.find_all):
            with self.assertRaises(SessionClosed):
                await done(lookup(EDIT))

    async def handle_cleanup(self, page, api):
        await done(page.evaluate(SET_ROWS, customer(edit("a") + edit("b"))))
        clear = "() => { document.querySelector('tbody').innerHTML = ''; }"
        for source in (page, page.locator("table")):
            search = prediq(source)
            with self.subTest(source=type(source).__name__):
                with track_handles(api) as held:
                    found = await done(search.find_all(EDIT))
                    self.assertEqual({id(h) for h in held()}, {id(h) for h in found})
                    self.assertEqual([await done(h.get_attribute("id")) for h in found], ["a", "b"])
                    for handle in found:
                        await done(handle.dispose())
                with track_handles(api) as held:
                    self.assertEqual(await done(search.find_all(EDIT.select("text"))), ["Edit"] * 2)
                    with self.assertRaises(NoMatch):
                        await done(search.find(button("Missing")))
                    with self.assertRaises(PredicateError):
                        await done(search.find(EDIT.filter(callback)))
                    self.assertEqual(held(), [])
                # Results are released when the lookup fails after creating them.
                with track_handles(api, fail_capture_dispose=True) as held:
                    with self.assertRaisesRegex(RuntimeError, "dispose failed"):
                        await done(search.find_all(EDIT))
                    self.assertEqual(held(), [])
        with track_handles(api) as held:
            with after_first(api.JSHandle, "evaluate", lambda: page.evaluate(clear)):
                with self.assertRaises(StaleSnapshot):
                    await done(prediq(page).find_all(EDIT))
            self.assertEqual(held(), [])


if __name__ == "__main__":
    unittest.main()
