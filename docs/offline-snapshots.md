# Offline queries and verification

[PrediQ](../README.md) · [Quick starts](../README.md#use-prediq-in-your-own-project)

## Try the offline example

Run `cargo run --locked --example why` from the repository root. The [Rust example](../examples/why.rs) starts **before** the $250 refund, when both Alex Smiths have a button. It also includes Pat Kim's $120 order. The name is ambiguous, the email selects `r2-refund`, and two orders meet the manager approval rule.

Here is how the example reuses a Rust function to find refunds over $100.

```rust
fn needs_manager(cents: &str) -> bool {
    cents.parse::<u64>().is_ok_and(|c| c > 10_000)
}

let big = row().reads([prediq::attr("data-cents")]).filter(|f| {
    matches!(&f["data-cents"], Literal::String(c) if needs_manager(c))
});
let refunds = page.find_all(button("Refund").in_row(big))?;
```

## 🔍 Save a capture and verify a proposed query

Try the checked-in customer example offline first. Substitute a proposed query for `alex.query.json` to test whether it finds exactly `alex-edit`.

```powershell
cargo run --locked --example replay -- conformance/customers.json conformance/alex.query.json conformance/alex.answer.json
```

Run from the workspace root. Choose a new directory for each recording. Omitting the output directory runs the same checks in temporary storage. Saved files can contain sensitive page text, attributes and form data. Review them before sharing.

```powershell
cargo run --locked --example record -- https://example.com/ target/example
cargo run --locked --example replay -- target/example/snapshot.json target/example/query.json
cargo run --locked --example replay -- target/example/snapshot.json target/example/query.json target/example/answer.json
```

The [recorder](../examples/record.rs) captures visible link identities from the entire document, saves the query, snapshot, explanation and answer, then verifies a disk round trip. Review the reference answer before treating it as ground truth. Pass a replacement query file in the second argument of [replay](../examples/replay.rs) and keep the trusted answer separate. The checker returns `AnswerMatched` (exit 0), `AnswerMismatch` (exit 1) or an error such as `SnapshotMismatch` (exit 2). It never opens a browser. Compare two snapshot files with a normal text diff. IDs are local to one capture. A SHA-256 fingerprint binds the answer to that exact normalized tree.

Rust exposes `Request::from_json`, `Request::to_json`, `Browser::capture`, `Snapshot::save`, `Snapshot::load`, `replay` and `check_answer`. Use `Browser::explain` or C# `page.ExplainJson(query)` for live JSON including hybrid callback counts, strategy, snapshot bytes and timing. Explanations run the callback once per candidate without returning handles or performing lookup revalidation. Browser requests count evaluator calls, excluding runtime installation. Use `Report::to_json` for offline explanations. Errors expose `code()` and `to_json()`. The CDP C# adapter exposes `page.Request(...)`, `PortableQuery.FromJson`, `page.ExplainJson(...)`, `browser.Capture()`, `Snapshot.Load`, `Save`, `Replay`, `CheckAnswer` and `QueryException.ToJson()`. See [C# replay checks](../examples/csharp/ReplayChecks.cs). Only typed queries are portable. The [query schema](../protocol/query-v1.schema.json) excludes executable callbacks.

## 💾 Offline Rust snapshots

```rust
use prediq::{Limits, Page, Snapshot, button, cell, row};

fn main() -> prediq::Result<()> {
    let data = include_str!("../conformance/customers.json");
    let snapshot = Snapshot::from_json(data, Limits::default())?;
    let page = Page::new(&snapshot);
    let customer = page.within(row().has_cell(cell().text("alex@example.test")));
    let edit = customer.find(button("Edit"))?;
    assert_eq!(edit, "alex-edit");
    Ok(())
}
```

### Run the snapshot example and Rust checks

Use a stable Rust toolchain with edition 2024 support. From the workspace root, run

```sh
cargo run --locked --example customer
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
```

The example prints `Snapshot identity: alex-edit`. An identity belongs to one snapshot. There is no click or live element handle in this backend.

### Snapshot query behavior

- `Page::at(&snapshot, id)` includes the selected root. Each `within` resolves one visible owner before searching its strict descendants. Duplicate owners raise `AmbiguousMatch` even for collection operations. Scope indices start at zero.
- `find` requires exactly one match. `find_all` preserves document order. `exists` and `count` return aggregates. `explain` reports step counts, callback activity, snapshot size and elapsed time without including query literals.
- `el("input").attribute("name").starts_with("user")` uses a typed attribute test. Use `attr("name", "user")` on the query for exact equality. Rust takes arrays or iterators for `any_of`, `in_` and `reads`.
- `filter` evaluates a synchronous Rust predicate after the step's typed conditions. The view includes the candidate subtree and its ancestor chain. Traversing beyond that view produces `PredicateError`. Use `reads([attr("data-vendor")]).filter(...)` to receive a field map with explicit `Literal::Null` for missing data. See the [invoice tests](../crates/prediq/tests/invoices.rs).
- A pure closure such as `page.find(|e: &ElementView| e.text() == Some("Edit"))` can traverse the full active scope. Callbacks must be deterministic and side-effect free. They are stored locally and require owned captures (`move` for owned variables). Requests containing callbacks cannot be serialized.
