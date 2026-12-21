# PrediQ for .NET 11 on Windows x64

Extract the entire ZIP and keep `NuGet.Config` beside the `packages` folder. No account or Rust toolchain is required. Open PowerShell in your application directory and use the path to the extracted configuration.

```powershell
$config = 'C:\Tools\PrediQ\NuGet.Config'
dotnet package add PrediQ.Selenium --version 0.3.0 --no-restore
dotnet restore --configfile $config
dotnet build --no-restore
```

Replace the package name with the adapter you need. The configuration directs PrediQ package IDs to the extracted files. Third-party dependencies come from NuGet.org and may require network access. Keep using the configuration on future restores, or merge its sources and mappings into your project's configuration with an absolute path to the extracted packages. Existing cached package versions may be reused. For an isolated install use `dotnet restore --configfile $config --packages .\obj\prediq-packages`.

| Package | What you get |
| --- | --- |
| PrediQ | Shared query builders and views, automatically included by the adapters |
| PrediQ.Cdp | Direct Chrome and Edge automation with the native runtime |
| PrediQ.Selenium | Existing Selenium sessions and native WebElement results |
| PrediQ.Playwright | Live locators and pinned handles, including the runtime from PrediQ.Cdp |
| PrediQ.Windows | Windows UI Automation for projects targeting `net11.0-windows` with `UseWPF` enabled |

Set `RuntimeIdentifier` to `win-x64` when publishing an app that uses the native runtime. Browsers and browser drivers are separate. Each package includes its own README with code examples.
