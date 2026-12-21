# PrediQ

Build typed UI queries with .NET 11. The shared library includes builders, relationships, projections and read-only callback views.

```csharp
using PrediQ;
using static PrediQ.Builders;

Query customer = Row().HasCell(Cell().Text("alex@example.test"));
Query edit = Button("Edit").Enabled();
```

To run queries, install the adapter you use. Each adapter brings in this package automatically.

| Package | Use |
| --- | --- |
| PrediQ.Cdp | Start Chrome or Edge directly with the bundled Windows x64 runtime |
| PrediQ.Selenium | Use an existing Selenium driver or element |
| PrediQ.Playwright | Return live locators or pinned handles from an existing page |
| PrediQ.Windows | Query Windows UI Automation controls from a WPF-enabled project |
