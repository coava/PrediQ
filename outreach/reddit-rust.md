---
title: "Designing a Rust UI query engine that refuses to guess (and keeps Python and C# callbacks out of the core)"
subreddit: r/rust
flair: (none needed for a text post; check the sidebar)
submit: https://www.reddit.com/r/rust/submit
---

<!--
Before posting, check r/rust rule 7 (No Code Dumps). A library announcement must tick ALL of:

  [ ] Worked on regularly for at least 4 months.  <- confirm this yourself. The public repo
      only shows history from 2026-12-21, so say in the post how long you've worked on it.
      If it is under 4 months, skip this post and use Version B in the weekly thread.
  [x] A full text post, not a README link.
  [x] Says who it is for (the "Who is this for" section).
  [x] Explains trade-offs against popular alternatives (the "Trade-offs" section).

This draft is framed as a Rust design write-up with PrediQ as context, which the rule
says is "always welcome". It contains no code; readers who want code can follow the repo link.
Rewrite it in your own words before posting: r/rust readers spot AI-written text quickly.
Keep the AI-collaborator sentence.
-->

# Version A: text post

I've been building PrediQ, a UI query engine with a Rust core and Python and C# SDKs. It finds elements in browsers and Windows desktop apps through relationships (rows, cells, ancestors, siblings) and your own predicates. I'd like to share a few design decisions that Rust made easier, and a few trade-offs.

## The problem: the right row depends on your business rules

Here's a page with three orders, all from customers named Alex Smith, and all with a Refund button:

| Customer | Tier | Amount | Status | Action |
|:---------|:-----|-------:|:-------|:-------|
| Alex Smith | Gold | $250 | Pending | Refund |
| Alex Smith | Silver | €400 | Pending | Refund |
| Alex Smith | Platinum | ¥80,000 | Archived | Refund |

The task: click Refund for the order that needs manager approval. The rule lives in your application code. An order needs approval if it's pending and its amount, converted to US dollars, exceeds the customer's membership limit: $300 for Gold, $400 for Silver and $500 for Platinum. At $1.10 per euro, Silver's €400 is $440, so only Silver qualifies.

**XPath** can match the name, the status and the button, but it can't convert currencies, look up a tier's limit or call your function. You end up copying the rule into the selector, or giving up on the selector and writing a loop.

**Playwright** locators can filter by text and by child elements, but they can't run your function either. So you fetch every candidate row, read its values, call the function yourself and pick a row. At that point you've written your own lookup: you have to check yourself that exactly one row qualified, and the page can change between reading the rows and clicking.

**PrediQ** calls your existing function inside the query. You declare the fields it needs (amount, currency and tier), PrediQ reads just those from each pending Alex Smith row, and your function decides. Then the usual rule applies: exactly one row must qualify before PrediQ looks for its Refund button.

- As shown, only Silver qualifies, so PrediQ finds Silver's Refund button.
- Raise Gold to $301 and both Gold and Silver qualify. PrediQ stops with an ambiguous-match error and clicks nothing.
- Lower Silver to €350, which is $385, and no order qualifies. PrediQ reports no match, and the button search never runs.

Each error also says which step of the query failed, so you know whether the row or the button was the problem.

You can try all three cases in the interactive demo: https://coava.github.io/PrediQ/#approval (the demo's examples are in Python; in Rust the rule is an ordinary closure, and the ambiguity rules are the same).

## Design decision 1: one query tree, serialized with Serde

The typed builders produce a predicate tree in the core crate: typed literals, property reads, comparisons, Boolean groups, quantifiers, relationship steps and scope steps. It has a versioned Serde wire format.

The same tree is:

- evaluated in the browser by a fixed JavaScript evaluator, with query values passed as data and never concatenated into code;
- evaluated in Rust against saved snapshots, so you can test a query offline without a browser;
- mapped onto Windows UI Automation trees through the uiautomation crate.

Rust's enums made the "one semantics, several backends" part much easier to keep honest. The Rust evaluators match on the same enum, so adding a node type makes the compiler point at every place that hasn't handled it yet. The browser evaluator is JavaScript, so shared conformance fixtures cover it instead of the compiler.

## Design decision 2: callbacks stay in their host language

People want to use their own logic in a query: a Python lambda that calls an existing approval function, a C# delegate, or an ordinary Rust closure.

A closure can't be pushed into the browser. So the engine runs the typed part of the query first, captures a bounded, immutable view of the surviving candidates, and runs the callback locally. Then it rechecks element identity before returning live handles. If you declare which fields the callback needs, the capture shrinks to just those fields.

For Python and C#, the callback never crosses into Rust at all. The SDKs talk to a narrow, versioned C ABI, through ctypes in Python and P/Invoke in C#, and element data crosses the boundary in batches rather than one FFI call per property.

## Design decision 3: never retry an action with an unknown outcome

If a click navigates the page away mid-action, PrediQ reports that the outcome is unknown instead of retrying. Retrying a Refund click is how you refund twice. The caller inspects the page and decides what to do.

## Who is this for

- Rust developers who drive Chrome or Edge, or Windows desktop apps, and want relationship-based queries with explicit ambiguity errors.
- Teams with test suites in Python or C# who want one query semantics across languages, with a Rust engine underneath.

## Trade-offs compared with existing crates

- 0.3.0 is a developer preview for Windows x64. It isn't on crates.io yet, so you add it as a path dependency from the checkout, and it needs edition 2024. macOS Accessibility support is planned.
- Offline evaluation returns snapshot identities and values, never live handles. That's by design, but it limits what you can do without a browser.


Repo (MIT or Apache 2.0): https://github.com/coava/PrediQ
Interactive demo (runs in the browser): https://coava.github.io/PrediQ/

I built this with Claude (Anthropic) and Codex (OpenAI) as AI collaborators. They're credited in the repo, and I reviewed and own the design.

---

# Version B: comment for the weekly "What's everyone working on this week?" thread

Use this if the project is under 4 months old, or for a low-key first appearance.

> Working on PrediQ, a Rust UI query engine with Python and C# SDKs. You find elements by relationship, like "the Edit button in the row whose cell says alex@example.test", and a scope that matches more than once is an error instead of "first match wins". Recently I added shadow-root and iframe steps. The fun Rust part has been keeping one Serde query tree evaluated in three places: browser JavaScript, offline snapshots and Windows UI Automation. Repo: https://github.com/coava/PrediQ
