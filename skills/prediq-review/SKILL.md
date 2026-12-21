---
name: prediq-review
description: Review PrediQ repository changes for query semantics, adapter correctness and release regressions.
---
# Review
Compare the changed path with the specification and conformance fixtures. Trace an ambiguous intermediate scope with a unique final child, an identical replacement node, a protected value and a session closed mid-query. Check exact error code and step, callback inputs, ordering and native identity.
Check which party owns handles and sessions, especially on exceptions, timeouts and cancellation. Check packaged runtime copies and support claims. Report concrete failures with locations, a reproducer and affected bindings. Separate unverified coverage from observed defects.
