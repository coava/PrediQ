---
name: prediq-development
description: Implement PrediQ engine, protocol, SDK or adapter changes in the PrediQ repository.
---
# Implement a change
Read AGENTS.md and the relevant contract in docs/PrediQ Technical Specification.md. Flag differences and seek approval before revising the specification.
Trace a matching conformance example to its builder, serialization and execution path. Keep portable semantics in crates/prediq-core, browser evaluation in browser-runtime and host callbacks inside their SDK. Check generated or packaged copies of scripts before claiming parity.
For desktop work keep native handles with the adapter, pass only semantic records across the bridge and recheck identity. Add a failing case and a successful scoped lookup. Exercise the installed artifact when changing distribution.
