import json
import math
import time
from dataclasses import dataclass, field

from .native import (AmbiguousMatch, BoundaryNotFound, InvalidQuery, NoMatch, PredicateError,
                     ProjectionError, Session, StaleScope, StaleSnapshot,
                     Timeout, UniqueTargetRequired, UnsupportedCapability, offline)
from .query import Nested, Query
from .columns import ColumnFilter
from .snapshot import Snapshot
from .views import ElementView, filter_batch, views


def click():
    return dict(version=1, op="click")


def clear():
    return dict(version=1, op="clear")


def fill(text):
    return dict(version=1, op="fill", text=text)


@dataclass(frozen=True, repr=False)
class Action:
    _json: str

    def __post_init__(self):
        object.__setattr__(self, "_json", offline("validate_action", command=self._json))

    @classmethod
    def from_json(cls, raw):
        return cls(raw)

    def to_json(self):
        return self._json

    @classmethod
    def click(cls):
        return cls(json.dumps(click()))

    @classmethod
    def clear(cls):
        return cls(json.dumps(clear()))

    @classmethod
    def fill(cls, text):
        return cls(json.dumps(fill(text)))


@dataclass(frozen=True)
class Source:
    kind: str
    locator: str

    @classmethod
    def css(cls, locator):
        return cls("CSS", locator)

    @classmethod
    def xpath(cls, locator):
        return cls("XPath", locator)


_CAPTURE = dict(version=1, operation="capture")
_SHADOW = Query(dict(op="enter", boundary="shadow"))
_FRAME = Query(dict(op="enter", boundary="frame"))


def entered(scopes):
    """Return a capture of the last entered root and the number of scopes it covers.

    Local callbacks see one root, so the browser resolves everything before it.
    """
    count = max((i + 1 for i, q in enumerate(scopes) if q in (_SHADOW, _FRAME)), default=0)
    if not count:
        return _CAPTURE, 0
    for step, q in enumerate(scopes[:count]):
        if q.filters or q.tree is None:
            raise UnsupportedCapability(step, reason="Scopes before shadow() or frame() cannot use callbacks")
    return dict(_CAPTURE, scopes=[q.tree for q in scopes[:count]]), count


@dataclass(frozen=True)
class Element:
    _session: Session
    _id: str
    _resolve: object = field(default=None, compare=False, repr=False)

    def same_node(self, other):
        return self == other

    @property
    def text(self):
        return self._session.call("text", id=self._id)

    @property
    def value(self):
        # The ABI's "value" command inserts text. Read from a live capture by ID.
        data = self._session.call("query", request=_CAPTURE)
        try:
            index = data["items"].index(self._id)
        except ValueError:
            # The document capture omits elements inside shadow roots and frames.
            return self._session.call("read_value", id=self._id)["value"]
        return json.loads(data["json"])[index]["value"]

    def _check(self):
        if self._resolve is None:
            raise UniqueTargetRequired()
        try:
            if self._resolve() != self:
                raise StaleSnapshot()
        except (NoMatch, BoundaryNotFound) as exc:
            raise StaleSnapshot(exc.step) from exc
        except (AmbiguousMatch, PredicateError) as exc:
            # A replaced document outranks whatever its successor contains.
            if not self._session.call("current", id=self._id):
                raise StaleSnapshot(exc.step) from exc
            raise

    def perform(self, action):
        command = action.to_json() if isinstance(action, Action) else Action.from_json(json.dumps(action)).to_json()
        self._check()
        self._session.call("perform", id=self._id, command=command)

    def click(self):
        self.perform(click())

    def clear(self):
        self.perform(clear())

    def fill(self, text):
        self.perform(fill(text))

    def send_keys(self, text):
        if not isinstance(text, str):
            raise TypeError("Expected text")
        self._check()
        self._session.call("value", id=self._id, text=text)


def predicate(q):
    if callable(q):
        return Query(None).filter(q)
    if not isinstance(q, Query):
        raise InvalidQuery()
    return q


def wait(attempt, timeout):
    if timeout < 0 or not math.isfinite(timeout):
        raise ValueError("Expected finite nonnegative seconds")
    deadline = time.monotonic() + timeout
    while True:
        try:
            return attempt(int(min(5, max(0, deadline - time.monotonic())) * 1000))
        except (NoMatch, BoundaryNotFound, StaleSnapshot) as exc:
            if not timeout:
                raise
            step = exc.step
        time.sleep(max(0, min(.1, deadline - time.monotonic())))
        if time.monotonic() >= deadline:
            raise Timeout(step)


class Page:
    last_capture = None

    def __init__(self, session, scopes=()):
        self._session = session
        self._scopes = scopes
        self.last_capture = None
        self._snapshot_bytes = 0

    @classmethod
    def at(cls, snapshot, identity):
        records = json.loads(snapshot.to_json())["nodes"]
        root = next((i for i, r in enumerate(records) if r["id"] == identity), None)
        if root is None:
            raise StaleScope()
        records = [records[i] for i in subtree(snapshot._records(), root)]
        records[0]["parent"] = None
        return cls(Snapshot(json.dumps(records, ensure_ascii=False)))

    def capture(self):
        if isinstance(self._session, Snapshot):
            return self._session
        return Snapshot(self._query(_CAPTURE)["json"])

    def capture_with_source(self, source):
        if isinstance(self._session, Snapshot):
            raise InvalidQuery()
        result = self._session.call("capture_with_source", kind=source.kind, locator=source.locator)
        return Snapshot(result["json"]), result["ids"]

    def title(self):
        return self._session.call("title")

    def navigate(self, url):
        self._session.call("navigate", url=url)
        return self

    open = navigate

    def within(self, q):
        q = predicate(q)
        if q.selected:
            raise InvalidQuery()
        return self._scoped_page((*self._scopes, q))

    def shadow(self):
        """Enter the open shadow root of the element matched by the last within()."""
        return self._scoped_page((*self._scopes, _SHADOW))

    def frame(self):
        """Enter the document of the iframe matched by the last within(). Chrome and Edge only."""
        return self._scoped_page((*self._scopes, _FRAME))

    def _scoped_page(self, scopes):
        return Page(self._session, scopes)

    def request(self, *args, operation="find", query=None):
        if len(args) == 2:
            operation, query = args if isinstance(args[0], str) else reversed(args)
        elif len(args) == 1:
            if isinstance(args[0], str):
                operation = args[0]
            else:
                query = args[0]
        elif args:
            raise InvalidQuery()
        return predicate(query).to_json(operation, self._scopes)

    def find_for(self, q, timeout):
        return self.find(q, timeout)

    def find(self, q, timeout=0):
        return wait(lambda ms: self._run(predicate(q), "find", ms)[0], timeout)

    def find_all(self, q):
        try:
            return self._run(predicate(q), "find_all")
        except NoMatch:
            return []

    def count(self, q):
        if predicate(q).selected:
            raise InvalidQuery()
        return len(self.find_all(q))

    def exists(self, q):
        return bool(self.count(q))

    def wait_until(self, q, timeout):
        def attempt(ms):
            if not self.exists(q):
                raise NoMatch(len(self._scopes))
            return True
        try:
            return wait(attempt, timeout)
        except NoMatch as exc:
            raise Timeout(exc.step) from exc

    def explain(self, q):
        if predicate(q).selected:
            return self.explain_selection(q)
        start = time.monotonic()
        report = self._run(predicate(q), "explain")
        report["elapsed_ms"] = 1000 * (time.monotonic() - start)
        return report

    def explain_json(self, q):
        return json.dumps(self.explain(q))

    def explain_selection(self, q):
        if not predicate(q).selected:
            raise InvalidQuery()
        start = time.monotonic()
        snapshot = isinstance(self._session, Snapshot)
        report = dict(version=2, backend="snapshot" if snapshot else "dom",
                      browser_requests=0 if snapshot else 1,
                      output_shape=q.selection["kind"] if q.selection else "local")
        traced = None
        if not snapshot and any(scope in (_SHADOW, _FRAME) for scope in self._scopes):
            # Aggregate counts would hide where a boundary failed, so add its trace.
            trace = self.explain(q.query())
            report["steps"] = trace["steps"]
            if trace["steps"][-1]["step"]["kind"] != "terminal":
                report.update(browser_requests=trace["browser_requests"], code=trace["code"],
                              step=trace["steps"][-1]["step"]["index"], strategy=None, snapshot_bytes=0,
                              rows_projected=0, host_transforms=0, elapsed_ms=1000 * (time.monotonic() - start))
                return report
            report["browser_requests"] = trace["browser_requests"] + self._lookup_requests()
            traced = trace["steps"][-1]["matches"]
        try:
            # A missing scope is an empty collection, unless the trace just found it.
            rows = len(self.find_all(q) if traced is None else self._run(q, "find_all"))
            if traced not in (None, rows):
                # The page changed between the trace and the extraction.
                raise StaleSnapshot(len(self._scopes))
            report["code"] = outcome(rows, True)
        except (NoMatch, AmbiguousMatch, BoundaryNotFound) as exc:
            if traced is not None:
                raise StaleSnapshot(exc.step) from exc
            if not isinstance(exc, AmbiguousMatch):
                raise
            report.update(code=exc.code, step=exc.step)
            rows = 0
        report.update(strategy=self.last_capture, snapshot_bytes=self._snapshot_bytes,
                      rows_projected=rows, host_transforms=rows * q.host_stages(),
                      elapsed_ms=1000 * (time.monotonic() - start))
        return report

    def _lookup_requests(self):
        """One lookup for each document on the way to the last scope."""
        return 1 + sum(scope is _FRAME for scope in self._scopes)

    def _query(self, request):
        return self._session.call("query", request=request)

    def _run(self, q, op, ms=0):
        result = self._resolve(q, op, ms)
        if not q.selected:
            return result
        if not q.host_stages():
            return result
        stages = ((q.value_callback,) if q.value_callback is not None else ()) + q.transforms
        return [project(value, stages, len(self._scopes), i) for i, value in enumerate(result)]

    def _resolve(self, q, op, ms):
        unique = op == "find"
        explain = op == "explain"
        step = len(self._scopes)
        snapshot = isinstance(self._session, Snapshot)
        self.last_capture = None
        self._snapshot_bytes = 0
        if not snapshot and q.fields and q.selection and not any(s.filters for s in self._scopes):
            columns = q.selection.get("fields", [])
            if len(q.fields) + max(1, len(columns)) <= 128:
                return self._project_filtered(q, columns, unique)
        if q.tree is None or q.value_callback is not None or any(s.filters for s in self._scopes) or (
            q.filters and (snapshot or q.selected or any(isinstance(fn, (Nested, ColumnFilter)) for fn, _ in q.filters))
        ) or (
            len(q.filters) > 1 and any(fields for _, fields in q.filters)
        ):
            self.last_capture = "full_snapshot"
            return self._local(q, unique, explain)

        if snapshot:
            self.last_capture = "projection" if q.selected else None
            outcome_data = self._session.replay(self.request(op, Query(q.tree, selection=q.selection)))["outcome"]
            if explain:
                return outcome_data
            if "ids" not in outcome_data:
                error = NoMatch if outcome_data["code"] == "NoMatch" else AmbiguousMatch
                raise error(outcome_data["step"].get("index", step))
            return outcome_data["values" if q.selection else "ids"]

        request = dict(version=1, scopes=[s.tree for s in self._scopes], predicate=q.tree, operation=op)
        if q.selection:
            self.last_capture = "projection"
            request.update(version=2, select=q.selection)
        elif q.filters:
            self.last_capture = "projection" if q.fields else "candidate_view"
            request.update(dict(reads=q.fields) if q.fields else dict(views=True))
            if unique:
                request["operation"] = "find_all"
        elif unique:
            request["wait_ms"] = ms

        result = self._query(request)
        if explain and "json" not in result:
            return result
        if q.selection:
            self._snapshot_bytes = result["snapshot_bytes"]
            return json.loads(result["json"])
        if not q.filters:
            return self._elements(q, result["items"], unique)

        data = json.loads(result["json"])
        targets = range(len(data)) if q.fields else data["targets"]
        nodes = () if q.fields else views(data["nodes"])
        hits = filter_batch(q, targets, nodes, step, unique, rows=data if q.fields else None)
        if explain:
            del result["json"]
            strategy = "projection" if q.fields else "candidate_view"
            result["steps"][-1].update(strategy=strategy, matches=len(hits),
                                       callbacks=[dict(strategy=strategy, calls=len(targets))])
            result["code"] = outcome(len(hits), True)
            return result
        if hits and result != self._query(request):
            raise StaleSnapshot(step)
        return self._elements(q, [result["items"][i] for i in hits], unique)

    def _project_filtered(self, q, columns, unique):
        # One atomic batch. Only declared input slots reach the predicate.
        outputs = [c["source"] for c in columns] if columns else [q.selection["source"]]
        fields = {f"p{i}": f for i, f in enumerate(q.fields)}
        fields.update({f"v{i}": f for i, f in enumerate(outputs)})
        rows = self._resolve(Query(q.tree).select(fields), "find_all", 0)
        inputs = [[r[f"p{i}"] for i in range(len(q.fields))] for r in rows]
        hits = filter_batch(q, range(len(rows)), (), len(self._scopes), unique, rows=inputs)
        if unique and not hits:
            raise NoMatch(len(self._scopes))
        if not columns:
            return [rows[i]["v0"] for i in hits]
        return [{c["key"]: rows[i][f"v{j}"] for j, c in enumerate(columns)} for i in hits]

    def _elements(self, q, ids, unique):
        if unique and not ids:
            raise NoMatch(len(self._scopes))
        resolve = (lambda: self.find(q)) if unique else None
        return [Element(self._session, key, resolve) for key in ids]

    def _local(self, q, unique, explain):
        snapshot = isinstance(self._session, Snapshot)
        if snapshot:
            for step, scope in enumerate(self._scopes):
                if scope in (_SHADOW, _FRAME):
                    raise UnsupportedCapability(step, reason="Snapshots do not record shadow roots or frames")
        capture, skip = entered(self._scopes)
        prefix, requests = [], self._lookup_requests()
        if explain and skip:
            # The browser resolves the entered prefix, so it also explains it.
            trace = self._query(dict(capture, operation="explain", predicate=dict(op="and", args=[])))
            if not trace["steps"] or trace["steps"][-1]["step"]["kind"] != "terminal":
                return trace
            prefix = trace["steps"][:-1]
            requests += trace["browser_requests"]
        before = None if snapshot else self._query(capture)
        records = self._session._records() if snapshot else json.loads(before["json"])
        nodes = views(records)
        raw = self._session.to_json() if snapshot else before["json"]
        self._snapshot_bytes = len(raw.encode())
        report = dict(version=1, backend="snapshot" if snapshot else "dom", capture="full_snapshot",
                      browser_requests=0 if snapshot else requests,
                      snapshot_bytes=self._snapshot_bytes, steps=prefix)
        root = -1
        for step, current in enumerate((*self._scopes[skip:], q), skip):
            last = step == len(self._scopes)
            scope = subtree(records, root)
            candidates = [i for i in scope if i != root and nodes[i]["visible"]]
            if root >= 0 and nodes[root]["tag"] == "tr":
                candidates = owned(nodes, candidates, root)
            hits = candidates
            if current.tree is not None:
                # Keep the Rust interpreter authoritative for mixed local and typed steps.
                subset = [records[i] for i in scope]
                if snapshot:
                    subset = [{k: v for k, v in r.items() if k != "identity"} for r in subset]
                subset[0] = dict(subset[0], parent=None)
                wire = Query(current.tree, selection=current.selection).to_json("find_all")
                answer = Snapshot(json.dumps(subset, ensure_ascii=False)).replay(wire)["outcome"]
                indices = {int(key): i for i, key in enumerate(answer["ids"])}
                hits = [i for i in candidates if i in indices]
            calls = []
            if current.filters:
                calls.append(dict(strategy="full_snapshot", calls=len(hits)))
                hits = filter_batch(current, hits, nodes, step, not explain and (unique or not last), root)
            if explain:
                label = dict(kind="terminal") if last else dict(kind="scope", index=step)
                report["steps"].append(dict(step=label, strategy="full_snapshot", candidates=len(candidates),
                                            matches=len(hits), callbacks=calls))
                if last or len(hits) != 1:
                    report["code"] = outcome(len(hits), last)
                    return report
            if not last or unique:
                if not hits:
                    raise NoMatch(step)
                if len(hits) > 1:
                    raise AmbiguousMatch(step)
            if not last:
                root = hits[0]
        if q.value_callback is not None:
            return [ElementView(nodes, i, root, {}, []) for i in hits]
        if q.selection:
            return [answer["values"][indices[i]] for i in hits]
        if snapshot:
            return [records[i]["identity"] for i in hits]
        if hits and before != self._query(capture):
            raise StaleSnapshot(step)
        return self._elements(q, [before["items"][i] for i in hits], unique)


def project(value, stages, step, index):
    def scalar(item):
        return item is None or type(item) in (str, bool) or (type(item) is int and abs(item) < 2**53)

    try:
        for fn in stages:
            value = fn(value)
            if not scalar(value) and not (
                type(value) is dict and value and all(type(k) is str and scalar(v) for k, v in value.items())
            ):
                raise TypeError("Expected a scalar or a nonempty record of scalars")
        return value
    except Exception as exc:
        raise ProjectionError(step, index) from exc


def subtree(records, root):
    if root < 0:
        return range(len(records))
    end = root + 1
    while end < len(records) and int(records[end]["parent"]) >= root:
        end += 1
    return range(root, end)


def owned(nodes, candidates, root):
    excluded = set()
    for i in range(root + 1, max(candidates, default=root) + 1):
        if nodes[i]["tag"] in ("table", "tr") or int(nodes[i]["parent"]) in excluded:
            excluded.add(i)
    return [i for i in candidates if i not in excluded]


def outcome(count, last):
    if count < 2:
        return "Matched" if count else "NoMatch"
    return "MultipleMatches" if last else "AmbiguousMatch"


class Chrome(Page):
    def __init__(self, headless=False):
        super().__init__(Session(headless))

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.close()

    def close(self):
        self._session.close()

    dispose = close


class Firefox(Chrome):
    def __init__(self, driver, headless=False):
        Page.__init__(self, Session(headless, driver))


class Browser:
    chrome = Chrome
    firefox = Firefox
