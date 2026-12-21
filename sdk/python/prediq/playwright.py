"""Opt-in Playwright lookups with native locators and pinned handles."""
from base64 import urlsafe_b64encode
from contextlib import ExitStack, AsyncExitStack
import asyncio
import json
import math
import time

from playwright import async_api, sync_api

from .browser import _SHADOW, entered, predicate, wait
from .framework import SCRIPT, runtime_script
from .native import (AmbiguousMatch, BoundaryNotFound, ERRORS, InvalidQuery, NativeFailure, NoMatch,
                     PrediQError, SessionClosed, StaleScope, StaleSnapshot, Timeout, UnsupportedCapability, offline)
from .snapshot import Snapshot


def register(playwright):
    """Register once before creating pages. Await this when using async Playwright."""
    engine = runtime_script("playwright.js").replace("/* PREDIQ_EVALUATOR */", SCRIPT)
    return playwright.selectors.register("prediq", script=engine, content_script=True)

# The array is supplied by Locator.evaluate_all. Never silently choose the
# first owner. The capture handle keeps node references within the page.
_CAPTURE = """(roots, wire) => {
    if (roots && roots.length !== 1)
        return {error: roots.length ? "AmbiguousMatch" : "NoMatch"};
    const result = (function() {""" + SCRIPT + """
    })(wire, roots ? roots[0] : null);
    return Object.assign(result, {wire});
}"""
_CAPTURE_PAGE = "wire => (" + _CAPTURE + ")(null, wire)"
_CAPTURE_ROOT = "(root, wire) => (" + _CAPTURE + ")([root], wire)"
_READ = "s => ({error:s.error, step:s.step, json:s.json})"
_VERIFY = """(roots, previous) => {
    // A root that was captured and then removed is an invalidation, not an absence.
    if (roots && !roots.length) return {error: 'StaleSnapshot'};
    const current = (""" + _CAPTURE + """)(roots, previous.wire);
    if (current.error) return {error: current.error, step: current.step};
    // Hosts matter too: equal content can move into a replaced shadow root.
    const same = key => (current[key] ?? []).length === (previous[key] ?? []).length &&
        (current[key] ?? []).every((node, i) => node === previous[key][i]);
    return current.json === previous.json && same('items') && same('owners')
        ? null : {error: 'StaleSnapshot'};
}"""
_CHECK_PAGE = "previous => (" + _VERIFY + ")(null, previous)"
_ELEMENT = "(s, i) => s.items[i]"


_PLAYWRIGHT_ERRORS = (sync_api.Error, async_api.Error)
_DETACHED = "Frame was detached"
_NAVIGATED = ("Execution context was destroyed",
              "can be evaluated only in the context they were created", _DETACHED)


def _check(error, step=-1):
    # An input locator is resolved again on each attempt. A root node that
    # detaches within an attempt is therefore stale, not permanently lost.
    if error == "StaleScope":
        error = "StaleSnapshot"
    if error:
        raise ERRORS.get(error, NativeFailure)(step)


def _verified(failure, step):
    if failure:
        at = failure.get("step")
        _check(failure["error"], step if at is None else at)


def _translate(exc, step):
    """Return the PrediQ error for a lifecycle failure, or None to keep the original."""
    message = str(exc)
    # Playwright does not export TargetClosedError from its public packages.
    if type(exc).__name__ == "TargetClosedError" or "Event loop is closed" in message:
        return SessionClosed()
    if any(text in message for text in _NAVIGATED):
        return StaleSnapshot(step)
    return None


def _wire(scopes):
    capture, skip = entered(scopes)
    return (offline("prepare", query=json.dumps(capture, separators=(",", ":"))) if skip
            else '{"version":1,"operation":"capture"}'), skip


def _resolve(capture, scopes, query, unique, skip):
    _check(capture.get("error"), capture.get("step") if capture.get("step") is not None else -1)
    page = Snapshot(capture["json"]).page()
    for scope in scopes[skip:]:
        page = page.within(scope)
    try:
        return [page.find(query)] if unique else page.find_all(query)
    except PrediQError as exc:
        if skip and exc.step >= 0:
            raise type(exc)(exc.step + skip, exc.candidate) from exc
        raise


class _Search:
    def __init__(self, source, scopes=()):
        self.source = source
        self.scopes = scopes

    def within(self, query):
        q = predicate(query)
        if q.selected:
            raise InvalidQuery()
        return type(self)(self.source, (*self.scopes, q))

    def shadow(self):
        """Enter the open shadow root of the element matched by the last within()."""
        return type(self)(self.source, (*self.scopes, _SHADOW))

    def frame(self):
        raise UnsupportedCapability(len(self.scopes), reason="Use frame_locator() or a Frame's own locator")

    def locator(self, query):
        """Build a strict, live Playwright Locator from a page and portable query."""
        if not isinstance(self.source, (sync_api.Page, async_api.Page)):
            raise UnsupportedCapability(reason="Start locators from a page and use within()")
        terminal = predicate(query)
        for step, q in enumerate((*self.scopes, terminal)):
            if q.filters or q.selected or q.transforms or q.tree is None:
                raise UnsupportedCapability(step, reason="Use find() for callbacks or projections")
        wire = offline("prepare", query=terminal.to_json("find", self.scopes))
        body = urlsafe_b64encode(wire.encode("utf-8")).decode("ascii")
        return self.source.locator("prediq=" + body)


class _Sync(_Search):
    def find(self, query, timeout=0):
        return wait(lambda _: self._lookup(predicate(query), True)[0], timeout)

    def count(self, query):
        # A scalar projection avoids allocating native handles for a count.
        return len(self.find_all(predicate(query).query().select("tag")))

    def exists(self, query):
        return self.count(query) > 0

    def find_all(self, query):
        try:
            return self._lookup(predicate(query), False)
        except NoMatch:
            return []

    def _lookup(self, query, unique):
        try:
            return self._attempt(query, unique)
        except _PLAYWRIGHT_ERRORS as exc:
            error = _translate(exc, len(self.scopes))
            if error is None:
                raise
            if _DETACHED in str(exc) and self._frame_detached():
                error = StaleScope()
            raise error from exc

    def _frame_detached(self):
        # A locator owned by a removed frame can never resolve again. One that
        # enters the frame from the page can, once the frame is replaced.
        if not isinstance(self.source, sync_api.Locator):
            return False
        try:
            self.source.evaluate_all("() => null")
        except _PLAYWRIGHT_ERRORS as exc:
            return _DETACHED in str(exc)
        return False

    def _attempt(self, query, unique):
        locator = isinstance(self.source, sync_api.Locator)
        wire, skip = _wire(self.scopes)
        # Results outlive the temporary handles, but not a failure to release them.
        with ExitStack() as results:
            result = []
            with ExitStack() as resources:
                if locator:
                    roots = self.source.element_handles()
                    for root in roots:
                        resources.callback(root.dispose)
                    if len(roots) != 1:
                        raise AmbiguousMatch() if roots else NoMatch()
                    capture = roots[0].evaluate_handle(_CAPTURE_ROOT, wire)
                else:
                    capture = self.source.evaluate_handle(_CAPTURE_PAGE, wire)
                resources.callback(capture.dispose)
                hits = _resolve(capture.evaluate(_READ), self.scopes, query, unique, skip)
                _verified(self.source.evaluate_all(_VERIFY, capture) if locator
                          else capture.evaluate(_CHECK_PAGE), len(self.scopes))
                if query.selected:
                    return hits
                for identity in hits:
                    handle = capture.evaluate_handle(_ELEMENT, int(identity))
                    results.callback(handle.dispose)
                    result.append(handle)
            results.pop_all()
            return result


class _Async(_Search):
    async def find(self, query, timeout=0):
        if timeout < 0 or not math.isfinite(timeout):
            raise ValueError("Expected finite nonnegative seconds")
        deadline = time.monotonic() + timeout
        while True:
            try:
                return (await self._lookup(predicate(query), True))[0]
            except (NoMatch, BoundaryNotFound, StaleSnapshot) as exc:
                if not timeout:
                    raise
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise Timeout(exc.step) from exc
                await asyncio.sleep(min(.1, remaining))

    async def count(self, query):
        # A scalar projection avoids allocating native handles for a count.
        return len(await self.find_all(predicate(query).query().select("tag")))

    async def exists(self, query):
        return await self.count(query) > 0

    async def find_all(self, query):
        try:
            return await self._lookup(predicate(query), False)
        except NoMatch:
            return []

    async def _lookup(self, query, unique):
        try:
            return await self._attempt(query, unique)
        except _PLAYWRIGHT_ERRORS as exc:
            error = _translate(exc, len(self.scopes))
            if error is None:
                raise
            if _DETACHED in str(exc) and await self._frame_detached():
                error = StaleScope()
            raise error from exc

    async def _frame_detached(self):
        # See _Sync._frame_detached.
        if not isinstance(self.source, async_api.Locator):
            return False
        try:
            await self.source.evaluate_all("() => null")
        except _PLAYWRIGHT_ERRORS as exc:
            return _DETACHED in str(exc)
        return False

    async def _attempt(self, query, unique):
        locator = isinstance(self.source, async_api.Locator)
        wire, skip = _wire(self.scopes)
        # Cancellation while releasing the temporary handles must release results too.
        async with AsyncExitStack() as results:
            result = []
            async with AsyncExitStack() as resources:
                if locator:
                    roots = await self.source.element_handles()
                    for root in roots:
                        resources.push_async_callback(root.dispose)
                    if len(roots) != 1:
                        raise AmbiguousMatch() if roots else NoMatch()
                    capture = await roots[0].evaluate_handle(_CAPTURE_ROOT, wire)
                else:
                    capture = await self.source.evaluate_handle(_CAPTURE_PAGE, wire)
                resources.push_async_callback(capture.dispose)
                hits = _resolve(await capture.evaluate(_READ), self.scopes, query, unique, skip)
                _verified(await self.source.evaluate_all(_VERIFY, capture) if locator
                          else await capture.evaluate(_CHECK_PAGE), len(self.scopes))
                if query.selected:
                    return hits
                for identity in hits:
                    handle = await capture.evaluate_handle(_ELEMENT, int(identity))
                    results.push_async_callback(handle.dispose)
                    result.append(handle)
            results.pop_all()
            return result


def prediq(source):
    if isinstance(source, (sync_api.Page, sync_api.Locator)):
        return _Sync(source)
    if isinstance(source, (async_api.Page, async_api.Locator)):
        return _Async(source)
    raise TypeError("Expected a Playwright Page or Locator")
