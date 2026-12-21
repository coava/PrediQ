//! DOM v1 candidate plans contain paths into the current validated expression,
//! never user literals, elements, or answers.
use serde_json::{Value, json};
use std::{cell::RefCell, collections::VecDeque};
thread_local! {
    static PLANS: RefCell<VecDeque<(String,Value)>> = const { RefCell::new(VecDeque::new()) };
}

fn shape(q: &Value, key: &mut String) {
    use std::fmt::Write;
    write!(
        key,
        "({}/{}/{}/{}",
        q["op"], q["left"]["field"], q["right"]["type"], q["relation"]
    )
    .unwrap();
    for a in q["args"].as_array().into_iter().flatten() {
        shape(a, key);
    }
    if let Some(child) = q.get("predicate") {
        shape(child, key);
    }
    key.push(')');
}

// A mandatory existential through row -> cells implies at least one
// direct cell with the requested rendered text. Never descend through OR/NOT.
fn row_text(q: &Value, depth: usize, path: String) -> Option<String> {
    match q["op"].as_str()? {
        "and" => q["args"]
            .as_array()?
            .iter()
            .enumerate()
            .find_map(|(i, a)| row_text(a, depth, format!("{path}/args/{i}"))),
        "any" if depth < 2 && q["relation"] == ["row", "cells"][depth] => {
            row_text(&q["predicate"], depth + 1, format!("{path}/predicate"))
        }
        "eq" if depth == 2 && q["left"]["field"] == "text" && q["right"]["type"] == "string" => {
            Some(path)
        }
        _ => None,
    }
}

fn collect(
    q: &Value,
    path: &mut Vec<usize>,
    paths: &mut Vec<Vec<usize>>,
    residual: &mut Vec<String>,
) {
    match q["op"].as_str().unwrap_or_default() {
        "and" => {
            for (i, a) in q["args"].as_array().into_iter().flatten().enumerate() {
                path.push(i);
                collect(a, path, paths, residual);
                path.pop();
            }
        }
        "has_class" => paths.push(path.clone()),
        "eq" if q["right"]["type"] == "string"
            && matches!(q["left"]["field"].as_str(), Some("attr" | "tag")) =>
        {
            paths.push(path.clone())
        }
        "contains" | "starts_with" if q["left"]["field"] == "attr" => paths.push(path.clone()),
        op => residual.push(op.into()),
    }
}

pub fn dom_v1(request: &Value) -> Value {
    let steps = request["scopes"]
        .as_array()
        .into_iter()
        .flatten()
        .chain([&request["predicate"]]);
    let mut key = String::from("dom-css-v1");
    for q in steps.clone() {
        shape(q, &mut key);
    }
    PLANS.with_borrow_mut(|cache| {
        if let Some((_, plan)) = cache.iter().find(|(k, _)| k == &key) {
            return json!({"hit":true,"steps":plan});
        }
        let plan: Value = steps
            .map(|q| {
                let mut paths = vec![];
                let mut residual = vec![];
                collect(q, &mut vec![], &mut paths, &mut residual);
                json!({"paths":paths,"residual":residual,"row_text":row_text(q,0,String::new())})
            })
            .collect();
        if cache.len() == 128 {
            cache.pop_front();
        }
        cache.push_back((key, plan.clone()));
        json!({"hit":false,"steps":plan})
    })
}

#[test]
fn row_constraint_requires_both_relations_and_positive_conjunction() {
    let mut q = json!({"predicate":{"op":"any","relation":"row","predicate":{"op":"any","relation":"cells","predicate":{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"pending"}}}}});
    assert_eq!(dom_v1(&q)["steps"][0]["row_text"], "/predicate/predicate");
    q["predicate"]["predicate"]["relation"] = json!("descendants");
    assert!(dom_v1(&q)["steps"][0]["row_text"].is_null());
    q["predicate"]["predicate"]["relation"] = json!("cells");
    let alternate =
        json!({"predicate":{"op":"or","args":[q["predicate"],{"op":"has_class","value":"other"}]}});
    assert!(dom_v1(&alternate)["steps"][0]["row_text"].is_null());
}

#[test]
fn binds_by_path_without_narrowing_disjunctions() {
    let mut q = json!({"predicate":{"op":"and","args":[{"op":"or","args":[{"op":"has_class","value":"secret"}]},{"op":"has_class","value":"a"}]}});
    let plan = dom_v1(&q);
    assert_eq!(plan["steps"][0]["paths"], json!([[1]]));
    assert!(!plan.to_string().contains("secret"));
    q["predicate"]["args"][1]["value"] = json!("other");
    assert_eq!(dom_v1(&q)["hit"], true);
}
