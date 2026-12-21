//! Explicit steps into shadow roots and frames, section 3.2.
use prediq::{Field, Query, Select, any_el, attr, button, cell, el, row, text};
use prediq_browser::{Browser, Error};
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const PAGE: &str = include_str!("../../../conformance/boundaries.html");
const WAIT: Duration = Duration::from_secs(5);

/// 127.0.0.1 and localhost are different sites, so Chrome isolates the frame.
fn serve() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap_or(0);
                let line = String::from_utf8_lossy(&request[..n]).into_owned();
                let path = line.split(' ').nth(1).unwrap_or("/");
                let body = match path {
                    "/" => PAGE.to_owned(),
                    // Taller than the window, so clicks have to scroll the page.
                    "/cross" => format!(
                        "<p id=log>none</p><div style='height:1500px'></div>\
                         <iframe name=pay width=500 height=300 src='http://localhost:{port}/pay'></iframe>\
                         <script>onmessage=e=>log.textContent=e.data</script>"
                    ),
                    "/pay" => format!(
                        "<input aria-label=Card value=old><div style='height:600px'></div>\
                         <button onclick=\"top.postMessage('paid','*')\">Pay</button>\
                         <pay-box><template shadowrootmode=open><button onclick=\"top.postMessage('boxed','*')\">Box</button></template></pay-box>\
                         <iframe name=back height=80 src='http://127.0.0.1:{port}/back'></iframe>"
                    ),
                    "/back" => {
                        "<button onclick=\"top.postMessage('back','*')\">Back</button>".into()
                    }
                    _ => String::new(),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    Ok(port)
}

fn open(path: &str) -> Result<(Browser, String), Box<dyn std::error::Error>> {
    let page = Browser::chrome(true)?;
    let url = format!("http://127.0.0.1:{}{path}", serve()?);
    page.navigate(&url)?;
    Ok((page, url))
}
fn named(name: &str) -> Query {
    el("iframe").attr("name", name)
}
fn logged(page: &Browser, value: &str) -> Test {
    page.find_for(el("p").id("log").text(value), WAIT)?;
    Ok(())
}
fn failure<T>(result: Result<T, Error>) -> serde_json::Value {
    result.err().expect("an error").diagnostic()
}

#[test]
#[ignore = "launches installed Chromium"]
fn shadow_roots_are_explicit_and_strict() -> Test {
    let (page, _) = open("/")?;
    let orders = page.within(el("my-orders")).shadow();
    // The outer page sees only its own button.
    assert_eq!(page.find_all(button("Edit"))?.len(), 1);
    assert_eq!(orders.find_all(button("Edit"))?.len(), 2);
    let e = failure(orders.find(button("Edit")));
    assert_eq!(
        (&e["code"], &e["step"]["kind"]),
        (&"AmbiguousMatch".into(), &"terminal".into())
    );

    let pat = orders.within(row().has_cell(cell().text("pat@example.test")));
    pat.find(button("Edit"))?.click()?;
    logged(&page, "pat")?;

    // The root itself and slotted light content are never results.
    assert!(orders.find_all(any_el().text("Slotted"))?.is_empty());
    assert_eq!(orders.find_all(el("#shadow-root"))?.len(), 0);
    assert_eq!(orders.find(el("h2").nth_child(1))?.text()?, "Orders");
    assert_eq!(orders.find_all(el("table").preceded_by(el("h2")))?.len(), 1);

    // A nested root needs its own step. Its label is slotted from outside.
    assert!(
        orders
            .find_all(any_el().has(el("slot")).and_(el("button")))?
            .is_empty()
    );
    let nested = orders.within(el("my-button")).shadow();
    nested.find(el("button"))?.click()?;
    logged(&page, "nested")?;
    page.within(el("my-contents"))
        .shadow()
        .find(button("Boxless"))?
        .click()?;
    logged(&page, "contents")?;
    let never = page.within(el("my-inert")).shadow().find(button("Never"))?;
    assert_eq!(failure(never.click())["code"], "Disabled");

    let note = orders.find(el("input"))?;
    note.fill("new")?;
    assert_eq!(orders.find(el("input").select(Field::Value {}))?, "new");
    note.clear()?;
    orders.find(el("input"))?.send_keys("typed")?;
    assert_eq!(orders.find(el("input").select(Field::Value {}))?, "typed");
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn callbacks_and_projections_cross_boundaries() -> Test {
    let (page, _) = open("/")?;
    for (root, step) in [
        (page.within(el("my-orders")).shadow(), 2),
        (page.within(el("my-orders")).shadow().within(el("table")), 3),
    ] {
        let big = |e: &prediq::ElementView<'_>| {
            e.attr("data-cents")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0)
                > 10_000
        };
        // Candidate view, declared fields, full snapshot and callback scopes.
        root.within(row().filter(big))
            .find(button("Edit"))?
            .click()?;
        logged(&page, "pat")?;
        root.find(row().filter(big))?;
        root.find(
            row()
                .reads([attr("data-cents")])
                .filter(|f| matches!(&f["data-cents"], prediq::Literal::String(s) if s == "4000")),
        )?;
        let e = failure(root.within(row().filter(|_| true)).find(button("Edit")));
        assert_eq!(e["code"], "AmbiguousMatch");
        assert_eq!(e["step"]["index"], step);
        let rows = root.find_all(row().select(Select::record([
            ("cents", attr("data-cents")),
            ("text", Field::Text {}),
        ])))?;
        assert_eq!(rows[1]["cents"], "25000");
        let report = root.explain(row().filter(|_| true))?;
        assert_eq!(report["code"], "MultipleMatches", "{report}");
        let steps = report["steps"].as_array().unwrap();
        assert_eq!(steps.len(), step + 1, "{report}");
        assert_eq!(steps[1]["strategy"], "boundary");
        // Full snapshots explain the prefix that the browser resolved.
        let report = root.explain(|_: &prediq::ElementView<'_>| true)?;
        let steps = report["steps"].as_array().unwrap();
        let indices: Vec<_> = steps.iter().map(|s| s["step"]["index"].as_u64()).collect();
        let expected: Vec<_> = (0..step as u64).map(Some).chain([None]).collect();
        assert_eq!(indices, expected, "{report}");
        assert_eq!(report["code"], "MultipleMatches");
        assert_eq!(report["browser_requests"], 2);
    }
    let local = |_: &prediq::ElementView<'_>| true;
    let report = page.within(any_el()).shadow().explain(local)?;
    assert_eq!(
        (&report["code"], report["steps"].as_array().unwrap().len()),
        (&"AmbiguousMatch".into(), 1)
    );
    // Selections report the same steps, and a failure at its own step.
    for select in [
        el("h2").select(Field::Text {}),
        el("h2").select_callback(|e| serde_json::json!(e.text())),
    ] {
        let report = page
            .within(el("my-orders"))
            .shadow()
            .explain_selection(&select)?;
        assert_eq!(report["code"], "Matched", "{report}");
        assert_eq!(report["steps"].as_array().unwrap().len(), 3, "{report}");
        let report = page
            .within(el("my-closed"))
            .shadow()
            .explain_selection(&select)?;
        assert_eq!(report["code"], "BoundaryNotFound", "{report}");
        assert_eq!(report["step"]["index"], 1, "{report}");
    }
    // An absent scope is an empty collection. An absent root is an error.
    let texts =
        |root: Browser| root.find_all(any_el().select_callback(|e| serde_json::json!(e.text())));
    assert!(texts(page.within(el("absent")).shadow())?.is_empty());
    assert_eq!(
        failure(texts(page.within(el("my-closed")).shadow()))["code"],
        "BoundaryNotFound"
    );
    // Callbacks see the root as an empty parent, like typed queries do.
    let orders = page.within(el("my-orders")).shadow();
    orders
        .find(el("h2").filter(|e| e.parent().is_some_and(|p| p.tag() == Some("#shadow-root"))))?;
    orders.find(el("h2").parent(el("#shadow-root")))?;

    let pay = page.within(named("payment")).frame();
    pay.find(el("button").filter(|e| e.text() == Some("Pay")))?
        .click()?;
    logged(&page, "pay")?;
    let host = page.within(|e: &prediq::ElementView<'_>| e.tag() == Some("my-orders"));
    let e = failure(host.shadow().find(|_: &prediq::ElementView<'_>| true));
    assert_eq!(
        (&e["code"], &e["step"]["index"]),
        (&"UnsupportedCapability".into(), &0.into())
    );
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn missing_boundaries_are_reported_and_awaited() -> Test {
    let (page, _) = open("/")?;
    for (root, code, step) in [
        (page.within(el("my-closed")).shadow(), "BoundaryNotFound", 1),
        (page.within(el("p")).shadow(), "BoundaryNotFound", 1),
        (page.within(el("p")).frame(), "BoundaryNotFound", 1),
        (page.within(el("absent")).frame(), "NoMatch", 0),
        (
            page.within(named("payment"))
                .frame()
                .within(el("input"))
                .frame(),
            "BoundaryNotFound",
            3,
        ),
        (
            page.within(named("payment"))
                .frame()
                .within(el("absent"))
                .shadow(),
            "NoMatch",
            2,
        ),
    ] {
        let e = failure(root.find(any_el()));
        assert_eq!(
            (&e["code"], &e["step"]["index"]),
            (&code.into(), &step.into())
        );
        if code == "BoundaryNotFound" {
            assert_eq!(failure(root.find_all(any_el()))["code"], code);
        }
        assert_eq!(root.explain(any_el())?["code"], code);
        let e = failure(root.find_for(any_el(), Duration::from_millis(250)));
        assert_eq!(e["code"], "Timeout");
    }
    // A step needs an element to enter.
    assert_eq!(
        failure(page.shadow().find(any_el()))["code"],
        "InvalidQuery"
    );
    let twice = page.within(el("my-orders")).shadow().shadow();
    assert_eq!(failure(twice.find(any_el()))["code"], "InvalidQuery");

    page.navigate(
        "data:text/html,<late-one></late-one><script>setTimeout(()=>{\
         document.querySelector('late-one').attachShadow({mode:'open'}).innerHTML='<b>Up</b>';\
         const f=document.createElement('iframe');f.srcdoc='<i>In</i>';document.body.append(f)},400)</script>",
    )?;
    page.within(el("late-one"))
        .shadow()
        .find_for(text("Up"), WAIT)?;
    page.within(el("iframe"))
        .frame()
        .find_for(el("i").text("In"), WAIT)?;
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn same_origin_frames_nest_and_stay_bound() -> Test {
    let (page, url) = open("/")?;
    let pay = page.within(named("payment")).frame();
    assert!(page.find_all(button("Pay"))?.is_empty());
    pay.find(button("Pay"))?.click()?;
    logged(&page, "pay")?;
    pay.within(el("pay-extra"))
        .shadow()
        .find(button("Edit"))?
        .click()?;
    logged(&page, "extra")?;
    let inner = pay.within(named("inner")).frame();
    inner.find(button("Deep"))?.click()?;
    logged(&page, "1")?;

    let card = pay.find(el("input"))?;
    card.fill("4111")?;
    assert_eq!(pay.find(el("input").select(Field::Value {}))?, "4111");
    pay.find(el("input"))?.send_keys("9")?;
    assert_ne!(pay.find(el("input").select(Field::Value {}))?, "4111");

    let report = inner.explain(button("Deep"))?;
    assert_eq!(report["code"], "Matched");
    let indices: Vec<_> = report["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["step"]["index"].as_u64())
        .collect();
    assert_eq!(indices, [Some(0), Some(1), Some(2), Some(3), None]);

    // Two equal frames are ambiguous, and an element never survives a reload.
    assert_eq!(
        failure(
            page.within(any_el().parent(el("body")))
                .frame()
                .find(any_el())
        )["code"],
        "AmbiguousMatch"
    );
    let old = pay.find(button("Pay"))?;
    page.navigate(&url)?;
    assert_eq!(failure(old.click())["code"], "StaleSnapshot");
    pay.find_for(button("Pay"), WAIT)?.click()?;
    logged(&page, "pay")
}

#[test]
#[ignore = "launches installed Chromium"]
fn cross_origin_frames_work_in_their_own_process() -> Test {
    let (page, url) = open("/cross")?;
    let pay = page.within(named("pay")).frame();
    // Repeat navigation so sessions attach and detach.
    for round in 0..3 {
        let old = pay.find_for(button("Pay"), WAIT)?;
        old.click()?;
        logged(&page, "paid")?;
        pay.within(el("pay-box"))
            .shadow()
            .find(button("Box"))?
            .click()?;
        logged(&page, "boxed")?;
        // Back to the first site inside the second.
        pay.within(named("back"))
            .frame()
            .find_for(button("Back"), WAIT)?
            .click()?;
        logged(&page, "back")?;
        pay.find(el("input"))?.fill("4111")?;
        assert_eq!(pay.find(el("input").select(Field::Value {}))?, "4111");
        pay.find(el("input"))?.clear()?;
        pay.find(el("input"))?.send_keys("typed")?;
        assert_eq!(
            pay.find(el("input").select(Field::Value {}))?,
            "typed",
            "round {round}"
        );
        pay.find(el("button").filter(|e| e.text() == Some("Pay")))?;
        page.navigate(&url)?;
        assert_eq!(failure(old.click())["code"], "StaleSnapshot");
    }
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn covered_and_scaled_frames_are_checked_before_clicking() -> Test {
    let page = Browser::chrome(true)?;
    let frame = "<iframe srcdoc=\"<button onclick='top.document.title=1'>Go</button>\"";
    page.navigate(&format!(
        "data:text/html,{frame} style=\"transform:scale(2);transform-origin:0 0;border:7px solid;padding:9px\"></iframe>"
    ))?;
    let go = || {
        page.within(el("iframe"))
            .frame()
            .find_for(button("Go"), WAIT)
    };
    go()?.click()?;
    assert_eq!(page.title()?, "1");
    page.navigate(&format!(
        "data:text/html,{frame}></iframe><div style='position:fixed;inset:0'></div>"
    ))?;
    assert_eq!(failure(go()?.click())["code"], "ClickIntercepted");
    assert_eq!(page.title()?, "");

    // The same applies when hovering is what reveals the cover.
    page.navigate(
        "data:text/html,<iframe srcdoc=\"<button onclick='top.document.title=1' \
         onmousemove='top.cover.hidden=false'>Go</button>\"></iframe>\
         <div id=cover hidden style='position:fixed;inset:0'></div>",
    )?;
    assert_eq!(failure(go()?.click())["code"], "ClickIntercepted");
    assert_eq!(page.title()?, "");
    Ok(())
}

/// Counts presses outside the frame, on a cover that hovering the frame reveals.
const COVER: &str = r#"<iframe name=f width=300 height=120 srcdoc="<button>Go</button>
<script>addEventListener('mousemove',()=>setTimeout(()=>top.cover(),top.delay))</script>"></iframe>
<style>.cover{position:fixed;inset:0;width:100vw;height:100vh;border:0}</style>
<button id=trap class=cover hidden>Trap</button><p id=log>0</p>
<script>
const query = new URLSearchParams(location.search);
var delay = +query.get('delay'), hits = 0, made = false;
function hit() { log.textContent = ++hits; }
for (const type of ['pointerdown','mousedown','click']) trap.addEventListener(type, hit);
function cover() {
    if (query.get('kind') === 'page') { trap.hidden = false; return; }
    if (made) return;
    made = true;
    const frame = document.createElement('iframe');
    frame.className = 'cover';
    frame.srcdoc = "<button style='position:fixed;inset:0;width:100vw;height:100vh' onmousedown='top.hit()'>New</button>";
    document.body.append(frame);
}
</script>"#;

#[test]
#[ignore = "launches installed Chromium"]
fn a_press_never_activates_anything_outside_its_frame() -> Test {
    let file = tempfile::Builder::new().suffix(".html").tempfile()?;
    std::fs::write(file.path(), COVER)?;
    let base = format!("file:///{}", file.path().display()).replace('\\', "/");
    std::thread::scope(|scope| {
        let runs = ["page", "frame"].map(|kind| {
            let base = &base;
            scope.spawn(move || {
                let page = Browser::chrome(true).unwrap();
                let mut wrong = vec![];
                for round in 0..90 {
                    let delay = round % 30;
                    page.navigate(&format!("{base}?kind={kind}&delay={delay}"))
                        .unwrap();
                    let go = page.within(named("f")).frame();
                    let result = go.find_for(button("Go"), WAIT).unwrap().click();
                    std::thread::sleep(Duration::from_millis(40));
                    let hits = page.find(el("p").id("log")).unwrap().text().unwrap();
                    if hits != "0" {
                        wrong.push((delay, hits, result.err().map(|e| e.code())));
                    }
                }
                assert!(wrong.is_empty(), "{kind} activated: {wrong:?}");
            })
        });
        for run in runs {
            run.join().unwrap();
        }
    });
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn selection_explanations_count_frames_and_notice_lost_hosts() -> Test {
    let (page, _) = open("/")?;
    page.navigate("data:text/html,<iframe srcdoc='<h2>Pay</h2>'></iframe>")?;
    let frame = page.within(el("iframe")).frame();
    frame.find_for(el("h2"), WAIT)?;
    // Explaining a frame step looks twice, and every lookup resolves it again.
    for select in [
        el("h2").select(Field::Text {}),
        el("h2").select_callback(|e| serde_json::json!(e.text())),
    ] {
        let report = frame.explain_selection(&select)?;
        assert_eq!(report["code"], "Matched", "{report}");
        assert_eq!(report["browser_requests"], 5, "{report}");
    }
    let report = frame.explain(|e: &prediq::ElementView<'_>| e.tag() == Some("h2"))?;
    assert_eq!(report["browser_requests"], 5, "{report}");

    // Nothing matches in either pass, but the host or a later scope is gone by the second.
    for (reads, lost) in [
        (false, "root.host"),
        (true, "root.host"),
        (false, "root.firstChild"),
        (true, "root.firstChild"),
    ] {
        page.navigate(&format!(
            "data:text/html,<x-a></x-a><button onclick={lost}.remove()>Drop</button><script>\
             root=document.querySelector('x-a').attachShadow({{mode:'open'}});\
             root.innerHTML='<section><hr></section>'</script>"
        ))?;
        let (top, dropped) = (page.clone(), std::cell::Cell::new(false));
        let drop_host = move || {
            if !dropped.replace(true) {
                top.find(button("Drop")).unwrap().click().unwrap();
            }
            false
        };
        let select = if reads {
            el("hr")
                .reads([attr("id")])
                .filter(move |_| drop_host())
                .select(Field::Text {})
        } else {
            el("hr").filter(move |_| drop_host()).select(Field::Text {})
        };
        let section = page.within(el("x-a")).shadow().within(el("section"));
        let e = failure(section.explain_selection(&select));
        assert_eq!(e["code"], "StaleSnapshot", "{lost}, reads: {reads}");
    }
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn a_click_that_removes_its_frame_is_never_reported_stale() -> Test {
    let (page, _) = open("/")?;
    let mut codes = std::collections::BTreeMap::<_, usize>::new();
    for round in 0..80 {
        page.navigate(&format!(
            "data:text/html,<p id=log>0</p><iframe srcdoc=\"<button onclick='top.done()'>Pay</button>\"></iframe>\
             <script>var n=0;function done(){{log.textContent=++n;\
             setTimeout(()=>document.querySelector('iframe').remove(),{})}}</script>",
            round % 8
        ))?;
        let pay = page.within(el("iframe")).frame();
        let result = pay.find_for(button("Pay"), WAIT)?.click();
        logged(&page, "1")?;
        *codes
            .entry(result.err().map_or("Ok", |e| e.code()))
            .or_default() += 1;
    }
    println!("{codes:?}");
    assert!(
        codes
            .keys()
            .all(|c| ["Ok", "ActionOutcomeUnknown"].contains(c)),
        "{codes:?}"
    );
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn replaced_hosts_and_documents_are_stale() -> Test {
    // The page moves the same button into an identical host during a callback.
    let page = Browser::chrome(true)?;
    page.navigate(
        "data:text/html,<x-a></x-a><button onclick=swap()>Swap</button><script>\
         const root=()=>document.querySelector('x-a');\
         root().attachShadow({mode:'open'}).innerHTML='<b>Same</b>';\
         function swap(){const old=root(),next=document.createElement('x-a');\
         next.attachShadow({mode:'open'}).append(...old.shadowRoot.childNodes);old.replaceWith(next)}</script>",
    )?;
    let swapped = std::cell::Cell::new(false);
    let e = failure(page.within(el("x-a")).shadow().find({
        let outer = page.clone();
        move |e: &prediq::ElementView<'_>| {
            if !swapped.replace(true) {
                outer.find(button("Swap")).unwrap().click().unwrap();
            }
            e.tag() == Some("b")
        }
    }));
    assert_eq!(e["code"], "StaleSnapshot");

    // A reloaded frame is stale even when its successor would be ambiguous.
    page.navigate(
        "data:text/html,<iframe srcdoc='<button>Go</button>'></iframe><button onclick=\"\
         document.querySelector('iframe').srcdoc='<button>Go</button><button>Go</button><i>new</i>'\
         \">Reload</button>",
    )?;
    let frame = page.within(el("iframe")).frame();
    let old = frame.find_for(button("Go"), WAIT)?;
    page.find(button("Reload"))?.click()?;
    frame.find_for(el("i"), WAIT)?;
    assert_eq!(failure(frame.find(button("Go")))["code"], "AmbiguousMatch");
    assert_eq!(failure(old.click())["code"], "StaleSnapshot");
    assert_eq!(failure(old.fill("x"))["code"], "StaleSnapshot");
    Ok(())
}
