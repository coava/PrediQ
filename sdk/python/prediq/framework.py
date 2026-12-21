"""Shared evaluator transport for caller-owned browser sessions."""
import json
from pathlib import Path

from .browser import Page
from .native import ERRORS, NativeFailure, NoMatch, UnsupportedCapability, offline

def runtime_script(name):
    path = Path(__file__).with_name(name)
    if not path.exists():
        path = path.resolve().parents[3] / "browser-runtime" / name
    return path.read_text(encoding="utf-8")


SCRIPT = runtime_script("evaluate.js")


def execute(run, operation, request=None, **kwargs):
    if operation != "query":
        raise UnsupportedCapability()
    wire = offline("prepare", query=json.dumps(request, separators=(",", ":")))
    result = run(SCRIPT, wire)
    if "error" in result:
        raise ERRORS.get(result["error"], NativeFailure)(result.get("step", -1))
    return result


class FrameworkPage(Page):
    def frame(self):
        raise UnsupportedCapability(len(self._scopes), reason="Select the frame with the driver first")

    def _scoped_page(self, scopes):
        return FrameworkPage(self._session, scopes)

    def _elements(self, q, ids, unique):
        if unique and not ids:
            raise NoMatch(len(self._scopes))
        return list(ids)
