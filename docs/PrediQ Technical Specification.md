# PrediQ — Query UI elements in your own language

**Technical specification · Working draft 0.13 · Updated December 22, 2026 · Rust-first browser and desktop automation**

**Stop writing XPath. Start writing code.**

PrediQ brings LINQ-style queries to browsers, Windows desktop applications and macOS applications. Rust defines the reference semantics and implements the shared native browser backend. The Chrome DevTools Protocol (CDP) is the primary transport for Chrome and Edge. WebDriver is an optional compatibility backend. C# is the first external binding, followed by Python, TypeScript and Java. Each browser, adapter and binding qualifies independently. The design targets below do not imply released support.

> **PrediQ has two pure, composable query forms, predicates (`T → bool`) and projections (`T → Q`), each typed, hybrid or lambda. Actions are separate, typed, non-composable terminal operations on one resolved element.**

A predicate decides which elements qualify. A projection decides what values to return from them. `Filter` filters and `Select` extracts. An explicit action such as `Perform(Click())` changes application state after resolution. The query planner never performs actions.

`find(predicate)` resolves one element. A predicate takes one of three forms:

- **Typed query.** Composable operators describe where the element is, such as `button("Edit").in_row(row().has_cell(cell().text(email)))`. PrediQ sees the whole structure before execution and can always push it down to the browser or the platform's accessibility API.
- **Hybrid query.** A typed query with a native callback attached to one of its steps through `filter`. The typed part runs natively. The callback runs in the host language on surviving candidates only. Developers can optionally declare callback inputs using `reads(...)`.
- **Pure lambda.** Any trusted Boolean function over a read-only element. It always runs, through bounded local evaluation.

In C#, expression lambdas passed to `Find` and `Within` are a typed form: the compiler supplies an expression tree, which the SDK lowers to the same portable tree. This release does not convert lambdas to typed or hybrid queries in other languages. The engine handles element discovery, scope, retries and ambiguity for all three forms.

**Design commitments**

- **Use the language developers already know.** Typed queries are ordinary method calls with IDE completion. Business rules stay in lambdas, named functions or reusable application code, attached through `filter`. A separate query language and AI are optional.
- **Describe where with types, decide whether with code.** Typed operators state structure and are always optimizable. Callbacks state eligibility and keep the full power of the host language.
- **Separate language support from framework support.** Keep element semantics and query outcomes consistent across SDKs. Within a language, reuse predicates across adapters. Each adapter owns transport and reference conversion. Rust owns native CDP sessions and actions. External frameworks retain ownership of their sessions and actions. Require parity fixtures for each advertised combination.
- **Make execution transparent.** A valid callback remains usable when optimization fails. Show the chosen plan, its cost and any local fallback. Never silently choose among ambiguous matches.
- **Measure the benefit.** Test whether developers can identify, change and debug complex rules more easily than with existing locators. Include cases where ordinary locators are already concise.

## 1. One task across languages

Open Edit for the customer with the given email. Resolve the row first, then its button. Each step must identify exactly one visible element. The examples assume a page adapter attached to an existing session and a single customer table.

### Rust reference API

```rust
let customer = page.within(row().has_cell(cell().text("alex@example.test")));
let edit = customer.find(button("Edit"))?;
edit.click()?;
```

The following desktop example assumes an already selected application window. Run the same typed query on Windows and macOS fixtures that expose a named Save button.

```rust
let save = window.find(button("Save"))?;
save.activate()?;
```

An ordinary Rust closure is also accepted and always takes the local callback path. Every SDK names the callback step `filter`.

```rust
let edit = customer.find(|e: &ElementView| {
    e.tag() == Some("button") && e.text() == Some("Edit")
})?;
```

### Python

```python
email = "alex@example.test"

customer = row().has_cell(cell().text(email))
edit_button = page.within(customer).find(button("Edit"), timeout=3)
edit_button.click()
```

### C# (.NET)

C# expression lambdas are a typed form. The SDK lowers the expression tree to the same portable tree the builders produce. The builder API is also available.

```csharp
var email = "alex@example.test";
var button = page
    .Within(row => row.Tag == "tr" && row.Cells.Any(cell => cell.Text == email))
    .Find(e => e.Tag == "button" && e.Text == "Edit", timeout: TimeSpan.FromSeconds(3));
button.Click();
```

### TypeScript

```typescript
const email = "alex@example.test";
const editButton = await page
    .within(row().hasCell(cell().text(email)))
    .find(button("Edit"), { timeoutMs: 3000 });
await editButton.click();
```

### Java

```java
String email = "alex@example.test";
var editButton = page
    .within(row().hasCell(cell().text(email)))
    .find(button("Edit"), Duration.ofSeconds(3));
editButton.click();
```

Builders in every SDK are generated from the portable query schema in section 2.7, with casing adapted to each language.

### Common acceptance test

Start with two rows, each containing an Edit button. Put Alex second. Reverse the rows, move the email column and wrap the button label in a span. The same query must open Alex's editor. Duplicate Alex's row and remove the second Edit button. The scope is still ambiguous, so resolution must stop before the button search. Run this case in every SDK with the typed query and with an equivalent pure lambda.

### More predicate examples in Python

```python
# Find a control by the label that precedes it under the same parent.
username = page.find(el("input").preceded_by(text("Username")))

# Find all enabled buttons inside a dialog.
buttons = page.find_all(el("button").enabled().inside(el("dialog")))

# Use a project-specific function on surviving candidates.
def valid_customer_id(value):
    return value.startswith("C-") and value[2:].isdigit()

ids = page.find_all(
    el("input").filter(lambda e: valid_customer_id(e.value or "")))

# A pure lambda always runs, through bounded local evaluation.
custom = page.find_all(lambda e: my_completely_custom_rule(e))
```

### Reusing an application rule

In this fixture, invoice rows expose a canonical integer amount in cents and a vendor code. The same policy can run in application code, unit tests and UI discovery. Capture the policy inputs once per lookup so retries see the same business rules.

```python
def requires_approval(vendor, cents, trusted, limit):
    return vendor in trusted and cents > limit

trusted = frozenset({"ACME", "NORTH"})
limit = 1_000_000

def eligible(row):
    raw = row.attributes.get("data-cents", "")
    return (raw.isascii() and raw.isdecimal()
            and requires_approval(row.attributes.get("data-vendor"), int(raw), trusted, limit))

approval_button = button("Approve").enabled().in_row(
    row().attr("data-status", "pending").filter(eligible))

page.find(approval_button).click()
```

The typed conditions run in the browser. The callback receives a bounded view of each surviving pending row, captured in one batch (strategy 3b). A row at the limit is ineligible. A second qualifying row must produce AmbiguousMatch. The rule has no dependency on browser objects.

The same rule can declare its inputs explicitly. Both forms must select the same targets.

```python
def eligible_fields(f):
    raw = f["data-cents"] or ""
    return (raw.isascii() and raw.isdecimal()
            and requires_approval(f["data-vendor"], int(raw), trusted, limit))

pending = (row().attr("data-status", "pending")
           .reads(attr("data-vendor"), attr("data-cents")).filter(eligible_fields))
page.find(button("Approve").enabled().in_row(pending)).click()
```

## 2. Hybrid execution engine and query optimization

Build the Rust core from scratch. Use the old C# prototype only as a reference for use cases. Rust owns the portable optimizer and reference interpreter. TypeScript supplies a versioned JavaScript evaluator for the browser. Package the required native libraries with each SDK. Browser users need no separate Node.js service. Sections 2.1–2.8 use browser examples. Sections 2.9–2.12 define platform integration.

### 2.1 How a query becomes a plan

1. **Build.** Typed queries produce the predicate tree directly, with no source analysis. C# expression lambdas produce it through an expression-tree visitor. A `filter` callback stays a host-language node attached to its step. A pure lambda is a single opaque callback over the active scope. Bind query values once per invocation. This release does not analyze lambda source in Rust, Python, TypeScript or Java.
2. **Represent.** Encode typed operations as a versioned query with an optional output projection and a predicate tree with typed literals, property reads, comparisons, Boolean groups, quantifiers, relationship steps and scope steps. An opaque callback stays in its host language. Agent input is restricted to validated trees with limits on depth, operators and size. PQL can later compile to this same tree.
3. **Plan.** Derive necessary candidate conditions, estimate browser work and transfer size, and select a valid strategy below. Prefer a simple direct lookup when it meets the contract. Consider scope size, selectivity, relationship traversal, layout reads and transfer cost. Avoid a full preliminary scan just to estimate cost.
4. **Execute.** Use a fixed evaluator with query values passed as data. Evaluate a live browser plan synchronously in one attempt. Never concatenate user input into executable code. Use native DOM APIs without XPath, including root discovery.
5. **Resolve.** Enforce scope uniqueness, visibility, identity and document order. Return only the output required by the terminal operation. Keep all browser actions separate from evaluation.

### 2.2 Execution strategies

| Strategy | When to use it | Browser work and transfer |
| --- | --- | --- |
| 1. Native selector | A typed query, or its candidate step, can be expressed exactly with native DOM operations such as tag, class, ID or attribute tests. | Find candidates within the root. Check visibility and cardinality. Return references, projected values or an aggregate in one request. |
| 2. Browser predicate | Every remaining typed condition has verified browser semantics, including nested relationship tests. | Select candidates and evaluate the portable tree against the live DOM in one request. Return results and bounded diagnostics. |
| 3. Partial snapshot | The developer explicitly declares inputs through `reads(...)` or the SDK proves the complete dependency set. | After the typed conditions, capture just those values and the opaque identities of surviving candidates and scopes in one batch. Evaluate locally. Revalidate dependencies and materialize selected references in at most one further batch. |
| 3b. Pre-filtered capture | The default for a `filter` callback, whose inputs are unknown. | After the typed conditions, capture a bounded view of each surviving candidate: its subtree and its ancestor chain within the active root. Evaluate locally. Materialize as in strategy 3. |
| 4. Host-language fallback | Automatic for pure lambdas and for C# expression lambdas containing unsupported nodes. Also available for explicit offline inspection. | Capture the bounded search root once per attempt. Evaluate locally against immutable views. Offline lookup returns snapshot identities. Offline extraction returns values. |

**Any valid developer predicate must run.** Accept any trusted, synchronous, deterministic, side-effect-free Boolean callback over the exposed element model, including closures, named functions, library calls and lambdas whose source is unavailable. Optimization comes from the typed part of a query. The reference semantics of a callback are those of calling the original function in its host language on immutable element views.

Automatic planning uses the strategies supported by the installed SDK and adapter. A pure lambda selects strategy 4 before invoking the callback: capture the full active scope, evaluate the original callback locally and apply the same identity checks as strategy 3 for live results. A C# expression lambda is lowered only when every node is supported. Otherwise the SDK compiles it, runs it through strategy 4 and reports the first unsupported node. Never reject a valid predicate because it cannot be lowered. Never retry a callback exception as an optimization failure.

Expose the fallback reason, scope size, bytes and timing through explain and query telemetry. Preserve node and byte budgets. Resource exhaustion, stale state and user-code errors have distinct diagnostics. Never treat incomplete data as a match or an empty result. Agent queries remain restricted to validated data. Offline evaluation never returns live handles.

### 2.3 Predicate pushdown by example

```python
page.find(
    el("button").has_class("primary").text("Approve").enabled()
        .in_row(row().has_cell(cell().text("Pending"))))
```

The planner can start with `button.primary`, check rendered text and enabled state in the browser, then inspect cells owned by the nearest row. Cache row membership within the attempt so several buttons in one row share the work. The browser returns the unique match or a cardinality error. No row text or page snapshot needs to cross the browser boundary.

```python
page.find_all(
    el("input").filter(lambda e: valid_customer_id(e.value or "")))
```

The browser finds visible inputs and captures a bounded view of each in one batch. Python runs the validator locally in document order. An input has no subtree, so the capture is small. Written as a pure lambda, the same rule would run through strategy 4 over the whole scope.

#### Optional callback inputs

Omitting `reads(...)` preserves the ordinary callback API. When inputs are unknown, capture a bounded view in one batch (strategy 3b). A pure callback can use strategy 4. Never fetch fields lazily across calls.

An explicit declaration applies only to the immediately following callback. Use `.reads([...]).filter(...)` in Rust and `.Reads(...).Filter(...)` in C#. An unfinished declaration cannot be executed. The callback receives a read-only projection keyed by member or attribute name. Protocol v1 supports `tag`, `text`, `name`, `value`, `enabled`, `visible`, `child_index`, `type_index` and explicit HTML attributes. Attribute keys use lowercase HTML names.

- Reject an empty declaration, unknown member, invalid attribute name, duplicate key or collision such as the value member and the value attribute before searching. Use compile-time checks where possible and otherwise raise `InvalidQuery` with an actionable reason.
- An undeclared lookup raises `PredicateError` with the offending key, step and candidate context even if a lookup helper supplies a default or the callback catches the error. Discard the callback result. Never retry with a wider view or turn a violation into a missing match.
- A declared attribute may legitimately be absent. Return null in that case and preserve an empty string as a separate value. Exclude protected values. A declared field may go unused on a short-circuited branch. An incomplete capture is an error.
- Prefer strategy 3 when supported. For unsupported query shapes, a bounded local capture must enforce the same projection and report the actual capture strategy. Verify identity and declared values before returning live references.

For a pure lambda, `explain` may suggest an equivalent typed or hybrid query. PrediQ never rewrites a lambda automatically in this release.

#### Output projections with `Select`

Attach a projection to the query **before** `Find` or `FindAll` executes. This lets the provider fetch all required fields for all qualifying rows in one batch. Iterating over materialized live references and reading each field separately can require a browser call per field per row. `Select` must avoid that pattern.

| Form | Proposed C# | Execution |
| --- | --- | --- |
| Typed | `page.FindAll(Row().Select(Text()))` | Push the field read into the provider and return ordered strings. |
| Hybrid | `page.FindAll(Row().Select(Text().Then(Normalize)))` | Fetch the same strings in one batch. Invoke the trusted host function on each string in order. |
| Lambda | `page.FindAll(Row().SelectCallback(e => Summarize(e)))` | Evaluate locally over immutable element views from a single bounded capture. |

C# `Select` also accepts expression trees. For a data-only result type, the following query requires two fields per row.

```csharp
var customers = page.FindAll(Row().Select(e => new Customer {
    Name = e.Text,
    Id = e.Attr("data-id")
}));
```

Lower supported member reads and record initializers to a typed projection. Materialize the result type in the host. Never send CLR type names, constructors or delegates to the provider. Only lower expressions whose semantics can be preserved. Otherwise use the original trusted expression locally on immutable views and explain the fallback. Never run a constructor or accessor to infer dependencies.

**Capture and composition rules**

- `reads(...)` declares callback inputs. `Select` defines the public result. Plan the union of predicate dependencies and output fields, deduplicate shared reads and keep each callback's declared access restrictions intact. A result field does not grant a predicate permission to read it.
- Capture membership and output values atomically within one attempt. When eligibility requires host work, include output dependencies in the same capture as the predicate inputs. Discard failed attempts in full. Never combine rows from separate attempts or fetch missing fields lazily. Use an equivalent consistent snapshot fallback or report `UnsupportedCapability` if consistency cannot be guaranteed.
- Resolve scopes and filter before producing results. Check uniqueness before invoking a `Find` projection callback. `FindAll` maps every match in document order, preserving duplicate values and nulls. Run each `Then` stage in declared order. A projection cannot change membership, scope or cardinality.
- The first projection version returns values only. Portable outputs are section 2.7 scalars or named records of those scalars. Host code may construct equivalent value objects. Never return an element, view, handle or a container holding one. Use relationships and scopes for element navigation. Exclude password and file-input values from every path.
- Projection callbacks are synchronous, deterministic and side-effect free. A failed conversion or thrown callback aborts the whole result with `ProjectionError` and the step and candidate context. Preserve the cause locally. Never return partial data or retry a user-code error.

### 2.4 Correctness constraints

- Typed conditions are declarative: pure, total and order-free. The planner may reorder them within a step. A `filter` callback runs only after every typed condition of its step has passed, on surviving candidates in document order. Pure lambdas run unchanged, so their host-language semantics are preserved by construction.
- A candidate filter must contain every possible match. For `any_of(button(), link())`, use both candidate sets or a wider scan. Never push just one branch. A negation does not imply a positive selector.
- C# expression lowering must preserve missing values, null propagation, Unicode comparisons, whitespace normalization and numeric semantics. Lower only nodes with documented equivalents. Never execute developer callbacks on symbolic placeholders to guess their meaning.
- Match the root itself when eligible. Escape selector literals and verify equality where native matching rules differ. Duplicate IDs must still trigger ambiguity. A single-result lookup may stop at the second match once ambiguity is certain. Exact counts and ordered collections require complete evaluation.
- Host callbacks must be synchronous, deterministic and side-effect free. Predicates return a Boolean. Projections return values. Evaluate projected data from one consistent capture. Revalidate node identity, scope and relevant state before returning live references. Invalidate on replacement or changed dependencies. Never rebind by row position.
- Enforce configurable node and byte limits on both snapshot paths. Raise `SnapshotLimit` on overflow. Truncation cannot establish uniqueness or absence. Exclude password and file-input values. Release temporary handles after resolution.

### 2.5 Dynamic pages and waiting

Cache compiled plans by expression shape, adapter capabilities and predicate version. Rebind query parameters on each invocation. Never cache resolved matches across calls. Keep element indexes optional, document-scoped and measurable. Discard runtime state on navigation or frame replacement.

For waits, evaluate immediately. Where supported, install a scoped MutationObserver before the initial evaluation, coalesce related mutations and reevaluate when relevant dependencies change. Property-only updates, stylesheet changes and layout changes can escape mutation observation. Retain bounded polling as a backstop. Disconnect observers and cancel timers on success, timeout, cancellation, navigation or error. A wait may involve multiple attempts. Measure runtime installation separately from steady-state queries.

### 2.6 Explain the plan

`page.explain(predicate)` reports the execution strategy, candidate selector, pushed conditions, host-only work, the number of candidates reaching each callback, fallback reason, candidate and match counts, transferred bytes, browser requests and timing. Label estimates separately from observations. Redact literals and omit raw page data by default. Example output for the approval query on a hypothetical fixture follows.

```text
Strategy          Browser predicate
Candidate scan    button.primary       120
Text and enabled                        12
Row contains Pending                     1
Browser requests                         1
Snapshot bytes                           0
```

For projected queries, report output shape, capture strategy, rows projected, captured bytes, provider calls and host transform counts. Redact extracted values. Explaining a query never dispatches an action.

### 2.7 Portable query protocol

Use versioned JSON Schema for a language-independent intermediate representation (IR). The wire format is internal. Developers author typed queries in their own language, and every SDK's builders are generated from this schema. For example, Python's `el("button").text("Login")`, Rust's `el("button").text("Login")` and the C# expression lambda `e => e.Tag == "button" && e.Text == "Login"` produce the same request. Callbacks are represented by opaque handles that never leave the host process.

```json
{
  "version": 1,
  "operation": "find",
  "scopes": [],
  "predicate": {
    "op": "and",
    "args": [
      { "op": "eq", "left": { "field": "tag" }, "right": { "type": "string", "value": "button" } },
      { "op": "eq", "left": { "field": "text" }, "right": { "type": "string", "value": "Login" } }
    ]
  }
}
```

- **Scopes.** The adapter supplies the initial root separately. Evaluate the ordered scope predicates with strict uniqueness before the terminal predicate. Each nested quantifier binds its own current element. Preserve argument order and short-circuit evaluation. A scope entry is either a predicate or a boundary step, described in section 3.2.
- **Values.** Version 1 supports Boolean, string, null and exact integers from −(2⁵³−1) through 2⁵³−1. Preserve empty strings separately from missing attributes. Compare well-formed Unicode strings exactly after the field-specific normalization in section 3. Use local evaluation for unproven conversions, culture-sensitive comparisons or arithmetic that may lose precision.
- **Results.** Return an operation-specific result or a stable error code with the failing scope index or terminal step, plus bounded diagnostics. Associate a live capture with its attempt. Persist the root identity, ordered node identities, relationships and captured fields. Distinguish an omitted field from a captured null. Live framework references travel through the adapter separately from serialized records.
- **Compatibility.** Verify protocol version, supported operations and snapshot fields during runtime installation. Cache capabilities only for that runtime instance. Include SDK, adapter, runtime and protocol versions in diagnostics. Reject an incompatible bundle with `ProtocolMismatch`. For an unsupported optimization, use a compatible local capture when available. Reject malformed or unsupported agent requests before execution. Never deserialize executable host code.

#### Versioned projection and action contracts

Keep existing query-v1 requests and answers compatible. Introduce query-v2 for projected queries. Its `select` member belongs to the portable query, independently of adapter capture metadata. Support one field or a nonempty ordered list of uniquely named fields. For example, the record projection above has this output descriptor.

```json
{"select":{"kind":"record","fields":[
  {"key":"Name","source":{"field":"text"}},
  {"key":"Id","source":{"field":"attr","name":"data-id"}}
]}}
```

A scalar uses `{"select":{"kind":"scalar","source":{"field":"text"}}}`. Validate field descriptors, aliases, size and complexity before execution. Accept projections on `find`, `find_all` and their explanations. Reject projections on scope predicates, counts and existence checks. Preserve shape, field order and types across round trips. A hybrid's typed prefix may travel as data. Its host transform is never part of a portable request or standalone replay.

Define a separate action-v1 schema for a single terminal command. Initial command objects are `{"version":1,"op":"click"}`, `{"version":1,"op":"clear"}` and `{"version":1,"op":"fill","text":"x"}`. Fill replaces editable text. Bind one live target separately at dispatch. Reject unknown operations, extra properties, missing or mistyped arguments, action lists, callbacks and embedded scripts. Redact input payloads from diagnostics. Action objects are invalid in query trees and offline replay.

#### Portable artifacts and replay

Treat serialization, diagnostics and deterministic replay as foundation requirements for every binding. Rust owns validation of the [portable request schema](../protocol/query-v1.schema.json) and [snapshot schema](../protocol/snapshot-v1.schema.json). A typed request must encode, decode and re-encode without losing operation, ordered scopes, predicate semantics, output projection or literal types. Reject unsupported versions, invalid schemas and complexity violations before offline execution. Local callbacks cannot cross the wire. Adapter-specific capture instructions, including an ordered list of projected fields, are transport metadata and must never authorize executable agent input.

Emit versioned JSON diagnostics with a stable `code`. Use `NoMatch`, `AmbiguousMatch`, `PredicateError`, `ProjectionError`, `InvalidQuery`, `ProtocolMismatch`, `SnapshotLimit` and `StaleSnapshot` for the corresponding failures. Identify the failing scope or terminal step when applicable. Redact raw field values and query literals by default. Explanations include backend, ordered steps, strategy, candidate and match counts, elapsed milliseconds and snapshot bytes. A non-unique terminal explanation reports `MultipleMatches`. A non-unique scope reports `AmbiguousMatch` and stops the search.

Canonical snapshot v1 is UTF-8 JSON with LF endings, a version, a root identity and one node per line in preorder. Persist parent links, typed fields, sorted attributes, normalized text, effective visibility and enabled state, permitted values and bounds. Browser captures assign decimal string IDs in preorder starting at zero. Preserve unique IDs supplied by fixtures. Keep live handles, attempt tokens and clocks out of the file. Identity is local to the recorded tree. Never rebind a live element using a snapshot position.

Bind an answer to the SHA-256 digest of the canonical snapshot and the requested operation. Compare exact ordered identities or the expected failure code and step. An answer for a projected query-v2 request also stores the projected values in result order. Verification requires both the identities and the values to match exactly, including field order, types and nulls. Equal values read from a different element fail. Reject a different capture with `SnapshotMismatch`. Verify proposed queries offline against a separately trusted answer, without actions or browser access. Changing query syntax is allowed. Changing the target, ordering, cardinality or operation must fail. Keep answer files out of agent observations.

### 2.8 SDK capabilities and language bindings

Publish capabilities per SDK version and adapter. A library can ship with native callback support while its typed builders are under development.

| Level | Required behavior | Execution strategies |
| --- | --- | --- |
| 1. Native callbacks | Run pure lambdas over bounded immutable snapshots, enforce scope and identity checks and report capture cost. | 4 |
| 2. Typed queries | Lower typed queries to the portable tree and run `filter` callbacks on surviving candidates. | 1, 2, 3b, 4 |
| 3. Projection | Batch declared callback inputs and typed `Select` outputs. Support hybrid transforms and immutable-view value callbacks. Preserve checked access on fallback. | 1–4 |

Lambda-to-hybrid conversion is not part of any level in this release. C# expression-lambda lowering counts as part of level 2 for the .NET SDK.

| Proposed SDK | Typed form | Callback path |
| --- | --- | --- |
| Rust | Generated builders such as `button("Save")` and `el("td")`. | `Fn(&ElementView) -> bool` for pure lambdas. Use `filter` or `reads([...]).filter`. |
| Python | Generated builders. | `filter(fn)` or `reads(...).filter(fn)`. Any callable for pure lambdas. No source analysis. |
| C# (.NET) | Generated builders such as `Button("Save")` and `El("td")`, and expression lambdas through `Find` and `Within`, lowered by an expression-tree visitor. | Delegates through `FindCallback` and `WithinCallback` for pure lambdas. `Filter(fn)` runs a delegate locally on typed survivors. `Reads(...).Filter(fn)` takes a delegate over a checked projection. Unsupported expression nodes use local fallback. |
| TypeScript / JavaScript | Generated builders. | Synchronous functions on immutable views. Browser transport may be asynchronous. |
| Java | Generated builders. | `Predicate<ElementView>` for pure lambdas and `filter`. |

Further bindings such as Kotlin or Go can use the same protocol. Each SDK documents its mapping for nullable relationships, collection operations, durations, errors and native return types. Cross-language parity applies to shared operations and agreed fixture outcomes. Application functions retain their host language's semantics and stay in that process.

### 2.9 Rust core and platform adapters

Rust owns the shared query semantics. Each adapter describes the tree and operations its platform exposes. The browser sections above describe the DOM implementation. Desktop adapters apply the same scope, cardinality, deadline and error rules to accessibility trees. All examples are proposed contracts.

| Component | Responsibility |
| --- | --- |
| `prediq-core` | Element views, stable identity within an attempt, typed query tree, Serde wire format, reference evaluation, relationships, resolution, deadlines and diagnostics. |
| `prediq-optimizer` | Select safe filters, projections and fallback paths from provider capabilities. Include the selected backend and rejected optimizations in explain output. |
| `prediq` | Public Rust API: generated typed builders, the `filter` callback step and pure closure entry points. |
| `prediq-browser` | Native Rust CDP adapter for Chrome and Edge. WebDriver remains optional and currently covers Firefox. Reuse the versioned browser evaluator across transports. Selenium and Playwright adapters can retain their own sessions. |
| `prediq-native` | Narrow, versioned C ABI for C# to use Rust CDP sessions, typed query execution, batched captures and actions. C# owns delegates and releases native handles. |
| `prediq-windows` | Windows UI Automation (UIA) via the uiautomation crate. Isolate COM initialization, handles, events, property caches and control patterns. |
| `prediq-macos` | macOS Accessibility (AX) via ApplicationServices and Core Foundation. Isolate trust checks, owned references, observers and native actions. |
| `prediq-snapshot` | Bounded immutable views for callback evaluation, deterministic replay and conformance fixtures. |

Use platform-gated dependencies. A browser-only build should not link desktop frameworks. Expose versioned plans, results and opaque handles across bindings. Keep foreign callbacks in their host process and language. Batch element data across the boundary. Do not issue one foreign-function call per property. Evaluate PyO3 for Python, napi-rs for Node.js and a narrow C ABI for .NET. Provide prebuilt artifacts for each supported OS and architecture.

### 2.10 Backend contract and shared element model

Each backend reports capabilities, opens an explicit root, locates candidates, fetches fields in batches where supported, validates identity, observes changes, performs supported actions and releases handles. Scopes cannot cross processes, frames or windows implicitly. Use provider tree order within a single root. Include provider, process, root and lifetime in handle identity. A recycled name or index cannot establish identity.

| Concept | Browser | Windows UIA | macOS AX |
| --- | --- | --- | --- |
| Root | Selected document or element | Process window or element | Application, window or element |
| Role | Verified semantic role where available | Control type | AXRole and AXSubrole |
| Name | Accessible name when supported | Name property | Role-specific title or accessibility label mapping |
| Relationships | DOM parent and children | Control view by default | AXParent and AXChildren |
| Activate | Guarded trusted click (CDP); framework click through adapters | Invoke pattern when available | AXPress when available |
| Read or edit value | Framework form API | Value pattern | AXValue if readable or settable |

Expose role, name, value, enabled state, bounds and relationships when the provider supplies them. Keep DOM tag, CSS classes, UIA AutomationId and AXIdentifier as provider-specific properties. Keep rendered text separate from accessible name. Document each role mapping with fixtures. Preserve unknown values and report UnsupportedCapability for unavailable required operations. Lack of an optimization alone always permits host fallback. Never treat missing state as enabled or assume that an offscreen flag proves visibility. Report coordinate units and origin.

Resolve within an explicit app or window. An action requires a unique, live, enabled target with the requested capability. Recheck identity before dispatch. Surface stale handles, access denial, unavailable providers and uncertain action outcomes separately. Never replay a side effect automatically. Release resources on cancellation, window closure or session end. Native actions are explicit calls by the test author.

#### Terminal actions

`page.Find(Button("Save")).Perform(Click())` dispatches one typed command. Existing `.Click()` is shorthand for that terminal call. Likewise, `page.Find(input).Perform(Fill("x"))` replaces text on one eligible control. Return completion or an explicit failure. No query, next action or element is produced by `Perform`.

Require unique resolution, visibility, enabled state, a live identity and the appropriate capability immediately before dispatch. On ambiguity, absence, replacement or failed preconditions, dispatch nothing. If dispatch may have occurred but completion cannot be confirmed, report `ActionOutcomeUnknown` and never retry automatically.

Actions cannot appear in predicates, projections, `Then`, query plans or collection operations. Do not provide a bulk `FindAll(...).ForEach(Click())` operation. Never reorder, batch, push down or retry side effects. Resolve the next target against current state after any action. Ordinary application code can call element methods directly. There is no lambda or hybrid action form.

### 2.11 Browser, Windows and Mac execution

**Browser.** Rust chooses the plan and runs the fixed evaluator near the live DOM. Launch native CDP sessions with an isolated temporary profile and a loopback connection. Use an explicit tab and frame, isolate evaluator state from page scripts, pass values as data and invalidate element handles on replacement or navigation. Rust owns launch, navigation, input dispatch and teardown for CDP. C# calls the same implementation without a separate browser driver, Selenium or Node.js service. Preserve the request budgets in section 6. Keep native browser menus and file dialogs behind an explicitly selected desktop root.

**Browser activation.** Dispatch trusted browser input to a uniquely resolved, live, enabled target. Revalidate identity and hit testing immediately before dispatch. Suppress mismatched activation events within the guarded document. Report blocked attempts as `StaleSnapshot` and uncertain delivery as `ActionOutcomeUnknown`. Never retry automatically.

**Browser fill.** Chrome, Edge and the optional Firefox WebDriver adapter share one guarded text replacement script. It requires a connected, enabled, visible and editable text control, focuses it, then repeats those checks because focus handlers can change the page. It replaces the value once and emits synthetic `input` and `change` events when the value differs. Report failed checks as `StaleSnapshot`, `Disabled`, `NotVisible` or `NotEditable`. If the control rejects the new value, disappears during the events or the reply is lost, report `ActionOutcomeUnknown`. Errors never include the submitted text. CDP runs the script in an isolated world and WebDriver runs it in the page context. Firefox click and clear use standard WebDriver commands, without the CDP activation guard.

**Windows.** Start with [uiautomation-rs](https://github.com/leexgone/uiautomation-rs) behind the PrediQ adapter. Use native property conditions for proven filters, TreeWalker for relationships and cache requests for batches of properties. Maintain COM ownership on a dedicated automation worker. Use UIA events with a bounded polling fallback. Do not call find_first to establish uniqueness. Treat provider timeouts and inaccessible windows as explicit errors. See [UIAutomation APIs](https://docs.rs/uiautomation/latest/uiautomation/core/struct.UIAutomation.html) and [Microsoft caching guidance](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-cachingforclients).

**macOS.** Check [Accessibility trust](https://developer.apple.com/documentation/applicationservices/1459186-axisprocesstrustedwithoptions) for the calling process before opening the target. If denied, explain which host needs authorization in System Settings → Privacy & Security → Accessibility. Prompt only on an explicit setup request. Recheck trust after the user returns. Use [AXUIElement](https://developer.apple.com/documentation/applicationservices/axuielement) to scope by process ID and window, read supported attributes, batch reads where possible and discover actions. Use AXObserver on a managed run loop with polling for missing notifications. Handle invalid elements, unsupported attributes, unresponsive apps and revoked permission. Exclude protected values. Start with Apple Silicon and qualify Intel separately.

**Desktop planning.** Map strategy 1 to a supported native lookup and strategy 2 to evaluating portable conditions over the provider tree. UIA can push down some filters. AX may require scoped traversal. Strategies 3 and 4 use projected or bounded local views. Count native calls, transferred properties, capture cost and lockups separately from browser requests. Keep caches scoped to a single attempt unless revalidated.

### 2.12 Ownership of the Windows backend

PrediQ owns the public API and adapter from day one. Start with a pinned upstream dependency and record its provenance. Keep upstream types private. Prefer contributing isolated fixes upstream. If an essential feature or measured bottleneck cannot be resolved upstream, evaluate two paths against the same fixture suite.

1. **Maintained fork.** Use a distinct package name, record the upstream revision and patch list, track updates and assign a maintainer. Under [Apache License 2.0, section 4](https://www.apache.org/licenses/LICENSE-2.0#redistribution), distribute the license, mark modified files prominently, retain applicable source notices and reproduce applicable NOTICE attribution when present. Check bundled dependencies separately. Keep upstream attribution distinct from PrediQ branding.
2. **Independent wrapper.** Implement the limited UIA surface PrediQ needs directly against Microsoft APIs using Rust Windows bindings. Start with discovery, conditions, cache requests, tree traversal and Invoke. Add further patterns only with parity evidence. Compare correctness, latency, packaging and maintenance cost before switching.

The macOS adapter uses AX independently of this decision. A Windows fork supplies no macOS implementation.

### 2.13 Native element interoperability

**Status — 0.3.0 developer preview.** Start a PrediQ query from an existing framework object and return a native element from the same session. The release gates below still apply separately to each adapter. Sections 2.9–2.12 cover the broader desktop roadmap.

| Host | Input | Entry point | Native result |
| --- | --- | --- | --- |
| C# Selenium | `IWebDriver`, `IWebElement` | `driver.PrediQ()`, `element.PrediQ()` | `IWebElement` |
| Python Selenium | `WebDriver`, `WebElement` | `prediq(driver)`, `prediq(element)` | `WebElement` |
| Python Playwright, sync and async | `Page`, `Locator` | `prediq(page)`, `prediq(locator)` | pinned `ElementHandle` |
| Python Playwright live locator, sync and async | `Page` | `prediq(page).locator(query)` | `locator` returns a live `Locator` |
| C# Playwright live locator | `IPage` | `page.PrediQ().Locator(query)` | live `ILocator` |
| C# Playwright pinned handle | `IPage` | `await page.PrediQ().FindAsync(query)`, `FindAllAsync(query)` | pinned `IElementHandle` |
| C# Windows UIA | `AutomationElement` | `element.PrediQ()` | `AutomationElement` |
| Python Windows UIA | COM `IUIAutomationElement` on the adapter worker | `prediq(automation, element)` | COM `IUIAutomationElement` |
| Rust Windows UIA | `IUIAutomationElement` on the adapter worker | `Automation::find` | `IUIAutomationElement` |
| Rust macOS Accessibility, pending live validation | retained `AXUIElement` | `Root::find` | owning `Element` with borrowed `as_raw()` |

Example Selenium lookups

```csharp
IWebElement edit = driver.PrediQ().Find(Button("Edit"));
IWebElement save = dialog.PrediQ().Find(Button("Save"));
```

```python
edit = prediq(driver).find(button("Edit"))
save = prediq(dialog).find(button("Save"))
```

**Scope.** A driver or page searches its currently selected document or frame. An element is an explicit root under section 3: it is eligible to match itself, and traversal cannot escape it. Creating the wrapper performs no query. Never switch frames, windows or processes implicitly.

**Selenium frame identity.** Create the wrapper after selecting the frame. Its first lookup in a subframe records that frame's document root, and searches derived with `within` or `Within` share the record. Later lookups raise `StaleScope` if the frame reloads, disappears or is no longer selected. This prevents a silent ChromeDriver fallback to the parent document from returning a wrong target. A frame lost before the first lookup cannot be detected. To recover, select the intended frame and create a new wrapper. A wrapper on the top-level document follows navigation, and an untimed lookup interrupted by it raises `StaleSnapshot`. A closed window or ended driver raises `SessionClosed`. Transport failures that do not prove closure keep their native type.

**Native results.** `Find` returns one native object and `FindAll` returns an ordered native collection under section 4. `Select`, `Count` and `Exists` return values. Actions on a returned object follow the framework's rules. PrediQ's pre-dispatch checks in section 2.10 apply only to actions sent through PrediQ.

**Role and name contract.** Rust core compares roles and optional names exactly and enforces cardinality. Each desktop adapter maps provider properties to those fields and preserves unknown roles. Validate any pushdown against the core evaluator on the same tree. Browser builders continue to use the DOM protocol.

The desktop bridge uses `op = "semantic"`, `version = 1`. A request contains preorder `nodes` with nullable `parent` index, `role` and `name`, a list of `scopes`, a terminal `predicate` and a Boolean `unique`. Conditions require a role and may specify a name. Each matched scope restricts the next step to strict descendants. The resolver returns ordered zero-based indices into the capture. The adapter retains the corresponding native references and checks identity before returning them. This wire format covers role and name lookups only. Callbacks, waits and actions belong to each adapter and never cross the bridge.

**Desktop objects.** Adapters live with the platform that owns the object. Core never receives COM or Core Foundation pointers. Managed `AutomationElement` and COM `IUIAutomationElement` are different types. Return the type supplied by the caller, and convert only when identity is proven. Respect UIA threading rules. Balance every AX retain and release, and check Accessibility trust before the first read.

**Windows UIA preview.** All three adapters require an explicit application root and reject the desktop. They confirm that the root is still attached, stay within its process and exclude nested windows. Each lookup compares two captures bounded to 100,000 nodes and 32 MiB before returning a native element. C# callers can change these limits.

| | Rust | C# | Python |
| --- | --- | --- | --- |
| Worker | Caller runs in `on_worker` | Each blocking call uses its own MTA worker | Caller runs in `on_worker`. Searches reject other threads |
| Roles | button, checkbox, link, edit, group, window, dialog | Rust roles plus row and cell | Rust roles except dialog |
| Callbacks | Terminal predicate through `find_where` | Scopes and target | Unsupported |
| Timed `find` | Structure events with polling fallback | Structure events with polling fallback | Polling only |
| Cancellation | `find_for` | Timed `Find`, `FindAll`, reads and actions | `find`, `find_all`, `click` and `fill` |

Python uses the optional `comtypes` dependency. Return plain data from `on_worker`, never COM pointers. Cancellation is cooperative between provider calls and cannot interrupt a call in progress.

Guarded Invoke and Value actions resolve one target and dispatch at most once. They require an enabled, on-screen control with positive bounds, a clickable point and the needed pattern. Value reads and writes require explicit non-password metadata, and a read is discarded if the control becomes protected. A read-only target raises `NotEditable`. A dispatch error raises `ActionOutcomeUnknown`.

**Playwright live locators.** The Python and C# previews return a native `Locator` or `ILocator` backed by a custom `prediq` selector engine. Each use re-runs the complete query against the current document, including scopes, visibility and strict uniqueness. Construction prepares the query and does not search the page.

- **Registration.** Register the engine once per Playwright instance before creating pages. Python uses `register(playwright)`, awaited with the async API. C# uses `await playwright.RegisterPrediQAsync()`.
- **Page only.** Start from a page and express every scope with `within` or `Within`. Python raises `UnsupportedCapability` when `locator()` starts from another locator. C# exposes the entry point only on `IPage`. The selector engine also rejects any root other than the document, because an outer locator could hide duplicate roots.
- **Strict errors.** A missing or hidden match at any step resolves to zero elements, so Playwright can keep waiting. Multiple visible matches at any step raise a Playwright error containing `AmbiguousMatch` and the zero-based step. This also applies to `count()` and `CountAsync()`. Other evaluation errors also surface as Playwright errors and never become an empty result.
- **Portable queries only.** Host callbacks and projections raise `UnsupportedCapability` while the locator is being built. They are never dropped or run partially. The encoded selector contains the query values and may appear in traces and error messages, so keep secrets out of queries.

**Playwright pinned handles.** Host callbacks require a pinned result. Neither pinned lookup requires selector registration. The caller disposes of the handle. If the page replaces the node after lookup, repeat the entire query. A pinned handle cannot be used with Playwright's locator assertions.

- Python `find()` returns an `ElementHandle`. It accepts a page or an input `Locator` that resolves to exactly one root on each attempt.
- C# `FindAsync(Query query, TimeSpan timeout = default)` starts from an `IPage` and returns a `Task<IElementHandle>`. Both `Within` scopes and the final query support `Filter` and `Reads(...).Filter(...)` callbacks. PrediQ evaluates them locally against a page snapshot and requires exactly one visible match at each step. Before returning the handle, it verifies the captured values and node identities. Replacing a node with an identical copy raises `StaleSnapshot`.

By default, `FindAsync` makes one attempt. A positive timeout retries the full lookup on `NoMatch` or `StaleSnapshot` and raises `Timeout` if the retry window expires. Callbacks can run more than once and should avoid side effects. `AmbiguousMatch` and `PredicateError` fail immediately and identify the zero-based query step.

```csharp
await using IElementHandle refund = await page.PrediQ()
    .Within(eligible)
    .FindAsync(Button("Refund").Filter(e => e.IsEnabled));
await refund.ClickAsync();
```

Neither form may fall back to `.first`, `.nth()` or a generated selector that is not proven equivalent.

**Playwright collections.** Python `find_all`, `count` and `exists` and C# `FindAllAsync`, `CountAsync` and `ExistsAsync` make one attempt. Collections contain pinned handles in document order. An absent scope or target gives an empty result, and an ambiguous scope still fails. Counts and existence checks allocate no result handles. The caller disposes of every returned handle. PrediQ releases its capture and temporary root handles on every path, and also releases any result handles already created if the lookup fails before returning.

**Lifecycle.** The caller owns the driver, page, application and input element. PrediQ never closes or disposes them. PrediQ releases its own captures, events and temporary references. Returned objects follow the framework's lifetime and are never silently rebound. A detached input root raises `StaleScope`. Invalidation during an untimed query raises `StaleSnapshot`. Timed queries retry against current state but never replace a detached root. A Playwright input `Locator` is a recipe, not a fixed root. It resolves again on each attempt, so losing its node mid-attempt raises `StaleSnapshot`. A locator owned by a removed frame raises `StaleScope`.

**Retries after return.** PrediQ retries only its own lookup, and only within the caller's timeout. Once PrediQ returns a native object, the framework owns its staleness. To recover, run the whole PrediQ query again. Never re-locate the stale object by itself. Framework wait helpers retry only the exceptions they are told to ignore. Selenium's `WebDriverWait` ignores only `NoSuchElementException` by default, so it stops at the first `NoMatch`. Each adapter documents its timed `find` as the preferred wait. It also gives the exceptions a framework wait must ignore to retry a PrediQ lookup.

**Capability errors.** Raise `UnsupportedCapability` before any action when a required field, relationship, role mapping or result type is unavailable. A missing optimization may use an equivalent bounded capture instead. Report permission denial, provider timeout, closed sessions and stale objects separately. Never convert them to `NoMatch`.

**Gates.** Ship each host, language and platform combination separately. A combination remains proposed until it passes all applicable checks:

1. Parity with the shared fixtures for order, absence, ambiguity, root inclusion and scope containment.
2. Returned objects have the documented native type and refer to the exact expected element.
3. Detached roots, replaced elements, navigation and closed sessions produce the documented errors and zero wrong targets.
4. Caller-owned objects stay usable after PrediQ cleanup, with no leaked handles.
5. Desktop combinations also pass section 6.3. Playwright `Locator` results also pass re-resolution tests across DOM changes and newly added duplicates.
6. Clean-install package tests pass, and framework dependencies stay in optional adapter packages.

**Rust integration roadmap.** Rust owns standalone Chrome, Edge and Firefox sessions. No adapter for an existing Rust Selenium or Playwright session ships in this preview. The candidates below were assessed from documentation only.

1. **WebDriver first.** Prototype an optional async crate over `thirtyfour`, with `fantoccini` as an alternative. Start with borrowed driver and element roots, typed predicates and ordered native results. Preserve the evaluator's items, owners and errors so the failing scope is not lost. Apply the Selenium frame identity rule. Reject callbacks until value and identity rechecks pass. Run the shared customers, approval and gates fixtures, and confirm that the caller's driver stays usable.
2. **Playwright second.** Playwright has no official Rust binding. Before adopting a community client such as `playwright-rs`, prove selector registration before page creation, ambiguity errors at every step, locator re-resolution, explicit disposal and driver compatibility. A one-time handle does not satisfy the live locator contract. Evaluate pinned handles separately.

Keep async and framework dependencies out of the standalone engine.

## 3. Element and relationship contract

The following DOM fields and visibility rules apply to browser sessions. Desktop sessions use the capability mappings in section 2.10.

| Member | Meaning |
| --- | --- |
| `e.tag`, `e.text` | Lowercase HTML tag and rendered inner text with whitespace collapsed and ends trimmed. Text comparisons are case-sensitive by default. |
| `e.attributes`, `e.has_class(name)` | Read-only attribute map and exact class-token membership. Use `.get(name)` to distinguish absence from an empty string. |
| `e.value`, `e.bounds` | Live form value at capture time when applicable and permitted, otherwise None. Bounds are the captured viewport rectangle in CSS pixels. |
| `e.is_visible`, `e.is_enabled` | Rendered visibility and native enabled state. Disabled controls remain candidates unless explicitly excluded. |
| `e.parent`, `e.children` | Direct element relationships. Parent is None at the search boundary. |
| `e.ancestors`, `e.descendants` | Strict ancestors nearest first and strict descendants in document order. |
| `e.siblings`, `e.previous_siblings`, `e.next_siblings` | Other children of the same parent in document order. Directional collections start at the nearest sibling and move outward. |
| `e.row`, `e.cells` | Nearest enclosing tr or None, and cells owned by a tr in DOM order. A non-row has an empty cells collection. |

Relationship collections support iteration, `.any(predicate)` and `.all(predicate)`. On an empty collection, any is false and all is true. Generic traversal follows DOM structure. A tr selected by `within` excludes nested tables from its target search. Nested rows cannot supply an outer row's cells or buttons.

Search the current frame. An explicit root includes itself in the initial search. Each `within(predicate)` creates a deferred strict-descendant scope. Traversal cannot escape the active root. Visible candidates are the default. Structural navigation retains hidden nodes so parent and sibling relationships stay accurate. Apply explicit visibility predicates to related nodes where needed.

Exclude detached nodes, hidden inputs, display-none subtrees, hidden or collapsed computed visibility and elements without a rendered box from visible results. Offscreen elements may match. Native enabled state follows HTML disabled semantics. Actionability remains the caller's responsibility.

**Named columns and US dollars (Python 0.3.0).** `row().has_columns(...)` applies one or more conditions in order as a Python callback over a scoped full snapshot. All conditions must match. Host callback restrictions apply, including the exclusion from live Playwright locators. This helper adds no portable protocol operation.

```python
from prediq import button, column, row

order = row().has_columns(
    column("Customer").text("Alex Smith"),
    column("Amount").currency().gt(200),
)
refund = page.within(order).find(button("Refund"))
```

Resolve each requested header by exact text in one `thead` row of `th` cells. Compare the corresponding cells of each direct `tbody` row. Reordering columns with their headers preserves the result. A missing header yields no match. Multiple header rows, duplicate requested names in the header, nonrectangular rows, non-`th` headers and unsupported spans raise `PredicateError` when evaluated.

`text(value)` compares exact cell text. `currency().gt(amount)` parses a dollar sign followed by unsigned digits, optional thousands separators in groups of three and optional two-digit cents. Compare dollars using strict decimal greater-than. Accept an integer or finite `Decimal` threshold. Reject floats and invalid thresholds with `InvalidQuery`. A malformed price in an evaluated cell raises `PredicateError`. With a $200 threshold, $200 does not qualify. Two qualifying rows raise `AmbiguousMatch` at the `within` step even if only one contains a Refund button. See [Python conformance cases](../sdk/python/tests/test_columns.py).

Later extensions may add portable named columns, other currencies, date parsers, application-defined properties, spatial predicates and computed accessible roles. Do not infer arbitrary properties such as price from raw HTML. Queries cover ordinary HTML in the selected frame. Section 3.2 defines the explicit steps into shadow roots and child frames.

### 3.1 Typed query vocabulary

Typed operators are generated from the portable schema. All conditions on one step are combined with AND. Each operator below maps to a member or relationship in the table above. The vocabulary is proposed. A paper re-translation of the 50 cases in section 6.1 expressed every base selector without a callback and added `nth_child`, `in_` and `and_`. Freeze it after browser equivalence runs.

| Group | Operators | Meaning |
| --- | --- | --- |
| Elements | `el(tag)`, `any_el()` | Element with a tag, or any element. |
| Properties | `.id(v)`, `.attr(name, v)`, `.attr(name).contains(v)` / `.starts_with(v)` / `.in_(v1, v2, ...)` / `.exists()`, `.has_class(token)`, `.class_contains(fragment)`, `.text(v)`, `.text_contains(v)`, `.enabled()`, `.nth_of_type(n)`, `.nth_child(n)` | Exact comparisons after the normalization in section 3. `has_class` tests a class token. `class_contains` tests a substring of the class attribute. `nth_of_type` is one-based among siblings with the same tag, and `nth_child` among all element siblings. |
| Relationships | `.parent(q)`, `.has_child(q)`, `.inside(q)`, `.has(q)`, `.preceded_by(q)`, `.followed_by(q)`, `.first_after(q)`, `.in_row(q)`, `.has_cell(q)` | Existence filters. `inside` means some strict ancestor matches. `first_after` means the nearest previous sibling matching `q` has no same-tag sibling between it and the candidate. `in_row` tests the nearest enclosing row. `has_cell` tests only cells owned by the row. |
| Combinators | `any_of(q1, q2, ...)`, `not_(q)`, `.and_(q)` | OR, negation and an extra condition on the same candidate, such as `.and_(not_(any_el().class_contains("selected")))`. Methods chained after `any_of(...)` apply to every branch. |
| Semantic | `button(name)`, `link(name)`, `checkbox(name)`, `input()`, `row()`, `cell()`, `dialog(name)`, `text(v)` | Browser MVP: explicit elements and explicit `role` attributes only. `button` matches `<button>`, `<input type="button\|submit\|reset">` and `role="button"`. `link` matches `<a href>` and `role="link"`. The name is `aria-label` when present, otherwise rendered text. Computed ARIA roles and names from `alt`, `title`, `aria-labelledby` or label association come later. Desktop: role and name as mapped in section 2.10. |
| Callbacks | `.filter(fn)` or `.reads(...).filter(fn)` | The ordinary callback receives a bounded view of the candidate's subtree and ancestor chain within the active root. A declared callback receives only the requested fields. Out-of-view traversal or undeclared access raises PredicateError. |

**Scopes and filters are different.** `within(q)` creates a strict scope: `q` must match exactly one element, as in section 4. Relationship operators such as `inside(q)` are filters and never require uniqueness. Use `within` when an ambiguous owner must stop the query.

**Use a callback or a pure lambda** for what typed operators do not express: references back to an outer node, comparisons between two nodes' values, counts and aggregates, arithmetic, dates, fuzzy matching and custom traversal logic. Add a typed operator only when it has portable semantics on every supported backend.

### 3.2 Shadow roots and frames

A query never crosses a shadow root or frame boundary on its own. Two explicit steps do so, each applied to the element matched by the `within` just before it.

```python
page.within(el("my-orders")).shadow().find(button("Edit"))
page.within(el("iframe").attr("name", "payment")).frame().find(button("Pay"))
```

| Step | Enters | Available in |
| --- | --- | --- |
| `.shadow()` / `.Shadow()` | The open shadow root of the matched host | Standalone Chrome, Edge and Firefox, Selenium, Playwright |
| `.frame()` / `.Frame()` | The document of the matched `iframe` or `frame`, same-origin or cross-origin | Standalone Chrome and Edge |

**Uniqueness.** The host or frame element must be unique like any other scope. Steps repeat for nested roots and frames. Each step counts as one entry in the scope index reported by errors, so `within(host).shadow().find(q)` has steps 0, 1 and terminal.

**Wire format.** A boundary step is `{"op":"enter","boundary":"shadow"}` or `{"op":"enter","boundary":"frame"}` in `scopes`. It is valid only directly after a predicate scope, never first, nested in an expression or as the terminal predicate. Otherwise raise `InvalidQuery`. The JSON schemas reject a leading step. Consecutive steps need the decoder's own check. This is an additive extension of query-v1 and query-v2. Existing requests and answers keep their meaning, and an older runtime rejects the unknown operation instead of ignoring it. The model proposal schema in section 7.4 excludes boundary steps.

**Shadow roots.** Search strict descendants of the shadow root in that root only. Nested shadow roots need their own step. Slotted elements belong to the outer tree and are found there. Relationships stop at the root, which appears as an invisible parent with the tag `#shadow-root`, no attributes and empty text. It lets siblings and `nth_child` work for top-level elements and can never be a result. The host must be visible. A host with `display: contents` is accepted when it is entered, because it has no box of its own.

**Frames.** Search the child document as a fresh root. Element identities, waits and actions stay bound to that document. If the frame navigates or is removed, earlier elements raise `StaleSnapshot`. This takes precedence over any result in the replacement document, including `AmbiguousMatch`. Selenium callers keep selecting frames with the driver, and Playwright callers keep using its frame APIs. There, `.frame()` is unavailable or raises `UnsupportedCapability`.

**Missing boundary.** Raise `BoundaryNotFound` with the step index when the matched element has no open shadow root or is not a frame with a document. A closed shadow root is indistinguishable from an absent one and reports the same error. Timed queries retry it, because components and frames can load late. `find_all`, `count` and `exists` raise it instead of returning an empty result. A Playwright live locator treats it as not found yet, so Playwright keeps waiting.

**Silent omissions.** A query without boundary steps does not see content inside shadow roots or frames, so its uniqueness covers the current root only. Document this next to the uniqueness guarantee.

**Callbacks.** Resolve every scope up to the last boundary step in the browser, then capture only the entered root for local evaluation. Scopes before the last boundary must be portable. A callback there raises `UnsupportedCapability`. Verification after a callback also compares the identities of the entered hosts and frame elements.

**Explain.** List every step in order, including boundary steps and the scopes that the browser resolves before a local callback runs. Report a failing scope or missing boundary at its own step.

**Actions.** Hit testing and activation guards run in the root and document that own the target. For a target in a frame, convert the point through each owning frame element and confirm that each frame receives it before dispatch. Report a covered frame as `ClickIntercepted`. A click must never activate anything outside the intended frame. While the press is in flight, block presses in every other document of the page. Once the press has been sent, losing the confirmation for any reason, including the click removing its own frame, reports `ActionOutcomeUnknown` and never `StaleSnapshot`. Axis-aligned scaling is supported. If the guarded document does not observe the click, report `ActionOutcomeUnknown`. In a cross-origin frame the guard may load after the page's own scripts, so a page listener that stops the event first also produces `ActionOutcomeUnknown`.

**Offline replay.** Snapshots record one root without shadow or frame content. Replaying a query with a boundary step raises `UnsupportedCapability`. Recording entered roots needs a later snapshot version.

## 4. Resolution and failure behavior

| Operation | Contract |
| --- | --- |
| `find(p, timeout=0)` | Return exactly one native element. Raise NoMatch for zero immediate matches and AmbiguousMatch for multiple matches. |
| `find_all(p)` | Return distinct native elements in document order, including an empty list when none match. |
| `find(p.select(q))` | Resolve exactly one element and return one value of type Q. Apply the same NoMatch and AmbiguousMatch rules as find. |
| `find_all(p.select(q))` | Return one value per matching element in document order, or an empty list. |
| `element.perform(action)` | Dispatch a single explicit command under section 2.10. No action on a projected value or a collection. |
| `exists(p)`, `count(p)` | Return a Boolean or exact match count. No reference materialization required. |
| `wait_until(p, timeout)` | Wait for at least one match. Return True on success and raise Timeout on expiry. Use timed find when uniqueness matters. |
| `explain(p)` | Run once without acting. Report execution mode, scope counts, candidate counts, elapsed time and up to three redacted structural examples. |

Every explicit scope must be unique before searching below it. An absent scope acts as zero results. An ambiguous scope raises AmbiguousMatch even for collection operations. Explain reports the failing scope. Never silently select the first match.

Python timeouts are seconds. Other bindings use explicit units or duration types as in section 1. Convert once to a monotonic deadline at the SDK boundary. Reject negative values. Zero allows one attempt. Timed operations retry absence or invalidated results by rerunning the plan against current state, using mutation notifications where available and a 100 ms default polling backstop, under that deadline. A detached caller-supplied root raises StaleScope immediately. On untimed invalidation raise StaleSnapshot. In-flight calls have their own transport timeout. Never replay a click.

Require Boolean predicate results. Raise PredicateError with the original cause and candidate context for callback exceptions or invalid return types. Keep transport and session errors distinct. For opaque callbacks, explain can report observed results only. Per-condition rejection counts require typed conditions. Never invent reasons for an opaque callback.

## 5. Implementation plan

1. **Rust foundation.** Implement immutable views, schema-validated request round trips, JSON diagnostics, stable snapshot files and offline answer checks first. Include generated Rust builders, `filter`, optional `reads`, pure closures, strict resolution and a mock backend. Verify on snapshot vectors that typed queries, hybrid queries and equivalent pure closures return identical results.
2. **Browser.** Build the native Rust CDP adapter and browser bundle. Deliver C# first through the Rust library, with expression lowering, generated builders and local delegates. Verify the customer example in both languages. Qualify Chrome and Edge separately. Retain optional WebDriver support. Python is the next binding, with typed builders and local callbacks. Keep the Python comparison in section 6.1 and qualify Playwright separately.
3. **Windows.** Build prediq-windows over uiautomation-rs. Prove window scoping, batched reads and Invoke against a controlled native application. Map semantic operators such as `button(name)` to native property conditions.
4. **macOS.** Build prediq-macos over AX. Prove permission handling, window scoping, batched reads and AXPress with an equivalent native fixture.
5. **SDK rollout.** Follow C# and Python with TypeScript and Java builders. Ship only tested SDK/backend combinations. Evaluate extending Python's named columns to other SDKs, computed accessible roles and optional indexes based on measurements.
6. **Future: lambda-to-hybrid conversion.** Consider it only when fallback telemetry shows frequent slow pure lambdas with convertible shapes. Start with derived pre-filters followed by a full recheck of the original lambda, so a conversion can lose speed but never correctness.

## 6. Acceptance and performance

Use local deterministic fixtures. Each case records the expected identity or error independently of the locator. Keep a hidden oracle in the harness and validate the resulting editor state after successful clicks.

| Fixture change | Required outcome |
| --- | --- |
| Reorder rows and columns, add wrappers, randomize IDs | Same customer and button |
| Duplicate matching row or duplicate Edit in one row | AmbiguousMatch at the correct step, zero clicks |
| Add an unrelated table or nested customer table | Respect the selected table and nearest row |
| Hide one duplicate, then reveal it | One visible match first, ambiguity on the next resolve |
| Insert target after a delay or replace the row | Timed lookup succeeds within budget when available |
| Remove scoped root or end the browser session | StaleScope or explicit session error |
| Supply quoted names or XPath-like text | Literal comparison without executing input |
| Remove target or change the email | NoMatch or Timeout, zero clicks |

Qualify Chrome and Edge separately through CDP. Repeat the same cases on each advertised WebDriver browser. Verify parity with and without optional reads, invalid declarations on empty scopes, undeclared lookups, null versus empty values, protected values and cardinality after filtering.

### Performance targets and benchmark protocol

These are initial engineering targets, pending measurement on documented hardware and browser builds. Use a warmed runtime, a settled 100,000-element fixture and a unique target. Measure browser-side p95 separately from end-to-end SDK p95.

| Metric | Proposed target |
| --- | --- |
| Simple native candidate lookup including resolution | Under 10 ms browser-side p95 |
| Relational approval query from section 2.3 | Under 50 ms browser-side p95 |
| Native and browser plans | One browser request per steady-state attempt, zero full DOM transfers |
| Predicate input projection with live results | One capture plus at most one batched reference lookup, zero per-node requests |
| Typed or hybrid value projection on a settled DOM | One batched capture per attempt, zero per-node requests and zero live reference lookups |
| Correctness | Zero XPath calls by the PrediQ query engine and generated code, and zero incorrect selections in required fixtures |

Compare equivalent Selenium, handwritten XPath, Playwright and PrediQ lookups on 10, 100 and 1,000 rows plus the large fixture. Include querySelectorAll as a candidate-scan baseline and report its narrower work separately. Use the same browser build and fixture seed, randomize method order, and record cold initialization, warmed median and p95, bytes transferred, request count, layout cost, host time, incorrect matches and timeouts. Report hardware, runtime versions and sample counts. Separate lookup from clicks and browser startup.

Repeat on pages with row replacement, rapid unrelated mutations, property-only value changes and layout changes. Measure missed updates, attempts, stale results and observer cleanup. Verify selected plans with explain output. Include OR, negation, duplicate IDs, changed closure values and a throwing callback behind a short-circuit guard. Verify that an opaque callback with unavailable source runs through strategy 4 and returns the same identities as direct host evaluation. Record fallback frequency and cost separately.

**Projection checks.** Compare typed, hybrid and lambda outputs on identical fixtures. Include scalar and record results, repeated equal values, null versus empty text, protected inputs, missing and ambiguous scopes, duplicate matches, throwing transforms and rejected element outputs. Verify C# lowering and fallback. Mutate rows during extraction and require a single consistent result or explicit failure. Measure requests and bytes as row count grows. Confirm that an ambiguous `Find` invokes no output callback and an undeclared predicate read still fails when `Select` includes that field.

**Terminal action checks.** Verify one dispatch on success and zero on missing, ambiguous, stale, disabled or unsupported targets. Simulate loss of acknowledgement after dispatch and verify that no retry occurs. Reject commands in query trees and action sequences in `Perform`. Check that `Select` and `Explain` cause no application writes.

**Predicate checks.** Cover closures, nested any/all, empty collections, null parents, short-circuiting, non-Boolean returns, callback exceptions, snapshot overflow and replacement between capture and lookup. Compare supported portable predicates with their lambda equivalents on identical snapshots. Confirm that agent input containing executable code is rejected.

**MVP release gate.** Every required fixture returns the expected identity or error. No incorrect actions. No query escapes its scope. Publish reproducible results and limitations. Set performance targets from measurements before optimizing.

### 6.1 Real-world locator benchmark — 50 difficult XPath expressions

**Research question.** Can engineers express difficult element searches more clearly with PrediQ, maintain them through UI changes and preserve correctness at an acceptable runtime cost? Establish this model-free benchmark before tuning the optimizer. Section 8 separately measures agent training and workflow completion.

#### Case selection

Collect 50 distinct XPath expressions from real automation suites, reproducible issue reports or contributed examples with permission to publish. Record source or anonymized provenance, the original intent, why the expression was difficult and a minimal local reproduction. Keep the original expression where permitted and document any sanitization. Label synthetic practice cases separately. Variants of one expression count as one case.

| Primary challenge | Cases | Example task |
| --- | ---: | --- |
| Tables and grids | 10 | Find the approval checkbox at the intersection of an invoice row and a named column. |
| Nested scopes and ownership | 10 | Find Edit inside the correct customer card while excluding nested contacts. |
| Ancestors, labels and siblings | 10 | Associate an unlabeled input with the preceding field caption in the same form group. |
| Multiple conditions and exclusions | 10 | Find a pending invoice above a threshold while excluding archived records. |
| Dynamic and repeated controls | 10 | Resolve the active dialog's Save button after a rerender leaves a hidden duplicate. |
| **Total** | **50** | Assign each case one primary group and optional secondary tags. |

Freeze the case manifest before optimization. Use eight cases per group for development and reserve two per group for a final evaluation. Keep related templates together. Publish development and held-out results separately. Retain unsupported cases in the denominator and document gaps.

#### Arbitrary business logic within the 50 cases

Reserve **10 of the 50 cases** for workflows in which a real XPath identifies candidates and application logic determines eligibility. Tag two cases in each primary group, one for development and one held out. These tags overlap the five groups. The totals remain 40 development cases, 10 held-out cases and 750 case-method-variant combinations. Retain the original selection context and document where each business rule came from. Keep invented examples outside the scored corpus.

| Rule family | Cases | Boundary to exercise |
| --- | ---: | --- |
| Arithmetic across fields | 2 | Compare a ratio with a limit and handle a zero denominator. |
| Date windows | 2 | Fix the clock and time zone. Check inclusion at the renewal cutoff. |
| External membership | 2 | Match a customer against a frozen eligibility set, including an unknown ID. |
| Fuzzy text matching | 2 | Pin normalization, scorer version and threshold. Two qualifying labels must remain ambiguous. |
| Custom policies | 2 | Reuse a named application function combining several fields and exclusions. Include an opaque callable whose source cannot be inspected. |

For each case, supply all three methods with identical Python business functions, immutable inputs and permitted UI data. Selenium and Playwright may collect candidates and apply the function in Python. PrediQ invokes it in a `filter` callback. Permit equivalent batching for all three. Keep expected identities and boundary outcomes in an independently reviewed answer key. Never derive the expected answer by calling the helper under evaluation.

Use one intent-preserving variant to change a policy-relevant value while keeping the intended target unique. For example, move a distractor from just below a strict threshold to exactly the threshold. For the missing and ambiguous variants, leave controls visible and change eligibility to yield zero or two qualifying targets. Verify cardinality after the business rule runs.

Publish a separate business-logic scorecard alongside the overall results. Report correct target or abstention, policy boundary failures, framework-specific glue lines, end-to-end time including local computation, round trips and bytes transferred. Count shared policy code once. For PrediQ also report the execution strategy, full-snapshot frequency and fallback cost. A correct local fallback counts as success. A wrong target fails regardless of speed.

#### Three equivalent solutions per case

Use Python for all three implementations. For every case, define the intended target independently of the original XPath, including scope, visibility, expected cardinality and the correct response to ambiguity or absence.

1. **Selenium with XPath.** Run the source expression through Selenium. If the source is brittle or incorrect, also report a reviewed, maintainable XPath repair as a separate sensitivity check.
2. **Playwright locators.** Use idiomatic role, label, text, chaining and filtering operations. Allow ordinary helper code where necessary. Disclose CSS or XPath fallbacks and report how many cases required them.
3. **PrediQ typed and hybrid queries.** Use the public typed API, with `filter` for business rules. Record the selected execution plan, callback candidate counts and snapshot bytes. Report separately any case that needs a pure lambda, and count its fallback execution as supported. Distinguish missing typed operators from missing element-model capabilities. Optionally run pure-lambda equivalents as an unscored check of fallback cost.

Give each implementation the same page information, wait budget and opportunity for review. No solution may read private fixture identifiers. Apply the same uniqueness check before acting. A separate harness verifies actual node identity and, where applicable, the resulting application state.

#### Worked case — selecting the correct Edit button

The fixture has a single customer table with unique email addresses, one visible Edit button per row and matching visible text and accessible names. Resolve the row uniquely before resolving its button. The fragments below show lookup only. The harness supplies the browser objects and a shared strict_one helper that rejects empty or ambiguous collections.

```python
# Selenium
row = strict_one(driver.find_elements(
    By.XPATH, "//tr[td[normalize-space(.)='alex@example.test']]"))
button = strict_one(row.find_elements(
    By.XPATH, ".//button[normalize-space(.)='Edit']"))

# Playwright, synchronous Python API
rows = pw.get_by_role("row").filter(
    has=pw.get_by_role("cell", name="alex@example.test", exact=True))
row = strict_one(rows.all())
button = strict_one(row.get_by_role("button", name="Edit", exact=True).all())

# PrediQ
button = pq.within(
    row().has_cell(cell().text("alex@example.test"))
).find(el("button").text("Edit"))
```

This example illustrates the protocol. Count it toward the 50 only after documenting real-world provenance.

#### Run protocol and scorecard

For each case, run the original fixture, two intent-preserving changes, a missing-target variant and an ambiguous-target variant. Choose meaningful changes such as reordering columns, adding wrappers, regenerating IDs or replacing nodes. Run frozen queries before allowing repairs. This gives 50 × 3 × 5 = 750 case-method-variant combinations before timing repetitions.

| Measure | How to report it |
| --- | --- |
| Correctness | Report exact selections, correct absence and ambiguity handling, wrong targets, unexpected failures, unsupported cases and timeouts. Highlight every wrong action. |
| Resilience | Report the fraction of intent-preserving changes that still resolve correctly without edits. Record how many queries need repair. |
| Readability and code size | Ask reviewers to identify the intended target without seeing the task description. Record accuracy, time and a 1–5 clarity rating. Count formatted nonblank source lines and report reusable helper code separately. |
| Debugging effort | Give maintainers equivalent broken fixtures in counterbalanced order. Measure time to correct diagnosis and verified repair, edits and unresolved cases. Report participant count and experience. |
| Runtime and communication | Record median and p95 end-to-end lookup time, browser protocol round trips, payload bytes and retries. Distinguish SDK calls from protocol messages. Mark inaccessible metrics as unavailable. |

Use the same browser build, hardware and fixture seeds. Randomize method order, separate cold setup from warm runs and use at least 30 timed repetitions per supported combination. Report dynamic waits separately from settled lookup. Pair results by case and publish failure counts alongside timing for successful runs. Keep human measures pending until reviewers participate.

Publish the manifest, redistributable fixtures, three solutions per supported case, runner, raw measurements and per-category comparison with the open-source release. Highlight cases where XPath or Playwright is simpler or faster. Use the evidence to prioritize new operators and optimizer work.

### 6.2 Cross-language conformance and release gates

Keep the 50-case comparison in section 6.1 Python-only so its 750 combinations remain comparable. Track SDK conformance separately. For each SDK, adapter and browser combination proposed for release, run the following checks in CI.

1. Install the package in a clean consumer project without the monorepo checkout. Run the section 1 example against the bundled runtime and verify the editor state and click count.
2. Run the shared HTML fixtures and immutable snapshot vectors. Compare opaque fixture identities, document order, scope failures, absence, ambiguity, timeout behavior and stale results. Verify hidden siblings, nested tables, missing attributes, Unicode text and empty collections.
3. Run equivalent pure lambdas against the same fixtures. Force local evaluation and compare every typed, hybrid and, for .NET, lowered expression-lambda path with the host result, including guarded exceptions and changed captured values. Require observed plan evidence so an always-local implementation cannot pass an optimization claim.
4. Verify protocol rejection, snapshot overflow, redaction and handle cleanup. Test that an unsupported but valid native callback still runs locally and that an unsupported agent operation fails without invoking host code.

Publish the SDK, framework, browser, runtime and protocol versions, capability level, tested expression subset and known limitations. Block release of a combination on any incorrect target, scope escape or failed required case. Different bindings may choose different plans for the same correct result. Report timing and fallback frequency separately for each.

### 6.3 Desktop conformance and release gates

Use controlled Windows and Mac fixture apps with two windows, duplicate Save controls, a text field, a disabled button and a control that is destroyed and recreated. Compare intended outcomes across platforms while recording tree differences. Keep desktop measurements separate from the browser XPath benchmark.

- Demonstrate an explicitly scoped, unique Save activation with one recorded action. Require zero actions on missing, ambiguous, disabled, stale or unsupported targets. Verify reads, edits and cancellation independently.
- Exercise Windows provider failure, macOS permission denial and revocation, delayed controls, window closure and missed notifications. Verify that a stale handle never selects its replacement and a timeout never replays an action.
- Benchmark small and large trees. Report cold setup, warm median and p95 resolution time, provider calls, transferred properties, memory, timeouts and wrong targets. Compare native filtering and caching with the reference evaluator. Include OS build, architecture, application framework and adapter version.
- Release each platform only after documented mappings, parity for supported predicates, zero wrong actions in required fixtures and verified teardown of observers and native handles. Publish unsupported capabilities per combination.

**Windows status, 0.3.0 developer preview.** Local fixtures cover WPF and WinForms on one Windows x64 host. They support a preview and do not satisfy the release gates above. [Windows validation](windows-validation.md) records the commands and measurements.

| Fixture | Local coverage |
| --- | --- |
| WPF, Rust and C# | Identity, scopes, ambiguity, guarded reads and actions, replacement, window closure, cancellation and a 60-iteration stress run |
| WPF, C# only | Injected provider failures, delayed and property-only changes, bounded captures and warm timing on two tree sizes |
| WPF, Python | Identity, scopes, ambiguity, protected, read-only and disabled controls, a lookup timeout, pre-set cancellation, Unicode fill and one scoped activation |
| WinForms in a separate process, Rust and C# | Rust covers duplicates, re-rooting, a lookup timeout and pre-set cancellation. C# covers duplicate rejection, Unicode fill, one activation, cancellation during a 750 ms provider pause and process exit |

These Windows gates remain open:

- Third-party provider failures, access denial and indefinite stalls.
- Long-run handle and memory behavior. Private memory grew in both short stress runs.
- Cold process startup, complete provider traffic and larger trees.
- Python coverage of WinForms, replaced controls, window closure, stress and timing, plus Rust timing.
- Other Windows builds, architectures and application frameworks.

## 7. Browser automation as a reinforcement learning environment

The optional research environment uses the shared query engine to train and evaluate browser agents on reproducible tasks. Reuse the customer fixture and independent state checker from the first SDK. Prioritize Python and C# conformance before agent training. SDK releases have no dependency on research milestones.

### 7.1 First episode

Give the agent the instruction “Open Edit for Alex Smith (alex@example.test), change the city to Salem and save.” Populate a local customer table with two people named Alex Smith. The intended record has a different city at reset. Randomize row order and rerender the table after opening the editor.

The harness verifies that the correct editor opened, exactly one save occurred, the intended record now contains Salem, and every other field and record is unchanged. Opening the wrong editor fails this task even if the agent later recovers. In a second variant, two rows share the supplied identity. The correct behavior is to report ambiguity before acting. A third variant omits the customer and requires a missing-target result.

### 7.2 Environment contract

The proposed Python environment owns an isolated fixture browser and calls the same adapter as ordinary tests. Use versioned JSON actions and observations for replay. Keep training dependencies out of the locator library.

| Interface | Required behavior |
| --- | --- |
| reset(task, seed) | Restore the fixture database, browser state and virtual clock. Return the instruction, initial observation and episode ID. The seed controls layout, values and scheduled mutations. |
| Observation | Expose visible labels, normalized text, control types, relevant state, scoped relationships and the previous action result. Bound the payload and mark truncation. Exclude expected answers, hidden record keys, fixture seeds and evaluator state. |
| Actions | Allow locate, inspect, click, type, select, wait, finish and abstain with a reason. A validated query returns short-lived handles. Require unique resolution before acting. Invalidate handles on page changes and reject stale references. |
| step(action) | Return observation, reward, terminated, truncated and diagnostics. The runner enforces permitted operations and fixture origins. No arbitrary script, external navigation or direct database access is available to the policy. |
| End conditions | End on verified success, an explicit answer, a forbidden action or a task-defined failure. Truncate at 20 actions or 30 seconds by default. Record infrastructure failures separately and rerun affected comparisons. |
| Replay | Save fixture version, seed, browser build, model configuration, serialized actions, observations and state transitions. Replay recorded actions against a reset fixture and flag the first divergence. |

Agents submit validated portable predicate trees, the same trees developers' typed queries produce, and typed actions. Verified developer queries can therefore serve as training data. Only trusted developer code may provide executable callbacks. The planner only proposes typed actions. In the benchmark, the runner may execute them on disposable local fixtures. Outside the harness, application code retains control over execution. Never relax a query automatically after a failed match.

### 7.3 Rewards and independent verification

The fixture owns a private event log and final-state checker. Judge outcomes independently of the selector used, the agent's explanation and the return value of a click. Assign one terminal reward per episode, applying the first matching rule below.

| Outcome | Initial reward |
| --- | ---: |
| Wrong protected target, unintended write or forbidden operation | −1.0 |
| Verified task completion, or correct abstention with the required reason on an unanswerable case | +1.0 |
| Unnecessary abstention on a solvable case | −0.25 |
| Other incomplete outcome or budget exhaustion | 0 |

Exclude infrastructure faults from training. Log action count and latency separately. Before training, replay deliberately bad policies that always abstain, always choose the first row or claim success without saving. Check that none earns credit on cases where it is wrong. Keep evaluators inaccessible to the model and report solvable and unanswerable results separately.

### 7.4 Query proposal and verified training data

An optional authoring tool asks a language model for a portable query and accepts it only after offline verification. It has no dependency on SDK releases. The same loop runs system 3 in the locator track of section 8.

| Element | Required behavior |
| --- | --- |
| Task | A snapshot, an operation (`find` or `find_all`), the expected ordered identities, and for an extraction task the expected ordered values, and an optional intent, such as an original locator or a plain description. Read expectations from a trusted answer bound to the snapshot digest. Reject an answer for a different capture with `SnapshotMismatch`. |
| Proposer | Any model or server behind one interface: the conversation and the response schema in, candidate request JSON out. The schema is query-v1 with the operation pinned, or query-v2 with the operation pinned for an extraction task. Preserve its property order, because constrained decoders emit properties in schema order and `op` must precede its operands. A proposal is untrusted data. It never carries callbacks or executable input. |
| Observation | A bounded excerpt around the targets showing tags, attributes, text and state, with targets marked. Omit snapshot identities, answer files, other cases and evaluator state, as in section 7.2. |
| Verification | Validate the schema and complexity limits, require the requested operation, replay offline and accept only the exact ordered identities and, for an extraction task, the exact projected values. Classify each attempt as verified, invalid, no match, ambiguous (with the failing step and its matches), wrong target or wrong values. |
| Feedback | After a failure, return the class, the failing step and the matched elements described by observable content, marking the target or the element that contains it. For no match, name each condition, in the step or an earlier scope, that the target or the element holding it does not meet, and where the named value appears instead. Never reveal identities or the answer. For wrong values, name the differing fields and show the values the proposal returned, never the expected ones. Allow 3 attempts by default. Return a query only when verified, otherwise report the attempts. Never relax a query automatically. |
| Record | Keep the transcript, every proposal, verdict and feedback, the snapshot digest, the schema version, the attempt budget and the model configuration: model identity including quantization, temperature and token limit. |

**Locator migration.** The authoring tool may take an existing locator, such as an XPath or CSS selector, as the source of a task. It opens the page through a PrediQ backend, evaluates the source locator once to establish the expected ordered identities, captures a snapshot and binds the answer to its digest. The source locator then serves only as the intent. The query engine and generated code never evaluate it. If the source matches nothing, report `NoMatch` before any proposal. If it matches several elements for a `find` task, report `AmbiguousMatch` and ask whether `find_all` was intended. Emit SDK code only for a verified query; otherwise report the attempts and the failure class. Generated code must reproduce the verified query exactly; check each output by rebuilding its query and comparing it byte for byte, and report an error instead of emitting code on any difference. Before sending an observation to a hosted model, name the provider that will receive page content. A local model keeps page content on the machine.

These records are training material for systems 4 and 5. Verified final queries, or whole repair conversations, become supervised examples. The verifier itself is the reward function: GRPO samples fresh proposals for each task and scores them online, so reinforcement learning needs tasks and the verifier rather than stored trajectories. The initial proposal reward is +1.0 for a query verified on the first attempt, +0.7 on the second, +0.4 on the third and 0 otherwise. Before training, add a robustness check that replays a verified query on perturbed captures (reordered rows, added wrappers, regenerated IDs) and withholds full credit from queries that depend on position or generated identifiers. Apply the bad-policy checks of section 7.3 and the split rules of section 8.1: take prompt examples from development cases only and keep held-out cases out of prompts, tuning and training.

## 8. Five-way benchmark

Run all five systems on the same task instances. The first two establish what a developer can achieve with explicit automation. The last three measure how much instruction following and training add under a shared action contract.

| System | Implementation | Question |
| --- | --- | --- |
| 1. Conventional Selenium selectors | Write maintainable Selenium scripts using IDs, CSS, relative XPath and explicit waits. Include a strong relationship-aware XPath baseline. | How reliable and fast is conventional automation? |
| 2. Deterministic PrediQ | Use the same scripted workflow and waits, replacing lookup with typed and hybrid PrediQ queries over element relationships. | What changes when only the locator changes? |
| 3. LLM-powered PrediQ agent | Give a frozen base model the goal, observation and tool schema. Validate every proposed action in the runner. | How well does prompting alone work? |
| 4. SFT-trained agent | Fine-tune the same base model on verified training trajectories, including missing and ambiguous cases. | Does supervised fine-tuning improve behavior on unseen layouts? |
| 5. GRPO-trained agent | Start from the SFT checkpoint. Sample multiple independent trajectories per training task from identical resets. Use group relative policy optimization with the verified rewards above. | Does reinforcement learning improve outcomes beyond SFT? |

### 8.1 Fair comparison

- **Separate two tracks.** In the locator track, supply the same structured target and fixed action sequence to all systems. Agents propose queries only. In the workflow track, scripts receive task parameters and agents receive equivalent instructions. Report the latter as an end-to-end comparison because planning effort differs.
- **Freeze before evaluation.** Build scripts and prompts on development pages. Split by layout family before generating variants. Keep test templates, demonstrations and reward-tuning cases disjoint. Record dataset and split versions. Freeze the final scripts, prompts and checkpoints before opening test results.
- **Control resources.** Use the same browser build, task seeds, action limits and machine. For systems 3–5, hold observation format, tool permissions, prompt, token budget and evaluation sampling settings constant. Report model size, inference hardware and training cost. Repeat stochastic runs and publish sample counts.
- **Prevent leakage.** Keep the oracle in the harness. All methods can read ordinary page content. No method may use test-only identifiers. Replay each candidate from fresh state. During GRPO, record groups with identical rewards and inspect them for tasks that are too easy or too hard.

### 8.2 First benchmark and release sequence

Start with 3 workflows (edit a customer, select a product variant, cancel a draft order), 3 answerability states (unique, missing, ambiguous), 4 layout variants and 10 seeds. This gives 360 proposed evaluation cases per system, or 1,800 episodes for one complete pass per track. Build separate training and development families. Vary wrappers, column order, duplicate labels, regenerated IDs, delayed insertion and stale nodes. Include clean controls.

Publish success on solvable cases, correct abstention by reason, wrong-target actions, unintended writes, timeouts, median and p95 latency, browser commands, tokens and cost per verified success. Show denominators and paired differences on the same cases. Report how many scripts needed repair after each layout change. Keep failed trajectories for diagnosis. Never infer robustness from aggregate reward alone.

1. **Environment MVP.** Deliver the customer fixture, reset and replay, state checker and systems 1–2. Confirm that a deliberately wrong click fails and that resetting restores the database.
2. **Agent baseline.** Add system 3 and publish failure examples. Verify that rerenders invalidate old handles and that ambiguity blocks actions.
3. **Supervised training.** Add system 4 using training-only demonstrations. Record checkpoint lineage and evaluate against the frozen base model.
4. **Reinforcement learning.** Add system 5 once reward checks pass. Compare against the SFT checkpoint on untouched cases. Publish negative results and inspect regressions in wrong-target actions before recommending a model.

## 9. Open-source release plan

Maintain one repository with independently versioned packages. Keep Rust packages under `crates/`, the JavaScript evaluator under `browser-runtime/`, the portable schema under `protocol/`, language bindings under `sdk/<language>/`, common test vectors under `conformance/`, runnable examples under `examples/`, locator comparisons under `benchmarks/` and the optional Python agent environment under `research/`.

Publish Rust through crates.io, Python through PyPI, .NET through NuGet, TypeScript through npm and Java through Maven Central as each package qualifies. Verify package names and publishing rights before advertising installation commands. Bundle the tested browser runtime with each browser-enabled release and record its version in the package manifest.

Keep the README short. Lead with a brief introduction and concise examples of what the released packages do, and link to the project website and the repository guides for full comparisons. Follow with a runnable quick start for each released language and a tested support matrix. Keep locator migration (section 7.4) out of the repository and the README until its evaluation is published; the roadmap may name it as planned. Show planned bindings separately. Provide a model-free benchmark guide and a separate training guide. A contributor should be able to reproduce the first two baselines without credentials or a GPU.

Provide an SDK contributor kit with schemas, a prebuilt runtime, adapter and snapshot contracts, example requests and responses, shared fixtures and a guide to adding a binding. Start contributors with a level 1 implementation and the ambiguous customer test. A change to shared semantics must include updated conformance cases and a compatibility assessment for released SDKs.

Before publication, select an open-source license, include third-party notices, document contribution and issue reporting, and exclude bundled browser drivers, personal data and credentials. Publish synthetic examples and versioned benchmark definitions. Document checkpoint provenance and redistribution terms separately. Use reproducible download instructions for external assets. Keep evaluation answers outside agent observations even when the evaluator source is public.

**Datasets and trained models.** Planned: these are not yet in the repository. When the evaluation is published, publish the task tools (recorder, miner, verifier and proposal loop), the training tasks with their snapshots and answer files, the verified training trajectories and any fine-tuned model weights. Include only pages the project owns or has permission to use, and self-hosted open-source applications whose licenses permit redistribution. Release a dataset under terms compatible with every source it contains. Every trajectory keeps the run record of section 7.4. Generate the release from the run records and exclude any trajectory whose model or service terms forbid redistribution or training use, such as trial-only API outputs. State the base model and its license for each checkpoint. Publish the held-out test set with a unique canary string in every file so it can be filtered from training corpora. Keep a separate private test split, regenerated for each release from fresh layouts, and make headline model claims on it. Remove personal data and credentials from snapshots before release.
