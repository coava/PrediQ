# PrediQ 0.3.0 developer preview for .NET 11

[Download all five packages](PrediQ-0.3.0-win-x64.zip?raw=true) · [Install an adapter](../../../sdk/csharp/README.md) · [Repeat the checks](../../../docs/development.md#c-package-checks)

Extract the ZIP and keep the included `NuGet.Config` next to its `packages` folder. The packages are distributed in this repository. No NuGet.org account or local Rust build is required. Selenium and Playwright still need their external packages and browser installation.

This download was updated on 2026-12-20 with [shadow root and frame steps](../../../docs/browser-automation.md#shadow-roots-and-frames). The version number is unchanged, so NuGet reuses an earlier 0.3.0 from its cache. If you installed one, delete the `0.3.0` folders under `prediq` and `prediq.*` in the folder shown by `dotnet nuget locals global-packages --list`, then restore again.

[Python wheel](../../python/0.3.0/README.md) · [Adapter guide](../../../docs/native-interop.md)

## Local validation

Tested on Windows x64 with .NET SDK 11.0.101 and Chrome 159.0.8154.112. Each package was restored directly into a separate application with an empty dependency cache. The checks run against the extracted ZIP.

| Entry package | Verified |
| --- | --- |
| PrediQ | Standalone typed builders, relationships and embedded browser evaluator |
| PrediQ.Cdp | Windows runtime, query and projection parity, snapshot replay, shadow roots, frames, ambiguity, redaction, limits, stale elements and closed sessions |
| PrediQ.Selenium | Selenium.WebDriver 4.55.0, driver and element roots, shadow roots, order, callbacks, protected fields, timeout, frame removal, navigation, closed sessions and a single save |
| PrediQ.Playwright | Microsoft.Playwright 1.66.1, native locators, shadow roots, pinned handles, strict scopes, callbacks, ordered collections, navigation, cleanup and a single save |
| PrediQ.Windows | WPF fixture, native UIA identity, scoped actions, value editing, cancellation and closure |

The browser packages use the v1 query protocol. CDP also tests v2 projections. Live Playwright locators accept portable queries only. Windows uses v1 semantic queries and remains a [desktop preview](../../../docs/windows-validation.md). Local checks do not certify other browsers, operating systems, prolonged resource use or a hosted CI run.

## Download integrity

Compare `Get-FileHash .\PrediQ-0.3.0-win-x64.zip -Algorithm SHA256` with this digest.

```text
E460C53124D274688CC3D117097640A3D206F78CE48E22CDFCE94E539070B4C1
```
