# PrediQ for Windows UI Automation

Use an existing `System.Windows.Automation.AutomationElement` to search one Windows application window. The preview targets Windows x64 and .NET 11 with WPF enabled. Run automation from a test thread so the target's UI thread can process requests.

```csharp
using System.Windows.Automation;
using PrediQ;
using static PrediQ.Builders;

var page = AutomationElement.FromHandle(hwnd).PrediQ();
var customer = ControlQuery.Edit().Filter(e => e.AutomationId == "customer-name");
page.Fill(customer, "Alex Smith");
string current = page.ReadValue(customer);

var order = page.Within(ControlQuery.Group("Order"));
AutomationElement save = order.Find(Button("Save"));
order.Click(Button("Save"));
```

Each call resolves against the current UI. `Find` returns a native element for use with your own UIA code. `Click` and `Fill` independently resolve and verify one target. They use Invoke and Value patterns. A failed dispatch with uncertain delivery raises `ActionOutcomeUnknown`. Check the application state before deciding whether to try again.

## Scope and callbacks

```csharp
var button = page.Within(e => e.Role == "group" && e.Name == "Order")
    .Find(e => e.Role == "button" && e.IsEnabled == true
        && e.Name == "Save" && e.Parent?.Name == "Order");
```

An explicit root can match itself. Each `Within` requires a single owner and searches its descendants. The callback view exposes `Parent`, `Children`, `Ancestors`, `Descendants` and `Siblings` inside that scope. Missing provider state is nullable. Bounds use physical screen pixels. The view exposes no native actions or password values. Keep callbacks free of side effects.

| UIA control | Query |
| --- | --- |
| Button | `Button("Save")` or `AnyButton()` |
| Hyperlink, CheckBox | `Link("Help")`, `Checkbox("Remember")` |
| Edit, Group | `ControlQuery.Edit("Customer")`, `ControlQuery.Group("Order")` |
| Window, dialog or modal window | `ControlQuery.Window()`, `Dialog("Confirm")` |
| DataItem without grid or table item patterns | `Row()` |
| Table item exposed as Custom, DataItem, Text or Edit | `Cell()` |

Names are exact UIA names. Lookups can return disabled or offscreen controls. Use `ControlQuery.Where(...)` to filter by Windows properties. DOM selectors and arbitrary browser query chains are unsupported.

## Waiting and actions

```csharp
using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(5));
var ready = page.Find(Button("Continue"), TimeSpan.FromSeconds(3), stop.Token);
```

Timed searches listen for structure changes and poll for missed changes. Cancellation is cooperative between provider calls. The timeout limits retries and cannot interrupt a blocked provider or callback. Missing or stale snapshots can be retried. Ambiguity, a detached root and predicate failures stop the lookup. A successful lookup gives no guarantee that a later action will still be possible.

Provider errors are reported separately from missing controls as `AccessDenied`, `ProviderTimeout` or `ProviderFailure`. An uncertain `Fill` reports only the provider's error code, because its message could repeat the submitted text.

Actions require an enabled control, positive bounds, on-screen state, a clickable point and the required control pattern. Keep the target unobscured. Password reads and writes, editing a read-only control, crossing into another window or process, and searching from the entire desktop are unsupported. A checked lookup uses two bounded captures, so use the narrowest reliable root for large applications.
