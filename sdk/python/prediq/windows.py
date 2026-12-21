"""Optional Windows UI Automation adapter. Keep native objects on one MTA worker."""
from concurrent.futures import ThreadPoolExecutor, CancelledError
from dataclasses import dataclass, replace
from threading import get_ident
from time import monotonic, sleep
import math

from . import query
from .native import (offline, UnsupportedCapability, SnapshotLimit, StaleSnapshot, StaleScope,
                     NoMatch, Timeout, Disabled, NotEditable, ActionOutcomeUnknown, NotVisible,
                     ProviderTimeout, ProviderFailure, AccessDenied)

_ROLES = {50000: "button", 50002: "checkbox", 50004: "edit", 50005: "link",
          50032: "window", 50026: "group"}


@dataclass(frozen=True)
class Control:
    role: str
    name: str | None = None


def _condition(q):
    if isinstance(q, Control) and q.role in _ROLES.values():
        if q.name is None or isinstance(q.name, str):
            return dict(role=q.role, name=q.name)
    if isinstance(q, query.Query):
        if q == query.any_button():
            return dict(role="button")
        for builder, role in ((query.button, "button"), (query.link, "link"),
                              (query.checkbox, "checkbox")):
            for term in q.tree.get("args", []):
                name = term.get("right", {}).get("value")
                if isinstance(name, str) and q == builder(name):
                    return dict(role=role, name=name)
    raise UnsupportedCapability()


def on_worker(task):
    """Run task(automation) in a fresh COM apartment. Return plain data only."""
    import comtypes
    import comtypes.client

    def run():
        comtypes.CoInitializeEx(0)
        try:
            uia = comtypes.client.GetModule("UIAutomationCore.dll")
            return task(comtypes.client.CreateObject(uia.CUIAutomation, interface=uia.IUIAutomation))
        finally:
            comtypes.CoUninitialize()

    with ThreadPoolExecutor(max_workers=1) as pool:
        return pool.submit(run).result()


def _provider(exc, stale=StaleSnapshot):
    code = exc.hresult & 0xffffffff
    kind = {0x80040201: stale, 0x80070005: AccessDenied, 0x80131505: ProviderTimeout,
            0x800705B4: ProviderTimeout, 0x80040200: Disabled, 0x80040202: NotVisible,
            0x80040204: UnsupportedCapability}.get(code, ProviderFailure)
    return kind()


def _unprotected(element):
    from comtypes.gen import UIAutomationClient as uia
    # Unsupported metadata must never default to a readable value.
    return element.GetCurrentPropertyValueEx(uia.UIA_IsPasswordPropertyId, True) is False


def _check(cancel):
    if cancel is not None and cancel.is_set():
        raise CancelledError()


@dataclass(frozen=True)
class Search:
    automation: object
    root: object
    thread: int
    scopes: tuple = ()

    def within(self, q):
        return replace(self, scopes=self.scopes + (_condition(q),))

    def _capture(self, cancel):
        import comtypes
        walker = self.automation.RawViewWalker
        # Detached controls can continue to answer property reads. Confirm
        # membership in both directions, without enumerating other windows.
        cursor = self.root
        try:
            desktop = self.automation.GetRootElement()
            if self.automation.CompareElements(cursor, desktop):
                raise UnsupportedCapability()
            remaining = 100_000
            while True:
                _check(cancel)
                parent = walker.GetParentElement(cursor)
                if not parent:
                    raise StaleScope()
                if self.automation.CompareElements(parent, desktop):
                    break
                child = walker.GetFirstChildElement(parent)
                while child:
                    remaining -= 1
                    if remaining < 0:
                        raise SnapshotLimit()
                    if self.automation.CompareElements(child, cursor):
                        break
                    child = walker.GetNextSiblingElement(child)
                if not child:
                    raise StaleScope()
                cursor = parent
        except comtypes.COMError as exc:
            raise _provider(exc, StaleScope) from exc
        nodes, refs = [], []
        stack = [(self.root, None)]
        size = visited = 0
        pid = None
        while stack:
            _check(cancel)
            element, parent = stack.pop()
            visited += 1
            if visited > 100_000:
                raise SnapshotLimit()
            try:
                process = element.CurrentProcessId
                if parent is None:
                    if process <= 0:
                        raise UnsupportedCapability()
                    pid = process
                else:
                    sibling = walker.GetNextSiblingElement(element)
                    if sibling:
                        stack.append((sibling, parent))
                if pid != process:
                    continue
                role = _ROLES.get(element.CurrentControlType)
                if parent is not None and role == "window":
                    continue
                if parent is not None and not element.CurrentIsControlElement:
                    child = walker.GetFirstChildElement(element)
                    if child:
                        stack.append((child, parent))
                    continue
                name = element.CurrentName
                try:
                    size += 64 + len((name or "").encode("utf-8"))
                except UnicodeEncodeError:
                    name = None
                    size += 64
                if size > 32 * 1024 * 1024:
                    raise SnapshotLimit()
                child = walker.GetFirstChildElement(element)
                if child:
                    stack.append((child, len(nodes)))
            except comtypes.COMError as exc:
                raise _provider(exc, StaleScope if parent is None else StaleSnapshot) from exc
            nodes.append(dict(role=role, name=name, parent=parent))
            refs.append(element)
        return nodes, refs

    def _resolve(self, q, unique, cancel=None):
        import comtypes
        if get_ident() != self.thread:
            raise RuntimeError("Use the UIA search on its original worker")
        predicate = _condition(q)
        first, refs = self._capture(cancel)
        indices = offline("semantic", version=1, nodes=first, scopes=self.scopes,
                          predicate=predicate, unique=unique)
        second, current = self._capture(cancel)
        try:
            if first != second or any(not self.automation.CompareElements(a, b)
                                      for a, b in zip(refs, current)):
                raise StaleSnapshot(len(self.scopes))
        except comtypes.COMError as exc:
            raise _provider(exc) from exc
        _check(cancel)
        return [current[i] for i in indices]

    def find_all(self, q, *, cancel=None):
        return self._resolve(q, False, cancel)

    def count(self, q):
        return len(self.find_all(q))

    def exists(self, q):
        return bool(self.find_all(q))

    def find(self, q, *, timeout=0, cancel=None):
        if timeout < 0 or not math.isfinite(timeout):
            raise ValueError("Expected a finite non-negative timeout in seconds")
        end = monotonic() + timeout
        while True:
            try:
                return self._resolve(q, True, cancel)[0]
            except (NoMatch, StaleSnapshot):
                if not timeout:
                    raise
            remaining = end - monotonic()
            if remaining <= 0:
                raise Timeout(len(self.scopes))
            (cancel.wait if cancel is not None else sleep)(min(0.1, remaining))
            _check(cancel)
            if monotonic() >= end:
                raise Timeout(len(self.scopes))

    def _pattern(self, q, action, cancel):
        import comtypes
        from comtypes.gen import UIAutomationClient as uia
        node = self.find(q, cancel=cancel)
        try:
            if not _unprotected(node):
                raise UnsupportedCapability()
            if action != "read" and not node.CurrentIsEnabled:
                raise Disabled()
            if action != "read":
                bounds = node.CurrentBoundingRectangle
                if (node.CurrentIsOffscreen or bounds.right <= bounds.left
                        or bounds.bottom <= bounds.top or not node.GetClickablePoint()[1]):
                    raise NotVisible()
            invoke = action == "click"
            raw = node.GetCurrentPattern(uia.UIA_InvokePatternId if invoke else uia.UIA_ValuePatternId)
            if not raw:
                raise UnsupportedCapability()
            pattern = raw.QueryInterface(uia.IUIAutomationInvokePattern if invoke
                                         else uia.IUIAutomationValuePattern)
            if action == "fill" and pattern.CurrentIsReadOnly:
                raise NotEditable()
            _check(cancel)
            if not _unprotected(node):
                raise UnsupportedCapability()
            return node, pattern
        except comtypes.COMError as exc:
            raise _provider(exc) from exc

    def read_value(self, q):
        import comtypes
        try:
            node, pattern = self._pattern(q, "read", None)
            value = pattern.CurrentValue
            if not _unprotected(node):
                raise UnsupportedCapability()
            return value
        except comtypes.COMError as exc:
            raise _provider(exc) from exc

    def click(self, q, *, cancel=None):
        import comtypes
        node, pattern = self._pattern(q, "click", cancel)
        try:
            pattern.Invoke()
        except comtypes.COMError:
            raise ActionOutcomeUnknown() from None

    def fill(self, q, text, *, cancel=None):
        import comtypes
        if not isinstance(text, str) or "\x00" in text:
            raise ValueError("Expected text without embedded NUL")
        node, pattern = self._pattern(q, "fill", cancel)
        try:
            pattern.SetValue(text)
        except comtypes.COMError:
            raise ActionOutcomeUnknown() from None


def prediq(automation, root):
    if not root:
        raise StaleScope()
    return Search(automation, root, get_ident())

