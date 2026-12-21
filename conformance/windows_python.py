"""Run against the live WPF fixture owned by conformance/native-csharp."""
import sys
import unittest
from concurrent.futures import CancelledError
from threading import Event

from prediq import (button, el, NoMatch, AmbiguousMatch, Disabled, NotEditable,
                    UnsupportedCapability, Timeout)
from prediq.windows import Control, on_worker, prediq


def probe(api):
    check = unittest.TestCase()
    root = api.ElementFromHandle(int(sys.argv[1]))
    page = prediq(api, root)
    check.assertRaises(UnsupportedCapability, prediq(api, api.GetRootElement()).find, button("Save"))
    save = button("Save")
    order = page.within(Control("group", "Order"))
    field = Control("edit", "Customer")
    check.assertEqual(page.count(save), 2)
    check.assertTrue(order.exists(save))
    target = order.find(save)
    check.assertTrue(api.CompareElements(target, prediq(api, target).find(save)))
    check.assertRaises(AmbiguousMatch, page.click, save)
    check.assertRaises(AmbiguousMatch, page.within(save).find_all, save)
    check.assertRaises(NoMatch, order.click, button("Disabled"))
    check.assertRaises(Disabled, page.click, button("Disabled"))
    check.assertRaises(UnsupportedCapability, page.find, el("div"))
    check.assertRaises(UnsupportedCapability, page.read_value, Control("edit", "Secret"))
    check.assertRaises(NotEditable, page.fill, Control("edit", "Locked"), "bad")
    check.assertRaises(Timeout, page.find, button("Missing"), timeout=0.1)
    cancel = Event()
    cancel.set()
    check.assertRaises(CancelledError, order.click, save, cancel=cancel)
    page.fill(field, "Python ✓")
    check.assertEqual(page.read_value(field), "Python ✓")
    order.click(save)


on_worker(probe)
print("PASS Python UI Automation")
