"""Typed query subset for the Selenium comparison. Uses the shared DOM evaluator."""
import json
import os
import ctypes
import sys
from functools import lru_cache
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = json.loads((ROOT / "protocol/query-v1.schema.json").read_text())
SCRIPT = (ROOT / "browser-runtime/evaluate.js").read_text()
BUILDERS = SCHEMA["x-builders"]


def eq(field, value):
    kind = "integer" if isinstance(value, int) else "string"
    return {"op":"eq","left":field,"right":{"type":kind,"value":value}}


@dataclass(frozen=True)
class Query:
    tree: dict

    def add(self, expr):
        args = self.tree["args"] if self.tree["op"] == "and" else [self.tree]
        return Query({"op":"and","args":[*args,expr]})

    def and_(self, query):
        return self.add(query.tree)

    def attr(self, name, value=None):
        field = {"field":"attr","name":name}
        return Attribute(self, field) if value is None else self.add(eq(field,value))

    def filter(self, callback, *, reads):
        if not reads or any(not name for name in reads) or len(set(reads)) != len(reads):
            raise ValueError("InvalidQuery: reads requires distinct attribute names")
        return Hybrid(self, tuple(reads), callback)


@dataclass(frozen=True)
class Hybrid:
    query: Query
    fields: tuple
    callback: object


@dataclass(frozen=True)
class Attribute:
    base: Query
    field: dict

    def starts_with(self, value):
        return self.base.add(dict(op="starts_with",left=self.field,value=value))

    def contains(self, value):
        return self.base.add(dict(op="contains",left=self.field,value=value))

    def exists(self):
        return self.base.add(dict(op="not",arg=dict(op="eq",left=self.field,right={"type":"null"})))

    def in_(self, *values):
        return self.base.add(dict(op="or",args=[eq(self.field,v) for v in values]))


def any_el():
    return Query(dict(op="and",args=[]))


def el(tag):
    return Query(eq({"field":"tag"},tag))


def any_of(*queries):
    return Query(dict(op="or",args=[q.tree for q in queries]))


def not_(query):
    return Query(dict(op="not",arg=query.tree))


def relation(name):
    return lambda self,q: self.add(dict(op="any",relation=name,predicate=q.tree))


def comparison(op, field, *attr):
    left = {"field":field}
    if attr:
        left["name"] = attr[0]
    return lambda self,v: self.add(eq(left,v) if op=="eq" else dict(op=op,left=left,value=v))


for name, rel in BUILDERS["relationships"].items():
    setattr(Query,name,relation(rel))
for name, config in BUILDERS["strings"].items():
    setattr(Query,name,comparison(*config))
for name, field in BUILDERS["positions"].items():
    setattr(Query,name,comparison("eq",field))


@lru_cache(maxsize=1)
def native():
    name = {"win32":"prediq_native.dll","darwin":"libprediq_native.dylib"}.get(sys.platform,"libprediq_native.so")
    target = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    build = os.environ.get("PREDIQ_BENCH_BUILD", "release")
    lib = ctypes.CDLL(str(target / build / name))
    lib.prediq_offline_v1.argtypes = [ctypes.c_char_p]
    lib.prediq_offline_v1.restype = ctypes.c_void_p
    lib.prediq_free_v1.argtypes = [ctypes.c_void_p]
    lib.prediq_free_v1.restype = None
    return lib


def prepare(query):
    lib = native()
    ptr = lib.prediq_offline_v1(json.dumps(dict(op="prepare",query=json.dumps(query))).encode())
    try:
        response = json.loads(ctypes.string_at(ptr))
    finally:
        lib.prediq_free_v1(ptr)
    if "error" in response:
        raise ValueError(response)
    return response["data"]


class Page:
    def __init__(self, driver):
        self.driver = driver

    def _run(self, query, operation):
        tree = query.query.tree if isinstance(query, Hybrid) else query.tree
        data = dict(version=1,operation=operation,scopes=[],predicate=tree)
        if isinstance(query, Hybrid) and operation == "find_all":
            data["reads"] = [dict(field="attr",name=k) for k in query.fields]
        result = self.driver.execute_script(SCRIPT,prepare(data))
        if "error" in result:
            raise RuntimeError(result["error"])
        return result

    def explain(self, query):
        return self._run(query,"explain")

    def find_all(self, query):
        capture = self._run(query,"find_all")
        self.snapshot_bytes = len(capture.get("json","").encode())
        if not isinstance(query, Hybrid):
            return capture["items"]
        hits = []
        for element, row in zip(capture["items"],json.loads(capture["json"]),strict=True):
            fields = dict(zip(query.fields,row,strict=True))
            try:
                include = query.callback(fields)
            except KeyError as e:
                raise ValueError(f"PredicateError: undeclared field {e}") from e
            if type(include) is not bool:
                raise ValueError("PredicateError: expected bool")
            if include:
                hits.append(element)
        if hits and self._run(query,"find_all") != capture:
            raise RuntimeError("StaleSnapshot")
        return hits
