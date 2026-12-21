# PrediQ — LINQ for UI Automation

## 50 XPath cases with Playwright and PrediQ typed-query translations

This companion to specification 0.10 pairs selectors from ownCloud Web, Jenkins Acceptance Test Harness and OpenStack Horizon with Python translations. Each case links to the original source line at a fixed revision. XPath strings are reconstructed from source literals, joining split lines and replacing format arguments with sample values such as Plan, Alex, move, row 2 and column 3. They are examples for review. Browser equivalence and performance have yet to be measured.

PrediQ translations use the typed query vocabulary in specification section 3.1. On paper, all 50 base selectors are expressible as typed queries with no callback and no pure lambda. The ten policy variants are hybrid queries using `filter`. Six cases add a semantic intent variant. The gap analysis at the end lists the operators this exercise added to the vocabulary. The pure-lambda translations from draft 0.9 are kept in `archive/PrediQ - 50 XPath cases with lambda translations (draft 0.9).md` for the fallback-cost check.

| Cases | Search problem | Development | Reserved for final evaluation |
| --- | --- | --- | --- |
| 01–10 | Tables and grids | 01–08 | 09–10 |
| 11–20 | Nested scopes and ownership | 11–18 | 19–20 |
| 21–30 | Ancestors, labels and siblings | 21–28 | 29–30 |
| 31–40 | Multiple conditions and exclusions | 31–38 | 39–40 |
| 41–50 | Dynamic and repeated controls | 41–48 | 49–50 |

The split is provisional. Group related templates before freezing the benchmark. The corpus includes shorter controls where the challenge is repeated state or alternative markup. Its concentration in three suites limits generalization.

### Reading the translations

- **pw** is a synchronous Playwright Python page or the original search root. **pq** is the corresponding proposed PrediQ scope. Each block defines a lazy Playwright locator, a PrediQ typed query `match` and a PrediQ list. Resolve the locator with `locator.all()` on a settled fixture and compare ordered element identities with `matches`. For live tests, wait for the fixture state before collecting lists. Require exactly one eligible target before any action.
- The goal is equivalent target sets on ordinary light-DOM fixtures. Use visible candidates, unique IDs, standard lowercase HTML attributes and simple text labels. Include relevant ancestors in scope. XPath can include hidden nodes, and direct text nodes, rendered text and accessible names can differ. Treat differences as explicit fixture outcomes. Parent or ancestor text can include descendants. Avoid inferring an accessible role from a tag alone.
- CSS through Playwright is intentional when structure, attribute substrings or child order are part of the source contract. A role locator can inadvertently broaden an exact element search. Preserve literal class substring checks even where the original condition looks fragile.
- **Policy variants** are new benchmark proposals layered on ten sourced expressions. The upstream tests establish the selectors only. They do not document these exact business rules. Record these variants separately from source behavior and obtain real policy provenance before treating them as field evidence.
- **Semantic intent variants** appear on six cases whose intent is a control's meaning rather than its markup. They use `button()` and `link()` alongside Playwright's `get_by_role`. The structural translation remains the scored equivalence answer. Score intent variants separately, on resilience to intent-preserving changes such as `<button>` becoming `<a role="button">`. A semantic query can match more than the source XPath. Record that broadening as a fixture outcome.
- **Semantic rules in the browser MVP.** `button()` matches `<button>`, `<input type="button|submit|reset">` and explicit `role="button"`. `link()` matches `<a href>` and explicit `role="link"`. The name is `aria-label` when present, otherwise rendered text. Names from `alt`, `title`, `aria-labelledby` and label association need the computed accessible names deferred in the specification.

### Shared Python vocabulary

PrediQ operators come from the proposed `prediq` package. The fragments below are ordinary query values: reusing one costs nothing at runtime, and every fragment remains optimizable. Count their lines when comparing implementations. The `exact` helper and `view_css` serve the Playwright translations.

```python
import re

from prediq import any_el, any_of, button, el, link, not_

view_css = 'select:is([name="defaultView"],[name="_.defaultViewName"])'

def exact(text):
    return re.compile(r"^\s*" + r"\s+".join(map(re.escape, text.split())) + r"\s*$")

def div_id(value):
    return el("div").id(value)

file_row = el("tr").has(any_el().attr("data-test-resource-name", "Plan"))

link_name = el("span").class_contains("files-links-name").text("Plan")

download = el("button").has(el("span").text("Download"))

target_input = el("input").id("textarea._.targets").attr("name", "_.targets")

preference_cell = (
    el("td")
    .preceded_by(el("td").text("Plan"))
    .inside(el("div").attr("class", "account-table"))
)
```

### Shared business-rule fixture

For the ten marked cases, add ordinary synthetic policy inputs to each candidate as `data-*` attributes. Use a frozen reference date, one shared policy implementation and independently labeled expectations. Provide all three implementations the same values. Keep expected outcomes out of the DOM.

```python
from datetime import date, timedelta
from difflib import SequenceMatcher

today = date(2026, 12, 15)
allowed = frozenset({"sales", "support"})

def ratio(d):
    limit = int(d["data-limit"])
    return limit > 0 and 5 * int(d["data-used"]) >= 4 * limit

def due(d):
    return today <= date.fromisoformat(d["data-date"]) < today + timedelta(days=30)

def member(d):
    return d.get("data-team") in allowed

def similar(d):
    label = " ".join(d["data-label"].casefold().split())
    return SequenceMatcher(None, label, "release plan", autojunk=False).ratio() >= 0.9

def permitted(d):
    return member(d) and d["data-approved"] == "yes" and d["data-locked"] == "no"

def eligible_playwright(locator, policy):
    return [item for item in locator.all()
            if policy(item.evaluate("(el) => Object.fromEntries([...el.attributes].map(a => [a.name, a.value]))"))]

def eligible_selenium(driver, xpath, policy):
    return [item for item in driver.find_elements("xpath", xpath)
            if policy(driver.execute_script(
                "return Object.fromEntries([...arguments[0].attributes].map(a => [a.name, a.value]))", item))]

def eligible_prediq(query, policy, fields):
    return pq.find_all(query.filter(policy, reads=fields))
```

The typed query runs in the browser. The experimental Python binding captures the declared attributes of surviving candidates in one batch and runs the policy locally on each attribute dictionary (specification strategy 3). The adapters above illustrate policy reuse on settled fixtures. Batch reads for timing runs. Exercise zero denominators, exactly 80% utilization, the excluded 30th day, missing team IDs, similarity ties and locked records. Also run one custom policy as a pure lambda over the whole scope to exercise strategy 4 fallback.

## Tables and grids

### 01. Tags cell for a named file

[owncloud/web · actions.ts L102](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/resource/actions.ts#L102)

```xpath
//*[@data-test-resource-name="Plan"]/ancestor::tr//td[contains(@class, "oc-table-data-cell-tags")]
```

```python
# Playwright
locator = pw.locator(
    'tr:has([data-test-resource-name="Plan"]) td[class*="oc-table-data-cell-tags"]'
)

# PrediQ
match = (
    el("td")
    .class_contains("oc-table-data-cell-tags")
    .inside(file_row)
)
matches = pq.find_all(match)
```

**Proposed policy variant · ratio** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, ratio)
playwright_hits = eligible_playwright(locator, ratio)
prediq_hits = eligible_prediq(match, ratio, ['data-limit', 'data-used'])
```

### 02. Lock indicator in a file row

[owncloud/web · actions.ts L131](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/resource/actions.ts#L131)

```xpath
//*[@data-test-resource-name="Plan"]/ancestor::tr//td//span[@data-test-indicator-type="resource-locked"]
```

```python
# Playwright
locator = pw.locator(
    'tr:has([data-test-resource-name="Plan"]) td span[data-test-indicator-type="resource-locked"]'
)

# PrediQ
match = (
    el("span")
    .attr("data-test-indicator-type", "resource-locked")
    .inside(el("td").inside(file_row))
)
matches = pq.find_all(match)
```

### 03. Thumbnail in a resource row

[owncloud/web · actions.ts L138](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/resource/actions.ts#L138)

```xpath
//span[@data-test-resource-name="Plan"]/ancestor::tr[contains(@class, "oc-tbody-tr")]//img[contains(@class,"oc-resource-thumbnail")]
```

```python
# Playwright
locator = pw.locator(
    'tr[class*="oc-tbody-tr"]:has(span[data-test-resource-name="Plan"]) img[class*="oc-resource-thumbnail"]'
)

# PrediQ
match = (
    el("img")
    .class_contains("oc-resource-thumbnail")
    .inside(
        el("tr")
        .class_contains("oc-tbody-tr")
        .has(el("span").attr("data-test-resource-name", "Plan"))
    )
)
matches = pq.find_all(match)
```

### 04. User marker for the selected file

[owncloud/web · utils.ts L5](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/share/utils.ts#L5)

```xpath
//*[@data-test-resource-name="Plan"]/ancestor::tr//span[@data-test-user-name="Alex"]
```

```python
# Playwright
locator = pw.locator('tr:has([data-test-resource-name="Plan"]) span[data-test-user-name="Alex"]')

# PrediQ
match = (
    el("span")
    .attr("data-test-user-name", "Alex")
    .inside(file_row)
)
matches = pq.find_all(match)
```

### 05. Peer cell in a ScienceMesh connection

[owncloud/web · actions.ts L13](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/federation/actions.ts#L13)

```xpath
//div[@id="sciencemesh-connections"]//td[text()="Plan"]/parent::tr/td[text()="Alex"]
```

```python
# Playwright
locator = pw.locator(
    'div#sciencemesh-connections tr:has(> td:text-is("Plan")) > td:text-is("Alex")'
)

# PrediQ
match = (
    el("td")
    .text("Alex")
    .parent(el("tr").has_child(el("td").text("Plan")))
    .inside(div_id("sciencemesh-connections"))
)
matches = pq.find_all(match)
```

### 06. Edit a named volume from its action cell

[openstack/horizon · test_volumes.py L375](https://github.com/openstack/horizon/blob/b27f441a065ec0630caf0e41b7fd40d8066fa693/openstack_dashboard/test/selenium/integration/test_volumes.py#L375)

```xpath
.//tr[@data-display='Plan']/td[@class='actions_column']/div/a[normalize-space()='Edit Volume']
```

```python
# Playwright
locator = pw.locator('tr[data-display="Plan"] > td[class="actions_column"] > div > a').filter(has_text=exact('Edit Volume'))

# PrediQ
match = (
    el("a")
    .text("Edit Volume")
    .parent(
        el("div").parent(
            el("td").attr("class", "actions_column").parent(
                el("tr").attr("data-display", "Plan"))))
)
matches = pq.find_all(match)
```

The source builds the expression across two lines. Keep the action cell class exact.

### 07. Second link in a specified row and column

[jenkinsci/acceptance-test-harness · JobsGridPortlet.java L71](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/dashboard_view/JobsGridPortlet.java#L71)

```xpath
//tbody/tr[2]/td[3]/a[2]
```

```python
# Playwright
locator = pw.locator('tbody > tr:nth-of-type(2) > td:nth-of-type(3) > a:nth-of-type(2)')

# PrediQ
match = (
    el("a").nth_of_type(2)
    .parent(
        el("td").nth_of_type(3).parent(
            el("tr").nth_of_type(2).parent(
                el("tbody"))))
)
matches = pq.find_all(match)
```

XPath positions are one-based among siblings of the selected type. This is per tbody, not a global row index.

### 08. First element under the RAW link’s grandparent

[jenkinsci/acceptance-test-harness · JobConfigHistory.java L50](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/job_config_history/JobConfigHistory.java#L50)

```xpath
//table//a[text()='(RAW)']/../../*[1]
```

```python
# Playwright
locator = pw.locator('table *:has(> * > a:text-is("(RAW)")) > :first-child')

# PrediQ
match = (
    any_el().nth_child(1)
    .parent(
        any_el().has_child(
            any_el().has_child(
                el("a").text("(RAW)").inside(el("table")))))
)
matches = pq.find_all(match)
```

The source takes the first element child of each grandparent, regardless of tag. Include a preceding header cell in the fixture.

### 09. Rows identified by test metadata

[jenkinsci/acceptance-test-harness · TestReport.java L53](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/junit/TestReport.java#L53)

```xpath
//tr[td[@data='Plan']]
```

```python
# Playwright
locator = pw.locator('tr:has(> td[data="Plan"])')

# PrediQ
match = (
    el("tr")
    .has_child(el("td").attr("data", "Plan"))
)
matches = pq.find_all(match)
```

**Proposed policy variant · member** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, member)
playwright_hits = eligible_playwright(locator, member)
prediq_hits = eligible_prediq(match, member, ['data-team'])
```

### 10. Second job group in the pipeline table

[jenkinsci/acceptance-test-harness · StageView.java L30](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/stageview/StageView.java#L30)

```xpath
//*[@id="pipeline-box"]/div/div/table/tbody[2]
```

```python
# Playwright
locator = pw.locator('#pipeline-box > div > div > table > tbody:nth-of-type(2)')

# PrediQ
match = (
    el("tbody").nth_of_type(2)
    .parent(
        el("table").parent(
            el("div").parent(
                el("div").parent(
                    any_el().id("pipeline-box")))))
)
matches = pq.find_all(match)
```

## Nested scopes and ownership

### 11. Role toggle belonging to a public link

[owncloud/web · actions.ts L70](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/link/actions.ts#L70)

```xpath
//span[contains(@class, "files-links-name") and text()="Plan"]//ancestor::li//button[contains(@class, "link-role-dropdown-toggle")]
```

```python
# Playwright
locator = pw.locator(
    'li:has(span[class*="files-links-name"]:text-is("Plan")) button[class*="link-role-dropdown-toggle"]'
)

# PrediQ
match = (
    el("button")
    .class_contains("link-role-dropdown-toggle")
    .inside(el("li").has(link_name))
)
matches = pq.find_all(match)
```

A nested list can match more than one ancestor. Compare all owners before narrowing the scope.

### 12. Download within the matching application item

[owncloud/web · actions.ts L9](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-store/actions.ts#L9)

```xpath
//a[contains(., "Plan")]/ancestor::li//button[.//span[text()="Download"]]
```

```python
# Playwright
locator = pw.locator('li').filter(has=pw.locator('a').filter(has_text=re.compile('Plan'))).locator('button:has(span:text-is("Download"))')

# PrediQ
match = (
    download
    .inside(el("li").has(el("a").text_contains("Plan")))
)
matches = pq.find_all(match)
```

**Proposed policy variant · due** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, due)
playwright_hits = eligible_playwright(locator, due)
prediq_hits = eligible_prediq(match, due, ['data-date'])
```

### 13. Download a specific application version

[owncloud/web · actions.ts L10](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-store/actions.ts#L10)

```xpath
//tr[@data-item-id="Plan"]//button[.//span[text()="Download"]]
```

```python
# Playwright
locator = pw.locator('tr[data-item-id="Plan"] button:has(span:text-is("Download"))')

# PrediQ
match = (
    download
    .inside(el("tr").attr("data-item-id", "Plan"))
)
matches = pq.find_all(match)
```

### 14. Resource name inside search previews

[owncloud/web · actions.ts L91](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/resource/actions.ts#L91)

```xpath
//div[@id="files-global-search-options"]//li[contains(@class,"preview")]//span[@class="oc-resource-name"]
```

```python
# Playwright
locator = pw.locator(
    'div#files-global-search-options li[class*="preview"] span[class="oc-resource-name"]'
)

# PrediQ
match = (
    el("span")
    .attr("class", "oc-resource-name")
    .inside(
        el("li")
        .class_contains("preview")
        .inside(div_id("files-global-search-options"))
    )
)
matches = pq.find_all(match)
```

### 15. Named action in the file sidebar

[owncloud/web · actions.ts L79](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/resource/actions.ts#L79)

```xpath
//div[contains(@class, "files-side-bar")]//*[contains(@data-testid, "action-handler")]//span[text()="Plan"]
```

```python
# Playwright
locator = pw.locator(
    'div[class*="files-side-bar"] [data-testid*="action-handler"] span:text-is("Plan")'
)

# PrediQ
match = (
    el("span")
    .text("Plan")
    .inside(
        any_el()
        .attr("data-testid").contains("action-handler")
        .inside(el("div").class_contains("files-side-bar"))
    )
)
matches = pq.find_all(match)
```

### 16. Button associated with a DSL target field

[jenkinsci/acceptance-test-harness · JobDslBuildStep.java L26](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/job_dsl/JobDslBuildStep.java#L26)

```xpath
//div[div/input[@id='textarea._.targets' and @name='_.targets']]//*[@type='button']
```

```python
# Playwright
locator = pw.locator(
    'div:has(> div > input[id="textarea._.targets"][name="_.targets"]) [type="button"]'
)

# PrediQ
match = (
    any_el()
    .attr("type", "button")
    .inside(el("div").has_child(el("div").has_child(target_input)))
)
matches = pq.find_all(match)
```

### 17. Advanced controls for an SVN setting

[jenkinsci/acceptance-test-harness · SubversionScm.java L25](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/subversion/SubversionScm.java#L25)

```xpath
//td[table/tbody/tr/td[@class='setting-main']/input[@name='_.ignoreDirPropChanges']]/div[@class='advancedLink']//button
```

```python
# Playwright
locator = pw.locator(
    'td:has(> table > tbody > tr > td[class="setting-main"] > input[name="_.ignoreDirPropChanges"]) > div[class="advancedLink"] button'
)

# PrediQ
match = (
    el("button")
    .inside(
        el("div").attr("class", "advancedLink").parent(
            el("td").has_child(
                el("table").has_child(
                    el("tbody").has_child(
                        el("tr").has_child(
                            el("td").attr("class", "setting-main").has_child(
                                el("input").attr("name", "_.ignoreDirPropChanges"))))))))
)
matches = pq.find_all(match)
```

The setting must belong to the exact nested table path. Include a similar input inside an unrelated table.

### 18. First description block within the view message

[jenkinsci/acceptance-test-harness · MainPanel.java L16](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/dashboard_view/read/MainPanel.java#L16)

```xpath
//div[@id="main-panel"]/div[@id="view-message"]/div[@id="description"]/div[1]
```

```python
# Playwright
locator = pw.locator('div#main-panel > div#view-message > div#description > div:first-of-type')

# PrediQ
match = (
    el("div").nth_of_type(1)
    .parent(
        div_id("description").parent(
            div_id("view-message").parent(
                div_id("main-panel"))))
)
matches = pq.find_all(match)
```

### 19. Active tab link in the main panel

[jenkinsci/acceptance-test-harness · MainPanel.java L14](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/dashboard_view/read/MainPanel.java#L14)

```xpath
//div[@id="main-panel"]//div[@class="tab active"]/a
```

```python
# Playwright
locator = pw.locator('div#main-panel div[class="tab active"] > a')

# PrediQ
match = (
    el("a")
    .parent(
        el("div")
        .attr("class", "tab active")
        .inside(div_id("main-panel"))
    )
)
matches = pq.find_all(match)
```

### 20. Project scan link identified by its child label

[jenkinsci/acceptance-test-harness · GitLabPluginTest.java L365](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/test/java/plugins/GitLabPluginTest.java#L365)

```xpath
//a[span[@class='task-link-text' and text()='Scan GitLab Project Now']]
```

```python
# Playwright
locator = pw.locator('a:has(> span[class="task-link-text"]:text-is("Scan GitLab Project Now"))')

# PrediQ
match = (
    el("a")
    .has_child(
        el("span")
        .attr("class", "task-link-text")
        .text("Scan GitLab Project Now")
    )
)
matches = pq.find_all(match)
```

**Semantic intent variant** — scored separately on resilience.

```python
# Playwright
intent_locator = pw.get_by_role("link", name="Scan GitLab Project Now", exact=True)

# PrediQ
intent = link("Scan GitLab Project Now")
```

The intent is the scan link, not its inner span markup. The variant survives a changed label class or a removed wrapper span. The fixture link needs an `href`, which the XPath does not require.

**Proposed policy variant · permitted** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, permitted)
playwright_hits = eligible_playwright(locator, permitted)
prediq_hits = eligible_prediq(match, permitted, ['data-team', 'data-approved', 'data-locked'])
```

## Ancestors, labels and siblings

### 21. In-app preference to the right of a named account setting

[owncloud/web · actions.ts L17](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/account/actions.ts#L17)

```xpath
//div[@class="account-table"]//td[text()="Plan"]//following-sibling::td//span//input[@aria-label="In-App"]
```

```python
# Playwright
locator = pw.locator(
    'div[class="account-table"] td:text-is("Plan") ~ td span input[aria-label="In-App"]'
)

# PrediQ
match = (
    el("input")
    .attr("aria-label", "In-App")
    .inside(el("span").inside(preference_cell))
)
matches = pq.find_all(match)
```

Use a flat row with an ordinary text label. The source’s double slash also visits descendants of the anchor cell. Add nested cells as a divergence probe.

### 22. Public link paragraphs after a heading

[owncloud/web · actions.ts L74](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/link/actions.ts#L74)

```xpath
//ul//h4[text()='Plan']/following-sibling::div//p
```

```python
# Playwright
locator = pw.locator('ul h4:text-is("Plan") ~ div p')

# PrediQ
match = (
    el("p")
    .inside(
        el("div").preceded_by(
            el("h4").text("Plan").inside(el("ul"))))
)
matches = pq.find_all(match)
```

### 23. Form containing a password-protection notice

[owncloud/web · public.ts L15](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/page/public.ts#L15)

```xpath
//span[contains(text(),"password-protected")]/ancestor::form
```

```python
# Playwright
locator = pw.locator('form').filter(has=pw.locator('span').filter(has_text=re.compile('password-protected')))

# PrediQ
match = (
    el("form")
    .has(el("span").text_contains("password-protected"))
)
matches = pq.find_all(match)
```

**Proposed policy variant · similar** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, similar)
playwright_hits = eligible_playwright(locator, similar)
prediq_hits = eligible_prediq(match, similar, ['data-label'])
```

### 24. List item owning a breadcrumb label

[owncloud/web · actions.ts L47](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/resource/actions.ts#L47)

```xpath
//*[@id="files-breadcrumb"]//span[text()='Plan']//ancestor::li
```

```python
# Playwright
locator = pw.locator('#files-breadcrumb li:has(span:text-is("Plan"))')

# PrediQ
match = (
    el("li")
    .has(
        el("span")
        .text("Plan")
        .inside(any_el().id("files-breadcrumb"))
    )
)
matches = pq.find_all(match)
```

Keep the breadcrumb list inside its navigation container. A wrapping list outside that container is a separate ancestor-axis edge case.

### 25. Div siblings after the field label

[openstack/horizon · widgets.py L84](https://github.com/openstack/horizon/blob/b27f441a065ec0630caf0e41b7fd40d8066fa693/openstack_dashboard/test/selenium/widgets.py#L84)

```xpath
.//*[@for='Plan']/following-sibling::div
```

```python
# Playwright
locator = pw.locator('[for="Plan"] ~ div')

# PrediQ
match = (
    el("div")
    .preceded_by(any_el().attr("for", "Plan"))
)
matches = pq.find_all(match)
```

### 26. Descendants of data cells in a labeled row

[openstack/horizon · widgets.py L153](https://github.com/openstack/horizon/blob/b27f441a065ec0630caf0e41b7fd40d8066fa693/openstack_dashboard/test/selenium/widgets.py#L153)

```xpath
.//*[text()='Plan']//ancestor::tr/td//*
```

```python
# Playwright
locator = pw.locator('tr:has(:text-is("Plan")) > td *')

# PrediQ
match = (
    any_el()
    .inside(
        el("td").parent(
            el("tr").has(any_el().text("Plan"))))
)
matches = pq.find_all(match)
```

Use leaf labels. XPath text() tests direct nodes, while PrediQ rendered text aggregates children. A wrapper with identical text is a deliberate stress case.

### 27. First span after a named category anchor

[jenkinsci/acceptance-test-harness · LogParserOutputPage.java L142](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/logparser/LogParserOutputPage.java#L142)

```xpath
//a[@name='PLAN1']/following-sibling::span[1]
```

```python
# Playwright
locator = pw.locator('a[name="PLAN1"] ~ span').first

# PrediQ
match = (
    el("span")
    .first_after(el("a").attr("name", "PLAN1"))
)
matches = pq.find_all(match)
```

Scope Playwright to one named anchor. The first span may be separated from it by other tags. With repeated anchors, evaluate per anchor and deduplicate.

### 28. First span after the paragraph owning a category anchor

[jenkinsci/acceptance-test-harness · LogParserOutputPage.java L146](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/logparser/LogParserOutputPage.java#L146)

```xpath
//a[@name='PLAN1']/parent::p/following-sibling::span[1]
```

```python
# Playwright
locator = pw.locator('p:has(> a[name="PLAN1"]) ~ span').first

# PrediQ
match = (
    el("span")
    .first_after(el("p").has_child(el("a").attr("name", "PLAN1")))
)
matches = pq.find_all(match)
```

Use one owning paragraph per scope. The sibling belongs to the paragraph, not the anchor.

### 29. Diff links following the matching filename

[jenkinsci/acceptance-test-harness · Changes.java L40](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/po/Changes.java#L40)

```xpath
//a[text()='/Plan']/following-sibling::a[text()='(diff)']
```

```python
# Playwright
locator = pw.locator('a:text-is("/Plan") ~ a:text-is("(diff)")')

# PrediQ
match = (
    el("a")
    .text("(diff)")
    .preceded_by(el("a").text("/Plan"))
)
matches = pq.find_all(match)
```

**Semantic intent variant** — scored separately on resilience.

```python
# Playwright
intent_locator = pw.locator('a:text-is("/Plan") ~ *').and_(
    pw.get_by_role("link", name="(diff)", exact=True))

# PrediQ
intent = link("(diff)").preceded_by(link("/Plan"))
```

Playwright role locators have no sibling relation, so the closest form still needs CSS. PrediQ keeps the relation typed.

### 30. Plugin row identified by an input name prefix

[jenkinsci/acceptance-test-harness · PluginManager.java L309](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/po/PluginManager.java#L309)

```xpath
//input[starts-with(@name,'plugin.Plan.')]/ancestor::tr
```

```python
# Playwright
locator = pw.locator('tr:has(input[name^="plugin.Plan."])')

# PrediQ
match = (
    el("tr")
    .has(el("input").attr("name").starts_with("plugin.Plan."))
)
matches = pq.find_all(match)
```

**Proposed policy variant · ratio** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, ratio)
playwright_hits = eligible_playwright(locator, ratio)
prediq_hits = eligible_prediq(match, ratio, ['data-limit', 'data-used'])
```

## Multiple conditions and exclusions

### 31. Default view by option text or stored value

[jenkinsci/acceptance-test-harness · NestedView.java L25](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/nested_view/NestedView.java#L25)

```xpath
//select[@name='defaultView' or @name='_.defaultViewName']/option[normalize-space(.)='Plan' or @value='Plan']
```

```python
# Playwright
locator = pw.locator(view_css + ' > option').filter(has_text=exact('Plan')).or_(pw.locator(view_css + ' > option[value="Plan"]'))

# PrediQ
match = (
    el("option")
    .parent(el("select").attr("name").in_("defaultView", "_.defaultViewName"))
    .and_(any_of(any_el().text("Plan"), any_el().attr("value", "Plan")))
)
matches = pq.find_all(match)
```

Option visibility and innerText differ for closed native selects. Use an expanded list box with rendered options and check browser behavior before scoring.

### 32. View link outside an active tab

[jenkinsci/acceptance-test-harness · NestedView.java L36](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/nested_view/NestedView.java#L36)

```xpath
//*[contains(@class, 'inactive') or not(contains(@class, 'active'))]/a[text()='Plan']
```

```python
# Playwright
locator = pw.locator(':is([class*="inactive"],:not([class*="active"])) > a:text-is("Plan")')

# PrediQ
match = (
    el("a")
    .text("Plan")
    .parent(any_of(
        any_el().class_contains("inactive"),
        not_(any_el().class_contains("active"))))
)
matches = pq.find_all(match)
```

The substring active also appears in inactive. Preserve the explicit inactive branch.

### 33. Console link labeled by a span or an image

[jenkinsci/acceptance-test-harness · BuildHistory.java L38](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/po/BuildHistory.java#L38)

```xpath
//a[@href]/span[text() = 'Console output']/.. | //a[@href][img/@alt = 'Console output']
```

```python
# Playwright
locator = pw.locator(
    'a[href]:has(> span:text-is("Console output")), a[href]:has(> img[alt="Console output"])'
)

# PrediQ
match = (
    el("a")
    .attr("href").exists()
    .has_child(any_of(
        el("span").text("Console output"),
        el("img").attr("alt", "Console output")))
)
matches = pq.find_all(match)
```

**Semantic intent variant · deferred** — `link("Console output")` would need the image's `alt` text as the link's accessible name. The browser MVP name rule covers `aria-label` and rendered text only.

**Proposed policy variant · member** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, member)
playwright_hits = eligible_playwright(locator, member)
prediq_hits = eligible_prediq(match, member, ['data-team'])
```

### 34. Submit action in either footer markup

[jenkinsci/acceptance-test-harness · ConfigurablePageObject.java L50](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/po/ConfigurablePageObject.java#L50)

```xpath
//div[contains(@class, 'bottom-sticker-inner')]//input[@type='submit'] | //div[contains(@class, 'bottom-sticker-inner')]//button[contains(@name, 'Submit')]
```

```python
# Playwright
locator = pw.locator(
    'div[class*="bottom-sticker-inner"] :is(input[type="submit"],button[name*="Submit"])'
)

# PrediQ
match = (
    any_of(
        el("input").attr("type", "submit"),
        el("button").attr("name").contains("Submit"))
    .inside(el("div").class_contains("bottom-sticker-inner"))
)
matches = pq.find_all(match)
```

Use canonical lowercase input types. CSS attribute matching for HTML type may be case-insensitive.

### 35. Add Parameter excluding the top duplicate

[jenkinsci/acceptance-test-harness · Job.java L399](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/po/Job.java#L399)

```xpath
//button[normalize-space(string(.)) = 'Add Parameter' and not(contains(@class, 'hetero-list-add-top'))]
```

```python
# Playwright
locator = pw.locator('button:not([class*="hetero-list-add-top"])').filter(has_text=exact('Add Parameter'))

# PrediQ
match = (
    el("button")
    .text("Add Parameter")
    .and_(not_(any_el().class_contains("hetero-list-add-top")))
)
matches = pq.find_all(match)
```

**Semantic intent variant** — scored separately on resilience.

```python
# Playwright
intent_locator = pw.get_by_role("button", name="Add Parameter", exact=True).and_(
    pw.locator(':not([class*="hetero-list-add-top"])'))

# PrediQ
intent = button("Add Parameter").and_(not_(any_el().class_contains("hetero-list-add-top")))
```

The exclusion is structural and stays. The variant also accepts `<input type="button">` and explicit `role="button"` markup.

### 36. Unselected plugin choices under a category

[jenkinsci/acceptance-test-harness · WizardCustomizeJenkins.java L140](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/po/WizardCustomizeJenkins.java#L140)

```xpath
//div[contains(@class, 'plugins-for-category')]/div[contains(@class, 'plugin') and not(contains(@class, 'selected'))]
```

```python
# Playwright
locator = pw.locator(
    'div[class*="plugins-for-category"] > div[class*="plugin"]:not([class*="selected"])'
)

# PrediQ
match = (
    el("div")
    .class_contains("plugin")
    .and_(not_(any_el().class_contains("selected")))
    .parent(el("div").class_contains("plugins-for-category"))
)
matches = pq.find_all(match)
```

### 37. Disk graph using either URL convention

[jenkinsci/acceptance-test-harness · DiskUsagePluginTest.java L98](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/test/java/plugins/DiskUsagePluginTest.java#L98)

```xpath
//img[@src='disk-usage/graph/png' or starts-with(@src, 'diskUsage/graph/png')]
```

```python
# Playwright
locator = pw.locator('img[src="disk-usage/graph/png"], img[src^="diskUsage/graph/png"]')

# PrediQ
match = (
    el("img")
    .and_(any_of(
        any_el().attr("src", "disk-usage/graph/png"),
        any_el().attr("src").starts_with("diskUsage/graph/png")))
)
matches = pq.find_all(match)
```

### 38. Sign out through a link or a button

[openstack/horizon · test_federation_login.py L267](https://github.com/openstack/horizon/blob/b27f441a065ec0630caf0e41b7fd40d8066fa693/openstack_dashboard/test/selenium/integration/test_federation_login.py#L267)

```xpath
//*[self::a or self::button][contains(normalize-space(.), 'Sign Out')]
```

```python
# Playwright
locator = pw.locator('a, button').filter(has_text=re.compile('Sign Out'))

# PrediQ
match = (
    any_of(el("a"), el("button"))
    .text_contains("Sign Out")
)
matches = pq.find_all(match)
```

**Semantic intent variant** — scored separately on resilience.

```python
# Playwright
intent_locator = pw.get_by_role("link", name="Sign Out").or_(
    pw.get_by_role("button", name="Sign Out"))

# PrediQ
intent = any_of(link(), button()).text_contains("Sign Out")
```

Playwright's inexact name match is a case-insensitive substring. PrediQ's `text_contains` is case-sensitive. Record the difference as a fixture outcome.

### 39. Task label in either navigation layout

[jenkinsci/acceptance-test-harness · Matchers.java L104](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/Matchers.java#L104)

```xpath
//div[@id='tasks']/div/span/a/span[text()='Plan'] | //div[@id='tasks']/div/a[text()='Plan']
```

```python
# Playwright
locator = pw.locator(
    'div#tasks > div > span > a > span:text-is("Plan"), div#tasks > div > a:text-is("Plan")'
)

# PrediQ
match = (
    any_of(
        el("span").parent(
            el("a").parent(
                el("span").parent(
                    el("div").parent(div_id("tasks"))))),
        el("a").parent(
            el("div").parent(div_id("tasks"))))
    .text("Plan")
)
matches = pq.find_all(match)
```

### 40. Delete button for a named column

[jenkinsci/acceptance-test-harness · ColumnsArea.java L36](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/dashboard_view/controls/ColumnsArea.java#L36)

```xpath
//div[@name='columns' and contains(.,'Plan')]//button[@title='Delete']
```

```python
# Playwright
locator = pw.locator('div[name="columns"]').filter(has_text=re.compile('Plan')).locator('button[title="Delete"]')

# PrediQ
match = (
    el("button")
    .attr("title", "Delete")
    .inside(el("div").attr("name", "columns").text_contains("Plan"))
)
matches = pq.find_all(match)
```

**Semantic intent variant · deferred** — `button("Delete")` would need the `title` attribute as the accessible name. The browser MVP name rule covers `aria-label` and rendered text only.

**Proposed policy variant · due** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, due)
playwright_hits = eligible_playwright(locator, due)
prediq_hits = eligible_prediq(match, due, ['data-date'])
```

## Dynamic and repeated controls

### 41. Sharing action for a named resource

[owncloud/web · actions.ts L14](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/share/actions.ts#L14)

```xpath
//*[@data-test-resource-name="Plan"]/ancestor::tr//button[contains(@class, "files-quick-action-show-shares")]
```

```python
# Playwright
locator = pw.locator(
    'tr:has([data-test-resource-name="Plan"]) button[class*="files-quick-action-show-shares"]'
)

# PrediQ
match = (
    el("button")
    .class_contains("files-quick-action-show-shares")
    .inside(file_row)
)
matches = pq.find_all(match)
```

**Proposed policy variant · permitted** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, permitted)
playwright_hits = eligible_playwright(locator, permitted)
prediq_hits = eligible_prediq(match, permitted, ['data-team', 'data-approved', 'data-locked'])
```

### 42. Parameterized action in a resource row

[owncloud/web · actions.ts L18](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/share/actions.ts#L18)

```xpath
//*[@data-test-resource-name="Plan"]/ancestor::tr//button[contains(@class, "oc-files-actions-move-trigger")]
```

```python
# Playwright
locator = pw.locator(
    'tr:has([data-test-resource-name="Plan"]) button[class*="oc-files-actions-move-trigger"]'
)

# PrediQ
match = (
    el("button")
    .class_contains("oc-files-actions-move-trigger")
    .inside(file_row)
)
matches = pq.find_all(match)
```

### 43. Deselect button for a selected tag

[owncloud/web · actions.ts L106](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/resource/actions.ts#L106)

```xpath
//span[contains(@class, "tags-select-tag")]//span[text()="Plan"]//ancestor::span//button[contains(@class, "vs__deselect")]
```

```python
# Playwright
locator = pw.locator(
    ':is(span[class*="tags-select-tag"]:has(span:text-is("Plan")), span:has(span[class*="tags-select-tag"] span:text-is("Plan")), span[class*="tags-select-tag"] span:has(span:text-is("Plan"))) button[class*="vs__deselect"]'
)

# PrediQ
match = (
    el("button")
    .class_contains("vs__deselect")
    .inside(
        el("span").has(
            el("span")
            .text("Plan")
            .inside(el("span").class_contains("tags-select-tag"))))
)
matches = pq.find_all(match)
```

Use one tag chip per enclosing span group. The original ancestor axis can reach outer spans and unrelated buttons. Inspect all matching owners before using the result.

### 44. True option of the title-only search filter

[owncloud/web · actions.ts L17](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/search/actions.ts#L17)

```xpath
//div[contains(@class,"files-search-filter-title-only")]//button[contains(@class,"item-inline-filter-option") and contains(@id,"true")]
```

```python
# Playwright
locator = pw.locator(
    'div[class*="files-search-filter-title-only"] button[class*="item-inline-filter-option"][id*="true"]'
)

# PrediQ
match = (
    el("button")
    .class_contains("item-inline-filter-option")
    .attr("id").contains("true")
    .inside(el("div").class_contains("files-search-filter-title-only"))
)
matches = pq.find_all(match)
```

### 45. Pause control while uploads change state

[owncloud/web · actions.ts L124](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/resource/actions.ts#L124)

```xpath
//button[contains(@id, "pause-upload") and @aria-label="Pause upload"]
```

```python
# Playwright
locator = pw.locator('button[id*="pause-upload"][aria-label="Pause upload"]')

# PrediQ
match = (
    el("button")
    .attr("id").contains("pause-upload")
    .attr("aria-label", "Pause upload")
)
matches = pq.find_all(match)
```

**Semantic intent variant** — scored separately on resilience.

```python
# Playwright
intent_locator = pw.get_by_role("button", name="Pause upload", exact=True)

# PrediQ
intent = button("Pause upload")
```

The name comes from `aria-label`. The variant drops the generated ID fragment, so it survives ID regeneration. With several uploads in progress it is a collection query.

### 46. Rename label within a generated dropdown

[owncloud/web · actions.ts L81](https://github.com/owncloud/web/blob/b16a34fdf5569d2fd63b1ff3c575c1a4ee569ad3/tests/e2e/support/objects/app-files/link/actions.ts#L81)

```xpath
//div[contains(@id,"edit-public-link-dropdown")]//button/span[text()="Rename"]
```

```python
# Playwright
locator = pw.locator('div[id*="edit-public-link-dropdown"] button > span:text-is("Rename")')

# PrediQ
match = (
    el("span")
    .text("Rename")
    .parent(
        el("button").inside(
            el("div").attr("id").contains("edit-public-link-dropdown")))
)
matches = pq.find_all(match)
```

**Semantic intent variant** — scored separately on resilience.

```python
# Playwright
intent_locator = pw.locator('div[id*="edit-public-link-dropdown"]').get_by_role(
    "button", name="Rename", exact=True)

# PrediQ
intent = button("Rename").inside(
    el("div").attr("id").contains("edit-public-link-dropdown"))
```

The variant targets the owning button rather than its inner span. Score it by the click outcome, not by node identity against the XPath.

### 47. Pending or installing log entries

[jenkinsci/acceptance-test-harness · UpdateCenter.java L85](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/po/UpdateCenter.java#L85)

```xpath
//*[@id='log']//*[contains(.,'Pending') or contains(.,'Installing')]
```

```python
# Playwright
locator = pw.locator('#log *').filter(has_text=re.compile('Pending|Installing'))

# PrediQ
match = (
    any_of(
        any_el().text_contains("Pending"),
        any_el().text_contains("Installing"))
    .inside(any_el().id("log"))
)
matches = pq.find_all(match)
```

A nested log message can match several ancestors. This is a collection query, not a unique progress marker.

### 48. Repository scan task under either label

[jenkinsci/acceptance-test-harness · WorkflowMultiBranchJob.java L71](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/po/WorkflowMultiBranchJob.java#L71)

```xpath
//div[@class="task"]//*[text()="Scan Repository" or text()="Branch Indexing"]
```

```python
# Playwright
locator = pw.locator(
    'div[class="task"] :is(:text-is("Scan Repository"),:text-is("Branch Indexing"))'
)

# PrediQ
match = (
    any_of(
        any_el().text("Scan Repository"),
        any_el().text("Branch Indexing"))
    .inside(el("div").attr("class", "task"))
)
matches = pq.find_all(match)
```

Use a single direct text label. If a wrapper adds the same rendered text, compare direct-node and aggregate matching separately.

### 49. Executor heading across two layouts

[jenkinsci/acceptance-test-harness · BuildExecutorStatus.java L23](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/dashboard_view/read/BuildExecutorStatus.java#L23)

```xpath
//div[@class="computer-caption"] | //table//th
```

```python
# Playwright
locator = pw.locator('div[class="computer-caption"], table th')

# PrediQ
match = any_of(
    el("div").attr("class", "computer-caption"),
    el("th").inside(el("table")),
)
matches = pq.find_all(match)
```

### 50. Named project in the first cell of a second table

[jenkinsci/acceptance-test-harness · DashboardView.java L223](https://github.com/jenkinsci/acceptance-test-harness/blob/ab9fd210de30b04d56441811a6f4808a47c383df/src/main/java/org/jenkinsci/test/acceptance/plugins/dashboard_view/DashboardView.java#L223)

```xpath
//table[2]//td[1]/div[contains(.,'Plan')]
```

```python
# Playwright
locator = pw.locator('table:nth-of-type(2) td:first-of-type > div').filter(has_text=re.compile('Plan'))

# PrediQ
match = (
    el("div")
    .text_contains("Plan")
    .parent(el("td").nth_of_type(1).inside(el("table").nth_of_type(2)))
)
matches = pq.find_all(match)
```

The table index is per parent. The source begins with // even when called through an element. Use the document as the search root.

**Proposed policy variant · similar** — Apply the shared rule to the candidates above. Bind `xpath` to the displayed expression.

```python
selenium_hits = eligible_selenium(driver, xpath, similar)
playwright_hits = eligible_playwright(locator, similar)
prediq_hits = eligible_prediq(match, similar, ['data-label'])
```

## Typed vocabulary gap analysis

Re-translating the 50 cases from lambdas to typed queries tested the specification 0.10 vocabulary. The results below describe what can be expressed on paper, not measured equivalence.

| Need | Cases | Resolution |
| --- | --- | --- |
| First element child of any tag | 08 | Added `.nth_child(n)`, one-based among all element siblings. |
| Attribute equal to one of several values | 31 | Added `.attr(name).in_(v1, v2, ...)`. |
| OR or negation on the candidate itself | 31, 35, 36, 37 | Added `.and_(q)`, which requires the candidate to also match `q`. Use it with `any_of` and `not_`. |
| Conditions shared by several alternatives | 34, 38, 39, 47, 48 | Specified that methods chained after `any_of(...)` apply to every branch. |
| Reference back to an outer node | 17 (in the lambda version) | Not needed. The lambda walked upward and compared identity. The typed form walks down from the owner cell with nested `has_child`, matching the XPath's exact child path. |
| Business-rule callbacks | 10 policy variants | `filter(policy, reads=fields)`. No base selector needs a callback. |
| Pure lambdas | None | Kept only as the fallback-cost check. |
| Computed accessible names | 33, 40 (semantic variants) | Deferred: names from `alt` and `title`. |
| Direct text nodes versus rendered text | 05, 20, 26, 29, 39, 48 | Unchanged from the lambda version. XPath `text()` tests direct text nodes, and PrediQ `.text()` tests rendered text. Use leaf labels and record divergence probes as fixture outcomes. |

Freeze the vocabulary only after the translations pass browser equivalence on the fixtures. Report any case that later needs a callback or a pure lambda as a vocabulary gap, not as an optimizer miss.

## Evaluation record

For each case, record target identity and cardinality before and after two intent-preserving changes, removal and duplication. Freeze browser versions, wait budgets and fixture seeds. Record wrong targets, abstentions, repair effort, helper code, median and p95 latency, commands, bytes and snapshot fallbacks. Review any divergence against the source and the intended task before awarding credit. The 50 cases yield 750 method–variant combinations before repetitions. No run results are claimed here.
