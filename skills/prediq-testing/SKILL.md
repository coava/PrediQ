---
name: prediq-testing
description: Select and run PrediQ conformance, browser, Windows fixture and installed package tests in this repository.
---
# Test
Read Makefile for prerequisites. Use make test for Rust, test-cdp for standalone Chrome, test-python for the wheel and test-csharp for C#. For integrations use the corresponding test-all recipes, including conformance/native_python.py, playwright_locator.py and the two dotnet fixture projects. Windows desktop tests require an interactive session. Keep fixture windows unobscured. Use make test-windows-stress for repeated UIA subscriptions and resource checks. See docs/browser-automation.md for optional Firefox and Edge runs.
Use make test-packages for clean .NET consumers and make test-all for the combined local gate. Capture exit codes and name skipped browsers, OS combinations and external services. Diagnose the first failure and rerun the affected fixture before the combined gate.
