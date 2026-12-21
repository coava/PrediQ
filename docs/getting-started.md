# Getting started

[PrediQ](../README.md) · [Create a standalone project](#create-a-standalone-project) · [Five-minute tutorial](#five-minute-tutorial)

## Create a standalone project

Choose [Python](#python-quick-start), [Rust](#rust-quick-start) or [C#](#c-quick-start). These Windows x64 examples use Chrome in headless mode and the local [customer page](../conformance/customers.html). Each opens Edit for the second Alex Smith and prints **`alex@example.test`** from the editor. No account, driver or web server is needed.

Start in the PrediQ checkout in PowerShell. Keep this shell open and run just the section for your language. Each example creates a new project beside the checkout. For an existing app, skip project creation and use the dependency commands in your app directory.

```powershell
$repo = (Get-Location).Path
$url = ([uri](Join-Path $repo 'conformance/customers.html')).AbsoluteUri
```

These instructions use the 0.3.0 developer preview packages and Rust source dependencies. The checkout supplies the sample page. Pass your own URL and adapt the queries to your page when integrating.

### Python quick start

Use Python 3.12+ and uv. The [repository wheel](../packages/python/0.3.0/README.md) includes the native runtime. Building from source is optional.

```powershell
Set-Location (New-Item -ItemType Directory ../customer-python).FullName
uv venv --python 3.12
uv pip install "$repo/packages/python/0.3.0/prediq-0.3.0-py3-none-win_amd64.whl"
```

Save as `customer.py` and run `.\.venv\Scripts\python.exe customer.py $url`.

```python
import sys
from prediq import Chrome, button, cell, el, row

with Chrome(headless=True) as browser:
    page = browser.navigate(sys.argv[1])
    customer = row().has_cell(cell().text("alex@example.test"))
    page.within(customer).find(button("Edit"), timeout=3).click()
    print(page.within(el("form")).find(el("p")).text)
```

### Rust quick start

Use stable Rust with edition 2024 support. Keep the checkout available for Cargo. The `prediq` crate provides query builders and `prediq-browser` runs them in Chrome.

```powershell
cargo new ../customer-rust
Set-Location ../customer-rust
cargo add --path "$repo/crates/prediq"
cargo add --path "$repo/crates/prediq-browser"
```

Replace `src/main.rs` with the following and run `cargo run -- $url`.

```rust
use prediq::{button, cell, el, row};
use prediq_browser::Browser;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::args().nth(1).expect("pass a page URL");
    let page = Browser::chrome(true)?;
    page.navigate(&url)?;
    let customer = row().has_cell(cell().text("alex@example.test"));
    page.within(customer).find(button("Edit"))?.click()?;
    println!("{}", page.within(el("form")).find(el("p"))?.text()?);
    Ok(())
}
```

### C# quick start

Use the .NET 11 SDK and the [repository ZIP](../packages/nuget/0.3.0/PrediQ-0.3.0-win-x64.zip). Installing `PrediQ.Cdp` brings in `PrediQ` and the native DLL. See [all five packages](../sdk/csharp/README.md) for existing Selenium, Playwright and Windows applications.

```powershell
$bundle = Join-Path $env:TEMP "PrediQ-0.3.0-$([guid]::NewGuid())"
Expand-Archive "$repo/packages/nuget/0.3.0/PrediQ-0.3.0-win-x64.zip" $bundle
dotnet new console -o ../CustomerDemo --framework net11.0 --no-restore
Set-Location ../CustomerDemo
dotnet package add PrediQ.Cdp --version 0.3.0 --no-restore
dotnet restore --configfile "$bundle/NuGet.Config" -r win-x64
```

Replace `Program.cs` with the following and run `dotnet run --no-restore -r win-x64 -- $url`. For an existing Windows x64 project, you can set `<RuntimeIdentifier>win-x64</RuntimeIdentifier>` in its project file.

```csharp
using PrediQ;
using static PrediQ.Builders;

using var browser = new Chrome(headless: true);
var page = browser.Open(args[0]);
var customer = Row().HasCell(Cell().Text("alex@example.test"));
page.Within(customer).Find(Button("Edit"), TimeSpan.FromSeconds(3)).Click();
Console.WriteLine(page.Within(El("form")).Find(El("p")).Text);
```

Return to the checkout with `Set-Location $repo` before running the tutorial or trying another language.

## Five-minute tutorial

You need a stable Rust toolchain (edition 2024) and Google Chrome. Run every command from the repository root. Each step builds on the one before it.

**Step 1. Query a saved page, no browser needed.**

```powershell
cargo run --locked --example customer
```

It prints `Snapshot identity: alex-edit`. The [example](../examples/customer.rs) loads a saved customer table, scopes to the row whose cell reads `alex@example.test` and finds the Edit button inside it:

```rust
let customer = page.within(row().has_cell(cell().text("alex@example.test")));
let edit = customer.find(button("Edit"))?;
```

`within` must match exactly one row, and `find` exactly one button in it. Anything else is an error, never a guess.

**Step 2. Do the same in a real browser.**

```powershell
cargo run --locked --example browser
```

Chrome opens the [customer page](../conformance/customers.html). The [script](../examples/browser.rs) first tries to find the row by the name "Alex Smith". Two customers have that name, so PrediQ returns `AmbiguousMatch` for the row scope. It then finds the row by email, clicks Edit, fills in the city, saves, and prints `Verified: alex@example.test | Salem | Portland | 1 | 1`. No ChromeDriver, Selenium or Node.js is needed.

**Step 3. Read any page.**

```powershell
cargo run --locked --example browser -- --url https://example.com/ --headless
```

This prints the title, the H1 headings and the number of visible links. It never clicks.

**Step 4. Write your own.** Copy [examples/browser.rs](../examples/browser.rs) and change the navigation and lookups. The building blocks are `el("tag")`, helpers such as `button("Save")`, `row()` and `cell()`, conditions such as `.text(...)`, `.id(...)`, `.attr(name, value)` and `.enabled()`, and relationships such as `.has_cell(...)` and `.in_row(...)`. Scopes come from `page.within(...)`. Lookups are `find` (exactly one), `find_all` (document order), `count` and `explain`.

**Step 5, optional: C#.** With the .NET 11 SDK installed, run `dotnet run --project examples/csharp`. It runs the same customer workflow using C# lambdas, and prints the same verified line.

**Step 6, optional: Python.** On Windows x64 with uv installed, run `make python HEADLESS=1`. This builds the wheel and runs the [customer example](../examples/python/customer.py). It prints the same verified line.
