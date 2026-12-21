import json
from enum import StrEnum
from dataclasses import dataclass, replace
from pathlib import Path

from .native import InvalidQuery, ProtocolError, offline
from .snapshot import PortableQuery
from .columns import ColumnFilter


class Field(StrEnum):
    tag = "tag"
    text = "text"
    name = "name"
    value = "value"
    enabled = "enabled"
    visible = "visible"
    child_index = "child_index"
    type_index = "type_index"

    @staticmethod
    def attr(name):
        return attr(name)


@dataclass(frozen=True)
class Select:
    descriptor: dict

    @classmethod
    def record(cls, columns):
        pairs = columns.items() if isinstance(columns, dict) else columns
        return cls(dict(kind="record", fields=[dict(key=k, source=field(v)) for k, v in pairs]))

    @classmethod
    def scalar(cls, source):
        return cls(dict(kind="scalar", source=field(source)))

    def validate(self):
        Query(any_el().tree, selection=self.descriptor).to_json()

    def extract(self, view):
        if self.descriptor["kind"] == "scalar":
            return view.read(self.descriptor["source"])
        return {item["key"]: view.read(item["source"]) for item in self.descriptor["fields"]}


@dataclass(frozen=True)
class Nested:
    op: str
    relation: str
    queries: tuple


def attr(name):
    return {"field": "attr", "name": name}


def field(source):
    return {"field": source} if isinstance(source, str) else source


def eq(left, value):
    if value is None:
        return dict(op="eq", left=left, right={"type": "null"})
    kind = {bool: "boolean", str: "string", int: "integer"}.get(type(value))
    if not kind:
        raise InvalidQuery()
    return dict(op="eq", left=left, right=dict(type=kind, value=value))


@dataclass(frozen=True)
class Query:
    tree: dict
    filters: tuple = ()
    selection: dict | None = None
    value_callback: object = None
    transforms: tuple = ()

    @property
    def selected(self):
        return self.selection is not None or self.value_callback is not None

    def host_stages(self):
        return len(self.transforms) + int(self.value_callback is not None)

    def query(self):
        return Query(self.tree, self.filters)

    def output(self):
        return Select(self.selection) if self.selection else None

    def transform(self, value):
        for fn in self.transforms:
            value = fn(value)
        return value

    def on_view(self, view):
        if not self.selected:
            raise InvalidQuery()
        value = self.output().extract(view) if self.selection else self.value_callback(view)
        return self.transform(value)

    @classmethod
    def from_json(cls, raw):
        data = json.loads(PortableQuery(raw))
        if data["version"] != 1 or data["scopes"] or data["operation"] != "find":
            raise InvalidQuery()
        return cls(data["predicate"])

    def condition(self, expr):
        return self.and_(expr) if isinstance(expr, Query) else self.add(expr)

    def equal(self, source, value):
        return self.add(eq(field(source), value))

    def contains(self, source, value):
        return self.add(dict(op="contains", left=field(source), value=value))

    def starts_with(self, source, value):
        return self.add(dict(op="starts_with", left=field(source), value=value))

    def has_sibling(self, q):
        return self.any("siblings", q)

    def has_columns(self, *conditions):
        """Match a body row by its table's named columns."""
        return self.filter(ColumnFilter(conditions))

    def into_expr(self):
        return self.expression()

    def any(self, relation, q):
        return self._related("any", relation, q)

    def all(self, relation, q):
        return self._related("all", relation, q)

    def _related(self, op, relation, q):
        if q.filters:
            if q.selected:
                raise InvalidQuery()
            self.add(dict(op=op, relation=relation, predicate=q.tree))._validate_tree()
            return self._nested(Nested(op, relation, (q,)))
        return self.add(dict(op=op, relation=relation, predicate=q.expression()))

    def _validate_tree(self):
        Query(self.tree).to_json()

    def _nested(self, rule):
        if self.selected:
            raise InvalidQuery()
        return replace(self, filters=(*self.filters, (rule, ())))

    @property
    def fields(self):
        return self.filters[0][1] if len(self.filters) == 1 else ()

    def expression(self):
        if self.filters or self.selected:
            raise InvalidQuery()
        return self.tree

    def add(self, expr):
        if self.selected:
            raise InvalidQuery()
        tree = self.tree
        args = tree["args"] if tree["op"] == "and" else [tree]
        return replace(self, tree=dict(op="and", args=[*args, expr]))

    def and_(self, q):
        if q.selected:
            raise InvalidQuery()
        return replace(self.add(q.tree), filters=self.filters + q.filters)

    def attr(self, name, value=None):
        return self.attribute(name) if value is None else self.add(eq(attr(name), value))

    def attribute(self, name):
        return Attribute(self, attr(name))

    def has_class(self, token):
        return self.add(dict(op="has_class", value=token))

    def filter(self, fn):
        return self._filter(fn, ())

    def _filter(self, fn, fields):
        if self.selected or not callable(fn):
            raise InvalidQuery()
        return replace(self, filters=(*self.filters, (fn, fields)))

    def reads(self, *sources):
        if len(sources) == 1 and isinstance(sources[0], (list, tuple)):
            sources = sources[0]
        fields = tuple(map(field, sources))
        # Use the runtime's exact key and attribute validation even for local scopes.
        wire = dict(version=1, operation="find_all", predicate=self.tree, scopes=[], reads=fields)
        try:
            offline("prepare", query=json.dumps(wire))
        except (ProtocolError, InvalidQuery, TypeError) as exc:
            raise InvalidQuery(reason="Declare distinct supported fields and lowercase attribute names") from exc
        return Reads(self, fields)

    def select(self, source=None, /, **columns):
        if self.selected:
            raise InvalidQuery()
        if isinstance(source, dict) and not (set(source) == {"field", "name"} and source["field"] == "attr"):
            if columns:
                raise InvalidQuery()
            columns, source = source, None
        if (source is None) == (not columns):
            raise InvalidQuery()
        output = source if isinstance(source, Select) else (
            Select.record(columns) if columns else Select.scalar(source))
        output.validate()
        return replace(self, selection=output.descriptor)

    def select_callback(self, fn):
        if self.selected or not callable(fn):
            raise InvalidQuery()
        return replace(self, value_callback=fn)

    def then(self, fn):
        if not self.selected or not callable(fn):
            raise InvalidQuery()
        return replace(self, transforms=(*self.transforms, fn))

    def to_json(self, operation="find", scopes=()):
        if self.filters or self.value_callback is not None or self.transforms:
            raise InvalidQuery()
        wire = dict(version=1, operation=operation, scopes=[s.expression() for s in scopes],
                    predicate=self.tree)
        if self.selection:
            wire.update(version=2, select=self.selection)
        return PortableQuery(json.dumps(wire))


@dataclass(frozen=True)
class Reads:
    query: Query
    fields: tuple

    def filter(self, fn):
        return self.query._filter(fn, self.fields)


@dataclass(frozen=True)
class Attribute:
    query: Query
    field: dict

    def equal(self, value):
        return self.query.add(eq(self.field, value))

    def starts_with(self, value):
        return self.query.add(dict(op="starts_with", left=self.field, value=value))

    def contains(self, value):
        return self.query.add(dict(op="contains", left=self.field, value=value))

    def exists(self):
        return self.query.add(dict(op="not", arg=dict(op="eq", left=self.field, right={"type": "null"})))

    def in_(self, *values):
        if len(values) == 1 and not isinstance(values[0], str):
            values = values[0]
        return self.query.add(dict(op="or", args=[eq(self.field, v) for v in values]))


def relation(name):
    return lambda self, q: self.any(name, q)


def comparison(op, key, *name):
    left = attr(*name) if name else field(key)
    return lambda self, v: self.add(eq(left, v) if op == "eq" else dict(op=op, left=left, value=v))


def flag(key):
    return lambda self: self.add(eq(field(key), True))


schema = Path(__file__).with_name("query-v1.schema.json")
if not schema.exists():
    schema = schema.resolve().parents[3] / "protocol" / schema.name
protocol = json.loads(schema.read_bytes())
Relation = StrEnum("Relation", {key: key for key in protocol["$defs"]["relation"]["enum"]})
builders = protocol["x-builders"]
for name, rel in builders["relationships"].items():
    setattr(Query, name, relation(rel))
for name, config in builders["strings"].items():
    setattr(Query, name, comparison(*config))
for name, key in builders["positions"].items():
    setattr(Query, name, comparison("eq", key))
for name, key in builders["flags"].items():
    setattr(Query, name, flag(key))


def all_of(*queries):
    result = Query(dict(op="and", args=[]))
    for q in unpack(queries):
        result = result.and_(q)
    return result


def unpack(queries):
    if len(queries) == 1 and not isinstance(queries[0], Query):
        return tuple(queries[0])
    return queries


def any_of(*queries):
    queries = unpack(queries)
    if any(q.filters for q in queries):
        for q in queries:
            if q.selected:
                raise InvalidQuery()
            q._validate_tree()
        return any_el()._nested(Nested("or", "", queries))
    return Query(dict(op="or", args=[q.expression() for q in queries]))


def not_(q):
    if q.filters and not q.selected:
        q._validate_tree()
        return any_el()._nested(Nested("not", "", (q,)))
    return Query(dict(op="not", arg=q.expression()))


def any_el():
    return all_of()


def el(tag):
    return Query(eq(field("tag"), tag.lower()))


def text(value):
    return any_el().text(value)


def input():
    return el("input")


def role(name):
    return any_el().attr("role", name)


def row():
    return any_of(el("tr"), role("row"))


def cell():
    return any_of(el("td"), el("th"), role("cell"))


def dialog(name):
    return any_of(el("dialog"), role("dialog")).add(eq(field("name"), name))


def checkbox(name):
    return any_of(input().attr("type", "checkbox"), role("checkbox")).add(eq(field("name"), name))


def any_button():
    return any_of(el("button"), input().attr("type").in_("button", "submit", "reset"), role("button"))


def button(name):
    return any_button().add(eq(field("name"), name))


def any_link():
    return any_of(el("a").attr("href").exists(), role("link"))


def link(name):
    return any_link().add(eq(field("name"), name))
