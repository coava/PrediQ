# Use PrediQ with an existing session

These adapters are available in the source tree. You own the session and perform actions through the framework you already use. PrediQ checks that each scope and the final single match are unique before returning an element. If the UI changes after lookup, repeat the whole query.

## Try the three Alex Smiths

The [Python walkthrough](../examples/python/interop.py) runs the [approval policy](../README.md#approval-policy) in Selenium and Playwright against a [local orders table](../conformance/approval.html). The buttons only record the selected tier. With Chrome, the local PrediQ wheel, Selenium and Playwright installed, run this from the repository root.

```powershell
python examples/python/interop.py
```

Both sessions select Silver once. The walkthrough then changes the policy inputs to verify that two eligible orders raise `AmbiguousMatch` and zero raise `NoMatch`. Neither case triggers another click.

## Selenium

With [the customers fixture](../conformance/customers.html) open in your driver, select the row by email before looking for Edit. Both rows have an Edit button.

```python
from prediq import button, cell, row
from prediq.selenium import prediq

customer = row().has_cell(cell().text("alex@example.test"))
edit = prediq(driver).within(customer).find(button("Edit"))
edit.click()  # Selenium WebElement
```

Install Selenium alongside the locally built PrediQ wheel. You can also pass a Selenium `WebElement` to `prediq()`. The element itself is eligible to match, and searches stay inside its subtree.

In C#, reference [PrediQ.Selenium](../sdk/csharp/PrediQ.Selenium). Both `IWebDriver` and `IWebElement` provide the extension. Given an existing Selenium element called `customerRow`, use it directly as the search root.

```csharp
using OpenQA.Selenium;
using PrediQ;
using static PrediQ.Builders;

IWebElement edit = customerRow.PrediQ().Find(Button("Edit"));
edit.Click();
```

### Shadow roots

`prediq(driver).within(el("my-orders")).shadow()` searches an open shadow root and still returns Selenium elements. C# uses `driver.PrediQ().Within(El("my-orders")).Shadow()`. Playwright wrappers have the same step, including for live locators. See [Shadow roots and frames](browser-automation.md#shadow-roots-and-frames) for the rules.

### Frames and waits

Create the wrapper after selecting the frame. The first lookup in a subframe records its document root. Scoped lookups share that reference. When the frame reloads, disappears or changes, start a fresh wrapper after explicitly selecting the intended document. ChromeDriver can silently move to the parent when a frame disappears. A new wrapper cannot recover the prior frame identity.

Prefer timed `find(query, timeout=...)` in Python or `Find(query, TimeSpan.FromSeconds(...))` in C#. When using a Selenium wait around a lookup, explicitly ignore only `NoMatch`, `BoundaryNotFound` and `StaleSnapshot` in Python. In C# catch `QueryException` only when its Code equals one of those three values and return false from the wait predicate. Let ambiguity, stale roots, closed sessions and callback errors surface. Never automatically repeat a click or fill. PrediQ reports a lost root as `StaleScope` and a closed window or driver as `SessionClosed`. Other transport errors can retain their native type.

## Playwright

Use a native locator when every step can run in the browser. Playwright repeats the whole lookup for assertions and actions, including the check that exactly one visible customer owns the button. For example, if two rows match the email and only one has an Edit button, the click fails at the row step.

### Python live locator

Install Playwright alongside the locally built wheel. Register the selector once per Playwright instance **before creating pages**. In an async test, with `api` from `async_playwright()` and a browser already launched, open the customers fixture.

```python
from pathlib import Path
from playwright.async_api import expect
from prediq import button, cell, row
from prediq.playwright import prediq, register

await register(api)
page = await browser.new_page()
await page.goto(Path("conformance/customers.html").resolve().as_uri())

customer = row().has_cell(cell().text("alex@example.test"))
edit = prediq(page).within(customer).locator(button("Edit"))
await expect(edit).to_be_visible()
await edit.click()
```

For synchronous tests, use `playwright.sync_api` and omit each `await`.

### C# live locator

Reference [PrediQ.Playwright](../sdk/csharp/PrediQ.Playwright). The source project uses the Rust runtime from PrediQ.Cdp for query preparation. Playwright owns the browser session.

```csharp
using Microsoft.Playwright;
using PrediQ;
using static PrediQ.Builders;

await api.RegisterPrediQAsync();
var page = await browser.NewPageAsync();
await page.GotoAsync(new Uri(Path.GetFullPath("conformance/customers.html")).AbsoluteUri);
var customer = Row().HasCell(Cell().Text("alex@example.test"));
ILocator edit = page.PrediQ().Within(customer).Locator(Button("Edit"));
await Assertions.Expect(edit).ToBeVisibleAsync();
await edit.ClickAsync();
```

### What happens when the page changes?

- A missing or hidden match returns zero elements. Playwright actions and retrying assertions can wait for the UI to change.
- Multiple visible matches at any step raise a Playwright error containing `AmbiguousMatch` and the zero-based step. This also applies to `count()`. Use Python `find_all()` for a collection.
- Start live lookups from the page and express each scope with `within`. Starting from another locator could hide duplicate roots. Callbacks and projections cannot become live locators.
- Playwright traces and error messages may include the encoded query and its values. Keep secrets out of queries.

### Python callbacks and existing locator roots

Use `find()` for Python business rules or when starting from a Playwright locator. No registration is needed. The input locator must resolve to exactly one root. The returned `ElementHandle` pins the node, so repeat the lookup if it is replaced. Dispose of the handle when finished.

```python
from prediq import button
from prediq.playwright import prediq

customer = page.locator("tbody tr").filter(has_text="alex@example.test")
edit = prediq(customer).find(button("Edit").filter(lambda e: e.is_enabled))
try:
    edit.click()
finally:
    edit.dispose()
```

With an async page, await `find`, `click` and `dispose`. Keep `prediq(...)` and `within(...)` synchronous.

### C# callbacks

Use `FindAsync` on an existing page for a C# policy. The method needs no selector registration. Given the same rates and limits as the [complete C# example](../conformance/playwright-csharp/Program.cs), declare the fields needed by the policy.

```csharp
var pending = Row().HasCell(Cell().Text("Alex Smith")).Attr("data-status", "pending");
var eligible = pending.Reads(Field.Attr("data-amount"), Field.Attr("data-currency"), Field.Attr("data-tier"))
    .Filter(f => decimal.Parse((string)f["data-amount"]!, System.Globalization.CultureInfo.InvariantCulture)
        * rates[(string)f["data-currency"]!] > limits[(string)f["data-tier"]!]);

await using IElementHandle refund = await page.PrediQ().Within(eligible).FindAsync(Button("Refund"));
await refund.ClickAsync();
```

The adapter captures the page, runs the policy locally and verifies that the captured values and node identities still match. A replacement during evaluation raises `StaleSnapshot`. An optional `TimeSpan` timeout retries missing or stale results, so callbacks should be free of side effects. After return, the handle remains pinned to that node.

### Collections and waits

For pinned results use Python `find_all`, `count` and `exists` or C# `FindAllAsync`, `CountAsync` and `ExistsAsync`. Dispose every returned handle, including on assertion failures. Counts avoid allocating result handles. A missing match gives an empty collection and ambiguous scopes still fail. For live assertions use Playwright's own locator waits. Prefer timed `find` or `FindAsync` for pinned results. Custom polling should retry only `NoMatch` and `StaleSnapshot` during lookup. A detached frame root requires a fresh frame selection. Reuse the caller's other open pages after one page closes.

## Desktop controls

The desktop adapters keep native references and verify identity against a second capture. Windows supports guarded Invoke and Value actions in Rust, Python and C#. C# also supports callbacks over a scoped control tree. See the [Windows SDK guide](../sdk/csharp/PrediQ.Windows/README.md) for role mappings, relationship queries and cancellation.

### Python Windows preview

Build with `make python-wheel` and install the optional dependency in your project.

```powershell
python -m pip install "target/python-feed/prediq-0.3.0-py3-none-win_amd64.whl[windows]"
```

Given the handle of your own test application window, keep all COM objects on a single worker. This example reads a control and returns a plain string.

```python
from prediq import button
from prediq.windows import Control, on_worker, prediq

def inspect_order(hwnd):
    def inspect(api):
        page = prediq(api, api.ElementFromHandle(hwnd))
        order = page.within(Control("group", "Order"))
        save = order.find(button("Save"), timeout=2)
        return save.CurrentName
    return on_worker(inspect)
```

The result inside the worker is a native COM IUIAutomationElement pointer. Use `find_all`, `count` or `exists` for collections. Use `click`, `read_value` and `fill` on the search for guarded operations. An optional `threading.Event` passed as `cancel` to `find`, `find_all`, `click` or `fill` cancels between provider calls. Timed lookups poll. Never return a COM pointer from the worker.

Supported Control roles are window, group, edit, checkbox, button and link. Exact named button, checkbox and link builders and any_button also work. DOM chains, projections and Python callback filters are unsupported here. Use a specific application root. Reads and writes require explicit non-password metadata. The WPF fixture checks both the native result and the number of actual clicks.

### C# and Rust

In a Windows C# project, reference [PrediQ.Windows](../sdk/csharp/PrediQ.Windows) and start with a UI Automation window.

```csharp
using System.Windows.Automation;
using PrediQ;
using static PrediQ.Builders;

var page = window.PrediQ();
var customer = ControlQuery.Edit().Filter(e => e.AutomationId == "customer-name");
page.Fill(customer, "Alex Smith");
var order = page.Within(ControlQuery.Group("Order"));
AutomationElement save = order.Find(Button("Save"));
order.Click(Button("Save"));
```

In Rust on Windows, use `prediq_windows::on_worker` to keep UI Automation calls on the same COM worker. The [working example](../crates/prediq-windows/examples/native_window.rs) uses `from_window`, `find`, `find_all`, `read_value`, `fill` and `click`. Rust supports button, checkbox, link, dialog, window, group and edit roles. Use `find_for` with a duration and cancellation flag for event-assisted waits. Use `find_where` for a read-only terminal predicate after typed scopes.

```rust
use prediq_core::semantic::Condition;
use prediq_windows::on_worker;

on_worker(|uia| {
    let window = uia.from_window(hwnd)?;
    let save = Condition::button("Save");
    let control = uia.find_where(&window, &[], &save, |e| {
        e.parent().is_some_and(|p| p.name() == Some("Order"))
    })?;
    // Use the native IUIAutomationElement on this worker.
    drop(control);
    Ok(())
})?;
```

The Windows crate pins [uiautomation 0.26.0](https://github.com/leexgone/uiautomation-rs/tree/e2fd07de025ab034553d9177986fb09186765ec9/crates/uiautomation) from crates.io. See [Windows validation](windows-validation.md) for test scope, measurements and open release checks.

The [Rust macOS adapter](../crates/prediq-macos/src/lib.rs) requires Accessibility permission. Use `Root::application` with a process ID or `Root::new` with a retained element. Keep the returned `Element` alive while using its borrowed `as_raw()` pointer. This adapter has been cross-checked for Apple Silicon and still needs live macOS testing.

## Verify locally

Run from the repository root with Chrome installed. The Python check uses the installed wheel, Selenium and Playwright. The Windows check opens temporary WPF windows for all three adapters. The WinForms fixture uses a separate local process for Rust and C#.

```powershell
python conformance/native_python.py -v
python conformance/playwright_locator.py -v
dotnet run --project conformance/playwright-csharp
make python-wheel
dotnet run --project conformance/native-csharp -- selenium windows rust python target/python-feed/prediq-0.3.0-py3-none-win_amd64.whl
dotnet run --project conformance/winforms
pwsh -File sdk/csharp/Test-WindowsConsumer.ps1
```
