//! Turn one recorded page into many `find` tasks for `propose`.
//!
//! cargo run -p prediq-assist --example mine -- SNAPSHOT OUTDIR [--max N] [--seen FILE] [--extract]
//!
//! Picks visible interactive elements (links, buttons, form controls). Elements
//! whose label repeats on the page come first: "Read more" five times can only be
//! told apart by structure, which is the skill being trained. Writes
//! OUTDIR/snapshot.json, OUTDIR/tasks/NNN.answer.json and OUTDIR/tasks.jsonl.
//! Selection is deterministic, so re-mining a page gives the same tasks.
//!
//! --seen FILE removes near-duplicates across the pages of one site. Each task has
//! a structural signature: the chain of ancestor tags plus the element's tag and
//! label, for example `html>body>footer>nav>ul>li>a|blog`. Signatures listed in
//! FILE are skipped, and the signatures of the tasks picked here are appended.
//! So a header or footer link becomes a task on the first page only.
//!
//! --extract writes extraction tasks instead (spec section 2.7): each list of three
//! or more same-shaped items, where every item holds one link, becomes a `find_all`
//! task whose answer stores the links and their `{name, href}` values.
use prediq::{ElementView, Field, Limits, Select, Snapshot};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::PathBuf,
};

/// Collapse whitespace. Zero-width characters count as whitespace here: icon
/// buttons often contain only U+200B, and their real label is an attribute.
fn collapse(s: &str) -> String {
    s.split(|c: char| {
        c.is_whitespace() || matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
    })
    .filter(|w| !w.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

fn interactive(e: ElementView<'_>) -> bool {
    matches!(
        e.tag(),
        Some("a" | "button" | "input" | "select" | "textarea" | "summary")
    ) || matches!(
        e.attr("role"),
        Some("button" | "link" | "tab" | "menuitem" | "checkbox" | "radio" | "switch")
    )
}

/// What a person would call the element.
fn label(e: ElementView<'_>) -> String {
    let text = collapse(e.text().unwrap_or(""));
    if !text.is_empty() {
        return text.chars().take(60).collect();
    }
    for attr in ["aria-label", "title", "placeholder", "alt", "name", "value"] {
        if let Some(v) = e.attr(attr).map(collapse).filter(|v| !v.is_empty()) {
            return format!("[{attr}] {}", v.chars().take(60).collect::<String>());
        }
    }
    String::new()
}

/// Structure and label, without positions or ids, which differ from page to page.
fn signature(e: ElementView<'_>, label: &str) -> String {
    let mut path: Vec<&str> = e.ancestors().map(|a| a.tag().unwrap_or("?")).collect();
    path.reverse();
    path.push(e.tag().unwrap_or("?"));
    format!("{}|{}", path.join(">"), label.to_lowercase())
}

/// The one link inside a list item, or the item itself when it is a link.
fn item_link(item: ElementView<'_>) -> Option<ElementView<'_>> {
    let usable = |e: ElementView<'_>| {
        e.is_visible() && e.tag() == Some("a") && e.attr("href").is_some() && !label(e).is_empty()
    };
    if usable(item) {
        return Some(item);
    }
    let mut links = item.descendants().filter(|d| usable(*d));
    let first = links.next()?;
    links.next().is_none().then_some(first)
}

/// Lists of same-shaped items, each with exactly one link, in document order.
fn link_lists(snapshot: &Snapshot) -> Vec<(ElementView<'_>, Vec<ElementView<'_>>)> {
    let mut lists = Vec::new();
    for parent in std::iter::once(snapshot.root()).chain(snapshot.root().descendants()) {
        if !parent.is_visible() {
            continue;
        }
        let mut groups: Vec<((String, String), Vec<ElementView<'_>>)> = Vec::new();
        for child in parent.children().filter(|c| c.is_visible()) {
            let key = (
                child.tag().unwrap_or("?").to_owned(),
                child.attr("class").unwrap_or("").to_owned(),
            );
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, items)) => items.push(child),
                None => groups.push((key, vec![child])),
            }
        }
        for (_, items) in groups.into_iter().filter(|(_, items)| items.len() >= 3) {
            if let Some(links) = items
                .iter()
                .map(|i| item_link(*i))
                .collect::<Option<Vec<_>>>()
            {
                lists.push((parent, links));
            }
        }
    }
    lists
}

/// Write extraction tasks for the link lists of one page.
fn mine_extraction(
    snapshot: &Snapshot,
    out: &std::path::Path,
    seen: &HashSet<String>,
    seen_path: Option<&PathBuf>,
    max: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let select = Select::record([
        ("name", Field::Text {}),
        (
            "href",
            Field::Attr {
                name: "href".into(),
            },
        ),
    ]);
    let lists = link_lists(snapshot);
    let found = lists.len();
    let fresh: Vec<_> = lists
        .into_iter()
        .filter(|(parent, _)| !seen.contains(&signature(*parent, "extract")))
        .take(max)
        .collect();
    snapshot.save(out.join("snapshot.json"))?;
    let mut manifest = fs::File::create(out.join("tasks.jsonl"))?;
    for (n, (_, links)) in fresh.iter().enumerate() {
        let file = format!("tasks/{:03}.answer.json", n + 1);
        let ids: Vec<_> = links.iter().map(|e| e.identity()).collect();
        let values: Vec<_> = links.iter().map(|e| select.extract(*e)).collect();
        let answer = json!({
            "version": 1,
            "snapshot_id": snapshot.fingerprint(),
            "operation": "find_all",
            "outcome": {"code": "Projected", "ids": ids, "values": values}
        });
        fs::write(out.join(&file), serde_json::to_string_pretty(&answer)?)?;
        let entry = json!({
            "answer": file,
            "kind": "extract",
            "id": ids[0],
            "tag": "list",
            "label": format!("{} links: {} ...", links.len(), label(links[0])),
            "repeats": links.len(),
        });
        writeln!(manifest, "{entry}")?;
    }
    if let Some(path) = seen_path {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        for (parent, _) in &fresh {
            writeln!(file, "{}", signature(*parent, "extract"))?;
        }
    }
    println!(
        "{} extraction tasks from {} link lists, {} skipped as seen -> {}",
        fresh.len(),
        found,
        found - fresh.len().min(found),
        out.display()
    );
    Ok(())
}

/// `count` evenly spaced positions in `0..len`, always including the first.
fn spread(len: usize, count: usize) -> Vec<usize> {
    let count = count.min(len);
    (0..count).map(|i| i * len / count.max(1)).collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut positional = Vec::new();
    let mut max = 40usize;
    let mut seen_path = None;
    let mut extract = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--max" => max = args.next().ok_or("--max needs a value")?.parse()?,
            "--seen" => seen_path = Some(PathBuf::from(args.next().ok_or("--seen needs a file")?)),
            "--extract" => extract = true,
            _ => positional.push(arg),
        }
    }
    let [snapshot_path, out] = positional.as_slice() else {
        return Err("usage: mine SNAPSHOT OUTDIR [--max N] [--seen FILE] [--extract]".into());
    };
    let snapshot = Snapshot::load(snapshot_path, Limits::default())?;
    let seen: HashSet<String> = match &seen_path {
        Some(path) if path.exists() => fs::read_to_string(path)?
            .lines()
            .map(str::to_owned)
            .collect(),
        _ => HashSet::new(),
    };
    let out = PathBuf::from(out);
    fs::create_dir_all(out.join("tasks"))?;
    if extract {
        return mine_extraction(&snapshot, &out, &seen, seen_path.as_ref(), max);
    }

    // Group candidates by (tag, label) in document order.
    let mut groups: BTreeMap<(String, String), Vec<ElementView<'_>>> = BTreeMap::new();
    let mut order = Vec::new();
    for e in snapshot.root().descendants() {
        if !e.is_visible() || !interactive(e) {
            continue;
        }
        let name = label(e);
        if name.is_empty() {
            continue;
        }
        let key = (e.tag().unwrap_or("?").to_owned(), name.to_lowercase());
        let group = groups.entry(key.clone()).or_default();
        if group.is_empty() {
            order.push(key);
        }
        group.push(e);
    }

    // `repeats` counts every copy on the page, seen or not, because that is what
    // makes a task hard. Only elements not seen on earlier pages can be picked.
    let fresh = |e: &ElementView<'_>| !seen.contains(&signature(*e, &label(*e)));
    let skipped = groups.values().flatten().filter(|e| !fresh(e)).count();

    // Repeated labels first (at most 2 per label, spread through the page),
    // then unique labels spread through the page, up to `max` tasks.
    let mut picked: Vec<(ElementView<'_>, usize)> = Vec::new();
    for key in &order {
        let group = &groups[key];
        if group.len() > 1 {
            let open: Vec<_> = group.iter().copied().filter(fresh).collect();
            for i in spread(open.len(), 2) {
                picked.push((open[i], group.len()));
            }
        }
    }
    picked.truncate(max * 2 / 3);
    let unique: Vec<_> = order
        .iter()
        .filter(|k| groups[*k].len() == 1 && fresh(&groups[*k][0]))
        .collect();
    for i in spread(unique.len(), max.saturating_sub(picked.len())) {
        picked.push((groups[unique[i]][0], 1));
    }
    if let Some(path) = &seen_path {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        for (e, _) in &picked {
            writeln!(file, "{}", signature(*e, &label(*e)))?;
        }
    }

    snapshot.save(out.join("snapshot.json"))?;
    let mut manifest = fs::File::create(out.join("tasks.jsonl"))?;
    let fingerprint = snapshot.fingerprint();
    for (n, (e, repeats)) in picked.iter().enumerate() {
        let file = format!("tasks/{:03}.answer.json", n + 1);
        let answer = json!({
            "version": 1,
            "snapshot_id": fingerprint,
            "operation": "find",
            "outcome": {"code": "Matched", "ids": [e.identity()]}
        });
        fs::write(out.join(&file), serde_json::to_string_pretty(&answer)?)?;
        let entry = json!({
            "answer": file,
            "id": e.identity(),
            "tag": e.tag(),
            "label": label(*e),
            "repeats": repeats,
        });
        writeln!(manifest, "{entry}")?;
    }
    let repeated = picked.iter().filter(|(_, r)| *r > 1).count();
    println!(
        "{} tasks ({} with a repeated label, {} unique) from {} candidates, {} skipped as seen -> {}",
        picked.len(),
        repeated,
        picked.len() - repeated,
        groups.values().map(Vec::len).sum::<usize>(),
        skipped,
        out.display()
    );
    Ok(())
}
