import tempfile
import unittest
from pathlib import Path

from prediq import AmbiguousMatch, Chrome, InvalidQuery, NoMatch, PredicateError, button, column, row


class NamedColumns(unittest.TestCase):
    def test_orders(self):
        order = row().has_columns(
            column("Customer").text("Alex Smith"),
            column("Amount").currency().gt(200),
        )
        with tempfile.TemporaryDirectory() as folder, Chrome(headless=True) as browser:
            def load(headers, rows):
                path = Path(folder) / f"{len(list(Path(folder).iterdir()))}.html"
                labels = "".join(f"<th>{h}</th>" for h in headers)
                body = "".join("<tr>" + "".join(f"<td>{v}</td>" for v in values)
                               + f'<td><button id="refund{i}">Refund</button></td></tr>'
                               for i, values in enumerate(rows))
                path.write_text(f"<table><thead><tr>{labels}<th>Action</th></tr></thead>"
                                f"<tbody>{body}</tbody></table>", encoding="utf-8")
                return browser.navigate(path.as_uri())

            alex = "Alex Smith"
            headers = ["Customer", "Email", "Amount"]
            rows = [[alex, "north", "$40.00"], [alex, "south", "$250.00"]]
            page = load(headers, rows)
            self.assertEqual(len(page.find_all(order)), 1)
            self.assertEqual(page.within(order).find(button("Refund")).text, "Refund")
            page = load(headers[::-1], [r[::-1] for r in rows])
            self.assertEqual(page.within(order).find(button("Refund")).text, "Refund")
            page = load(headers, [[alex, "north", "$200.00"]])
            with self.assertRaises(NoMatch):
                page.find(order)
            page = load(headers, rows + [[alex, "other", "$1,000.25"]])
            with self.assertRaises(AmbiguousMatch):
                page.within(order).find(button("Refund"))
            for cols, data in [(["Customer", "Amount", "Amount"], rows),
                               (headers, [[alex, "south", "$2,50.00"]])]:
                with self.assertRaises(PredicateError):
                    load(cols, data).find(order)

    def test_invalid_threshold(self):
        with self.assertRaises(InvalidQuery):
            column("Amount").currency().gt(0.1)
