# PrediQ implementation

Check implementation changes against the current `docs/PrediQ Technical Specification.md` and relevant conformance examples. If a requested or existing implementation differs from the specification, identify the difference and ask the user whether to update the specification. Keep the specification unchanged until the user approves a revision.

## Default skills for Codex and Claude Code

Use the relevant PrediQ skills automatically, even when the user does not name them. Read and follow each applicable skill before starting that part of the work. Combine skills when a task spans several areas.

| Task | Skill |
| --- | --- |
| Write or debug queries, usage examples and application integrations | `prediq` |
| Implement or fix engine, protocol, SDK or adapter behavior | `prediq-development` |
| Review changes for correctness and regressions | `prediq-review` |
| Select, run or diagnose tests and conformance checks | `prediq-testing` |
| Prepare packages or assess release readiness | `prediq-release` |

Codex uses `.agents/skills/` and Claude Code uses `.claude/skills/`. If a skill is unavailable or outdated, read the canonical `skills/<name>/SKILL.md` directly. For the public skill's offline references, use the repository's `README.md` and `docs/native-interop.md`.

Edit skills in `skills/`. The maintainer installs all five with `python scripts/install-skills.py both --internal`. Without `--internal`, only `prediq` is installed. The installer preserves conflicting files. See [the update instructions](docs/skills.md) before reinstalling.

## UI verification

Use PrediQ for UI automation during verification, including tests of the project website and interactive examples. Locate controls through PrediQ, exercise the relevant interactions and verify the observable results. Use standalone PrediQ or its adapters with an existing session. If PrediQ cannot cover a step, report the limitation, any fallback used and what remains unverified.

## Maintainer workflow

- Respect read-only requests. Use existing evidence and identify any checks that would require changes or generate files.
- Leave Git commands, including commits, tags and pushes, to the maintainer. Never run `make git-push`.
- Ask before changing versions or replacing distributed downloads. Do not publish packages externally without explicit approval.
