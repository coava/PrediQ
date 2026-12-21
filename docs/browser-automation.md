# Browser automation

[PrediQ](../README.md) · [Quick starts](../README.md#use-prediq-in-your-own-project)

## 🌐 Run Chrome without a driver

From the repository root, use installed Google Chrome and a stable Rust toolchain with edition 2024 support. C# also requires the .NET 11 SDK. The .NET project builds and copies the Rust native library automatically. Set `PREDIQ_CHROME` to the absolute path of the executable for a nonstandard installation. The first build restores dependencies. ChromeDriver, Selenium and Node.js are unnecessary for this path.

The [Rust CDP adapter](../crates/prediq-browser/src/cdp.rs) launches a browser with a temporary profile and connects over a loopback WebSocket. The [C# CDP project](../sdk/csharp/PrediQ.Cdp) calls this adapter through a [versioned C ABI](../crates/prediq-native/src/lib.rs). Rust validates the portable query and runs the same embedded evaluator in an isolated browser context for both languages. The session controls one tab and its main document. Native text entry inserts text into ordinary editable fields. It does not simulate key combinations. To use Edge on Windows, set `$env:PREDIQ_CHROME = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'` in the current shell.

Run either command to watch a fresh browser session. The window closes automatically after verification.

```powershell
cargo run --locked --example browser
dotnet run --project examples/csharp
```

Both should print `Verified: alex@example.test | Salem | Portland | 1 | 1`. The last three values check the other customer's unchanged city, the number of editors opened and the number of saves.

To read the title, visible H1 headings and visible link count from a URL, run

```powershell
cargo run --locked --example browser -- --url https://example.com/
dotnet run --project examples/csharp -- --url https://example.com/
```

Add `--headless` after the argument separator `--` to either demo. URL mode performs no clicks or form edits. To script your own workflow, change the navigation and lookup steps in [Rust](../examples/browser.rs) or [C#](../examples/csharp/Program.cs).

### Rust

```rust
let page = Browser::chrome(false)?;
page.navigate(url)?;
let customer = page.within(row().has_cell(cell().text("alex@example.test")));
customer.find(button("Edit"))?.click()?;
```

Use [`prediq_browser::Browser`](../crates/prediq-browser/src/lib.rs) with `navigate`, `find`, `find_all`, and `find_for` with a duration. Live elements support `text`. Uniquely resolved targets also support `perform`, `click`, `fill`, `clear` and `send_keys`. Dropping the last browser or element handle closes the session.

### C#

```csharp
using var browser = new PrediQ.Chrome();
var page = browser.Open(url);
var email = "alex@example.test";
var edit = page.Within(r => r.Tag == "tr" && r.Cells.Any(c => c.Text == email))
    .Find(e => e.Tag == "button" && e.Text == "Edit", TimeSpan.FromSeconds(3));
edit.Click();
```

The expression visitor supports a subset of string equality, attribute tests, state flags, Boolean groups and `Any` over cells, children or ancestors. Other expressions run as local delegates. Use `FindCallback` or `WithinCallback` for statement-bodied delegates.

### Python

See the [Python quick start](../README.md#python-quick-start) for installation. From the checkout, `make python-wheel` also builds the wheel in `target/python-feed`.

```python
from prediq import Chrome, button, cell, row

with Chrome() as browser:
    page = browser.navigate(url)
    customer = row().has_cell(cell().text("alex@example.test"))
    page.within(customer).find(button("Edit"), timeout=3).click()
```

Timeouts are in seconds. Use `find_all` for an ordered list. Missing values and parents are `None`. Catch `PrediQError` for the error code and step. Python supports levels 1 and 2, including pure callables, `filter` and `reads`. Use `.select("text")` for strings or `.select(label="text", key=attr("data-key"))` for dictionaries. Run `make test-python` for the offline and headless checks.

<a id="perform-one-terminal-action"></a>

## 🎯 Perform one terminal action

Use a unique lookup to bind one live target. The Rust and C# CDP adapters rerun the lookup once immediately before dispatch and check that the same node still qualifies. This includes any local predicate callbacks. A missing or replaced target yields `StaleSnapshot`. A new duplicate yields `AmbiguousMatch`. Handles from `FindAll` reject actions with `UniqueTargetRequired`, even for a one-item collection.

```rust
use prediq::{Action, button, el};
page.find(el("input").id("city"))?.perform(Action::Fill("Salem".into()))?;
page.find(button("Save"))?.perform(Action::Click)?;
```

```csharp
using static PrediQ.UiAction;
page.Find(e => e.Tag == "input" && e.Attr("id") == "city").Perform(Fill("Salem"));
page.Find(e => e.Tag == "button" && e.Text == "Save").Perform(Click());
```

The [action-v1 schema](../protocol/action-v1.schema.json) accepts a single click, clear or fill command. Rust `Action::from_json` and C# `UiAction.FromJson` validate data without dispatching it. Serialized fill commands contain the input text. Keep them out of logs. A query or snapshot cannot execute a command.

CDP checks visibility, identity, enabled state and hit position before sending trusted mouse input. After moving the pointer it checks again for overlays or replacement. An uncertain delivery raises `ActionOutcomeUnknown`. Inspect the application state before taking another action. Non-HTML click targets remain unsupported.

Fill replaces a supported editable input or textarea value and Clear empties it. Both emit DOM input and change events when the value changes. Use SendKeys for insertion. If the browser may have applied a command but completion is uncertain, PrediQ reports `ActionOutcomeUnknown`. Check the application state before taking further action. PrediQ never retries a side effect.

### Windows x64 CDP qualification

Run `make cdp-gates` for the Rust browser tests, customer demo and clean C# package consumer. Set `PREDIQ_CHROME` to the browser executable to select Edge. The C# pack step honors `CARGO_TARGET_DIR` relative to the repository root or as an absolute path.

The local headless runs passed on Chrome 159.0.8154.59 and Edge 159.0.4402.55 with Rust 1.100.0 and .NET SDK 11.0.101. PrediQ 0.1.0 uses its embedded DOM runtime v1, query protocols v1 and v2 and action protocol v1. The checks cover capability levels 1–3, including C# equality, Boolean conditions and cell `Any`, local callback fallback, candidate views and declared reads. The [shared cases](../conformance/gates.json) check ordered identities in live HTML and saved snapshots. This qualification covers the main document in the tested builds.

Run `make test-browser` for Rust and C# Chrome checks. The optional Firefox WebDriver adapter supports click, clear and typed Fill. Chrome, Edge and Firefox share the guarded text replacement script. Fill dispatches synthetic input and change events. WebDriver runs the script in the page context.

### Optional Firefox WebDriver adapter

On Windows x64 with Firefox installed, run `./scripts/setup-firefox.ps1` once to download and verify geckodriver or set `GECKODRIVER` to its path. Use `cargo run --locked --example browser -- --firefox`. The separate [Selenium C# project](../sdk/csharp/PrediQ.Selenium) wraps an existing WebDriver session with `new PrediQ.Page(driver)` and returns native `IWebElement` objects. The caller owns the driver.

### Repeat the expanded Windows checks

Run from the repository root with Chrome, Edge, Firefox and the local geckodriver installed. Use a fresh PowerShell session to keep the browser overrides local.

```powershell
$env:GECKODRIVER = (Resolve-Path .drivers/geckodriver.exe).Path
make test-all
cargo run --locked --example browser -- --headless --firefox
$env:PREDIQ_CHROME = "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
cargo test --locked -p prediq-browser --lib --tests -- --include-ignored --test-threads=1
```

The Firefox Python parity test runs only when GECKODRIVER is set. The Edge command runs the same standalone Rust browser suite with a different executable. Selenium and Playwright conformance runs against Chrome separately.

<a id="shadow-roots-and-frames"></a>

## Shadow roots and frames

Web components and iframes keep their content in separate trees. A PrediQ lookup stays in the current one, so step inside explicitly. First find the unique host or iframe with `within`, then enter it.

```python
orders = page.within(el("my-orders")).shadow()
orders.within(row().has_cell(cell().text("alex@example.test"))).find(button("Edit")).click()

payment = page.within(el("iframe").attr("name", "payment")).frame()
payment.find(button("Pay"), timeout=5).click()
```

Rust uses the same names. C# uses `Shadow()` and `Frame()`. Repeat the pair for nested roots and frames.

| Session | Shadow roots | Frames |
| --- | --- | --- |
| Standalone Chrome and Edge | `.shadow()` | `.frame()`, same-origin and cross-origin |
| Standalone Firefox | `.shadow()` | Not available |
| Selenium | `.shadow()` | Select the frame with the driver, then create the wrapper |
| Playwright | `.shadow()` | Use Playwright's own frame APIs |

The 0.3.0 downloads were updated on 2026-12-20 to include shadow root and frame steps. If you installed 0.3.0 earlier, reinstall it for [Python](../packages/python/0.3.0/README.md) or [C#](../packages/nuget/0.3.0/README.md).

- **Uniqueness covers one tree.** If a page has one Edit button in the document and another in a shadow root, `page.find(button("Edit"))` returns the first without reporting the second.
- **Missing boundary.** An element with no open shadow root, or one that is not a frame, raises `BoundaryNotFound`. Timed lookups keep trying because components and frames can load late. Closed shadow roots cannot be entered.
- **Slotted content** belongs to the outer document. Find it there.
- **Callbacks** work after the last `shadow()` or `frame()`. A callback in an earlier scope raises `UnsupportedCapability`.
- **Snapshots** do not record shadow roots or frames. Offline replay of these queries raises `UnsupportedCapability`.
- **Clicks in frames** check that every enclosing frame receives the point. A covered frame raises `ClickIntercepted`. A click that closes its own frame, such as a payment dialog, can raise `ActionOutcomeUnknown` even though it worked. Check the page before trying again.

### Browser scope and limits

Both adapters use the [same embedded evaluator](../browser-runtime/evaluate.js) for typed queries in the current document or an entered root. Lookups default to one attempt. Timed typed CDP lookups observe document mutations with a 100 ms polling backstop. Other paths poll for missing or invalidated matches. Ambiguity stops the lookup immediately. Actions are separate and never replayed by PrediQ.

Full captures use a 100,000-node and 32 MiB record budget. Unrelated changes can invalidate a capture. Prefer typed queries on large or constantly changing pages. Browser checks have run on Chrome, Edge and Firefox on Windows. Run `cargo test --locked -p prediq-browser --test chrome -- --ignored` for the live headless Chrome checks. Full SDK parity, desktop automation and the human review of the 50-case benchmark from [draft 0.11](PrediQ%20Technical%20Specification.md) remain outstanding.
