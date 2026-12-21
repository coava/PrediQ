# Native CDP scale checks

`make benchmark-scale` runs two strict Rust queries against the same button in a settled HTML table. Every button has the primary class, the same label and enabled state. Only the last row has a Pending cell. After warm-up, each size runs 30 shuffled pairs with seed 731. Every result must equal the reference button handle. Browser times cover query evaluation. Rust CDP times include request serialization, validation, planning and transport. Browser timer resolution can round short samples to zero.

| 100,000 elements | Baseline browser p95 | Optimized browser p95 | Optimized Rust CDP p95 | Browser target |
| --- | ---: | ---: | ---: | ---: |
| ID | 0.4 ms | 0.6 ms | 3.1 ms | <10 ms |
| Approval | 161.8 ms | 83.0 ms | 85.5 ms | <50 ms |

The row prefilter reduced work on this fixture. Approval still misses the proposed threshold. These are single-machine Chrome measurements using a debug Rust build. The [baseline](results/scale-baseline.json) and [optimized samples](results/scale.json) include raw times and plans. Cross-framework scale comparisons and layout cost breakdowns remain open.

# Settled lookup comparison

Run `make benchmark` from the root with uv and Chrome installed. Selenium Manager may download ChromeDriver for this comparison. The Rust and C# CDP demos remain driverless. The runner builds the Rust native library in debug mode and writes `target/benchmark/{raw.jsonl,summary.json}`. Run `target/bench-env/Scripts/python.exe benchmarks/run.py --development --reps 1` for a short Windows smoke test after setup.

[Manifest](manifest.json) · [Fixtures](fixtures.py) · [Solutions](solutions.py) · [Recorded summary](results/summary.json) · [Raw samples](results/raw.jsonl)

The source links identify the original expressions. See the [case catalog](../docs/PrediQ%20-%2050%20Real-World%20XPath%20Expressions%20vs%20Playwright%20and%20Typed%20Queries.md) for context. Reproductions are local HTML. Each target is marked independently, then markers are removed before lookup. A unique target, no target and two targets require exact ordered node identities. No actions run. Cases use the base page, a wrapper, reordered controls, absence and ambiguity. Eight cases per group are development and two are held out.

All methods use the same Chrome tab. Selenium runs the original XPath, Playwright connects via CDP, and the experimental Python PrediQ adapter calls Rust for planning then sends the shared evaluator through Selenium. This measures Python lookup overhead including transport. Native CDP performance requires a separate measurement. One warm-up precedes 30 timed repetitions with shuffled method order. Timing excludes oracle verification and handle disposal. Failed combinations stay in the denominator and are excluded from latency.

| Method | Passed | Median ms | p95 ms |
| --- | ---: | ---: | ---: |
| Selenium XPath | 250/250 | 3.90 | 4.62 |
| Playwright | 248/250 | 2.95 | 3.82 |
| PrediQ | 250/250 | 4.12 | 4.89 |

All three passed 100/100 intent-preserving changes. The frozen Playwright translations for 27 and 28 used first-match selection and missed ambiguity. Playwright was fastest overall. This run does not establish an optimizer speedup.

Ten invented policies are separate exercises. Each method passed 50/50 supplementary checks. The policy runs include Python computation and PrediQ revalidation. PrediQ used declared projections throughout. The recorded byte count covers projected JSON only. Lookup calls count browser-facing API calls, with another call for policy collection or successful revalidation. Wire bytes and protocol message counts are unavailable. Source permissions, independent answer review, real policy provenance, human readability and debugging trials, large-page and dynamic performance qualification remain open. The fixture results alone cannot establish the full release gate.
