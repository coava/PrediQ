use prediq::{ElementView, Field, Literal, Step, button, cell, el, row};
use prediq_browser::{Browser, Error};
use std::{path::Path, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let driver = std::env::var_os("GECKODRIVER")
        .map(Into::into)
        .unwrap_or_else(|| {
            root.join(".drivers")
                .join(format!("geckodriver{}", std::env::consts::EXE_SUFFIX))
        });
    let headless = std::env::args().any(|a| a == "--headless");
    let pause = || {
        if !headless {
            std::thread::sleep(Duration::from_millis(750));
        }
    };
    let firefox = std::env::args().any(|a| a == "--firefox");
    let page = if firefox {
        Browser::firefox(driver, headless)?
    } else {
        Browser::chrome(headless)?
    };
    if let Some(index) = std::env::args().position(|a| a == "--url") {
        let url = std::env::args()
            .nth(index + 1)
            .ok_or("Expected a URL after --url")?;
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err("Use an HTTP or HTTPS URL".into());
        }
        page.navigate(&url)?;
        println!("Title: {}", page.title()?);
        for heading in page.find_all(el("h1"))? {
            println!("Heading: {}", heading.text()?);
        }
        println!(
            "Visible links: {}",
            page.find_all(el("a").attribute("href").exists())?.len()
        );
        if !headless {
            std::thread::sleep(Duration::from_secs(3));
        }
        return Ok(());
    }
    let fixture = root.join("conformance/customers.html").canonicalize()?;
    let path = fixture
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/");
    page.navigate(&format!("file:///{}", path.trim_start_matches('/')))?;
    assert_eq!(page.find_all(button("Edit"))?.len(), 2);
    assert!(matches!(
        page.within(row().has_cell(cell().text("Alex Smith")))
            .find(button("Edit")),
        Err(Error::Query(prediq::Error::AmbiguousMatch(Step::Scope(0))))
    ));
    let customer = page.within(row().has_cell(cell().text("alex@example.test")));
    let edit = customer.find(button("Edit"))?;
    pause();
    edit.perform(prediq::Action::Click)?;
    let city = page.find_for(el("input").id("city"), Duration::from_secs(3))?;
    pause();
    city.perform(prediq::Action::Fill("Salem".into()))?;
    let saved_city = el("input")
        .reads([Field::Value {}])
        .filter(|f| matches!(&f["value"], Literal::String(city) if city == "Salem"));
    page.within(el("form")).find(saved_city)?;
    pause();
    page.find(button("Save"))?.click()?;
    let result = page
        .find(|e: &ElementView| e.attr("id") == Some("result"))?
        .text()?;
    assert_eq!(result, "alex@example.test | Salem | Portland | 1 | 1");
    println!("Verified: {result}");
    if !headless {
        std::thread::sleep(Duration::from_secs(3));
    }
    Ok(())
}
