# PrediQ skills for Claude Code and Codex

Run from the PrediQ checkout with Python 3.12. Choose one command and point it at the project where you write automation.

```powershell
python scripts/install-skills.py claude --project D:\work\my-tests
python scripts/install-skills.py codex --project D:\work\my-tests
python scripts/install-skills.py both --project D:\work\my-tests
```

The installer copies the [shared skill](../skills/prediq/SKILL.md) and offline copies of the README and native adapter guide into `.claude/skills/prediq` or `.agents/skills/prediq`. It leaves the runtime and user settings alone. Start a fresh session in the destination project and try `/prediq` in Claude Code or `$prediq` in Codex followed by “Find Edit for alex@example.test in my existing Selenium session and test duplicate rows.”

For maintainers, run `python scripts/install-skills.py both --internal` in the checkout. This adds prediq-development, prediq-review, prediq-testing and prediq-release. The generated folders are local copies. Edit the canonical sources under skills/. Reinstalling identical files is safe. For an update, move aside any conflicting skill folder first and review local changes. To uninstall, remove only the installed PrediQ skill folders.
