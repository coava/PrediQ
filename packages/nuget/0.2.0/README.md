# PrediQ 0.2.0 for .NET 11

The 0.2.0 ZIP has been retired. [Download 0.3.0](../0.3.0/README.md) · [Install an adapter](../../../sdk/csharp/README.md) · [Repeat the checks](../../../docs/development.md#c-package-checks)

Extract the ZIP and keep the included `NuGet.Config` next to its `packages` folder. The packages are distributed in this repository. No NuGet.org account or local Rust build is required. Selenium and Playwright still need their external packages and browser installation.

The Selenium project and assembly are now named `PrediQ.Selenium`. Replace old project references with the new package or source project. The C# namespace remains `PrediQ`.

## Local validation

Tested on Windows x64 with .NET SDK 11.0.101 and Chrome 159.0.8154.112. Each package was restored directly into a separate application with an empty dependency cache. The checks run against the extracted ZIP.

| Entry package | Verified |
| --- | --- |
| PrediQ | Standalone typed builders, relationships and embedded browser evaluator |
| PrediQ.Cdp | Windows runtime, query and projection parity, snapshot replay, ambiguity, redaction, limits, stale elements and closed sessions |
| PrediQ.Selenium | Selenium.WebDriver 4.55.0, driver and element roots, order, callbacks, protected fields, timeout, replacement and a single save |
| PrediQ.Playwright | Microsoft.Playwright 1.66.1, native locators, pinned handles, strict scopes, callbacks, navigation, redaction and a single save |
| PrediQ.Windows | WPF fixture, native UIA identity, scoped actions, value editing, cancellation and closure |

The browser packages use the v1 query protocol. CDP also tests v2 projections. Live Playwright locators accept portable queries only. Windows uses v1 semantic queries and remains a [desktop preview](../../../docs/windows-validation.md). Local checks do not certify other browsers, operating systems, prolonged resource use or a hosted CI run.

## Download integrity

Compare `Get-FileHash .\PrediQ-0.2.0-win-x64.zip -Algorithm SHA256` with this digest.

```text
8704DFEC5D7A9CDCBF4C32D605549560E020BA678F78D64AE6DDCDFC72980DF9
```
