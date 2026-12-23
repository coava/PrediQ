# PrediQ

**Query the DOM and UI elements through relationships, typed builders, lambdas and your own business rules.**

**PrediQ** = **Predi**cate + **Q**uery. Describe what you want. Let PrediQ find it. The **Q** also nods to the Latin verb *quaerō*, meaning "I seek."

PrediQ is a standalone UI query engine for **Rust, Python and C#**. You can also use it in existing Selenium and Playwright sessions with Python or C#, and on Windows desktop apps through Windows UI Automation (macOS planned).

Navigate parents, children, ancestors, descendants, siblings, rows and cells, and combine typed queries with lambdas, reusable functions and third-party libraries.

> **Think LINQ for UI automation.** Query live browsers and desktop applications using familiar predicates and relationships. Unlike LINQ to XML, PrediQ can return native UI elements you can interact with directly, such as Selenium's `IWebElement`, Playwright's `ILocator` or Windows' `AutomationElement`.

PrediQ handles element discovery, filtering, scope resolution and ambiguity detection. Inspect query execution with `explain()` and verify portable queries against saved DOM snapshots without opening a browser.

[![Try the interactive demos on coava.github.io/PrediQ](docs/images/demos.svg)](https://coava.github.io/PrediQ/)

[Why PrediQ](#why-prediq-the-two-alex-smiths) · [Quick starts](#use-prediq-in-your-own-project) · [Selenium and Playwright](#already-using-selenium-or-playwright) · [Guides](#guides) · [Roadmap](#roadmap) · [Offline reference (PDF)](output/pdf/PrediQ-AI-Reference.pdf?raw=true) · [Claude Code and Codex skills](docs/skills.md)

<a id="why-prediq-the-two-alex-smiths"></a>

## 💡 Why PrediQ

### 1️⃣ Two Alex Smiths — which Refund?

Both rows belong to Alex Smith and both have a Refund button. Only the order above $200 qualifies.

![Two Alex Smith orders for $40 and $250, each with a Refund button. The $250 order is highlighted.](docs/images/alex-amount-orders.png)

PrediQ names the columns, so the query survives a column reorder. `within` requires exactly one qualifying row before `find` looks for its button.

```python
from prediq import button, column, row

candidates = row().has_columns(
    column("Customer").text("Alex Smith"),
    column("Amount").currency().gt(200),
)
order = candidates.any("descendants", button("Refund"))
refund = page.within(order).find(button("Refund"))
```

Try one change at a time and restore it before the next. Raise $40 to $300 and both orders qualify, so the lookup raises `AmbiguousMatch` at the `within` step instead of picking one. Lower $250 to $150 and it raises `NoMatch` there. In both cases the button search never runs. The Refund condition matters when [only one row still has the button](docs/locator-comparison.md#what-if-only-one-refund-button-remains).

The column helper is Python-only in 0.3.0. It reads US dollar text such as `$1,250.50`. A differently formatted price in a cell it evaluates raises `PredicateError`. [Column helper limits](docs/query-reference.md#named-columns-and-us-dollar-amounts)

[![Try the interactive demo: Two Alex Smiths](docs/images/demo-two-orders.svg)](https://coava.github.io/PrediQ/#two-orders)<br>
[Full explanation: XPath, Playwright and PrediQ →](https://coava.github.io/PrediQ/two-alex-smiths.html)

Prefer lambdas or a plain Python function? See [three more versions of this query](docs/locator-comparison.md#prefer-a-lambda).

<a id="approval-policy"></a>

### 2️⃣ Three Alex Smiths — call your own approval policy

All three orders have a Refund button. An order needs approval if it is pending and exceeds the customer's membership limit after conversion to US dollars.

![Three Alex Smith orders with identical Refund buttons: Gold 250 USD pending, Silver 400 EUR pending and highlighted, Platinum 80,000 JPY archived.](docs/images/alex-approval-orders.png)

Suppose your application already has this function.

```python
from decimal import Decimal

rates = {"USD": Decimal("1"), "EUR": Decimal("1.10"), "JPY": Decimal("0.007")}
limits = {"Gold": 300, "Silver": 400, "Platinum": 500}

def requires_approval(amount, currency, tier):
    return Decimal(amount) * rates[currency] > limits[tier]
```

XPath cannot call it, and Playwright has to apply it outside its locator. PrediQ calls it inside the query. Declare the fields the function needs and pass them to a lambda.

```python
from prediq import attr, button, cell, row

pending = (
    row().has_cell(cell().text("Alex Smith"))
    .attr("data-status", "pending")
    .any("descendants", button("Refund"))
)
fields = attr("data-amount"), attr("data-currency"), attr("data-tier")
eligible = pending.reads(*fields).filter(
    lambda f: requires_approval(f["data-amount"], f["data-currency"], f["data-tier"])
)
refund = page.within(eligible).find(button("Refund"))
```

Silver qualifies: €400 is $440, above its $400 limit. Try one change at a time and restore it before the next. Raise Gold to $301 and PrediQ raises `AmbiguousMatch`. Lower Silver to €350 ($385) and it raises `NoMatch`.

[![Try the interactive demo: Three Alex Smiths](docs/images/demo-approval.svg)](https://coava.github.io/PrediQ/#approval)<br>
[Full explanation: XPath, Playwright and PrediQ →](https://coava.github.io/PrediQ/three-alex-smiths.html)

### Look inside web components and iframes

Many sites build tables as web components and load payment forms in iframes. Find the one you want with `within`, then step inside.

```python
from prediq import button, cell, el, row

orders = page.within(el("my-orders")).shadow()
customer = row().has_cell(cell().text("alex@example.test"))
orders.within(customer).find(button("Edit")).click()

payment = page.within(el("iframe").attr("name", "payment")).frame()
payment.find(button("Pay"), timeout=5).click()
```

`.shadow()` works on open shadow roots in every browser session, including Selenium and Playwright. `.frame()` works in PrediQ's own Chrome and Edge sessions. In Selenium and Playwright, choose the frame with their own tools first. [How it works and limits](docs/browser-automation.md#shadow-roots-and-frames)

### Write queries your way

On the [customer page](conformance/customers.html), both customers have an Edit button. Here are three ways to find the enabled one in a specific customer's row.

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

### How this compares with the usual tools

**YES** means the operation shown provides the check directly. **NO** means you need a different expression, an extra check or a helper.

| Does the lookup… | Selenium + XPath | Playwright | PrediQ |
| --- | --- | --- | --- |
| Find a button by its row's contents? | **YES** — XPath predicate | **YES** — `filter(has=…)` | **YES** — `within` |
| Require exactly one eligible row before the final button lookup? | **NO** — check the row count separately | **NO** — assert the row count separately | **YES** — `within` checks the full row rule |
| Reject two matching buttons before a single click? | **NO** — `find_element` takes the first | **YES** — `click()` requires one target | **YES** — `find` requires one target |
| Identify the ambiguous row step automatically? | **NO** — count the rows separately | **NO** — assert the row count separately | **YES** — `AmbiguousMatch` identifies the step |
| Compare a numeric amount with a fixed limit? | **YES** — `number(@data-amount) > 200` | **YES** — use an XPath locator | **YES** — `column("Amount").currency().gt(200)` for US dollar text |
| Call an existing Python approval policy inside the locator? | **NO** — extract the fields first | **NO** — apply the policy outside the locator | **YES** — pass it to `filter` |
| Use a third-party Python scorer inside the locator? | **NO** — XPath cannot call RapidFuzz | **NO** — page evaluation runs JavaScript | **YES** — call it from the predicate |
| Automatically require one eligible row after Python filtering? | **NO** — check the filtered list | **NO** — check the filtered list | **YES** — `within(eligible)` checks the result |

For the same row guarantee in Selenium, check the size of `find_elements` before searching inside the row. In Playwright, use `expect(rows).to_have_count(1)` before the action. PrediQ makes that check part of every explicit scope.

<a id="use-prediq-in-your-own-project"></a>

## 🚀 Quick starts

**0.3.0 developer preview · Windows x64**

| Environment | Python 3.12+ | Rust | C# (.NET 11) |
|---|---|---|---|
| Standalone Chrome and Edge | Element | Element | CdpElement |
| Standalone Firefox with geckodriver | Element | Element | — |
| Existing Selenium session | WebElement | — | IWebElement |
| Existing Playwright session | Locator or ElementHandle | — | ILocator or IElementHandle |
| Windows UI Automation | COM IUIAutomationElement | IUIAutomationElement | AutomationElement |

A dash means this preview ships no adapter for that combination. A lookup covers the current document and does not enter shadow roots or frames unless you ask it to. [Shadow roots and frames](docs/browser-automation.md#shadow-roots-and-frames) · [Browser limits](docs/browser-automation.md#browser-scope-and-limits) · [Native return types and setup](docs/native-interop.md) · [Windows validation](docs/windows-validation.md)

From the checkout on Windows x64, use Chrome and stable Rust with edition 2024 support. Each demo opens the [customer page](conformance/customers.html), edits the second Alex Smith and verifies that the first customer's city stayed unchanged.

**Building your own app?** Follow the [standalone setup](docs/getting-started.md#create-a-standalone-project) for local packages, dependencies and complete programs. The snippets below show the lookup in each language.

### Python quick start

[Download the Windows x64 wheel](packages/python/0.3.0/prediq-0.3.0-py3-none-win_amd64.whl?raw=true) · [Installation guide](docs/getting-started.md#python-quick-start) · [Optional adapters and SHA-256](packages/python/0.3.0/README.md)

From the download folder, run `python -m pip install ./prediq-0.3.0-py3-none-win_amd64.whl`. The wheel includes the native engine. To build from source and run the [Python demo](examples/python/customer.py), use `make python HEADLESS=1`.

```python
customer = row().has_cell(cell().text("alex@example.test"))
page.within(customer).find(button("Edit"), timeout=3).click()
```

### Rust quick start

[Add the Cargo dependencies](docs/getting-started.md#rust-quick-start). Run `cargo run --locked --example browser -- --headless` for the [Rust demo](examples/browser.rs).

```rust
let customer = row().has_cell(cell().text("alex@example.test"));
page.within(customer).find(button("Edit"))?.click()?;
```

### C# quick start

[Download the C# packages for Windows x64](packages/nuget/0.3.0/PrediQ-0.3.0-win-x64.zip?raw=true) · [Installation guide](docs/getting-started.md#c-quick-start) · [Package details](sdk/csharp/README.md) · [Checks and SHA-256](packages/nuget/0.3.0/README.md)

The ZIP contains `PrediQ`, `PrediQ.Cdp`, `PrediQ.Selenium`, `PrediQ.Playwright` and `PrediQ.Windows`. Extract it and install the adapter you need with .NET 11. No Rust build or NuGet.org account is required.

From source, run `dotnet run --project examples/csharp -- --headless` for the [C# demo](examples/csharp/Program.cs).

```csharp
var customer = Row().HasCell(Cell().Text("alex@example.test"));
page.Within(customer).Find(Button("Edit"), TimeSpan.FromSeconds(3)).Click();
```

All three demos should print `Verified: alex@example.test | Salem | Portland | 1 | 1`.

<a id="already-using-selenium-or-playwright"></a>

## 🔌 Already using Selenium or Playwright?

Keep your session, waits and actions. PrediQ finds the element and returns one your framework already understands. Both adapters are included in the 0.3.0 developer preview.

Here are the three Alex Smiths again, using `pending` and `eligible` from the [approval example](#approval-policy). `driver` and `pw` are your existing Selenium driver and synchronous Playwright page.

**Selenium** returns a `WebElement`.

```python
from prediq import button
from prediq.selenium import prediq

refund = prediq(driver).within(eligible).find(button("Refund"))
refund.click()
```

**Playwright with your Python policy** returns an `ElementHandle` pinned to the button it found. If the page replaces that button, run the lookup again.

```python
from prediq.playwright import prediq

refund = prediq(pw).within(eligible).find(button("Refund"))
try:
    refund.click()
finally:
    refund.dispose()
```

**Playwright without a callback** can return a live `Locator`. Playwright repeats the whole query for each action or assertion and raises an error if any step is ambiguous. Call `register(api)` from `prediq.playwright` once on your Playwright instance before creating pages.

```python
silver = pending.attr("data-tier", "Silver")
refund = prediq(pw).within(silver).locator(button("Refund"))
refund.click()
```

This version selects the Silver order by its tier. It does not run the approval policy, because Python callbacks cannot run inside a live locator.

See the [complete example](examples/python/interop.py) and the [native elements guide](docs/native-interop.md) for setup, async Playwright and C#.

<a id="guides"></a>
<a id="benchmarks"></a>

## 📖 Guides

| Task | Guide |
| --- | --- |
| Run your first queries | [Five-minute tutorial](docs/getting-started.md) |
| Combine typed filters, callbacks and projections | [Query reference](docs/query-reference.md) |
| Compare all three Alex Smith scenarios | [XPath, Playwright and PrediQ](docs/locator-comparison.md) |
| Launch Chrome, perform actions and check platform limits | [Browser automation](docs/browser-automation.md) |
| Evaluate Rust integrations with existing WebDriver and Playwright sessions | [Rust adapter assessment](docs/rust-interop.md) |
| Use an existing Selenium or Playwright session, or query desktop controls | [Native elements (source preview)](docs/native-interop.md) |
| Compare locator accuracy across 50 cases: PrediQ and Selenium XPath pass all 250 variants, Playwright translations 248 | [Benchmark](benchmarks/README.md) |
| Verify a portable query against saved data | [Offline snapshots and replay](docs/offline-snapshots.md) |
| Build, test and inspect the engine | [Development guide](docs/development.md) · [Technical specification](docs/PrediQ%20Technical%20Specification.md) |

Portable queries can be saved as JSON and replayed without a browser. Native callbacks stay in the host language.

<a id="locator-migration-experimental"></a>

## 🧪 Locator migration (experimental)

> [!IMPORTANT]
> [Locator migration](docs/locator-migration.md) is experimental and not part of the 0.3.0 release until its evaluation is published. A model proposes a typed query for an XPath or CSS locator. PrediQ checks the result against the original selection before emitting code.

<a id="roadmap"></a>

## 🗺️ Roadmap

- **Query proposals.** Evaluate locator migration on unseen sites and publish the [model training results](docs/locator-migration.md#model-training-roadmap).
- **More languages.** TypeScript and Java bindings, and Python and C# on Linux and macOS, over the same portable query protocol.
- **Desktop automation.** Expand [Windows UI Automation](sdk/csharp/PrediQ.Windows/README.md) testing beyond WPF and WinForms and validate the macOS adapter on a Mac.
- **Benchmark review.** Human readability and debugging trials for the 50-case comparison, and real-world provenance for its business-rule cases.

<a id="license-and-authors"></a>

## ⚖️ License and authors

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT), at your option. Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in this work, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.

PrediQ is built by **coava.k**, with **Claude** (Anthropic) and **Codex** (OpenAI) as AI collaborators. See [AUTHORS.md](AUTHORS.md).
