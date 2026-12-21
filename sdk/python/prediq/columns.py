"""Named columns for simple HTML tables, evaluated on a scoped snapshot."""
from dataclasses import dataclass
from decimal import Decimal
import re

from .native import InvalidQuery


@dataclass(frozen=True)
class _Condition:
    name: str
    expected: str | Decimal

    def matches(self, text):
        if isinstance(self.expected, str):
            return text == self.expected
        if not re.fullmatch(r"\$(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)(?:\.[0-9]{2})?", text):
            raise ValueError("Expected a US dollar amount")
        return Decimal(text[1:].replace(",", "")) > self.expected


@dataclass(frozen=True)
class _USD:
    name: str

    def gt(self, amount):
        if type(amount) not in (int, Decimal) or not Decimal(amount).is_finite():
            raise InvalidQuery(reason="Use an integer or finite Decimal dollar threshold")
        return _Condition(self.name, Decimal(amount))


@dataclass(frozen=True)
class column:
    name: str

    def __post_init__(self):
        if not isinstance(self.name, str) or not self.name.strip():
            raise InvalidQuery(reason="Expected a column header")

    def text(self, value):
        if not isinstance(value, str):
            raise InvalidQuery(reason="Expected column text")
        return _Condition(self.name, value)

    def currency(self):
        """Compare explicit US dollar amounts in dollars, never cents."""
        return _USD(self.name)


@dataclass(frozen=True)
class ColumnFilter:
    conditions: tuple

    def __post_init__(self):
        if not self.conditions or not all(isinstance(c, _Condition) for c in self.conditions):
            raise InvalidQuery(reason="Expected at least one column condition")

    def __call__(self, row):
        if row.tag != "tr" or not (parent := row.parent) or parent.tag != "tbody":
            return False
        table = parent.parent
        if not table or table.tag != "table":
            return False
        headers = [r for head in table.children if head.tag == "thead"
                   for r in head.children if r.tag == "tr"]
        if not headers:
            return False
        if len(headers) != 1:
            raise ValueError("Expected one header row")
        labels, cells = headers[0].cells, row.cells
        names = [c.text for c in labels]
        if any(c.name not in names for c in self.conditions):
            return False
        if len(labels) != len(cells) or any(c.tag != "th" for c in labels):
            raise ValueError("Expected a rectangular table with th headers")
        if any(c.attr(k) not in (None, "1") for c in labels + cells for k in ("colspan", "rowspan")):
            raise ValueError("Spanning table cells are unsupported")
        if any(names.count(c.name) != 1 for c in self.conditions):
            raise ValueError("Duplicate column header")
        return all(c.matches(cells[names.index(c.name)].text) for c in self.conditions)
