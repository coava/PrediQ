# Query builders and callbacks

[PrediQ](../README.md) · [Quick starts](../README.md#use-prediq-in-your-own-project)

### Write queries your way

On the [customer page](../conformance/customers.html), both customers have an Edit button. Here are three ways to find the enabled one in a specific customer's row.

```python
from prediq import button, cell, row

def customer_by_email(email):
    return row().has_cell(cell().text(email))

customer = page.within(customer_by_email("alex@example.test"))

# Typed builder
edit = customer.find(button("Edit").enabled())

# Lambda over a read-only element
edit = customer.find(lambda e: e.tag == "button" and e.text == "Edit" and e.is_enabled)

# Reusable function combined with a builder
def available(e):
    return e.is_enabled

edit = customer.find(button("Edit").filter(available))
```

The builder matches the button's name. The lambda checks its rendered text. They agree on this page, but an icon button with an accessible label can have a name and no text.

| To… | Use |
| --- | --- |
| Match an attribute | `el("input").attr("type", "email")` |
| Match a class token | `el("div").has_class("active")` |
| Match a row by a cell | `row().has_cell(cell().text("Alex Smith"))` |
| Compare a dollar amount by header | `row().has_columns(column("Amount").currency().gt(200))` |
| Search inside an open shadow root | `page.within(el("my-orders")).shadow()` |
| Search inside an iframe (Chrome and Edge) | `page.within(el("iframe").attr("name", "payment")).frame()` |
| Return text in document order | `page.find_all(cell().select("text"))` |

[Shadow roots and frames](browser-automation.md#shadow-roots-and-frames) lists what each session supports.

## Named columns and US dollar amounts

```python
from prediq import button, column, row

order = row().has_columns(
    column("Customer").text("Alex Smith"),
    column("Amount").currency().gt(200),
)
refund = page.within(order).find(button("Refund"))
```

**The same query finds the $250 order after the columns move.** If both amounts exceed $200, `within` raises `AmbiguousMatch` before searching for a button.

This Python helper uses a full snapshot. It matches exact header text in a single `thead` row of `th` cells over a rectangular `tbody`. Missing headers yield no match. Duplicate requested headers, unsupported spans and invalid prices in evaluated cells raise `PredicateError`. Use US dollar strings such as `$250` or `$1,250.50` and an integer or `Decimal` threshold in dollars. For multiple currencies, use a policy like the one below.

## Filtering with Python libraries

The callback can also call a third-party library. For example, with RapidFuzz installed, `cell().reads("text").filter(lambda f: fuzz.ratio(f["text"], "Alex Smith") >= 90)` uses `from rapidfuzz import fuzz` to match spelling variations. Apply a unique identifier before acting on a fuzzy match.

## 📦 Extract values with Select

Attach a projection before calling `Find` or `FindAll`. The browser reads all requested fields in one synchronous batch for a typed query. A final predicate with declared reads can share the batch. Each callback still sees only its declared fields. Ordered results preserve nulls, empty strings and duplicates.

```rust
use prediq::{Field, Select, attr, el};

let rows = page.find_all(el("tr").select(Select::record([
    ("name", Field::Text {}),
    ("id", attr("data-id")),
])))?;
let cities = page.find_all(el("input").select(Field::Value {}))?;
```

Rust returns `serde_json::Value` for each projected scalar or record. Use `.then(...)` for a local value transform and `.select_callback(...)` for a function over a captured view. The same syntax works on a Rust snapshot page and in the browser.

```csharp
var rows = page.FindAll(Query.For(e => e.Tag == "tr")
    .Select(e => new { Name = e.Text, Id = e.Attr("data-id") }));
var cities = page.FindAll(Query.For(e => e.Tag == "input")
    .Select(e => e.Value).Then(value => value?.Trim()));
```

C# lowers direct field reads and simple record constructors or initializers. Unsupported expressions and explicit `SelectCallback` use a bounded immutable snapshot. `Find` checks uniqueness before running the output callback. The [query-v2 schema](../protocol/query-v2.schema.json) describes typed outputs. Rust `Selected::to_json` rejects local callbacks. Use `browser.explain_selection(&selection)` or C# `page.ExplainJson(selection)` for a redacted summary. Run `make test-browser` to check both SDKs.

### Optional callback inputs

```rust
let city = el("input").reads([Field::Value {}])
    .filter(|f| matches!(&f["value"], Literal::String(s) if s == "Salem"));
```

```csharp
var city = Query.For(e => e.Tag == "input")
    .Reads(Field.Value).Filter(f => f["value"] is "Salem");
```

Omit the declaration to use ordinary element predicates. Empty declarations, duplicate keys and invalid HTML attribute names fail with `InvalidQuery`. An undeclared lookup fails with `PredicateError`. A declared missing field returns null. A single final projected filter with typed scopes transfers only declared values and identities. More complex callback queries can capture the document and enforce declared access locally. Inspect `last_capture()` in Rust or `LastCapture` in C#. Run `dotnet run --project examples/csharp -- --headless --check-reads --check-replay` for both checks.
