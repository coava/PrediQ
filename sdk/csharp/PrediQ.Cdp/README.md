# PrediQ.Cdp for .NET

Install `PrediQ.Cdp` for driverless Chrome on Windows x64 with .NET 11. NuGet restores the shared `PrediQ` query library and the native CDP runtime. Set the application's `RuntimeIdentifier` to `win-x64`. Chrome must be installed.

## Typed builders

Import the starting queries with `using static PrediQ.Builders;`. Use `Find` for one visible target and `FindAll` for a collection in document order. Browser actions require a uniquely resolved target.

```csharp
using PrediQ;
using static PrediQ.Builders;
using static PrediQ.UiAction;

using var browser = new Chrome(headless: true);
var page = browser.Open("data:text/html,<table><tr><td>alex@example.test</td><td><button>Edit</button></td></tr></table>");
var email = "alex@example.test";
var customer = Row().HasCell(Cell().Text(email));
page.Within(customer).Find(Button("Edit")).Perform(Click());
```

`Within` requires a unique customer row before searching for the button. To return all matching buttons across rows, use a relationship inside the query.

```csharp
var edits = page.FindAll(Button("Edit").InRow(customer));
var labels = page.FindAll(AnyButton().Enabled().Select(Field.Text));
var links = page.FindAll(AnyLink().Attribute("href").StartsWith("/orders/"));
var inputs = page.FindAll(Input().Attribute("type").In("text", "email"));
```

`Button("Edit")` checks the accessible name and includes button roles and supported input types. Use `El("button").Text("Edit")` for the specific HTML tag and rendered text.

## Expression lambdas

`Find` and `Within` also accept C# expression trees. The SDK translates supported expressions into portable queries and evaluates unsupported expressions locally.

```csharp
var edit = page.Within(row => row.Tag == "tr" && row.Cells.Any(cell => cell.Text == email))
    .Find(e => e.Tag == "button" && e.Text == "Edit");
```

## Hybrid callbacks

Use `Filter` for a local rule on typed survivors. Typed conditions run first, even when chained after `Filter`. Use `Reads` to declare exactly which fields the rule needs. Each declaration applies to the following callback.

```csharp
Func<string, bool> allowed = name => name == "Edit" || name == "Save";
var buttons = page.FindAll(AnyButton().Enabled().Filter(e => allowed(e.Text)));
var projected = page.FindAll(AnyButton().Enabled().Reads(Field.Text)
    .Filter(p => p["text"] is string text && allowed(text)));
```

Pass a delegate, method group, or statement lambda to `Filter`. It runs in document order before result resolution. Keep callbacks deterministic and side-effect free.
