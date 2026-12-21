# Rust framework integration assessment

PrediQ already owns standalone Chrome, Edge and Firefox sessions in Rust. Attaching to an existing session needs a separate adapter that borrows the caller's client. No Rust Selenium or Playwright binding ships with this checkout.

## WebDriver first

Prototype an optional async crate against [thirtyfour](https://docs.rs/thirtyfour/latest/thirtyfour/session/handle/struct.SessionHandle.html). Its execute API accepts separate script arguments and [ScriptRet::elements](https://docs.rs/thirtyfour/latest/thirtyfour/session/scriptret/struct.ScriptRet.html) decodes arrays into WebElement values. The current PrediQ evaluator returns an envelope with items, owners and errors. Preserve the envelope and decode its native references with the owning session. Flattening to an array would lose the failing scope. [Fantoccini](https://docs.rs/fantoccini/latest/fantoccini/struct.Client.html) offers another async script transport if downstream projects need it.

Start with borrowed driver and element roots, typed predicates and ordered native results. Reject callbacks until value and identity rechecks pass. Run the same customers, approval and gates fixtures as the Python and C# clients. Retain the first subframe document so automatic parent fallback fails closed. Verify the caller can still use the driver after dropping every search and result. Keep async dependencies out of the standalone engine.

## Playwright second

The [official language list](https://playwright.dev/docs/languages) omits Rust. A community client such as [playwright-rs](https://docs.rs/playwright-rs/latest/playwright_rs/) offers locators. Require a live proof of custom engine registration before creating pages, intermediate ambiguity errors, locator re-resolution, explicit disposal and compatible driver versions. A one-time handle cannot satisfy the live locator API. Evaluate pinned handles independently with callback and cancellation fixtures.

This assessment reviewed documented interfaces. Neither candidate was compiled or qualified in this work.
