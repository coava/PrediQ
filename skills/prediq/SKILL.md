---
name: prediq
description: Write and debug PrediQ queries for end users in Python, Rust or C#, including standalone browsing, Selenium, Playwright and Windows UI Automation.
---
# PrediQ
Start with the user's existing session and language. Use the installed references/README.md for standalone examples and references/native-interop.md for framework adapters. Check the installed SDK version before using preview APIs.

- For duplicate labels, identify a unique business object first. In Python use `page.within(row().has_cell(cell().text("alex@example.test"))).find(button("Edit"))` with builders imported from prediq. Verify zero and duplicate scopes fail even when only one descendant matches.
- Use typed comparisons for portable logic. Keep application policy local in a read-only filter. Declare needed fields with reads when possible. Avoid secrets in selectors and traces.
- Selenium returns its own elements. With the locally built wheel, use `from prediq.playwright import register, prediq` and call `register(api)` before creating pages. For portable queries use `prediq(page).within(customer).locator(button("Edit"))`. For callbacks use a pinned handle via find. Dispose owned handles. Repeat the lookup if the node changes. Never retry an action with unknown outcome.
- For Windows queries scope to the supplied application window and check the platform mapping. In Python use prediq.windows.on_worker and keep COM pointers inside the callback. See the Python Windows preview in references/native-interop.md. Do not translate DOM attributes to invented accessibility fields.
- Demonstrate a unique target and check the observable outcome on a fixture. Keep destructive actions out of demonstrations.
