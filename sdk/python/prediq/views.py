from collections.abc import Mapping
from dataclasses import dataclass, replace
from types import MappingProxyType

from .native import AmbiguousMatch, PredicateError


class Relations(tuple):
    def any(self, predicate):
        return any(predicate(e) for e in self)

    def all(self, predicate):
        return all(predicate(e) for e in self)


@dataclass(frozen=True, slots=True)
class Projection(Mapping):
    _data: Mapping
    _errors: list

    def __getitem__(self, key):
        if key not in self._data:
            self._errors.append(KeyError(key))
            raise self._errors[-1]
        return self._data[key]

    def __iter__(self):
        return iter(self._data)

    def __len__(self):
        return len(self._data)


@dataclass(frozen=True, slots=True)
class ElementView:
    _nodes: tuple
    _index: int
    _root: int
    _guard: dict
    _errors: list

    @property
    def _node(self):
        return self._nodes[self._index]

    identity = property(lambda self: self._node.get("identity", self._node["id"]))
    tag = property(lambda self: self._node["tag"])
    text = property(lambda self: self._node["text"])
    value = property(lambda self: self._node["value"])
    attributes = property(lambda self: self._node["attributes"])
    is_enabled = property(lambda self: self._node["enabled"])
    is_visible = property(lambda self: self._node["visible"])
    bounds = property(lambda self: self._node["bounds"])
    name = property(lambda self: self.attributes.get("aria-label", self.text))

    def attr(self, name):
        return self.attributes.get(name)

    def has_class(self, token):
        return token in self.attributes.get("class", "").split()

    @property
    def parent(self):
        index = self._node.get("parent")
        if index is not None and self._index != self._root:
            return replace(self, _index=int(index))

    @property
    def children(self):
        indices = self._node["children"]
        if self._index in self._guard and indices != (self._guard[self._index],):
            self._errors.append(ValueError("Outside candidate view"))
            raise self._errors[-1]
        return Relations(replace(self, _index=i) for i in indices)

    @property
    def ancestors(self):
        result = []
        node = self.parent
        while node:
            result.append(node)
            node = node.parent
        return Relations(result)

    @property
    def descendants(self):
        stack = list(reversed(self.children))
        result = []
        while stack:
            node = stack.pop()
            result.append(node)
            stack.extend(reversed(node.children))
        return Relations(result)

    @property
    def cells(self):
        return Relations(e for e in self.children if self.tag == "tr" and e.tag in ("td", "th"))

    @property
    def row(self):
        return next((e for e in self.ancestors if e.tag == "tr"), None)

    @property
    def siblings(self):
        return Relations(e for e in self.parent.children if e._index != self._index) if self.parent else Relations()

    @property
    def previous_siblings(self):
        return Relations(e for e in reversed(self.siblings) if e._index < self._index)

    @property
    def next_siblings(self):
        return Relations(e for e in self.siblings if e._index > self._index)

    @property
    def child_index(self):
        return len(self.previous_siblings) + 1 if self.parent else None

    @property
    def type_index(self):
        return 1 + sum(e.tag == self.tag for e in self.previous_siblings) if self.parent else None

    def read(self, field):
        key = field["field"]
        if key == "attr":
            return self.attr(field["name"])
        return getattr(self, "is_" + key if key in ("visible", "enabled") else key)


def views(records):
    nodes = [dict(r, children=[]) for r in records]
    for i, node in enumerate(nodes):
        if node.get("parent") is not None:
            nodes[int(node["parent"])]["children"].append(i)
    for node in nodes:
        node["children"] = tuple(node["children"])
        node["attributes"] = MappingProxyType(node.get("attributes", {}))
        node["bounds"] = tuple(node["bounds"]) if node.get("bounds") else None
    return tuple(map(MappingProxyType, nodes))


def related(view, name):
    if name in ("row", "parent"):
        item = getattr(view, name)
        return () if item is None else (item,)
    if name == "first_after":
        previous = []
        for item in view.previous_siblings:
            previous.append(item)
            if item.tag == view.tag:
                break
        return previous
    return getattr(view, name)


def matches(view, expr):
    """Evaluate typed subexpressions around a nested host predicate, including hidden relatives."""
    op = expr["op"]
    if op in ("and", "or"):
        return (all if op == "and" else any)(matches(view, child) for child in expr["args"])
    if op == "not":
        return not matches(view, expr["arg"])
    if op in ("any", "all"):
        return (any if op == "any" else all)(
            matches(item, expr["predicate"]) for item in related(view, expr["relation"]))
    if op == "has_class":
        return view.has_class(expr["value"])
    value = view.read(expr["left"])
    if op == "eq":
        right = expr["right"].get("value")
        return type(value) is type(right) and value == right
    if not isinstance(value, str):
        return False
    return value.startswith(expr["value"]) if op == "starts_with" else expr["value"] in value


def nested(rule, view, step):
    def test(q, item):
        return matches(item, q.tree) and (not q.filters or bool(
            filter_batch(q, [item._index], item._nodes, step, False, item._root)))

    if rule.op == "or":
        return any(test(q, view) for q in rule.queries)
    if rule.op == "not":
        return not test(rule.queries[0], view)
    return (any if rule.op == "any" else all)(
        test(rule.queries[0], item) for item in related(view, rule.relation))


def filter_batch(query, indices, nodes, step, unique, root=-1, rows=None):
    from .query import Nested
    from .columns import ColumnFilter
    hits = []
    for i in indices:
        errors = []
        guard = {}
        view = ElementView(nodes, i, root, guard, errors)
        if query.tree is not None and rows is None:
            child = view
            for ancestor in view.ancestors:
                guard[ancestor._index] = child._index
                child = ancestor
        try:
            for callback, fields in query.filters:
                arg = view
                if fields:
                    keys = [f.get("name", f["field"]) for f in fields]
                    full = replace(view, _guard={})
                    values = rows[i] if rows is not None else [full.read(f) for f in fields]
                    arg = Projection(MappingProxyType(dict(zip(keys, values, strict=True))), errors)
                if isinstance(callback, Nested):
                    match = nested(callback, replace(view, _guard={}), step)
                elif isinstance(callback, ColumnFilter):
                    match = callback(replace(view, _guard={}))
                else:
                    match = callback(arg)
                if errors:
                    raise errors[0]
                if type(match) is not bool:
                    raise TypeError("Expected a Boolean predicate result")
                if not match:
                    break
        except PredicateError:
            raise
        except Exception as exc:
            reason = f"Undeclared field {errors[0]}" if errors and isinstance(errors[0], KeyError) else None
            raise PredicateError(step, i, reason) from exc
        if match:
            hits.append(i)
            if unique and len(hits) > 1:
                raise AmbiguousMatch(step)
    return hits
