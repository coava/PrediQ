# PrediQ.Playwright

Use Playwright's .NET API with .NET 11 on Windows x64. Microsoft.Playwright supplies the driver. PrediQ.Cdp supplies the native query runtime. Install the browser separately.

Register once before creating pages for live locator support.

```csharp
using Microsoft.Playwright;
using PrediQ;
using static PrediQ.Builders;

using var api = await Playwright.CreateAsync();
await api.RegisterPrediQAsync();
await using var browser = await api.Chromium.LaunchAsync(new() { Channel = "chrome" });
var page = await browser.NewPageAsync();
await page.SetContentAsync("<button>Save</button>");
ILocator save = page.PrediQ().Locator(Button("Save"));
await Assertions.Expect(save).ToBeVisibleAsync();
```

For C# callbacks use a pinned handle. This path requires no selector registration.

```csharp
await using var handle = await page.PrediQ().FindAsync(Button("Save").Filter(e => e.IsEnabled));
await handle.ClickAsync();
```

Repeat the lookup if the page replaces a pinned element. Live locators repeat the portable query on each use. Both paths require unique scopes.
