use prediq::{ElementView, Field, Literal, Step, attr, button, cell, el, row};
use prediq_browser::{Browser, Error};
use std::time::Duration;

#[test]
#[ignore = "opens installed Chrome with a temporary profile"]
fn driverless_conformance() -> Result<(), Error> {
    let browser = Browser::chrome(true)?;
    let url = "data:text/html;charset=utf-8,<title>CDP</title><table><tr><td>Alex</td><td><button>Edit</button></td></tr><tr><td>Alex</td><td>None</td></tr></table><button hidden>Edit</button><button disabled>Locked</button><input id='city'><button onclick='this.replaceWith(this.cloneNode(true)); setTimeout(()=>document.querySelector(&quot;[hidden]&quot;).removeAttribute(&quot;hidden&quot;),200)'>Replace</button>";
    browser.navigate(url)?;
    assert_eq!(browser.title()?, "CDP");
    assert!(matches!(
        browser
            .within(row().has_cell(cell().text("Alex")))
            .find(button("Edit")),
        Err(Error::Query(prediq::Error::AmbiguousMatch(Step::Scope(0))))
    ));
    let relational = button("Edit").in_row(row().has_cell(cell().text("Alex")));
    let report = browser.explain(&relational)?;
    assert_eq!(report["steps"][0]["row_prefilter"], true);
    assert_eq!(report["code"], "Matched");
    assert_eq!(browser.find(relational)?.text()?, "Edit");
    let edit = browser.find(button("Edit"))?;
    assert_eq!(edit.text()?, "Edit");
    assert!(matches!(
        browser.find(button("missing")),
        Err(Error::Query(prediq::Error::NoMatch(Step::Terminal)))
    ));
    assert!(matches!(
        browser.find_for(button("missing"), Duration::from_millis(120)),
        Err(Error::Timeout)
    ));
    assert!(
        matches!(browser.find(button("Locked"))?.click(),Err(Error::Cdp(reason)) if reason=="Disabled")
    );
    let old = browser.find(button("Replace"))?;
    old.click()?;
    assert!(matches!(old.click(), Err(Error::StaleSnapshot)));
    browser.find_for(
        el("body").has_child(button("Edit").visible()),
        Duration::from_secs(3),
    )?;
    assert_eq!(browser.find_all(button("Edit"))?.len(), 2);
    let city = browser.find(el("input").id("city"))?;
    city.send_keys("Salem '東京'")?;
    let projected = el("input")
        .reads([Field::Value {}, attr("missing")])
        .filter(|f| {
            f["value"] == Literal::String("Salem '東京'".into()) && f["missing"] == Literal::Null
        });
    for (query, strategy) in [
        (projected.clone(), "projection"),
        (
            el("input").filter(|e| e.value().is_some()),
            "candidate_view",
        ),
    ] {
        let report = browser.explain(query)?;
        assert_eq!(report["code"], "Matched");
        assert_eq!(report["steps"][0]["strategy"], strategy);
        assert_eq!(report["steps"][0]["callbacks"][0]["calls"], 1);
        assert!(report["snapshot_bytes"].as_u64().unwrap() > 0);
        assert!(report.get("json").is_none() && !report.to_string().contains("Salem"));
    }
    let full = browser.explain(|e: &ElementView| e.tag() == Some("input"))?;
    assert_eq!(full["capture"], "full_snapshot");
    let body = browser.within(el("body"));
    assert_eq!(body.find_all(projected)?.len(), 1);
    assert_eq!(body.last_capture(), Some(prediq::Strategy::Projection));
    let invalid = el("input")
        .reads([Field::Value {}])
        .filter(|f| f.contains_key("id"));
    assert!(matches!(browser.find_for(invalid,Duration::from_secs(1)),
        Err(Error::Query(prediq::Error::PredicateError{cause,..})) if cause.contains("id")));
    let ambiguous = button("Edit").reads([Field::Text {}]).filter(|_| true);
    assert!(matches!(
        browser.find(ambiguous),
        Err(Error::Query(prediq::Error::AmbiguousMatch(Step::Terminal)))
    ));
    assert_eq!(
        browser
            .find_all(|e: &ElementView| e.value() == Some("Salem '東京'"))?
            .len(),
        1
    );
    assert_eq!(browser.last_capture(), Some(prediq::Strategy::FullSnapshot));
    city.clear()?;
    assert_eq!(
        browser
            .find_all(el("input").filter(|e| e.value() == Some("")))?
            .len(),
        1
    );
    assert_eq!(
        browser.last_capture(),
        Some(prediq::Strategy::CandidateView)
    );
    assert!(matches!(
        browser.find(el("input").filter(|e| e.siblings().count() == 0)),
        Err(Error::Query(prediq::Error::PredicateError { .. }))
    ));
    browser.navigate("data:text/html,<button id='dup'>Edit</button><button id='dup'>Other</button><button id='a:b'>Third</button>")?;
    assert!(matches!(
        browser.find(el("button").id("dup")),
        Err(Error::Query(prediq::Error::AmbiguousMatch(_)))
    ));
    assert_eq!(browser.find(el("button").id("a:b"))?.text()?, "Third");
    let plan = browser.explain(el("button").id("dup"))?;
    assert_eq!(plan["steps"][0]["scan"], "id");
    assert_eq!(plan["steps"][0]["candidates"], 2);
    assert_eq!(plan["steps"][0]["cache_hit"], true);
    assert!(matches!(edit.click(), Err(Error::StaleSnapshot)));
    assert_eq!(browser.find(button("Edit"))?.text()?, "Edit");
    browser.navigate("data:text/html,<table><tr><td> Pending   review </td><td><button>Approve</button><table><tr><td>Closed</td><td><button>Approve</button></td></tr></table></td></tr></table>")?;
    let approval = el("button")
        .text("Approve")
        .in_row(row().has_cell(cell().text("Pending review")));
    let plan = browser.explain(&approval)?;
    assert_eq!(plan["code"], "Matched");
    assert_eq!(plan["steps"][0]["row_rejected"], 1);
    assert_eq!(browser.find(approval)?.text()?, "Approve");
    Ok(())
}

#[test]
#[ignore = "opens installed Chrome with a temporary profile"]
fn property_only_wait() -> Result<(), Error> {
    let mut chrome = prediq_browser::cdp::Cdp::launch(true)?;
    chrome.navigate("data:text/html,<input><script>setTimeout(()=>document.querySelector('input').value='ready',400)</script>")?;
    let request = serde_json::json!({"version":1,"operation":"find","scopes":[],"wait_ms":3000,
        "predicate":{"op":"eq","left":{"field":"value"},"right":{"type":"string","value":"ready"}}});
    let result = chrome.query(&request.to_string())?;
    assert_eq!(result["items"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[test]
#[ignore = "opens installed Chrome with a temporary profile"]
fn sparse_row_scan() -> Result<(), Error> {
    let browser = Browser::chrome(true)?;
    browser.navigate(
        r#"data:text/html,<!doctype html><table><tbody></tbody></table><script>
        const body=document.querySelector('tbody');
        const closed='<tr><td>Closed</td><td><button>Skip</button></td></tr>';
        body.innerHTML=closed.repeat(150)+
            '<tr><td style="text-transform:capitalize">pending</td><td><button>First</button></td></tr>'+
            '<tr><td hidden>Wrong</td><td><button>Skip</button></td></tr>'+
            '<tr><td> Pending </td><td><button>Last</button></td></tr>';
        body.onclick=e=>e.target.closest('tr').remove();
        </script>"#,
    )?;
    let pending = || el("button").in_row(row().has_cell(cell().text("Pending")));
    let items = browser.find_all(pending())?;
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].text()?, "First");
    assert_eq!(items[1].text()?, "Last");
    assert!(matches!(
        browser.find(pending()),
        Err(Error::Query(prediq::Error::AmbiguousMatch(Step::Terminal)))
    ));
    browser.find(button("First"))?.click()?;
    let remaining = browser.find(pending())?;
    assert_eq!(remaining.text()?, "Last");
    remaining.click()?;
    assert!(matches!(
        browser.find(pending()),
        Err(Error::Query(prediq::Error::NoMatch(Step::Terminal)))
    ));
    Ok(())
}

#[test]
#[ignore = "opens installed Chrome with a temporary profile"]
fn row_scan_uses_rendered_cell_text() -> Result<(), Error> {
    let browser = Browser::chrome(true)?;
    browser.navigate(
        r#"data:text/html;charset=utf-8,<!doctype html><table>
        <tr>
            <th> Order   1042, Jan 5 </th>
            <td> 12345 </td>
            <td><button>Order</button></td>
        </tr>
        <tr><td>Pen<span hidden>extra</span>ding</td><td><button>Visible</button></td></tr>
        <tr><td>Pen<span hidden>ding</span></td><td><button>Partial</button></td></tr>
        <tr><td style="text-transform:uppercase">straße</td><td><button>Unicode</button></td></tr>
        <tr><td> 東京 42 </td><td><button>City</button></td></tr>
        </table>"#,
    )?;
    for (text, label) in [
        ("Order 1042, Jan 5", "Order"),
        ("12345", "Order"),
        ("Pending", "Visible"),
        ("Pen", "Partial"),
        ("STRASSE", "Unicode"),
        ("東京 42", "City"),
    ] {
        let query = el("button").in_row(row().has_cell(cell().text(text)));
        assert_eq!(browser.find(query)?.text()?, label);
    }
    Ok(())
}

#[test]
#[ignore = "opens installed Chrome with a temporary profile"]
fn row_scan_subtree_text() -> Result<(), Error> {
    let browser = Browser::chrome(true)?;
    browser.navigate(
        r#"data:text/html;charset=utf-8,<!doctype html>
        <style>.gen::before{content:'Before'}.gen::after{content:'After'}</style>
        <table><tbody></tbody></table><script>
        const cases = [
            '<x-open>Light</x-open>',
            '<x-closed>Light</x-closed>',
            '<span id="host">Light</span>',
            '<slot>Fallback</slot>',
            '<input value="Initial">',
            '<textarea>Initial</textarea>',
            '<select><option>First</option><option>Second</option></select>',
            'Generated',
            '<span class="gen">Nested</span>',
            '<svg><text x="0" y="20">Vector</text></svg>',
            '<math><mi>Math</mi></math>',
            '<img alt="Alternative">',
            'New<br>Line',
            'Soft<wbr>Break',
            '<span style="display:contents">Contents</span>',
            '<button>Action</button>',
            '<span>Vis<span hidden>Hidden</span>ible</span>',
            '<select><optgroup label="Group"><option label="Label">Markup</option></optgroup></select>',
            '<span class="closed">Light</span>',
            '<div>Light</div>',
            '<span style="display:none">Removed</span>Shown'
        ];
        document.querySelector('tbody').innerHTML=cases.map((html,i)=>
            '<tr><td class="'+(i===7?'gen':'')+'">Case'+i+' '+html+'</td><td><button class="result">Result'+i+'</button></td></tr>').join('');
        for (const [selector,mode] of [['x-open','open'],['x-closed','closed'],['span','open'],['.closed','closed'],['div','open']])
            document.querySelector(selector).attachShadow({mode}).innerHTML='Shadow';
        document.querySelector('input').value='Changed';
        document.querySelector('textarea').value='Changed';
        document.querySelector('select').selectedIndex=1;
        </script>"#,
    )?;
    // Normalized Chrome innerText and a plausible but incorrect alternative.
    for (i, (rendered, wrong)) in [
        ("", "Shadow"),
        ("", "Light"),
        ("", "Shadow"),
        ("Fallback", ""),
        ("", "Changed"),
        ("", "Changed"),
        ("First Second", "Second"),
        ("Generated", "GeneratedAfter"),
        ("Nested", "BeforeNestedAfter"),
        ("Vector", ""),
        ("Math", ""),
        ("", "Alternative"),
        ("New Line", "NewLine"),
        ("SoftBreak", "Soft Break"),
        ("Contents", ""),
        ("Action", ""),
        ("Visible", "VisHiddenible"),
        ("Markup", "Label"),
        ("", "Shadow"),
        ("", "Light"),
        ("Shown", "RemovedShown"),
    ]
    .into_iter()
    .enumerate()
    {
        let query = |suffix: &str| {
            let text = format!("Case{i} {suffix}");
            el("button")
                .has_class("result")
                .in_row(row().has_cell(cell().text(text.trim())))
        };
        assert_eq!(browser.find(query(rendered))?.text()?, format!("Result{i}"));
        assert!(browser.find_all(query(wrong))?.is_empty(), "case {i}");
    }
    Ok(())
}
