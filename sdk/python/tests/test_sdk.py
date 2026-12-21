import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from urllib.parse import quote

import prediq as pq
from prediq import attr, button, cell, el, row

ROOT = Path(__file__).resolve().parents[3]
CASES = ROOT / "conformance"
GATES = json.loads((CASES / "gates.json").read_bytes())
LABEL = GATES["label"]
TYPED = el("button").text(LABEL)


def local(e):
    return e.tag == "button" and e.text == LABEL


class Offline(unittest.TestCase):
    def test_consumer(self):
        wheel = ROOT / "target/python-feed/prediq-0.3.0-py3-none-win_amd64.whl"
        with tempfile.TemporaryDirectory() as directory:
            temp = Path(directory)
            self.assertFalse(temp.resolve().is_relative_to(ROOT))
            for name in ("examples/python/customer.py", "conformance/customers.html"):
                (temp / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / name, temp / name)
            env = os.environ.copy()
            for key in ("PREDIQ_NATIVE", "PYTHONPATH", "VIRTUAL_ENV"):
                env.pop(key, None)

            def run(*args):
                return subprocess.check_output(args, cwd=temp, env=env, text=True)

            run("uv", "venv", "--python", "3.12", "consumer")
            python = temp / "consumer/Scripts/python.exe"
            run("uv", "pip", "install", "--no-cache", "--no-index", "--python", python, wheel)
            output = run(python, "-I", "examples/python/customer.py", "--headless")
            self.assertEqual(output.strip(), "Verified: alex@example.test | Salem | Portland | 1 | 1")

    def test_replay(self):
        for vector in GATES["vectors"]:
            snapshot = pq.Snapshot.load(CASES / vector["snapshot"])
            wire = el("button").text(vector["text"]).to_json("find_all")
            self.assertEqual(snapshot.replay(wire)["outcome"]["ids"], vector["ids"])
        snapshot = pq.Snapshot.load(CASES / "customers.json")
        query = (CASES / "alex.query.json").read_text(encoding="utf-8")
        self.assertTrue(snapshot.check_answer(query, CASES / "alex.answer.json"))
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "snapshot.json"
            snapshot.save(path)
            self.assertEqual(snapshot.to_json(), pq.Snapshot.load(path).to_json())
        for code, bad in [(pq.ProtocolMismatch, query.replace('"version": 1', '"version": 99')),
                          (pq.InvalidQuery, query.replace('"find"', '"click"'))]:
            with self.assertRaises(code):
                snapshot.replay(bad)

    def test_reads(self):
        for fields in ([], ["unknown"], [attr("A")], ["value", attr("value")], ["text", "text"]):
            with self.assertRaises(pq.InvalidQuery):
                TYPED.reads(*fields)
        with self.assertRaises(pq.InvalidQuery):
            TYPED.filter(local).to_json()


class Browser(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.page = pq.Chrome(headless=True)
        cls.addClassCleanup(cls.page.close)

    def setUp(self):
        self.page.navigate((CASES / "gates.html").as_uri())

    def test_plans(self):
        p = self.page
        self.assertEqual(p.title(), "Conformance")
        expected = {key: p.find(el("button").attr("data-key", key)) for key in GATES["ordered"]}
        for query, plan, key in [
            (button(LABEL), "browser_predicate", "ordered"),
            (local, "full_snapshot", "ordered"),
            (TYPED.filter(lambda e: e.attr("data-note") is None), "candidate_view", "missingNote"),
            (TYPED.reads(attr("data-note")).filter(lambda f: f["data-note"] is None),
             "projection", "missingNote"),
        ]:
            self.assertEqual(p.find_all(query), [expected[k] for k in GATES[key]])
            self.assertEqual(p.explain(query)["steps"][0]["strategy"], plan)
        for wanted in ("q7", "x2"):
            def captured(e):
                return e.attr("data-key") == wanted
            self.assertEqual(p.find(captured), p.find(TYPED.filter(captured)))
        self.assertEqual(p.find(lambda e: local(e) and e.attr("data-note") is not None
                                and len(e.attr("data-note")) == 0), expected["x2"])
        self.assertEqual(p.find_all(TYPED.select(attr("data-key"))), GATES["ordered"])
        self.assertEqual(p.find_all(TYPED.select(key=attr("data-key"), label="text"))[0],
                         dict(key="q7", label=LABEL))

    def test_scope(self):
        p = self.page
        for scope in (row().id("owner"), lambda e: e.attr("id") == "owner"):
            for target in (local, TYPED):
                self.assertEqual(p.within(scope).find(target),
                                 p.find(el("button").attr("data-key", GATES["owner"])))
        for query in (local, TYPED):
            with self.assertRaises(pq.AmbiguousMatch):
                p.find(query)
            with self.assertRaises(pq.AmbiguousMatch) as failure:
                p.within(row()).find_all(query)
            self.assertEqual(failure.exception.step, 0)
            self.assertEqual(p.within(row()).explain(query)["code"], "AmbiguousMatch")
            self.assertFalse(p.within(el("footer")).exists(query))
        missing = el("footer")
        self.assertEqual(p.find_all(missing), [])
        with self.assertRaises(pq.NoMatch):
            p.find(missing)
        with self.assertRaises(pq.Timeout):
            p.find(missing, timeout=.12)
        with self.assertRaises(ValueError):
            p.find(TYPED, timeout=-1)

    def test_boundaries(self):
        p = self.page
        p.navigate((CASES / "boundaries.html").as_uri())
        edit = button("Edit")

        def logged(value):
            p.find(el("p").id("log").text(value), timeout=5)

        orders = p.within(el("my-orders")).shadow()
        self.assertEqual((p.count(edit), orders.count(edit)), (1, 2))
        for scope, text in [(row().has_cell(pq.cell().text("pat@example.test")), "pat"),
                            (row().filter(lambda e: e.attr("data-cents") == "4000"), "alex"),
                            (lambda e: e.attr("data-cents") == "25000", "pat")]:
            for target in (edit, edit.filter(lambda e: e.is_enabled)):
                orders.within(scope).find(target).click()
                logged(text)
        for query in (edit, local_edit := (lambda e: e.tag == "button" and e.text == "Edit")):
            with self.assertRaises(pq.AmbiguousMatch) as failure:
                orders.find(query)
            self.assertEqual(failure.exception.step, 2)
        report = orders.explain(local_edit)
        self.assertEqual([s["step"].get("index") for s in report["steps"]], [0, 1, None])
        self.assertEqual((report["code"], report["browser_requests"]), ("MultipleMatches", 2))
        report = p.within(pq.any_el()).shadow().explain(local_edit)
        self.assertEqual((report["code"], len(report["steps"])), ("AmbiguousMatch", 1))
        self.assertEqual(p.within(el("absent")).shadow().find_all(local_edit), [])
        for select in (el("h2").select("text"), el("h2").select_callback(lambda e: e.text)):
            report = orders.explain(select)
            self.assertEqual((report["code"], len(report["steps"])), ("Matched", 3))
            report = p.within(el("my-closed")).shadow().explain(select)
            self.assertEqual((report["code"], report["step"]), ("BoundaryNotFound", 1))
        self.assertEqual(orders.find(lambda e: e.tag == "h2" and e.parent.tag == "#shadow-root").text, "Orders")
        self.assertEqual(orders.find_all(row().select(attr("data-cents"))), ["4000", "25000"])
        p.navigate("data:text/html,<x-a></x-a><button onclick=root.append(document.createElement('hr'))>Add</button>"
                   "<script>root=document.querySelector('x-a').attachShadow({mode:'open'});"
                   "root.innerHTML='<hr>'</script>")
        calls = []

        def add(e):
            calls.append(e)
            if len(calls) == 1:
                p.find(button("Add")).click()
            return True

        with self.assertRaises(pq.StaleSnapshot):
            p.within(el("x-a")).shadow().explain(el("hr").filter(add).select("tag"))
        p.navigate((CASES / "boundaries.html").as_uri())
        note = orders.find(pq.input())
        note.fill("new")
        self.assertEqual(note.value, "new")

        pay = p.within(el("iframe").attr("name", "payment")).frame()
        for target in (button("Pay"), button("Pay").filter(lambda e: e.is_enabled), lambda e: e.tag == "button" and e.text == "Pay"):
            pay.find(target).click()
            logged("pay")
        pay.within(el("pay-extra")).shadow().find(edit).click()
        logged("extra")
        pay.within(el("iframe")).frame().find(button("Deep")).click()
        logged("1")
        self.assertEqual([s["step"].get("index") for s in pay.explain(button("Pay"))["steps"]], [0, 1, None])
        for root in (p.within(el("my-closed")).shadow(), p.within(el("p")).frame()):
            for query in (edit, lambda e: True):
                with self.assertRaises(pq.BoundaryNotFound) as failure:
                    root.find_all(query)
                self.assertEqual(failure.exception.step, 1)
            with self.assertRaises(pq.Timeout):
                root.find(edit, timeout=.12)
        with self.assertRaises(pq.InvalidQuery):
            p.shadow().find(edit)
        with self.assertRaises(pq.UnsupportedCapability):
            p.within(lambda e: e.tag == "my-orders").shadow().find(edit)

    def test_selection_explanations_count_frames_and_notice_lost_hosts(self):
        p = self.page
        p.navigate("data:text/html,<iframe srcdoc='<h2>Pay</h2>'></iframe>")
        frame = p.within(el("iframe")).frame()
        frame.find(el("h2"), timeout=5)
        for q in (el("h2").select("text"), el("h2").select_callback(lambda e: e.text), lambda e: e.tag == "h2"):
            report = frame.explain(q)
            self.assertEqual(report["browser_requests"], 5, report)
        for query, lost in ((q, lost) for q in (el("hr"), el("hr").reads("tag"))
                            for lost in ("root.host", "root.firstChild")):
            p.navigate(f"data:text/html,<x-a></x-a><button onclick={lost}.remove()>Drop</button><script>"
                       "root=document.querySelector('x-a').attachShadow({mode:'open'});"
                       "root.innerHTML='<section><hr></section>'</script>")
            calls = []

            def drop(e):
                if not calls:
                    calls.append(p.find(button("Drop")).click())
                return False

            with self.assertRaises(pq.StaleSnapshot):
                p.within(el("x-a")).shadow().within(el("section")).explain(query.filter(drop).select("tag"))

    def test_replaced_boundaries_are_stale(self):
        p = self.page
        p.navigate("data:text/html,<x-a></x-a><button onclick=swap()>Swap</button><script>"
                   "const root=()=>document.querySelector('x-a');"
                   "root().attachShadow({mode:'open'}).innerHTML='<b>Same</b>';"
                   "function swap(){const old=root(),next=document.createElement('x-a');"
                   "next.attachShadow({mode:'open'}).append(...old.shadowRoot.childNodes);old.replaceWith(next)}</script>")
        calls = []

        def swap(e):
            if not calls:
                calls.append(p.find(button("Swap")).click())
            return e.tag == "b"

        with self.assertRaises(pq.StaleSnapshot):
            p.within(el("x-a")).shadow().find(swap)

        p.navigate("data:text/html,<iframe srcdoc='<button>Go</button>'></iframe><button onclick=\""
                   "document.querySelector('iframe').srcdoc='<button>Go</button><button>Go</button><i>new</i>'"
                   "\">Reload</button>")
        frame = p.within(el("iframe")).frame()
        old = frame.find(button("Go"), timeout=5)
        p.find(button("Reload")).click()
        frame.find(el("i"), timeout=5)
        with self.assertRaises(pq.AmbiguousMatch):
            frame.find(button("Go"))
        with self.assertRaises(pq.StaleSnapshot):
            old.click()

    def test_callback_errors(self):
        for query in (lambda e: "yes", TYPED.filter(lambda e: not e.siblings),
                      TYPED.reads("text").filter(lambda f: f.get("value", True)),
                      TYPED.filter(lambda e: 1 / 0)):
            with self.assertRaises(pq.PredicateError) as failure:
                self.page.find_all(query)
            self.assertIsNotNone(failure.exception.__cause__)
            self.assertIsNotNone(failure.exception.candidate)

    def test_chained_filters(self):
        seen = []

        def record(e):
            seen.append(e.attr("data-key"))
            return True

        query = el("button").filter(record).text(LABEL).reads(attr("data-note")).filter(
            lambda fields: fields["data-note"] is None)
        self.assertEqual(self.page.count(query), 2)
        self.assertEqual(seen, GATES["ordered"])
        self.assertEqual(self.page.explain(query)["capture"], "full_snapshot")
        owner = row().reads(attr("id")).filter(lambda fields: fields["id"] == "owner")
        self.assertEqual(self.page.within(owner).find(TYPED.select(attr("data-key"))), GATES["owner"])

    def test_revalidate_callback(self):
        wanted = "q7"
        item = self.page.find(TYPED.filter(lambda e: e.attr("data-key") == wanted))
        wanted = "x2"
        with self.assertRaises(pq.StaleSnapshot):
            item.click()
        self.assertTrue(self.page.wait_until(TYPED, timeout=0))

    def test_actions(self):
        p = self.page
        p.navigate((CASES / "customers.html").as_uri())
        p.within(row().has_cell(cell().text("alex@example.test"))).find(button("Edit")).click()
        city = p.find(el("input"))
        city.clear()
        city.send_keys("New")
        self.assertEqual(city.value, "New")
        city.perform(pq.fill("Salem"))
        self.assertEqual(city.value, "Salem")
        with self.assertRaises(pq.InvalidAction):
            city.perform(dict(version=1, op="click", extra=True))

    def test_stale(self):
        p = self.page
        old = p.within(row().id("owner")).find(TYPED)
        with self.assertRaises(pq.UniqueTargetRequired):
            p.find_all(button("Replace"))[0].click()
        p.find(button("Replace")).click()
        with self.assertRaises(pq.StaleSnapshot):
            old.click()

    def test_limits(self):
        p = self.page
        self.assertNotIn("private-marker", p.capture().to_json())
        self.assertNotIn("private-marker", json.dumps(p.explain(el("input").text("private-marker"))))
        self.assertEqual(p.find_all(el("input").select("value")), [None, None])
        p.navigate("data:text/html,<body><script>document.body.innerHTML='<i></i>'.repeat(100001)</script>")
        with self.assertRaises(pq.SnapshotLimit):
            p.capture()

    def test_closed(self):
        with pq.Chrome(headless=True) as browser:
            pass
        browser.close()
        with self.assertRaises(pq.SessionClosed):
            browser.title()

    def test_acceptance(self):
        email = "alex@example.test"
        for scope, target in [
            (row().has_cell(cell().text(email)), button("Edit")),
            (lambda e: e.tag == "tr" and e.cells.any(lambda c: c.text == email),
             lambda e: e.tag == "button" and e.text == "Edit"),
        ]:
            for changed, duplicate in [(False, False), (True, False), (True, True)]:
                rows = []
                for name in (["alex", "pat"] if changed else ["pat", "alex"]):
                    cells = [name, name + "@example.test"]
                    if changed:
                        cells.reverse()
                    label = "<span>Edit</span>" if changed else "Edit"
                    markup = "".join(f"<td>{v}</td>" for v in cells)
                    rows.append(f"""<tr>{markup}<td><button onclick="document.title='{name}'">
                                 {label}</button></td></tr>""")
                if duplicate:
                    rows.append(f"<tr><td>{email}</td></tr>")
                self.page.navigate("data:text/html," + quote("<table>" + "".join(rows) + "</table>"))
                owner = self.page.within(scope)
                if duplicate:
                    with self.assertRaises(pq.AmbiguousMatch) as error:
                        owner.find(target)
                    self.assertEqual(error.exception.step, 0)
                else:
                    owner.find(target).click()
                    self.assertEqual(self.page.title(), "alex")
