//! Compact page excerpts for the model. Excerpts show what a query can test
//! (tags, attributes, text, state) and never the snapshot's opaque identities,
//! which a portable query cannot reference anyway.
use prediq::{ElementView, Snapshot};
use std::{collections::HashSet, fmt::Write};

pub const TARGET_MARK: &str = "<<TARGET>>";

#[derive(Clone, Copy, Debug)]
pub struct ContextOptions {
    /// How many ancestors above the targets' common ancestor to include.
    pub levels: usize,
    /// Rendered element budget. Elements on the path to a target always render.
    pub max_nodes: usize,
    pub max_text: usize,
    pub max_attributes: usize,
}

impl Default for ContextOptions {
    fn default() -> Self {
        Self {
            levels: 4,
            max_nodes: 120,
            max_text: 80,
            max_attributes: 6,
        }
    }
}

fn clip(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max {
        s
    } else {
        s.chars().take(max).collect::<String>() + "…"
    }
}

/// `button#save.primary [type="submit"] "Save" (disabled)`
fn line(e: ElementView<'_>, opts: &ContextOptions) -> String {
    let mut out = e.tag().unwrap_or("?").to_owned();
    if let Some(id) = e.attr("id") {
        write!(out, "#{}", clip(id, 80)).unwrap();
    }
    for class in e.attr("class").unwrap_or("").split_whitespace().take(4) {
        write!(out, ".{class}").unwrap();
    }
    let attrs: Vec<String> = e
        .attributes()
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "id" | "class" | "style"))
        .take(opts.max_attributes)
        .map(|(k, v)| format!("{k}=\"{}\"", clip(v, 80)))
        .collect();
    if !attrs.is_empty() {
        write!(out, " [{}]", attrs.join(" ")).unwrap();
    }
    if let Some(v) = e.value().filter(|v| !v.is_empty()) {
        write!(out, " value=\"{}\"", clip(v, 80)).unwrap();
    }
    let text = e.text().unwrap_or("");
    if e.children().next().is_none() && !text.trim().is_empty() {
        write!(out, " \"{}\"", clip(text, opts.max_text)).unwrap();
    }
    if !e.is_visible() {
        out.push_str(" (hidden)");
    }
    if !e.is_enabled() {
        out.push_str(" (disabled)");
    }
    out
}

/// One line with up to three ancestors, for feedback about unintended matches.
pub fn describe(snapshot: &Snapshot, id: &str) -> String {
    let Some(e) = snapshot.in_root(id) else {
        return "(unknown element)".into();
    };
    let opts = ContextOptions::default();
    let mut path: Vec<String> = e
        .ancestors()
        .take(3)
        .map(|a| {
            let mut s = a.tag().unwrap_or("?").to_owned();
            if let Some(id) = a.attr("id") {
                write!(s, "#{}", clip(id, 30)).unwrap();
            }
            s
        })
        .collect();
    path.reverse();
    let mut own = line(e, &opts);
    // Containers are told apart by what they contain.
    let own_text = e.text().unwrap_or("");
    let text = if own_text.trim().is_empty() {
        e.descendants()
            .filter(|d| d.children().next().is_none())
            .filter_map(|d| d.text())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        own_text.to_owned()
    };
    if e.children().next().is_some() && !text.trim().is_empty() {
        write!(own, " containing \"{}\"", clip(&text, opts.max_text)).unwrap();
    }
    path.push(own);
    path.join(" > ")
}

/// One line for an element as a query sees it: tag, id, classes, attributes, text.
pub(crate) fn summary(e: ElementView<'_>) -> String {
    line(e, &ContextOptions::default())
}

/// Everything a query can test about an element and its contents, unclipped.
/// Two elements with the same signature cannot be told apart by any condition
/// on themselves or their descendants.
pub(crate) fn signature(e: ElementView<'_>) -> String {
    let opts = ContextOptions {
        max_text: usize::MAX,
        max_attributes: usize::MAX,
        ..ContextOptions::default()
    };
    let mut out = String::new();
    fn walk(e: ElementView<'_>, depth: usize, opts: &ContextOptions, out: &mut String) {
        writeln!(out, "{depth} {}", line(e, opts)).unwrap();
        for child in e.children() {
            walk(child, depth + 1, opts, out);
        }
    }
    walk(e, 0, &opts, &mut out);
    out
}

/// Whether `ancestor` is `id` itself or one of its ancestors.
pub(crate) fn contains(snapshot: &Snapshot, ancestor: &str, id: &str) -> bool {
    snapshot.in_root(id).is_some_and(|e| {
        std::iter::once(e)
            .chain(e.ancestors())
            .any(|a| a.identity() == ancestor)
    })
}

fn common_ancestor<'a>(snapshot: &'a Snapshot, targets: &[String]) -> Option<ElementView<'a>> {
    let first = snapshot.in_root(targets.first()?)?;
    let chains: Vec<HashSet<&str>> = targets[1..]
        .iter()
        .filter_map(|id| snapshot.in_root(id))
        .map(|e| {
            std::iter::once(e)
                .chain(e.ancestors())
                .map(|a| a.identity())
                .collect()
        })
        .collect();
    std::iter::once(first)
        .chain(first.ancestors())
        .find(|a| chains.iter().all(|c| c.contains(a.identity())))
}

/// Render the region around `targets`, marking each target.
pub fn render_context(snapshot: &Snapshot, targets: &[String], opts: &ContextOptions) -> String {
    let Some(mut top) = common_ancestor(snapshot, targets) else {
        return String::new();
    };
    // Always show the target's siblings, then widen while the region stays small.
    for level in 0..opts.levels {
        match top.parent() {
            Some(p) if level == 0 || p.descendants().count() <= opts.max_nodes => top = p,
            _ => break,
        }
    }
    let wanted: HashSet<&str> = targets.iter().map(String::as_str).collect();
    let keep: HashSet<&str> = targets
        .iter()
        .filter_map(|id| snapshot.in_root(id))
        .flat_map(|e| std::iter::once(e).chain(e.ancestors()))
        .map(|e| e.identity())
        .collect();
    let mut out = String::new();
    let mut budget = opts.max_nodes;
    render(top, 0, &wanted, &keep, &mut budget, opts, &mut out);
    out
}

fn render(
    e: ElementView<'_>,
    depth: usize,
    wanted: &HashSet<&str>,
    keep: &HashSet<&str>,
    budget: &mut usize,
    opts: &ContextOptions,
    out: &mut String,
) {
    let indent = "  ".repeat(depth);
    let mark = if wanted.contains(e.identity()) {
        format!("  {TARGET_MARK}")
    } else {
        String::new()
    };
    writeln!(out, "{indent}{}{mark}", line(e, opts)).unwrap();
    let mut skipped = 0;
    for child in e.children() {
        let required = keep.contains(child.identity());
        if required || *budget > 0 {
            if !required {
                *budget -= 1;
            }
            render(child, depth + 1, wanted, keep, budget, opts, out);
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        writeln!(out, "{indent}  … {skipped} more").unwrap();
    }
}
