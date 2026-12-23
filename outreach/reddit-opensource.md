---
title: "I built PrediQ, an open-source UI query engine that lets you find elements using relationships, lambdas and business logic"
subreddit: r/opensource
flair: Promotional
submit: https://www.reddit.com/r/opensource/submit
---

Hi everyone,

I've been working on an open-source project called **PrediQ** (Predicate + Query), a programmable UI query engine for Rust, Python and C#.

The idea started with a simple question:

**What if we could use the full power of our programming language to find UI elements?**

Instead of expressing everything through CSS selectors or XPath, what if we could use typed queries, lambda expressions, reusable functions and even our existing business logic?

PrediQ works as a standalone engine or alongside Selenium and Playwright. It also works on Windows desktop apps through Windows UI Automation (macOS planned).

Let me show you a simple example.

## Two Alex Smiths. Which Refund?

Imagine a web application containing two customers named Alex Smith.

| Customer | Amount | Action |
|:---------|-------:|:-------|
| Alex Smith | $40 | Refund |
| Alex Smith | $250 | Refund |

Your task is to find the Refund button for the order above $200.

With XPath, you might write something like this:

    //tr[
        td[1]='Alex Smith'
        and number(translate(normalize-space(td[2]), '$,', '')) > 200
    ]//button[normalize-space(.)='Refund']

This works. But what happens when the columns move?

And what happens when your requirements become more complicated?

Here's how the same problem looks in PrediQ using Python.

    from prediq import button, column, row

    order = row().has_columns(
        column("Customer").text("Alex Smith"),
        column("Amount").currency().gt(200),
    ).any("descendants", button("Refund"))

    refund = page.within(order).find(button("Refund"))

The query continues to work when the columns move.

And when the data changes? Raise $40 to $300 and both rows qualify. The XPath matches both, and Selenium's `find_element` quietly takes the first one. PrediQ raises `AmbiguousMatch` and clicks nothing. Lower $250 to $150 and PrediQ raises `NoMatch`. It refuses to guess.

## What about business logic?

Now there are three Alex Smith orders, all with a Refund button. An order needs approval if it's pending and its amount, converted to US dollars, is over the customer's membership limit.

| Tier | Amount | Status |
|:-----|-------:|:-------|
| Gold | 250 USD | pending |
| Silver | 400 EUR | pending |
| Platinum | 80,000 JPY | archived |

Suppose your application already has this function:

    from decimal import Decimal

    rates = {"USD": Decimal("1"), "EUR": Decimal("1.10"), "JPY": Decimal("0.007")}
    limits = {"Gold": 300, "Silver": 400, "Platinum": 500}

    def requires_approval(amount, currency, tier):
        return Decimal(amount) * rates[currency] > limits[tier]

Browser XPath cannot call your Python function.

With PrediQ, you can call it inside the query through a lambda expression.

    from prediq import attr, button, cell, row

    pending = (
        row().has_cell(cell().text("Alex Smith"))
        .attr("data-status", "pending")
        .any("descendants", button("Refund"))
    )

    eligible = pending.reads(
        attr("data-amount"),
        attr("data-currency"),
        attr("data-tier"),
    ).filter(
        lambda f: requires_approval(
            f["data-amount"],
            f["data-currency"],
            f["data-tier"],
        )
    )

    refund = page.within(eligible).find(button("Refund"))

Silver qualifies: €400 is $440, above its $400 limit. Your business rules remain in one place, in code you already test.

## Other features

- Typed queries and lambda expressions
- Parent, child, ancestor, descendant and sibling relationships
- Standalone browser automation
- Selenium and Playwright integration
- Windows desktop apps through Windows UI Automation (macOS planned)
- Shadow DOM in every session, and iframes in PrediQ's own Chrome and Edge sessions
- Explicit ambiguity detection
- Offline DOM snapshot testing

PrediQ is built on a Rust core and is currently a **0.3.0 developer preview for Windows x64**.

Some features, including the named-column and currency helpers above, are currently Python-specific.

I built PrediQ with Claude (Anthropic) and Codex (OpenAI) as AI collaborators, and they're credited in the repo.

## Try it yourself

I've created interactive examples where you can change amounts, swap columns and remove buttons to see how the queries behave.

**Interactive demo**

https://coava.github.io/PrediQ/

**GitHub — MIT or Apache 2.0**

https://github.com/coava/PrediQ

## I'd love your feedback

I'm particularly interested in hearing from developers working with Selenium, Playwright or desktop automation.

- How do you currently handle element selection that depends on business logic?
- Would you prefer typed builders, lambda expressions or a combination of both?
- What would prevent you from using something like PrediQ in your projects?

Feedback, criticism and contributions are welcome!
