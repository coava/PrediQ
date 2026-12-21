import json
from pathlib import Path

from .native import SnapshotLimit, offline
from .views import ElementView, views


class PortableQuery(str):
    def __new__(cls, raw):
        return super().__new__(cls, offline("query", query=raw))

    @classmethod
    def from_json(cls, raw):
        return cls(raw)

    def to_json(self):
        return str(self)


class Snapshot:
    def __init__(self, data):
        self._json = offline("normalize", snapshot=data)

    @classmethod
    def from_json(cls, data):
        return cls(data)

    def fingerprint(self):
        from .query import any_el
        return self.replay(any_el().to_json("exists"))["snapshot_id"]

    def page(self):
        from .browser import Page
        return Page(self)

    def _records(self):
        records = json.loads(self._json)["nodes"]
        index = {r["id"]: str(i) for i, r in enumerate(records)}
        for record in records:
            record["identity"] = record["id"]
            record["id"] = index[record["id"]]
            record["parent"] = index.get(record["parent"])
        return records

    def root(self):
        return ElementView(views(self._records()), 0, 0, {}, [])

    def get(self, identity):
        return self._view(identity, False)

    def in_root(self, identity):
        return self._view(identity, True)

    def _view(self, identity, retain_root):
        nodes = views(self._records())
        for i, node in enumerate(nodes):
            if node["identity"] == identity:
                return ElementView(nodes, i, 0 if retain_root else i, {}, [])
        return None

    @classmethod
    def load(cls, path):
        with Path(path).open("rb") as stream:
            data = stream.read(33554433)
        if len(data) > 33554432:
            raise SnapshotLimit()
        return cls(data.decode())

    def to_json(self):
        return self._json

    def save(self, path):
        Path(path).write_bytes(self._json.encode())

    def replay(self, query):
        return offline("replay", snapshot=self._json, query=query)

    def check_answer(self, query, answer):
        if isinstance(answer, Path):
            answer = answer.read_text(encoding="utf-8")
        return offline("check", snapshot=self._json, query=query,
                       answer=json.loads(answer) if isinstance(answer, str) else answer)
