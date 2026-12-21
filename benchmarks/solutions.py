import re

from selenium_baseline import any_el, any_of, el, not_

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



def case_1(pw):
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
    return locator, match


def case_2(pw):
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
    return locator, match


def case_3(pw):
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
    return locator, match


def case_4(pw):
    # Playwright
    locator = pw.locator('tr:has([data-test-resource-name="Plan"]) span[data-test-user-name="Alex"]')

    # PrediQ
    match = (
        el("span")
        .attr("data-test-user-name", "Alex")
        .inside(file_row)
    )
    return locator, match


def case_5(pw):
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
    return locator, match


def case_6(pw):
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
    return locator, match


def case_7(pw):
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
    return locator, match


def case_8(pw):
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
    return locator, match


def case_9(pw):
    # Playwright
    locator = pw.locator('tr:has(> td[data="Plan"])')

    # PrediQ
    match = (
        el("tr")
        .has_child(el("td").attr("data", "Plan"))
    )
    return locator, match


def case_10(pw):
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
    return locator, match


def case_11(pw):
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
    return locator, match


def case_12(pw):
    # Playwright
    locator = pw.locator('li').filter(has=pw.locator('a').filter(has_text=re.compile('Plan'))).locator('button:has(span:text-is("Download"))')

    # PrediQ
    match = (
        download
        .inside(el("li").has(el("a").text_contains("Plan")))
    )
    return locator, match


def case_13(pw):
    # Playwright
    locator = pw.locator('tr[data-item-id="Plan"] button:has(span:text-is("Download"))')

    # PrediQ
    match = (
        download
        .inside(el("tr").attr("data-item-id", "Plan"))
    )
    return locator, match


def case_14(pw):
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
    return locator, match


def case_15(pw):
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
    return locator, match


def case_16(pw):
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
    return locator, match


def case_17(pw):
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
    return locator, match


def case_18(pw):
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
    return locator, match


def case_19(pw):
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
    return locator, match


def case_20(pw):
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
    return locator, match


def case_21(pw):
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
    return locator, match


def case_22(pw):
    # Playwright
    locator = pw.locator('ul h4:text-is("Plan") ~ div p')

    # PrediQ
    match = (
        el("p")
        .inside(
            el("div").preceded_by(
                el("h4").text("Plan").inside(el("ul"))))
    )
    return locator, match


def case_23(pw):
    # Playwright
    locator = pw.locator('form').filter(has=pw.locator('span').filter(has_text=re.compile('password-protected')))

    # PrediQ
    match = (
        el("form")
        .has(el("span").text_contains("password-protected"))
    )
    return locator, match


def case_24(pw):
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
    return locator, match


def case_25(pw):
    # Playwright
    locator = pw.locator('[for="Plan"] ~ div')

    # PrediQ
    match = (
        el("div")
        .preceded_by(any_el().attr("for", "Plan"))
    )
    return locator, match


def case_26(pw):
    # Playwright
    locator = pw.locator('tr:has(:text-is("Plan")) > td *')

    # PrediQ
    match = (
        any_el()
        .inside(
            el("td").parent(
                el("tr").has(any_el().text("Plan"))))
    )
    return locator, match


def case_27(pw):
    # Playwright
    locator = pw.locator('a[name="PLAN1"] ~ span').first

    # PrediQ
    match = (
        el("span")
        .first_after(el("a").attr("name", "PLAN1"))
    )
    return locator, match


def case_28(pw):
    # Playwright
    locator = pw.locator('p:has(> a[name="PLAN1"]) ~ span').first

    # PrediQ
    match = (
        el("span")
        .first_after(el("p").has_child(el("a").attr("name", "PLAN1")))
    )
    return locator, match


def case_29(pw):
    # Playwright
    locator = pw.locator('a:text-is("/Plan") ~ a:text-is("(diff)")')

    # PrediQ
    match = (
        el("a")
        .text("(diff)")
        .preceded_by(el("a").text("/Plan"))
    )
    return locator, match


def case_30(pw):
    # Playwright
    locator = pw.locator('tr:has(input[name^="plugin.Plan."])')

    # PrediQ
    match = (
        el("tr")
        .has(el("input").attr("name").starts_with("plugin.Plan."))
    )
    return locator, match


def case_31(pw):
    # Playwright
    locator = pw.locator(view_css + ' > option').filter(has_text=exact('Plan')).or_(pw.locator(view_css + ' > option[value="Plan"]'))

    # PrediQ
    match = (
        el("option")
        .parent(el("select").attr("name").in_("defaultView", "_.defaultViewName"))
        .and_(any_of(any_el().text("Plan"), any_el().attr("value", "Plan")))
    )
    return locator, match


def case_32(pw):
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
    return locator, match


def case_33(pw):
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
    return locator, match


def case_34(pw):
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
    return locator, match


def case_35(pw):
    # Playwright
    locator = pw.locator('button:not([class*="hetero-list-add-top"])').filter(has_text=exact('Add Parameter'))

    # PrediQ
    match = (
        el("button")
        .text("Add Parameter")
        .and_(not_(any_el().class_contains("hetero-list-add-top")))
    )
    return locator, match


def case_36(pw):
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
    return locator, match


def case_37(pw):
    # Playwright
    locator = pw.locator('img[src="disk-usage/graph/png"], img[src^="diskUsage/graph/png"]')

    # PrediQ
    match = (
        el("img")
        .and_(any_of(
            any_el().attr("src", "disk-usage/graph/png"),
            any_el().attr("src").starts_with("diskUsage/graph/png")))
    )
    return locator, match


def case_38(pw):
    # Playwright
    locator = pw.locator('a, button').filter(has_text=re.compile('Sign Out'))

    # PrediQ
    match = (
        any_of(el("a"), el("button"))
        .text_contains("Sign Out")
    )
    return locator, match


def case_39(pw):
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
    return locator, match


def case_40(pw):
    # Playwright
    locator = pw.locator('div[name="columns"]').filter(has_text=re.compile('Plan')).locator('button[title="Delete"]')

    # PrediQ
    match = (
        el("button")
        .attr("title", "Delete")
        .inside(el("div").attr("name", "columns").text_contains("Plan"))
    )
    return locator, match


def case_41(pw):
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
    return locator, match


def case_42(pw):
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
    return locator, match


def case_43(pw):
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
    return locator, match


def case_44(pw):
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
    return locator, match


def case_45(pw):
    # Playwright
    locator = pw.locator('button[id*="pause-upload"][aria-label="Pause upload"]')

    # PrediQ
    match = (
        el("button")
        .attr("id").contains("pause-upload")
        .attr("aria-label", "Pause upload")
    )
    return locator, match


def case_46(pw):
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
    return locator, match


def case_47(pw):
    # Playwright
    locator = pw.locator('#log *').filter(has_text=re.compile('Pending|Installing'))

    # PrediQ
    match = (
        any_of(
            any_el().text_contains("Pending"),
            any_el().text_contains("Installing"))
        .inside(any_el().id("log"))
    )
    return locator, match


def case_48(pw):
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
    return locator, match


def case_49(pw):
    # Playwright
    locator = pw.locator('div[class="computer-caption"], table th')

    # PrediQ
    match = any_of(
        el("div").attr("class", "computer-caption"),
        el("th").inside(el("table")),
    )
    return locator, match


def case_50(pw):
    # Playwright
    locator = pw.locator('table:nth-of-type(2) td:first-of-type > div').filter(has_text=re.compile('Plan'))

    # PrediQ
    match = (
        el("div")
        .text_contains("Plan")
        .parent(el("td").nth_of_type(1).inside(el("table").nth_of_type(2)))
    )
    return locator, match
