# Publishing PrediQ on Show HN

**Submit the [PrediQ repository](https://github.com/coava/PrediQ).** Lead with the problem of choosing the right Refund button when two customers have the same name. Use the approval example to show why someone might want Python inside a UI query.

This is a planning guide. [Hacker News guidelines](https://news.ycombinator.com/newsguidelines.html) ask you to write the submission yourself, prohibit generated or AI-edited comments, and ask you to post manually. Write the title and first comment in your own words.

## 1. Pick the technical angle

Use **XPath alternative** to orient readers. Pick one specific capability for the title, such as calling a Python function inside a UI query. Save the language list, integrations and version details for the discussion.

The [Show HN guidelines](https://news.ycombinator.com/showhn.html) welcome early projects that people can try. The repository gives readers the engine, packages and examples. The website illustrates the lookup in JavaScript. Make that distinction clear when linking to the demo.

Before posting, check that the [Python download](https://github.com/coava/PrediQ/tree/main/packages/python/0.3.0) and [runnable Chrome example](https://coava.github.io/PrediQ/two-alex-smiths.html#run) still match the current release. Pick a time when you can stay around to answer questions.

## 2. Submit the link

1. [Sign in or create an account](https://news.ycombinator.com/login).
2. Open the [submission form](https://news.ycombinator.com/submit).
3. Fill out the fields below and submit once.
4. Open the resulting discussion and add your first comment there. Save the discussion URL.

| Field | What to enter |
| --- | --- |
| Title | Start with `Show HN: PrediQ`, then describe the technical idea in your own words. |
| URL | `https://github.com/coava/PrediQ` |
| Text | Leave blank for a link submission. Put the background in a comment. |

See the [HN FAQ on link submissions](https://news.ycombinator.com/newsfaq.html). For comments, use plain paragraphs, full URLs and indented code blocks as described in [HN formatting help](https://news.ycombinator.com/formatdoc).

## 3. Plan your first comment

Aim for three short paragraphs. Use these prompts to decide what to include.

1. **Your motivation.** What lookup made you want to build PrediQ? What did you personally find awkward about your existing approach? If the Alex Smith table is illustrative, introduce it as an example.
2. **One experiment.** Link to [Two Alex Smiths](https://coava.github.io/PrediQ/#two-orders). Explain the $200 rule and how the two tables differ. The most revealing change is raising $40 to $300. Readers can see the outcome in both tables with one click.
3. **The design trade-off.** Explain why you chose to reuse application code in a query. Mention the Windows x64 developer preview and the cost of evaluating Python callbacks. Pick one design decision you would like to discuss, such as when tests should independently verify a business rule.

## 4. Keep these facts handy for replies

| Reader question | PrediQ 0.3.0 details |
| --- | --- |
| What makes the two tables different? | At $300 and $250, both rows pass the amount test. With two Refund buttons, both rows qualify and `within` raises `AmbiguousMatch`. With only the second button, only the $250 row qualifies. |
| What if neither qualifies? | Restore $40, then lower $250 to $150. Both tables report `NoMatch` at the row step. The final `find()` never runs. |
| Can XPath do this? | Browser XPath can compare numbers and test for descendant buttons. It cannot call an existing Python function. The [approval example](https://coava.github.io/PrediQ/approval.html) shows how PrediQ calls the same currency and membership policy through a lambda. |
| Does it work with Playwright? | Python and C# can use existing sessions. Supported portable queries can return live locators. A Python callback requires a pinned element handle. Repeat the lookup if the UI changes. See [native integration details](../docs/native-interop.md). |
| What are the limits? | The named-column helper is Python-only, reads a full snapshot and expects a simple table with one header row. Its currency parser handles US dollar text. Multi-currency conversion comes from the application policy. See [column helper limits](../docs/query-reference.md#named-columns-and-us-dollar-amounts). |

## 5. Follow the discussion

Look for the submission on [Show New](https://news.ycombinator.com/shownew). The [main Show page](https://news.ycombinator.com/show) has a small points threshold. Absence from that page alone does not mean the submission was removed.

Answer technical questions from your own experience. For bug reports, ask for a minimal example, SDK version and browser. Avoid asking anyone for votes or comments, and leave the original submission in place if it starts slowly.
