# PrediQ.Selenium

Query an existing Selenium session in .NET 11. The package depends on Selenium.WebDriver and PrediQ. Supply your own driver and browser.

```csharp
using OpenQA.Selenium;
using PrediQ;
using static PrediQ.Builders;

var customer = Row().HasCell(Cell().Text("alex@example.test"));
IWebElement edit = driver.PrediQ().Within(customer).Find(Button("Edit"));
edit.Click();
```

Start from an `IWebDriver` or an `IWebElement` backed by a JavaScript-capable driver. Each `Within` must identify one visible owner. A stale root requires a new lookup. The caller owns the driver and all actions on returned elements.
