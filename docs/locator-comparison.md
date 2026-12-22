# Finding the right Alex Smith

[PrediQ](../README.md) · [Quick starts](../README.md#use-prediq-in-your-own-project)

### Which Alex Smith spent more than $200?

**Two Alex Smiths. Two Refund buttons. Find the one for the order over $200.** The name matches both rows. Only the $250 order qualifies.

![Two Alex Smith orders for $40 and $250, each with a Refund button. The $250 order is highlighted.](images/alex-amount-orders.png)

The amount is formatted text in a table cell. The button lives in a different cell of the same row.

![DOM tree showing both Refund buttons and the $250.00 amount in the second row.](images/alex-amount-dom.png)

#### Selenium + XPath

```xpath
//tr[
    td[1]='Alex Smith'
    and number(translate(normalize-space(td[3]), '$,', '')) > 200
]//button[normalize-space(.)='Refund']
```

Read the expression from the inside out. Take the third cell, normalize whitespace, strip dollar signs and commas, convert to a number, then compare. Swap Email and Amount and `td[3]` now reads an email address. The comparison silently returns no matches. You can derive the positions from the headers in XPath, but that adds another lookup for each column.

#### Playwright with Python

Playwright can reuse that XPath. To follow the headers instead, this version builds a column map, parses the prices and checks the qualifying rows in Python. It assumes a settled table with unique headers.

```python
from decimal import Decimal

table = pw.get_by_role("table")
headers = table.get_by_role("columnheader").all_inner_texts()
customer, amount = headers.index("Customer"), headers.index("Amount")
eligible = []
for order in table.locator("tbody > tr").all():
    if not order.get_by_role("button", name="Refund", exact=True).count():
        continue
    cells = order.get_by_role("cell")
    if cells.nth(customer).inner_text() != "Alex Smith":
        continue
    price = cells.nth(amount).inner_text().removeprefix("$").replace(",", "")
    if Decimal(price) > 200:
        eligible.append(order)

if len(eligible) != 1:
    raise ValueError(f"Expected one eligible order, found {len(eligible)}")
refund = eligible[0].get_by_role("button", name="Refund", exact=True)
```

#### PrediQ with Python

```python
from prediq import button, column, row

candidates = row().has_columns(
    column("Customer").text("Alex Smith"),
    column("Amount").currency().gt(200),
)
order = candidates.any("descendants", button("Refund"))
refund = page.within(order).find(button("Refund"))
```

**The same query finds the $250 order after the columns move.** Change the $40 order to $300 and both orders qualify. With both buttons present, the lookup raises `AmbiguousMatch` at the `within` step, before the button search.

#### What if only one Refund button remains?

Remove the first button. At $300 and $250, both orders exceed $200, but only the $250 row contains Refund. The query selects that button. Lower $250 to $150 and neither row satisfies both conditions. The lookup raises `NoMatch` at the `within(order)` step and the button search never runs.

#### Prefer a lambda?

The typed column checks select Alex Smith orders above $200. The lambda keeps only rows that contain an HTML button named Refund.

```python
from prediq import button, column, row

order = row().has_columns(
    column("Customer").text("Alex Smith"),
    column("Amount").currency().gt(200),
).filter(
    lambda r: any(
        e.tag == "button" and e.name == "Refund"
        for e in r.descendants
    )
)

refund = page.within(order).find(button("Refund"))
```

`column("Amount").currency().gt(200)` compares US dollars using decimal arithmetic. It accepts an integer or a finite `Decimal` threshold. Exactly $200 fails the strict comparison.

#### Use lambdas for the entire query

You can pass lambdas directly to `within()` and `find()`. Each `any()` asks whether at least one element passes its test. The same `is_refund` predicate checks that the row contains a Refund button and then selects it.

```python
from decimal import Decimal

is_refund = lambda e: e.tag == "button" and e.name == "Refund"

refund = page.within(
    lambda r: r.tag == "tr"
    and r.cells.any(lambda c: c.text == "Alex Smith")
    and r.cells.any(
        lambda c: c.text.startswith("$")
        and Decimal(c.text[1:].replace(",", "")) > 200
    )
    and r.descendants.any(is_refund)
).find(is_refund)
```

This example assumes one well-formed dollar price per row. It works when columns move because it checks the cell text. If shipping or tax also starts with `$`, use `column("Amount")` to specify which price to compare.

#### Or write a named function

Any function that takes an element and returns `True` or `False` works, not only a lambda. A named function can use a `for` loop, is easier to debug, and you can unit-test and reuse it. Keep it free of side effects, because PrediQ may call it more than once.

```python
from decimal import Decimal

def is_refund(e):
    return e.tag == "button" and e.name == "Refund"

def eligible_order(r):
    """Alex Smith row with a dollar price above $200 and a Refund button."""
    if r.tag != "tr":
        return False
    name_ok = price_ok = False
    for c in r.cells:
        if c.text == "Alex Smith":
            name_ok = True
        elif c.text.startswith("$") and Decimal(c.text[1:].replace(",", "")) > 200:
            price_ok = True
    return name_ok and price_ok and r.descendants.any(is_refund)

refund = page.within(eligible_order).find(is_refund)
```

Why check each cell instead of `r.text`? A row's text joins all of its cells, such as `Alex Smith south@example.test $250.00 Refund`. So `r.text == "Alex Smith"` never matches, and a substring test can't tell which part is the price.

This Python helper uses a full snapshot. It matches exact header text in a single `thead` row of `th` cells over a rectangular `tbody`. Missing headers yield no match. Duplicate requested headers, unsupported spans and invalid prices in evaluated cells raise `PredicateError`. Use US dollar strings such as `$250` or `$1,250.50` and an integer or `Decimal` threshold in dollars. For multiple currencies, see the three-order example below.

### After the refund, one button remains

The $250 order has now been refunded. A second lookup by name still finds a unique Refund button, but it belongs to the **$40 order**.

![Orders page showing two Alex Smiths. Only the $40 order has a Refund button. The $250 order is already refunded.](images/alex-orders.png)

The DOM shows how the ambiguity disappears. Both rows match the name. Searching their descendants for a button drops the second row from the results.

![DOM tree with two matching tr elements and one Refund button under the first row.](images/alex-dom.png)

### What happens if you check only the name?

The following queries intentionally omit the amount and button requirements from the row selector. With the full rule above, the $40 order is too small and the $250 order lacks a button, so no row qualifies.

```python
# Selenium + XPath: one button, on the $40 order.
driver.find_element(By.XPATH, "//tr[td='Alex Smith']//button[.='Refund']")

# Playwright: two rows, but only one button passes the final locator.
rows = pw.get_by_role("row").filter(
    has=pw.get_by_role("cell", name="Alex Smith", exact=True)
).filter(has=pw.get_by_role("button", name="Refund", exact=True))
assert rows.get_by_role("button", name="Refund").count() == 1

# PrediQ: AmbiguousMatch at step 0. The button search never runs.
alex = row().has_cell(cell().text("Alex Smith"))
page.within(alex).find(button("Refund"))
```

Use the email to identify the intended order. On this page, the row now resolves and the button lookup raises `NoMatch`. The other customer's refund stays out of scope.

```python
customer = row().has_cell(cell().text("alex.smith@south.test"))
page.within(customer).find(button("Refund"))
```

### Three Alex Smiths, three Refund buttons, one eligible order

**Which Alex Smith needs manager approval?** All three orders have a Refund button. An eligible order must be pending, have a Refund button and exceed the membership limit in US dollars.

![Three Alex Smith orders with identical Refund buttons. The pending 400 EUR Silver order is highlighted.](images/alex-approval-orders.png)

The Gold order is below its $300 limit. The Platinum order is archived. **Silver qualifies** because €400 converts to $440, above the $400 limit.

Each row exposes the policy inputs as attributes. Here’s the relevant part of the DOM.

![Simplified DOM tree with data-amount, data-currency, data-tier and data-status on each row. The Silver row owns the highlighted Refund button.](images/alex-approval-dom.png)

Suppose your application already uses this Python function. Can your locator call it directly?

```python
from decimal import Decimal

# Fixed example rates and USD limits for this lookup.
rates = {"USD": Decimal("1"), "EUR": Decimal("1.10"), "JPY": Decimal("0.007")}
limits = {"Gold": 300, "Silver": 400, "Platinum": 500}

def requires_approval(amount, currency, tier):
    return Decimal(amount) * rates[currency] > limits[tier]
```

#### Selenium + XPath — the policy stays outside XPath

```xpath
//tr[td='Alex Smith' and @data-status='pending' and .//button[normalize-space(.)='Refund']]
```

This selects **two rows**. Browser XPath can compare numbers, but it cannot call `requires_approval`. You would have to duplicate the rates and limits in the expression or pass the candidates to Python.

#### Playwright — collect, filter and check the rows yourself

Playwright can solve the task in Python. Its locator filters cannot invoke the Python policy directly. On this settled table, the test reads each candidate's attributes, keeps the eligible rows and checks their count before locating Refund.

```python
pending = pw.locator('tr[data-status="pending"]').filter(
    has=pw.get_by_role("cell", name="Alex Smith", exact=True)
).filter(has=pw.get_by_role("button", name="Refund", exact=True))
eligible = []
for order in pending.all():
    if requires_approval(
        order.get_attribute("data-amount"),
        order.get_attribute("data-currency"),
        order.get_attribute("data-tier"),
    ):
        eligible.append(order)

if len(eligible) != 1:
    raise ValueError(f"Expected one eligible order, found {len(eligible)}")
refund = eligible[0].get_by_role("button", name="Refund", exact=True)
```

#### PrediQ — use the policy inside the query

Declare the fields the function needs. PrediQ supplies them to the Python callback, then `within` requires exactly one eligible row before `find` looks for its button.

```python
from prediq import attr, button, cell, row

pending = (
    row().has_cell(cell().text("Alex Smith"))
    .attr("data-status", "pending")
    .any("descendants", button("Refund"))
)
fields = attr("data-amount"), attr("data-currency"), attr("data-tier")
eligible = pending.reads(*fields).filter(
    lambda f: requires_approval(f["data-amount"], f["data-currency"], f["data-tier"])
)
refund = page.within(eligible).find(button("Refund"))
```

Raise the Gold order to $301 and both pending orders qualify. PrediQ raises `AmbiguousMatch` at the row step. If neither qualifies, it raises `NoMatch`. The same query handles all three outcomes.

### How this compares with the usual tools

**YES** means the operation shown provides the check directly. **NO** means you need a different expression, an extra check or a helper.

| Does the lookup… | Selenium + XPath | Playwright | PrediQ |
| --- | --- | --- | --- |
| Find a button by its row's contents? | **YES** — XPath predicate | **YES** — `filter(has=…)` | **YES** — `within` |
| Require exactly one eligible row before the final button lookup? | **NO** — check the row count separately | **NO** — assert the row count separately | **YES** — `within` checks the full row rule |
| Reject two matching buttons before a single click? | **NO** — `find_element` takes the first | **YES** — `click()` requires one target | **YES** — `find` requires one target |
| Identify the ambiguous row step automatically? | **NO** — count the rows separately | **NO** — assert the row count separately | **YES** — `AmbiguousMatch` identifies the step |
| Compare a numeric amount with a fixed limit? | **YES** — `number(@data-amount) > 200` | **YES** — use an XPath locator | **YES** — compare in `filter` |
| Call an existing Python approval policy inside the locator? | **NO** — extract the fields first | **NO** — apply the policy outside the locator | **YES** — pass it to `filter` |
| Use a third-party Python scorer inside the locator? | **NO** — XPath cannot call RapidFuzz | **NO** — page evaluation runs JavaScript | **YES** — call it from the predicate |
| Automatically require one eligible row after Python filtering? | **NO** — check the filtered list | **NO** — check the filtered list | **YES** — `within(eligible)` checks the result |

For the same row guarantee in Selenium, check the size of `find_elements` before searching inside the row. In Playwright, use `expect(rows).to_have_count(1)` before the action. PrediQ makes that check part of every explicit scope.
