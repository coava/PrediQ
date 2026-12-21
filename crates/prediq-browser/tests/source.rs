use prediq::{Operation, el};
use prediq_browser::{Browser, Error, Source};
use serde_json::json;

#[test]
#[ignore = "opens installed Chrome with a temporary profile"]
fn source_identities() -> Result<(), Error> {
    let page = Browser::chrome(true)?;
    page.navigate(
        r#"data:text/html,<!doctype html><table><tr><td>A</td><td><button>Edit</button>
        <table><tr><td><button title="O'Brien ]">Edit</button></td></tr></table>
        </td></tr><tr><td>B</td><td><button>Edit</button></td></tr></table>"#,
    )?;
    for source in [
        Source::XPath("//button[.='Edit']".into()),
        Source::Css("table button".into()),
    ] {
        let (snapshot, ids) = page.capture_with_source(&source)?;
        let request = page.request(Operation::FindAll, el("button").text("Edit"));
        assert_eq!(ids.len(), 3);
        assert_eq!(
            snapshot.replay(&request.to_json()?)?["outcome"]["ids"],
            json!(ids)
        );
        assert_eq!(snapshot.to_json(), page.capture()?.to_json());
    }
    let (snapshot, ids) =
        page.capture_with_source(&Source::XPath(r#"//button[@title="O'Brien ]"]"#.into()))?;
    let request = page.request(Operation::Find, el("button").attr("title", "O'Brien ]"));
    assert_eq!(
        snapshot.replay(&request.to_json()?)?["outcome"]["ids"],
        json!(ids)
    );
    for source in [
        Source::Css("footer".into()),
        Source::XPath("//footer".into()),
    ] {
        assert!(page.capture_with_source(&source)?.1.is_empty());
    }
    for (source, detail) in [
        (Source::Css("[".into()), "Invalid CSS"),
        (Source::XPath("//[".into()), "Invalid XPath"),
        (Source::XPath("//button/text()".into()), "Text"),
        (Source::XPath("//button/@title".into()), "Attr"),
        (Source::XPath("count(//button)".into()), "Invalid XPath"),
    ] {
        let err = page.capture_with_source(&source).err().expect("bad source");
        assert!(err.to_string().contains(detail), "{err}");
    }
    page.navigate(
        "data:text/html,<body><script>document.body.innerHTML='<i></i>'.repeat(100001)</script>",
    )?;
    assert!(matches!(
        page.capture_with_source(&Source::Css("i".into())),
        Err(Error::Query(prediq::Error::SnapshotLimit))
    ));
    Ok(())
}
