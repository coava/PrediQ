import json
import os
import unittest
from pathlib import Path

import prediq as pq

ROOT = Path(__file__).resolve().parents[3]
CASES = ROOT / "conformance"
EDIT = pq.button("Edit")
ALEX = pq.row().has_cell(pq.cell().text("alex@example.test"))


class Parity(unittest.TestCase):
    def setUp(self):
        self.snapshot = pq.Snapshot.load(CASES / "customers.json")
        self.page = pq.Page(self.snapshot)

    def test_surface(self):
        schema = json.loads((ROOT / "protocol/query-v1.schema.json").read_bytes())
        required = [
            (pq, "Chrome chrome Page Snapshot PortableQuery Action el any_el button any_button link "
                 "any_link input checkbox dialog row cell text attr all_of any_of not_"),
            (pq.Chrome, "navigate title within shadow frame find find_all find_for count exists explain explain_json "
                        "explain_selection request capture capture_with_source close"),
            (pq.Element, "click clear fill send_keys text value perform same_node"),
            (pq.Action, "click clear fill to_json from_json"),
            (pq.Query, "attr attribute has_class and_ any all condition filter reads select then "
                       "select_callback into_expr from_json to_json"),
            (pq.el("a").attribute("href"), "starts_with contains exists in_"),
            (pq.Field, "tag text name value enabled visible child_index type_index attr"),
            (pq.ElementView, "tag text name value attr attributes has_class is_enabled is_visible bounds "
                             "identity parent children descendants ancestors siblings previous_siblings "
                             "next_siblings row cells child_index type_index"),
            (pq.Snapshot, "from_json load save to_json fingerprint replay check_answer root get in_root"),
            (self.page, "within find find_all count exists explain last_capture request"),
            (pq.PortableQuery, "from_json to_json"),
            (pq.NoMatch(), "code step diagnostic to_json"),
        ]
        for owner, names in required:
            for name in names.split():
                self.assertTrue(hasattr(owner, name), (owner, name))
        for group in schema["x-builders"].values():
            for name in group:
                self.assertTrue(callable(getattr(pq.Query, name)), name)

    def test_snapshots_do_not_cross_boundaries(self):
        for page in (self.page.within(ALEX).shadow(), self.page.within(ALEX).frame()):
            self.assertIn('"enter"', page.request("find", EDIT))
            for query in (EDIT, lambda e: True):
                with self.assertRaises(pq.UnsupportedCapability) as failure:
                    page.find(query)
                self.assertEqual(failure.exception.step, 1)
        # The first boundary is reported, whichever scope or callback follows it.
        nested = self.page.within(ALEX).shadow().within(ALEX).shadow()
        local = self.page.within(lambda e: True).within(ALEX).shadow()
        for page, step in ((nested, 1), (local, 2)):
            for query in (EDIT, lambda e: True):
                with self.assertRaises(pq.UnsupportedCapability) as failure:
                    page.find(query)
                self.assertEqual(failure.exception.step, step)

    def test_round_trips(self):
        for action in (pq.Action.click(), pq.Action.clear(), pq.Action.fill("private")):
            self.assertEqual(action, pq.Action.from_json(action.to_json()))
            self.assertNotIn("private", repr(action))
        with self.assertRaises(pq.InvalidAction):
            pq.Action.from_json('{"version":1,"op":"click","op":"clear"}')
        wire = self.page.within(ALEX).request("find", EDIT)
        self.assertIsInstance(wire, pq.PortableQuery)
        proposal = pq.PortableQuery.from_json(wire.to_json())
        s = pq.Snapshot.from_json(self.snapshot.to_json())
        answer = s.replay(proposal)
        self.assertEqual(answer["snapshot_id"], s.fingerprint())
        self.assertTrue(s.check_answer(proposal, answer))
        self.assertEqual(answer["outcome"]["ids"], ["alex-edit"])
        self.assertEqual(s.root().identity, "table")
        self.assertEqual(s.in_root("alex-edit").row.identity, "alex")
        self.assertIsNone(s.get("alex").parent)
        self.assertEqual(pq.Page.at(s, "alex").find(EDIT), "alex-edit")

    def test_codegen(self):
        wire = self.page.request("find", pq.el("button"))
        selected = self.page.request("find_all", pq.el("button").select("text"))
        for generate in (pq.codegen.rust, pq.codegen.csharp):
            self.assertIn("button", generate(wire))
        for generate in (pq.codegen.rust_projected, pq.codegen.csharp_projected):
            self.assertIn("button", generate(selected))

    @unittest.skipUnless(os.getenv("GECKODRIVER"), "Optional Firefox adapter")
    def test_firefox(self):
        with pq.firefox(os.environ["GECKODRIVER"], headless=True) as page:
            page.open((CASES / "customers.html").as_uri())
            self.assertEqual(page.count(EDIT), 2)
            page.within(ALEX).find(EDIT).click()
            city = page.find(pq.input())
            city.fill("Salem")
            self.assertEqual(city.value, "Salem")
            city.clear()
            city.send_keys("Salem")
            page.find(pq.button("Save")).click()
            self.assertEqual(page.find(lambda e: e.attr("id") == "result").text,
                             "alex@example.test | Salem | Portland | 1 | 1")

            page.open("data:text/html,<input disabled><textarea readonly></textarea>"
                      "<input id='swap' onfocus='this.replaceWith(this.cloneNode())'>"
                      "<input id='reset' oninput='this.value=String()'>")
            for query, failure in (
                (pq.input().attribute("disabled").exists(), pq.Disabled),
                (pq.el("textarea"), pq.NotEditable),
                (pq.input().attr("id", "swap"), pq.StaleSnapshot),
                (pq.input().attr("id", "reset"), pq.ActionOutcomeUnknown),
            ):
                with self.subTest(error=failure.__name__), self.assertRaises(failure) as error:
                    page.find(query).fill("private-test-text")
                self.assertNotIn("private-test-text", str(error.exception))
            self.assertEqual(page.find(pq.input().attr("id", "swap")).value, "")

            page.open((CASES / "boundaries.html").as_uri())
            orders = page.within(pq.el("my-orders")).shadow()
            self.assertEqual((page.count(EDIT), orders.count(EDIT)), (1, 2))
            pat = pq.row().has_cell(pq.cell().text("pat@example.test"))
            for scope, text in ((pat, "pat"), (lambda e: e.attr("data-cents") == "4000", "alex")):
                orders.within(scope).find(EDIT).click()
                self.assertEqual(page.find(pq.el("p").id("log")).text, text)
            note = orders.find(pq.input())
            note.fill("new")
            self.assertEqual(note.value, "new")
            with self.assertRaises(pq.BoundaryNotFound):
                page.within(pq.el("my-closed")).shadow().find(EDIT)
            with self.assertRaises(pq.UnsupportedCapability):
                page.within(pq.el("iframe")).frame().find(EDIT)
            page.open("data:text/html,<x-a></x-a><script>document.querySelector('x-a')"
                      ".attachShadow({mode:'open'}).innerHTML='<input type=password value=secret>'</script>")
            self.assertIsNone(page.within(pq.el("x-a")).shadow().find(pq.input()).value)

    def test_snapshot_page(self):
        p = self.page
        button = pq.Query.from_json(EDIT.to_json())
        self.assertEqual(p.count(button), 2)
        self.assertTrue(p.exists(pq.any_el().condition(EDIT.into_expr())))
        self.assertEqual(p.count(pq.row().all("cells", pq.cell())), 2)
        self.assertEqual(p.find(pq.row().any("cells", pq.text("alex@example.test"))), "alex")
        self.assertEqual(p.within(lambda e: e.identity == "alex").find(button), "alex-edit")
        self.assertEqual(p.within(ALEX).find(lambda e: e.tag == "button"), "alex-edit")
        self.assertEqual(p.find_all(button.select_callback(lambda e: e.identity)), ["pat-edit", "alex-edit"])
        self.assertEqual(p.explain(EDIT)["code"], "MultipleMatches")
        with self.assertRaises(pq.AmbiguousMatch) as caught:
            p.within(pq.row()).find(EDIT)
        self.assertEqual(caught.exception.step, 0)
        self.assertEqual(json.loads(caught.exception.to_json()), caught.exception.diagnostic())

    def test_nested_rule(self):
        big = pq.row().reads(pq.Field.child_index).filter(lambda f: f["child_index"] == 2)
        q = EDIT.in_row(big)
        self.assertEqual(self.page.find(q), "alex-edit")
        self.assertEqual(self.page.find_all(pq.not_(big).and_(pq.row())), ["pat"])
        with self.assertRaises(pq.InvalidQuery):
            q.to_json()

    def test_projection_contract(self):
        calls = []
        q = EDIT.select_callback(lambda e: calls.append(e.identity))
        with self.assertRaises(pq.AmbiguousMatch):
            self.page.find(q)
        self.assertFalse(calls)
        record = pq.Select.record({"label": pq.Field.text, "status": pq.attr("data-status")})
        selected = EDIT.select(record).then(lambda r: r["label"]).then(str.upper)
        self.assertEqual(selected.on_view(self.snapshot.get("alex-edit")), "EDIT")
        self.assertEqual(selected.query(), EDIT)
        self.assertEqual(selected.output(), record)
        self.assertEqual(selected.host_stages(), 2)
        self.assertEqual(self.page.find_all(selected), ["EDIT", "EDIT"])
        self.assertEqual(self.page.explain_selection(selected)["host_transforms"], 4)
        with self.assertRaises(pq.InvalidQuery):
            selected.to_json()
        for bad in (EDIT.select_callback(lambda e: {"node": e}), EDIT.select("text").then(int)):
            with self.assertRaises(pq.ProjectionError) as failure:
                self.page.find_all(bad)
            self.assertEqual(failure.exception.candidate, 0)
            self.assertIsNotNone(failure.exception.__cause__)

    def test_live(self):
        with pq.chrome(True) as browser:
            page = browser.navigate((CASES / "customers.html").as_uri())
            for source in (pq.Source.css("td button"), pq.Source.xpath("//td//button")):
                snapshot, ids = page.capture_with_source(source)
                self.assertEqual(ids, snapshot.page().find_all(EDIT))
            one = page.within(ALEX).find_for(EDIT, 1)
            again = page.find(EDIT.in_row(ALEX))
            self.assertTrue(one.same_node(again))
            self.assertEqual(len({one, again}), 1)
            hybrid = EDIT.reads("text").filter(lambda f: f["text"] == "Edit")
            selection = hybrid.select({"label": pq.Field.text}).then(lambda r: r["label"].upper())
            self.assertEqual(page.find_all(selection), ["EDIT", "EDIT"])
            self.assertEqual(page.last_capture, "projection")
            self.assertEqual(page.explain_selection(selection)["rows_projected"], 2)
            with self.assertRaises(pq.PredicateError):
                page.find_all(EDIT.reads("text").filter(lambda f: f["name"] == "Edit").select("name"))
            self.assertEqual(page.find_all(EDIT.select_callback(lambda e: e.row.tag)), ["tr", "tr"])
            self.assertEqual(page.last_capture, "full_snapshot")
            one.perform(pq.Action.click())
            self.assertEqual(page.find(pq.input().select(pq.Field.value)), "Seattle")
