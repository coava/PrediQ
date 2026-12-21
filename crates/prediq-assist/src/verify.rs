//! Deterministic judgement of a proposal. No model is involved past this point.
use crate::{
    Task,
    context::{contains, describe, signature, summary},
};
use prediq::{ElementView, Operation, ProjectedRequest, Request};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::HashSet, fmt::Write};

const MAX_LISTED: usize = 8;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    /// Exactly the expected identities, in order.
    Verified,
    /// Not JSON, not schema-valid, wrong operation, or failed to evaluate.
    Invalid {
        message: String,
    },
    NoMatch {
        step: Value,
        /// Conditions the wanted elements do not meet. Feedback only, not recorded.
        #[serde(skip)]
        unmet: Option<String>,
    },
    Ambiguous {
        step: Value,
        matches: Vec<String>,
    },
    WrongTarget {
        matches: Vec<String>,
    },
    /// Extraction only: the right elements, but the projected values differ.
    WrongValues {
        /// Record keys that differ, or `value` for a scalar.
        fields: Vec<String>,
        /// What the proposal returned. The expected values are never recorded here.
        returned: Vec<Value>,
    },
}

impl Verdict {
    pub fn is_verified(&self) -> bool {
        matches!(self, Self::Verified)
    }
    pub fn label(&self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Invalid { .. } => "invalid",
            Self::NoMatch { .. } => "no_match",
            Self::Ambiguous { .. } => "ambiguous",
            Self::WrongTarget { .. } => "wrong_target",
            Self::WrongValues { .. } => "wrong_values",
        }
    }
}

fn ids(outcome: &Value) -> Vec<String> {
    outcome["ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect()
}

/// Replay `response` on the task's snapshot and compare it with the targets.
pub fn verify(task: &Task<'_>, response: &str) -> Verdict {
    let invalid = |message: String| Verdict::Invalid { message };
    // Name a wrong version before schema errors, which would hide the cause.
    let version = serde_json::from_str::<Value>(response)
        .ok()
        .and_then(|v| v["version"].as_u64());
    match (task.is_extraction(), version) {
        (true, Some(v)) if v != 2 => {
            return invalid("an extraction task needs \"version\":2 and \"select\"".into());
        }
        (false, Some(v)) if v != 1 => {
            return invalid("this task needs \"version\":1 without \"select\"".into());
        }
        _ => {}
    }
    let parsed = if task.is_extraction() {
        ProjectedRequest::from_json(response).map(|p| p.request())
    } else {
        Request::from_json(response)
    };
    let request = match parsed {
        Ok(request) => request,
        Err(e) => return invalid(e.to_string()),
    };
    if request.operation != task.operation {
        return invalid(format!(
            "operation must be {}",
            serde_json::to_string(&task.operation).unwrap()
        ));
    }
    let replay = match task.snapshot.replay(response) {
        Ok(replay) => replay,
        Err(e) => return invalid(e.to_string()),
    };
    let outcome = &replay["outcome"];
    match outcome["code"].as_str() {
        Some("Matched" | "Collection" | "Projected") => {
            let found = ids(outcome);
            if found != task.targets {
                return Verdict::WrongTarget { matches: found };
            }
            match &task.values {
                Some(expected) => compare_values(expected, &outcome["values"]),
                None => Verdict::Verified,
            }
        }
        Some("NoMatch") => Verdict::NoMatch {
            step: outcome["step"].clone(),
            unmet: unmet_advice(task, response, &outcome["step"]),
        },
        Some("AmbiguousMatch") => Verdict::Ambiguous {
            step: outcome["step"].clone(),
            matches: matches_at(task, &request, &outcome["step"]),
        },
        _ => invalid(format!("unexpected outcome {outcome}")),
    }
}

/// Equality that also requires object keys in the same order. With serde_json's
/// `preserve_order`, `==` on objects ignores key order, which section 2.7 forbids.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((ka, va), (kb, vb))| ka == kb && same(va, vb))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        _ => a == b,
    }
}

/// Exact comparison, including field order, types and nulls (spec section 2.7).
fn compare_values(expected: &[Value], returned: &Value) -> Verdict {
    let returned = returned.as_array().cloned().unwrap_or_default();
    if returned.len() == expected.len() && returned.iter().zip(expected).all(|(r, e)| same(r, e)) {
        return Verdict::Verified;
    }
    let keys = |v: &Value| -> Vec<String> {
        v.as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default()
    };
    let mut fields: Vec<String> = Vec::new();
    let mut add = |k: &str| {
        if !fields.iter().any(|f| f == k) {
            fields.push(k.to_owned());
        }
    };
    for (i, want) in expected.iter().enumerate() {
        let got = returned.get(i).unwrap_or(&Value::Null);
        match (want.as_object(), got.as_object()) {
            (Some(w), Some(g)) => {
                if keys(want) != keys(got) {
                    add("(keys or their order)");
                }
                for (k, v) in w {
                    if g.get(k) != Some(v) {
                        add(k);
                    }
                }
                for k in g.keys().filter(|k| !w.contains_key(*k)) {
                    add(k);
                }
            }
            (Some(_), None) | (None, Some(_)) => add("(record or scalar)"),
            (None, None) if want != got => add("value"),
            (None, None) => {}
        }
    }
    Verdict::WrongValues { fields, returned }
}

/// Everything the ambiguous step matched, so the model can see the distractors.
fn matches_at(task: &Task<'_>, request: &Request, step: &Value) -> Vec<String> {
    let mut probe = request.clone();
    probe.operation = Operation::FindAll;
    if let Some(i) = step["index"].as_u64().map(|i| i as usize)
        && step["kind"] == "scope"
        && i < probe.scopes.len()
    {
        probe.predicate = probe.scopes[i].clone();
        probe.scopes.truncate(i);
    }
    probe
        .to_json()
        .and_then(|json| task.snapshot.replay(&json))
        .map(|replay| ids(&replay["outcome"]))
        .unwrap_or_default()
}

fn listing(task: &Task<'_>, found: &[String]) -> String {
    let mut out = String::new();
    for id in found.iter().take(MAX_LISTED) {
        let mark = if task.targets.contains(id) {
            "  (TARGET)"
        } else if task.targets.iter().any(|t| contains(task.snapshot, id, t)) {
            "  (contains the TARGET)"
        } else {
            ""
        };
        writeln!(out, "- {}{mark}", describe(task.snapshot, id)).unwrap();
    }
    if found.len() > MAX_LISTED {
        writeln!(out, "- … {} more", found.len() - MAX_LISTED).unwrap();
    }
    out
}

/// Advice for exact copies: when the match holding the target has a twin with the
/// same tag, attributes and contents, no condition on it or its descendants can
/// separate them. Name the enclosing elements where the two first differ, so the
/// model scopes by owner instead. Describes elements only by observable content.
fn copy_advice(task: &Task<'_>, matches: &[String]) -> Option<String> {
    let s = task.snapshot;
    let marked = matches
        .iter()
        .find(|m| task.targets.iter().any(|t| contains(s, m, t)))?;
    let mine = s.in_root(marked)?;
    let sig = signature(mine);
    let twins: Vec<_> = matches
        .iter()
        .filter(|m| *m != marked)
        .filter_map(|m| s.in_root(m))
        .filter(|e| signature(*e) == sig)
        .collect();
    let twin = *twins.first()?;
    // Ancestors of the target's copy that hold no twin, nearest first.
    let owners: Vec<_> = mine
        .ancestors()
        .take_while(|a| {
            twins
                .iter()
                .all(|t| !contains(s, a.identity(), t.identity()))
        })
        .collect();
    // The nearest owner that looks different from the copy's ancestor at the same
    // height and that a query can name by id or class; else the nearest that looks
    // different; else the outermost one, which differs in what it contains.
    let differs =
        |i: usize, a: &ElementView<'_>| twin.ancestors().nth(i).map(summary) != Some(summary(*a));
    let named = |a: &ElementView<'_>| {
        a.attr("id").is_some() || a.attr("class").is_some_and(|c| !c.trim().is_empty())
    };
    let level = (0..owners.len())
        .find(|&i| differs(i, &owners[i]) && named(&owners[i]))
        .or_else(|| (0..owners.len()).find(|&i| differs(i, &owners[i])))
        .unwrap_or(owners.len().checked_sub(1)?);
    let owner = owners[level];
    // For contrast, the copy's outermost owner that does not also hold the target.
    let other = twin
        .ancestors()
        .take_while(|a| !contains(s, a.identity(), marked))
        .last()?;
    let n = twins.len();
    Some(format!(
        "The match holding the TARGET and {n} other{} are exact copies: same tag, attributes \
         and contents, so no condition on them or on their descendants can tell them apart. \
         They differ only in where they sit. The one you need is inside:\n- {}\nwhile a copy \
         is inside:\n- {}\nAdd an earlier scope that matches that enclosing element and not \
         the copy's, then search for the rest inside it.",
        if n == 1 { "" } else { "s" },
        describe(s, owner.identity()),
        describe(s, other.identity())
    ))
}

/// For an `eq` on an attribute or on text: what `holder` itself has, and the
/// nearest element inside it, else around it, else anywhere, carrying the value.
/// `scope` says `holder` is a scope's owner rather than the target itself.
fn value_location(
    task: &Task<'_>,
    holder: ElementView<'_>,
    scope: bool,
    cond: &Value,
) -> Option<String> {
    if cond["op"] != "eq" {
        return None;
    }
    let want = cond["right"]["value"].as_str()?;
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    // The attribute name, or None for text.
    let attr = match cond["left"]["field"].as_str()? {
        "attr" => Some(cond["left"]["name"].as_str()?),
        "text" => None,
        _ => return None,
    };
    let label = attr.map_or("text".into(), |n| format!("attribute {n}"));
    let get = |e: ElementView<'_>| match attr {
        Some(n) => e.attr(n).map(str::to_owned),
        None => e.text().map(norm),
    };
    let has = |e: ElementView<'_>| get(e).is_some_and(|v| norm(&v) == norm(want));
    let own = match get(holder) {
        Some(v) => format!("Its own {label} is \"{}\".", norm(&v)),
        None => format!("It has no {label}."),
    };
    let holds_target = |e: ElementView<'_>| {
        task.targets
            .iter()
            .any(|t| contains(task.snapshot, e.identity(), t))
    };
    let elsewhere = if let Some(d) = holder.descendants().find(|e| has(*e)) {
        // Inside a scope's owner but beside the target: the same mistake again.
        let place = if scope && !holds_target(d) {
            "inside it, but not around the TARGET"
        } else {
            "inside it"
        };
        format!(
            " That value is on an element {place}:\n  - {}",
            describe(task.snapshot, d.identity())
        )
    } else if let Some(a) = holder.ancestors().find(|e| has(*e)) {
        format!(
            " That value is on an element that contains it:\n  - {}",
            describe(task.snapshot, a.identity())
        )
    } else if let Some(o) = task.snapshot.root().descendants().find(|e| has(*e)) {
        format!(
            " That value is on an element elsewhere, not around it:\n  - {}",
            describe(task.snapshot, o.identity())
        )
    } else {
        String::new()
    };
    Some(format!(" {own}{elsewhere}"))
}

/// When a step matches nothing, check the conditions of every step up to it
/// against the element each step should find: the target for the predicate, and
/// for a scope the element around the target that meets most of its conditions.
/// Name the conditions that element does not meet. The model must still write the
/// fix itself: nothing is relaxed, and no query is returned.
fn unmet_advice(task: &Task<'_>, response: &str, step: &Value) -> Option<String> {
    let s = task.snapshot;
    let query: Value = serde_json::from_str(response).ok()?;
    let target = s.in_root(task.targets.first()?)?;
    let scopes = query["scopes"].as_array().cloned().unwrap_or_default();
    let last = match (step["kind"].as_str(), step["index"].as_u64()) {
        (Some("scope"), Some(i)) => Some(i as usize),
        _ => None,
    };
    let mut steps: Vec<(String, &Value)> = scopes
        .iter()
        .enumerate()
        .take(last.map_or(scopes.len(), |i| i + 1))
        .map(|(i, scope)| (format!("Scope {i}"), scope))
        .collect();
    if last.is_none() {
        steps.push(("The predicate".into(), &query["predicate"]));
    }
    // Everything one condition matches on its own, anywhere on the page.
    let matched = |cond: &Value| -> HashSet<String> {
        let probe = json!({"version": 1, "operation": "find_all", "scopes": [], "predicate": cond});
        s.replay(&probe.to_string())
            .map(|r| ids(&r["outcome"]).into_iter().collect())
            .unwrap_or_default()
    };
    let mut inside: Option<ElementView<'_>> = None;
    let mut lines = String::new();
    for (i, (name, expr)) in steps.iter().enumerate() {
        let conditions: Vec<&Value> = match expr["args"].as_array() {
            Some(args) if expr["op"] == "and" => args.iter().collect(),
            _ => vec![*expr],
        };
        let sets: Vec<HashSet<String>> = conditions.iter().map(|c| matched(c)).collect();
        let met = |e: ElementView<'_>| sets.iter().filter(|m| m.contains(e.identity())).count();
        let predicate = last.is_none() && i == steps.len() - 1;
        let holder = if predicate {
            target
        } else {
            // Each scope searches inside the previous one; the nearest best fit wins.
            let mut best: Option<(ElementView<'_>, usize)> = None;
            for a in target
                .ancestors()
                .take_while(|a| inside.is_none_or(|p| p.identity() != a.identity()))
            {
                let m = met(a);
                if best.is_none_or(|(_, n)| m > n) {
                    best = Some((a, m));
                }
            }
            best?.0
        };
        let unmet: Vec<&Value> = conditions
            .iter()
            .zip(&sets)
            .filter(|(_, m)| !m.contains(holder.identity()))
            .map(|(c, _)| *c)
            .collect();
        if !unmet.is_empty() {
            if predicate {
                writeln!(lines, "{name}: the TARGET does not meet").unwrap();
            } else {
                writeln!(
                    lines,
                    "{name}: the element around the TARGET that fits it best,\n  {}\ndoes not meet",
                    describe(s, holder.identity())
                )
                .unwrap();
            }
            for cond in unmet {
                let location = value_location(task, holder, !predicate, cond).unwrap_or_default();
                writeln!(lines, "- {cond}.{location}").unwrap();
            }
        }
        if !predicate {
            inside = Some(holder);
        }
    }
    (!lines.is_empty()).then(|| format!("{lines}Fix or remove these conditions. "))
}

fn step_name(step: &Value) -> String {
    match (step["kind"].as_str(), step["index"].as_u64()) {
        (Some("scope"), Some(i)) => format!("Scope {i}"),
        _ => "The predicate".into(),
    }
}

/// The message sent back to the model after a failed attempt.
pub fn feedback(task: &Task<'_>, verdict: &Verdict) -> String {
    let fix = "Reply with the corrected query JSON only.";
    match verdict {
        Verdict::Verified => String::new(),
        Verdict::Invalid { message } => format!("The query was rejected: {message}. {fix}"),
        Verdict::NoMatch {
            step,
            unmet: Some(advice),
        } => format!(
            "{} matched no element. Checked against the TARGET and the elements around it:\n\
             {advice}{fix}",
            step_name(step)
        ),
        Verdict::NoMatch { step, .. } => format!(
            "{} matched no element. Check exact text and attribute values in the excerpt, \
             and remember each scope searches only inside the previous one. {fix}",
            step_name(step)
        ),
        Verdict::Ambiguous { step, matches } => {
            let scope = step["kind"] == "scope";
            let scope_is_target = scope && matches.iter().any(|m| task.targets.contains(m));
            // A scope written about the target is a structural mistake: name it first.
            let copies = (!scope_is_target)
                .then(|| copy_advice(task, matches))
                .flatten();
            let advice = if let Some(copies) = &copies {
                copies.as_str()
            } else if scope_is_target {
                // The commonest small-model mistake: conditions describing the
                // target written as a list of scopes, so a scope finds the target.
                "This scope matches the TARGET itself, so its conditions describe the target. \
                 A scope is never the target: it is an owner that contains it, such as a row, \
                 card or list item. Move every condition about the target into \"predicate\", \
                 combined with {\"op\":\"and\",\"args\":[...]}, and keep in \"scopes\" only \
                 owners. Often no scope is needed at all."
            } else if scope {
                "Keep only the one that contains the target: add to the same scope, inside an \
                 \"and\", a condition such as {\"op\":\"any\",\"relation\":\"descendants\",...} \
                 that tests text or an attribute found only in that one. Scopes are not a list \
                 of conditions: each scope is searched for inside the previous one."
            } else {
                "Add a condition that holds for the target and not the others, for example an \
                 owner scope, an attribute or a neighbouring label."
            };
            format!(
                "{} must match exactly one element but matched {}:\n{}{advice} {fix}",
                step_name(step),
                matches.len(),
                listing(task, matches)
            )
        }
        Verdict::WrongValues { fields, returned } => {
            let mut shown = String::new();
            for (id, value) in task.targets.iter().zip(returned).take(MAX_LISTED) {
                writeln!(shown, "- {} -> {value}", describe(task.snapshot, id)).unwrap();
            }
            format!(
                "The query found the right elements, but these output fields hold the wrong \
                 values: {}. Your query returned:\n{shown}Keep the scopes and predicate. Change \
                 only \"select\": pick the source (text, value or an attribute) that holds the \
                 wanted value, with the requested keys in the requested order. {fix}",
                fields.join(", ")
            )
        }
        Verdict::WrongTarget { matches } => format!(
            "The query matched:\n{}but it must match:\n{}{fix}",
            listing(task, matches),
            listing(task, &task.targets)
        ),
    }
}
