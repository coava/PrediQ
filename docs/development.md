# Building and testing PrediQ

[PrediQ](../README.md) · [Quick starts](../README.md#use-prediq-in-your-own-project)

## 🛠️ Building from source

Run `make` or `make help` from the repository root for the full command list. Try `make demo` for an offline check, `make rust` or `make csharp` for a visible Chrome demo, and `make test-browser` for headless checks in both languages.

```powershell
make record URL=https://example.com/ OUT=target/example
make replay OUT=target/example
make verify OUT=target/example
```

Choose a new output directory for each recording. Use `QUERY=proposal.json` with `make verify` to check a different query against the saved answer.

## Test and push from local-dev

Run the local checks first. Use a logged-in, unlocked Windows x64 desktop with Chrome, ChromeDriver, Rust with Clippy and rustfmt, .NET 11, uv and PowerShell 7.3 or newer. Keep the temporary WPF windows unobscured.

```powershell
make test-all
```

This runs the Rust build, workspace tests and lint, Chrome integration checks, Python wheel tests, Selenium and Playwright examples and tests, Windows UI Automation fixtures and clean NuGet consumer tests. It stops on the first failing command. Benchmarks, macOS validation and the live model server test are separate. Firefox checks depend on the optional driver setup.

After reviewing the changes, run the following command from `local-dev`.

```powershell
make git-push "Add scoped Windows controls"
```

This stages **all** changes with `git add -A`, commits the message, pushes `local-dev` directly to `origin/main`, checks out `main`, runs `git pull` using its configured upstream and returns to `local-dev`. A failed commit or push stops the sequence. If pull fails, the helper still attempts to return to `local-dev`. A successful remote push stays in effect.

Use a single quoted argument for the message. For messages that Make might interpret as flags or assignments, use `make git-push COMMENT="Fix x=y"`. The push target does not run tests or change versions or tags.

## 📊 Benchmarks and query diagnostics

- `make explain` prints a local CDP plan and 30 warm lookup timings summarized as median and p95.
- `make conformance` runs the workspace tests and the Rust and C# headless Chrome checks.
- `make benchmark` uses uv, Python 3.12 and Chrome. See [protocol and results](../benchmarks/README.md).
- `make benchmark-scale` writes native CDP timing and plans for 10 through 24,998 table rows to `target/scale.json`.
- `make benchmark-real` measures visible links on `URL` (default https://example.com/) via Rust CDP without clicking.

The [Rust optimizer](../crates/prediq-optimizer/src/lib.rs) caches structural plans for the DOM evaluator. It narrows scans by mandatory tag, ID, class and attribute constraints, then checks the full query. A single terminal filter after typed conditions can use a bounded candidate view. Optional reads use a projection. Pure callbacks and complex combinations retain the full snapshot fallback.

## C# package checks

`make pack-csharp` builds five local packages and creates `target/PrediQ-0.3.0-win-x64.zip`. `make test-packages` builds and validates that ZIP in separate consumer projects outside the checkout. It also runs from `make test-all`. These targets never upload packages or overwrite the repository download.

To verify the exact [repository download](../packages/nuget/0.3.0/PrediQ-0.3.0-win-x64.zip), run the following on Windows x64 with .NET 11, Chrome and a visible desktop.

```powershell
pwsh -File sdk/csharp/Test-Packages.ps1 -Archive packages/nuget/0.3.0/PrediQ-0.3.0-win-x64.zip
```

The tests check package IDs, dependency lists, versions, both license files, package READMEs and native DLL hashes. They compile a standalone builder example, run the CDP, Selenium and Playwright workflows, and use a disposable WPF app for Windows UI Automation. Selenium and Playwright restore third-party packages from the public feed. For source projects, the Selenium adapter now lives at [PrediQ.Selenium](../sdk/csharp/PrediQ.Selenium/PrediQ.Selenium.csproj).

## ⚙️ Implementation

[The core](../crates/prediq-core/src) owns snapshot validation, the v1 expression tree, the reference interpreter and resolution. [The Rust API](../crates/prediq/src) provides builders and the in-memory page. Cargo generates common string, position, flag and relationship methods from the [query schema](../protocol/query-v1.schema.json). Semantic helpers and combinators compose those primitives in Rust.

[Fixtures](../conformance) are JSON arrays in document preorder. Each record needs a unique `id`, a `tag` and, except for the root, a `parent` identity. DOM attributes go in `attributes`. Supply rendered `text` for each node, including aggregate text for containers. The capture provider supplies `visible` and `enabled` (both default to true), optional form `value` and optional `bounds`. Text defaults to an empty string. The reader normalizes whitespace and excludes password and file input values. Default limits are 100,000 nodes and 32 MiB of encoded JSON.

The snapshot backend interprets every query locally in one attempt. Projected reads restrict the callback's inputs within an already loaded snapshot.
