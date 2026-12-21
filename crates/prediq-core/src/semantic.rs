//! Provider-independent native identity resolution. Nodes are in provider preorder.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub parent: Option<usize>,
    pub role: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub role: String,
    pub name: Option<String>,
}

impl Condition {
    pub fn button(name: impl Into<String>) -> Self {
        Self {
            role: "button".into(),
            name: Some(name.into()),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{code} at step {step}")]
pub struct Failure {
    pub code: &'static str,
    pub step: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub op: String,
    pub version: u32,
    pub nodes: Vec<Node>,
    pub scopes: Vec<Condition>,
    pub predicate: Condition,
    pub unique: bool,
}

/// The supplied root participates in the initial lookup. Each scope narrows
/// the next search to the strict descendants of the one resolved owner.
pub fn resolve(
    nodes: &[Node],
    scopes: &[Condition],
    predicate: &Condition,
    unique: bool,
) -> Result<Vec<usize>, Failure> {
    resolve_filtered(nodes, scopes, predicate, unique, |_, _| true)
}

/// Apply a local terminal predicate to typed matches before cardinality checks.
/// The predicate receives the selected root and candidate preorder indices.
pub fn resolve_filtered(
    nodes: &[Node],
    scopes: &[Condition],
    predicate: &Condition,
    unique: bool,
    mut accepts: impl FnMut(usize, usize) -> bool,
) -> Result<Vec<usize>, Failure> {
    let invalid = Failure {
        code: "InvalidSnapshot",
        step: 0,
    };
    if nodes.is_empty() || nodes[0].parent.is_some() {
        return Err(invalid);
    }
    if nodes.len() > 100_000 || scopes.len() > 64 {
        return Err(Failure {
            code: "SnapshotLimit",
            step: 0,
        });
    }
    let mut ends = vec![nodes.len(); nodes.len()];
    let mut ancestors = vec![0];
    for (index, node) in nodes.iter().enumerate().skip(1) {
        let Some(parent) = node.parent else {
            return Err(invalid);
        };
        while ancestors.last() != Some(&parent) {
            let Some(closed) = ancestors.pop() else {
                return Err(invalid);
            };
            ends[closed] = index;
        }
        ancestors.push(index);
    }
    let mut range = 0..nodes.len();
    for (step, condition) in scopes.iter().chain([predicate]).enumerate() {
        let terminal = step == scopes.len();
        if !matches!(
            condition.role.as_str(),
            "button"
                | "row"
                | "cell"
                | "dialog"
                | "checkbox"
                | "link"
                | "edit"
                | "group"
                | "window"
        ) {
            return Err(Failure {
                code: "UnsupportedCapability",
                step,
            });
        }
        let matches: Vec<_> = range
            .clone()
            .filter(|&i| {
                let node = &nodes[i];
                node.role.as_ref() == Some(&condition.role)
                    && (condition.name.is_none() || node.name == condition.name)
                    && (!terminal || accepts(range.start.saturating_sub(1), i))
            })
            .take(if terminal && !unique { usize::MAX } else { 2 })
            .collect();
        if matches.is_empty() && unique {
            return Err(Failure {
                code: "NoMatch",
                step,
            });
        }
        if matches.len() > 1 && (!terminal || unique) {
            return Err(Failure {
                code: "AmbiguousMatch",
                step,
            });
        }
        if terminal || matches.is_empty() {
            return Ok(matches);
        }
        let root = matches[0];
        range = root + 1..ends[root];
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_preorder() {
        let node = |parent, role: &str| Node {
            parent,
            role: Some(role.into()),
            name: Some("Save".into()),
        };
        let mut tree = vec![
            node(None, "dialog"),
            node(Some(0), "row"),
            node(Some(1), "button"),
            node(Some(0), "button"),
        ];
        let button = Condition::button("Save");
        let row = Condition {
            role: "row".into(),
            name: None,
        };
        assert_eq!(resolve(&tree, &[], &button, false).unwrap(), [2, 3]);
        assert_eq!(
            resolve_filtered(&tree, &[], &button, true, |root, i| root == 0 && i == 3).unwrap(),
            [3]
        );
        assert_eq!(
            resolve(&tree, std::slice::from_ref(&row), &button, true).unwrap(),
            [2]
        );
        assert_eq!(
            resolve(&tree[2..], &[], &button, true).unwrap_err().code,
            "InvalidSnapshot"
        );
        tree.push(node(Some(0), "row"));
        assert_eq!(
            resolve(&tree, &[row], &button, false).unwrap_err(),
            Failure {
                code: "AmbiguousMatch",
                step: 0
            }
        );
        tree.push(node(Some(1), "button"));
        assert_eq!(
            resolve(&tree, &[], &button, false).unwrap_err().code,
            "InvalidSnapshot"
        );
    }
}
