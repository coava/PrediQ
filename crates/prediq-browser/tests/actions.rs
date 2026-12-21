use prediq::{Action, Field, el};
use prediq_browser::{Browser, Error};

#[test]
#[ignore = "opens a local page in headless Chromium"]
fn covered_target_never_clicks_the_overlay() -> Result<(), Error> {
    let page = Browser::chrome(true)?;
    page.navigate(r#"data:text/html,<button id="target" onclick="document.title='target'"
        onfocus="document.querySelector('aside').hidden=false">Pay</button>
        <aside hidden style="position:fixed;inset:0;background:white" onclick="document.title='overlay'">Trap</aside>
        <title>untouched</title>"#)?;
    let target = page.find(el("button").id("target"))?;
    assert_eq!(target.click().unwrap_err().code(), "StaleSnapshot");
    assert_eq!(page.title()?, "untouched");
    Ok(())
}

#[test]
#[ignore = "opens a local page in headless Chromium"]
fn trusted_click_reaches_a_child_in_order() -> Result<(), Error> {
    let page = Browser::chrome(true)?;
    page.navigate(
        r#"data:text/html,<title>events</title><button><span>Save</span></button>
        <script>
        for(const type of ['pointerdown','mousedown','pointerup','mouseup','click'])
            window.addEventListener(type,e=>document.title+=' '+e.type+':'+e.isTrusted,true);
        </script>"#,
    )?;
    page.find(el("button"))?.click()?;
    assert_eq!(
        page.title()?,
        "events pointerdown:true mousedown:true pointerup:true mouseup:true click:true"
    );
    Ok(())
}

#[test]
#[ignore = "opens a local page in headless Chromium"]
fn overlay_during_input_cannot_receive_activation() -> Result<(), Error> {
    let page = Browser::chrome(true)?;
    for trigger in ["mousemove", "pointerdown", "mousedown"] {
        page.navigate(&format!(r#"data:text/html,<title>ready</title>
            <button>Pay</button><aside hidden style="position:fixed;inset:0;background:white">Trap</aside>
            <script>
            const trap=document.querySelector('aside');
            document.querySelector('button').addEventListener('{trigger}',()=>{{
                trap.hidden=false;document.title='covered';
            }});
            for(const type of ['pointerdown','mousedown','pointerup','mouseup','click'])
                window.addEventListener(type,e=>{{
                    if(e.target===trap || type==='click') document.title+=' leaked '+type;
                }},true);
            </script>"#))?;
        assert_eq!(
            page.find(el("button"))?.click().unwrap_err().code(),
            "StaleSnapshot",
            "{trigger}"
        );
        assert_eq!(page.title()?, "covered", "{trigger}");
    }
    Ok(())
}

#[test]
#[ignore = "opens headless Chrome on a local document"]
fn terminal_actions() -> Result<(), Error> {
    let page = Browser::chrome(true)?;
    page.navigate(r#"data:text/html;charset=utf-8,
        <output>0</output>
        <input id="city" value="old" oninput="record()">
        <input id="readonly" readonly oninput="record()">
        <input id="replace" onfocus="this.replaceWith(this.cloneNode())" oninput="record()">
        <input id="uncertain" oninput="record(); this.remove()">
        <button aria-disabled="true" onclick="record()">Disabled</button>
        <button onclick="record()">Save</button>
        <button hidden onclick="record()">Save</button>
        <button onclick="document.querySelector('[hidden]').hidden=false">Duplicate</button>
        <script>function record(){const out=document.querySelector('output');out.value=String(Number(out.value)+1)}</script>"#)?;
    let count = || page.find(el("output"))?.text();
    let save = || el("button").text("Save");
    let city = || el("input").id("city");
    let text = "Salem '東京' <b>literal</b>";
    let target = page.find(city())?;
    page.explain(save())?;
    page.find_all(save().select(Field::Text {}))?;
    assert_eq!(count()?, "0");
    target.perform(Action::Fill(text.into()))?;
    assert_eq!(page.find(city().select(Field::Value {}))?, text);
    assert_eq!(count()?, "1");
    target.perform(Action::Clear)?;
    assert_eq!(page.find(city().select(Field::Value {}))?, "");
    assert_eq!(count()?, "2");
    let button = page.find(save())?;
    button.perform(Action::Click)?;
    assert_eq!(count()?, "3");
    assert_eq!(
        page.find_all(save())?[0].click().unwrap_err().code(),
        "UniqueTargetRequired"
    );
    assert_eq!(
        page.find(el("input").id("readonly"))?
            .fill("secret")
            .unwrap_err()
            .code(),
        "NotEditable"
    );
    assert_eq!(
        page.find(el("input").id("replace"))?
            .fill("secret")
            .unwrap_err()
            .code(),
        "StaleSnapshot"
    );
    assert_eq!(
        page.find(el("button").text("Disabled"))?
            .click()
            .unwrap_err()
            .code(),
        "Disabled"
    );
    assert_eq!(button.fill("x").unwrap_err().code(), "NotEditable");
    page.find(el("button").text("Duplicate"))?.click()?;
    assert_eq!(button.click().unwrap_err().code(), "AmbiguousMatch");
    assert_eq!(count()?, "3");
    let error = page
        .find(el("input").id("uncertain"))?
        .fill("secret")
        .unwrap_err();
    assert_eq!(error.code(), "ActionOutcomeUnknown");
    assert!(!error.to_json().contains("secret"));
    assert_eq!(count()?, "4");
    Ok(())
}
