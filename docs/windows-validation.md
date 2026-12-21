# Windows UI Automation validation

Run on an interactive, unlocked Windows x64 desktop. The fixture opens two temporary WPF windows and checks control identity and action counts. Keep the windows unobscured. Leave the mouse, keyboard and other applications alone until it finishes. Desktop activity can cause an occasional failure such as `StaleSnapshot`. The Rust example's action mode runs only against a uniquely named test window.

```powershell
dotnet run --project conformance/native-csharp -- windows rust measure
pwsh -File sdk/csharp/Test-WindowsConsumer.ps1
```

The second command builds a private local NuGet feed and runs the C# fixture outside the checkout with a fresh package directory. It verifies the native DLL against the package. No upload is involved.

## Coverage

- Verify native results, explicit root inclusion, strict scopes, relationship callbacks and duplicate names. A button and its text child can share a name.
- Require exactly one Save activation per successful adapter invocation. Reject missing, ambiguous, disabled, unsupported and replaced targets. Keep a second window out of scope.
- Read and edit Unicode text through ValuePattern. Reject password reads and read-only edits.
- Exercise a delayed control, property-only changes, cancellation, a detached root, window closure and bounded captures in C#.

## Additional release checks

Run `make test-all` to build a fresh wheel and include the Python UIA probe alongside Rust and C#. The WPF provider deliberately fails a read and actions, changes a field to password mode during a read and replaces a button. The Python probe checks native identity, ambiguous scopes, protected and read-only controls, cancellation, Unicode fill and one scoped activation. The WPF host verifies the resulting value and click count.

Run `dotnet run --project conformance/winforms` for a separate WinForms process. Rust checks duplicate controls, native re-rooting and cancellation. C# checks duplicate rejection, Unicode fill and Save, queues cancellation while the provider pauses for 750 ms, and verifies the root becomes stale after process exit. This fixture places a small foreground window near the upper left during the test. Obstructing it can correctly cause NotVisible. A finite pause cannot establish behavior with a permanently hung provider.

Run `make test-windows-stress` for repeated searches and subscription checks. On this Windows x64 host, one 60-iteration WPF run recorded these process-level measurements.

| Adapter | Handles before → after | Private bytes before → after | Active subscriptions after |
|---|---:|---:|---:|
| Rust | 224 → 224 | 2,916,352 → 3,112,960 | Unmeasured |
| C# | 731 → 723 | 87,289,856 → 97,013,760 | 0 |

A short run detects gross handle growth. Both processes used more private memory by the end. Repeat over longer periods and investigate trends before release.

## Local timing sample

Windows build 26200 x64, WPF, .NET 11.0.1, PrediQ.Windows 0.2.0, debug build. Two tree sizes, 20 warm lookups per case. Each returned the expected native control. The first lookup in this table follows fixture setup and identity verification, so it is not a cold process start.

| Lookup | Extra text controls | First | Median | p95 | Walker calls | Requested properties | Managed bytes per lookup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Native, group already located | 0 | 6.44 ms | 4.46 ms | 5.22 ms | — | — | 104,352 |
| PrediQ from window | 0 | 156.89 ms | 140.14 ms | 168.80 ms | 116 | 754 | 3,354,005 |
| Native, group already located | 100 | 3.73 ms | 3.60 ms | 7.44 ms | — | — | 104,335 |
| PrediQ from window | 100 | 618.38 ms | 620.48 ms | 665.07 ms | 516 | 3,354 | 15,949,624 |

The native comparison starts from a known group and runs one filtered lookup. PrediQ resolves that group from the window and verifies two captures. These workloads differ. The counters measure client tree-walker calls and requested cache properties, not all COM traffic. Allocations include the fixture in the same process. Prefer a small explicit root when the application already supplies one.

## Remaining release evidence

Coverage is limited to WPF and WinForms on one host. Third-party provider failures, access denial, indefinite stalls, prolonged handle and memory behavior, cold process startup and complete provider traffic remain open. Cancellation cannot interrupt an in-flight COM call. Keep this adapter in preview until the outstanding checks in sections 2.13 and 6.3 pass.
