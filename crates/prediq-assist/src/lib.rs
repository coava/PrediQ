//! AI-assisted query authoring. A language model proposes a portable query;
//! PrediQ's own engine replays it on a recorded snapshot and accepts it only
//! when it selects exactly the expected elements. Failures go back to the model
//! as feedback. Nothing the model writes is executed as code.
#![forbid(unsafe_code)]
mod context;
mod ordered;
mod proposer;
mod verify;

pub use context::{ContextOptions, TARGET_MARK, describe, render_context};
pub use proposer::{ApiKey, Message, OpenAiCompatible, ProposerConfig, QueryProposer, Role};
pub use verify::{Verdict, feedback, verify};

use ordered::Json;
use prediq::{Operation, ProjectedRequest, Request, SCHEMA, SELECT_SCHEMA, Snapshot};
use serde::Serialize;
use serde_json::Value;
use std::fmt::Write;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("model server request failed: {0}")]
    Transport(String),
    #[error("unexpected model server response: {0}")]
    Response(String),
    #[error("invalid task: {0}")]
    Task(String),
    #[error(transparent)]
    Query(#[from] prediq::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What a proposal must select on one snapshot.
pub struct Task<'a> {
    pub snapshot: &'a Snapshot,
    /// `Find` for one element or `FindAll` for an ordered collection.
    pub operation: Operation,
    /// Expected identities in document order.
    pub targets: Vec<String>,
    /// Optional intent: an original XPath or locator, or a plain description.
    pub hint: Option<String>,
    /// Expected projected values for an extraction task, one per target. Only the
    /// verifier reads them; the prompt shows just the output shape.
    pub values: Option<Vec<Value>>,
}

impl<'a> Task<'a> {
    pub fn new(
        snapshot: &'a Snapshot,
        operation: Operation,
        targets: Vec<String>,
        hint: Option<String>,
    ) -> Result<Self> {
        let task = Self {
            snapshot,
            operation,
            targets,
            hint,
            values: None,
        };
        task.validate()?;
        Ok(task)
    }

    /// Use a recorded answer, the same file `make verify` checks against.
    pub fn from_answer(
        snapshot: &'a Snapshot,
        answer: &Value,
        hint: Option<String>,
    ) -> Result<Self> {
        if answer["snapshot_id"] != snapshot.fingerprint() {
            return Err(prediq::Error::SnapshotMismatch.into());
        }
        let operation: Operation = serde_json::from_value(answer["operation"].clone())
            .map_err(|_| Error::Task("answer has no operation".into()))?;
        let targets = answer["outcome"]["ids"]
            .as_array()
            .ok_or_else(|| Error::Task("answer outcome has no ids".into()))?
            .iter()
            .map(|id| id.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| Error::Task("answer ids must be strings".into()))?;
        let task = Self::new(snapshot, operation, targets, hint)?;
        match answer["outcome"]["code"].as_str() {
            Some("Projected") => {
                let values = answer["outcome"]["values"]
                    .as_array()
                    .ok_or_else(|| Error::Task("projected answer has no values".into()))?;
                task.with_values(values.clone())
            }
            _ => Ok(task),
        }
    }

    /// Make this an extraction task: the query must also return these values.
    pub fn with_values(mut self, values: Vec<Value>) -> Result<Self> {
        if values.len() != self.targets.len() {
            return Err(Error::Task("one expected value per target".into()));
        }
        let shape = |v: &Value| v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>());
        if values.iter().any(|v| shape(v) != shape(&values[0])) {
            return Err(Error::Task("expected values must share one shape".into()));
        }
        self.values = Some(values);
        Ok(self)
    }

    pub fn is_extraction(&self) -> bool {
        self.values.is_some()
    }

    /// Record keys, in order, for a record extraction; `None` for a scalar one.
    pub fn record_keys(&self) -> Option<Vec<String>> {
        self.values
            .as_ref()?
            .first()?
            .as_object()
            .map(|o| o.keys().cloned().collect())
    }

    fn validate(&self) -> Result<()> {
        match (self.operation, self.targets.len()) {
            (Operation::Find, 1) | (Operation::FindAll, 1..) => {}
            (Operation::Find | Operation::FindAll, _) => {
                return Err(Error::Task(
                    "find needs one target, find_all at least one".into(),
                ));
            }
            _ => return Err(Error::Task("only find and find_all can be proposed".into())),
        }
        if let Some(id) = self
            .targets
            .iter()
            .find(|id| self.snapshot.in_root(id).is_none())
        {
            return Err(Error::Task(format!("target {id} is not in the snapshot")));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Attempt {
    pub response: String,
    pub verdict: Verdict,
    /// What was sent back to the model; absent for the verified attempt.
    pub feedback: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Proposal {
    /// Canonical query JSON, present only when an attempt was verified.
    pub query: Option<String>,
    pub attempts: Vec<Attempt>,
    /// The full conversation, for debugging prompts and collecting trajectories.
    pub transcript: Vec<Message>,
    pub record: RunRecord,
}

/// What a trajectory needs to be reproduced and compared (spec section 7.4).
#[derive(Clone, Debug, Serialize)]
pub struct RunRecord {
    pub snapshot_id: String,
    pub operation: Operation,
    /// Expected identities, so runs from different models can be joined per task.
    pub targets: Vec<String>,
    pub schema_version: u32,
    pub max_attempts: usize,
    pub proposer: Value,
}

impl Proposal {
    pub fn is_verified(&self) -> bool {
        self.query.is_some()
    }
}

pub struct Assistant<P> {
    proposer: P,
    pub max_attempts: usize,
    pub context: ContextOptions,
}

impl<P: QueryProposer> Assistant<P> {
    pub fn new(proposer: P) -> Self {
        Self {
            proposer,
            max_attempts: 3,
            context: ContextOptions::default(),
        }
    }

    /// Ask for a query, verify it, and feed failures back until one is verified
    /// or the attempts run out. An unverified result is never returned as a query.
    pub fn propose(&self, task: &Task<'_>) -> Result<Proposal> {
        task.validate()?;
        let schema = if task.is_extraction() {
            extraction_schema(task.operation)
        } else {
            response_schema(task.operation)
        };
        let mut messages = vec![
            Message::system(SYSTEM_PROMPT),
            Message::user(task_prompt(task, &self.context)),
        ];
        let record = RunRecord {
            snapshot_id: task.snapshot.fingerprint(),
            operation: task.operation,
            targets: task.targets.clone(),
            schema_version: if task.is_extraction() { 2 } else { 1 },
            max_attempts: self.max_attempts.max(1),
            proposer: self.proposer.describe(),
        };
        let mut attempts = Vec::new();
        for _ in 0..record.max_attempts {
            let response = self.proposer.propose(&messages, &schema)?;
            let verdict = verify(task, &response);
            if verdict.is_verified() {
                let query = if task.is_extraction() {
                    ProjectedRequest::from_json(&response)?.to_json()?
                } else {
                    Request::from_json(&response)?.to_json()?
                };
                messages.push(Message::assistant(response.clone()));
                attempts.push(Attempt {
                    response,
                    verdict,
                    feedback: None,
                });
                return Ok(Proposal {
                    query: Some(query),
                    attempts,
                    transcript: messages,
                    record,
                });
            }
            let note = feedback(task, &verdict);
            messages.push(Message::assistant(response.clone()));
            messages.push(Message::user(note.clone()));
            attempts.push(Attempt {
                response,
                verdict,
                feedback: Some(note),
            });
        }
        Ok(Proposal {
            query: None,
            attempts,
            transcript: messages,
            record,
        })
    }
}

/// The protocol schema as JSON text, restricted to the task's operation and
/// without the builder metadata that decoders do not need. `oneOf` and `const`
/// are rewritten for hosted structured-output modes. Key order follows
/// `query-v1.schema.json`, so constrained decoding writes `op` before operands.
pub fn response_schema(operation: Operation) -> String {
    pinned_schema(SCHEMA, operation)
}

/// The query-v2 schema for extraction tasks: query-v1 plus `select`.
pub fn extraction_schema(operation: Operation) -> String {
    pinned_schema(SELECT_SCHEMA, operation)
}

fn pinned_schema(text: &str, operation: Operation) -> String {
    let mut schema: Json = serde_json::from_str(text).expect("embedded query schema");
    for key in ["$schema", "title", "description", "x-builders"] {
        schema.remove(key);
    }
    let op = serde_json::to_value(operation).expect("operation name");
    let pinned = Json::Object(vec![(
        "const".into(),
        Json::String(op.as_str().expect("operation name").into()),
    )]);
    *schema
        .get_mut("properties")
        .and_then(|p| p.get_mut("operation"))
        .expect("operation property") = pinned;
    // Proposals never cross a boundary (section 3.2), so models keep seeing
    // the schema they were trained and evaluated on.
    let expr = Json::Object(vec![("$ref".into(), Json::String("#/$defs/expr".into()))]);
    let scopes = schema
        .get_mut("properties")
        .and_then(|p| p.get_mut("scopes"))
        .expect("scopes property");
    scopes.remove("$comment");
    scopes.remove("prefixItems");
    *scopes.get_mut("items").expect("scope items") = expr;
    schema
        .get_mut("$defs")
        .expect("schema definitions")
        .remove("scope");
    schema.portable();
    serde_json::to_string(&schema).expect("serializable schema")
}

pub fn task_prompt(task: &Task<'_>, opts: &ContextOptions) -> String {
    let mut out = String::new();
    let goal = match task.operation {
        Operation::Find => "exactly the one element marked",
        _ => "exactly the elements marked, in document order, and nothing else",
    };
    let op = serde_json::to_string(&task.operation).unwrap();
    writeln!(out, "Operation: {op}. Select {goal} {TARGET_MARK}.").unwrap();
    if task.is_extraction() {
        let shape = match task.record_keys() {
            Some(keys) => format!(
                "a record with exactly these keys, in this order: {}",
                keys.iter()
                    .map(|k| format!("\"{k}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            None => "a single scalar value".into(),
        };
        writeln!(
            out,
            "This is an extraction task: use version 2 and add \"select\" so that each selected element returns {shape}.\n{EXTRACTION_RULES}"
        )
        .unwrap();
    }
    if let Some(hint) = &task.hint {
        writeln!(
            out,
            "Intent (an original locator or description; translate it, do not copy its syntax):\n{hint}"
        )
        .unwrap();
    }
    writeln!(
        out,
        "Page excerpt:\n{}Write the query.",
        render_context(task.snapshot, &task.targets, opts)
    )
    .unwrap();
    out
}

/// Sent only with extraction tasks, so ordinary task prompts stay unchanged.
pub const EXTRACTION_RULES: &str = r#"Put "select" after "predicate":
- one value per element: "select":{"kind":"scalar","source":<field>}
- a record per element: "select":{"kind":"record","fields":[{"key":"name","source":<field>}, ...]} with the requested keys in the requested order.
- <field> is {"field":"text"}, {"field":"value"}, {"field":"tag"} or {"field":"attr","name":"href"}. Pick the field that holds the wanted value; "select" never changes which elements are found."#;

pub const SYSTEM_PROMPT: &str = r#"You write PrediQ portable queries: JSON that selects elements in a captured web page. Reply with one JSON object only.

Shape: {"version":1,"operation":"<given>","scopes":[<expr>, ...],"predicate":<expr>}
- Each scope must match exactly one element. Later scopes and the predicate search only strictly inside it. Use a scope for an owning row, card, list item or dialog.
- The predicate selects the result among visible elements inside the last scope (or the whole page when there are no scopes).
- Scopes are owners, never the target and never a list of conditions. Conditions about the target itself all go in the predicate, joined with "and".

Expressions:
- {"op":"eq","left":<field>,"right":{"type":"string","value":"..."}}. Other literals: {"type":"boolean","value":true}, {"type":"integer","value":2}, {"type":"null"} for a missing attribute.
- {"op":"contains","left":<field>,"value":"..."} and {"op":"starts_with","left":<field>,"value":"..."}
- {"op":"has_class","value":"one-class-token"}
- {"op":"and","args":[...]}, {"op":"or","args":[...]}, {"op":"not","arg":<expr>}
- {"op":"any","relation":<relation>,"predicate":<expr>} is true when some related element matches; "all" requires every one.

Fields: {"field":"tag"} lowercase tag name. {"field":"text"} the element's whole rendered text including descendants, whitespace collapsed. {"field":"attr","name":"data-id"}. {"field":"name"} accessible name. {"field":"value"} form value. {"field":"enabled"}, {"field":"visible"} booleans. {"field":"child_index"} and {"field":"type_index"} 1-based position among element siblings or same-tag siblings.
Relations: parent, children, ancestors, descendants, siblings, previous_siblings, next_siblings, row (nearest enclosing tr), cells (td and th of a tr), first_after.

Guidelines:
- Match the intended elements and nothing else, and keep matching them if the page is reordered or gains wrappers.
- Prefer stable facts: tag, exact visible text, attributes such as data-*, name, aria-label, role, type, and relationships to a uniquely labelled owner or neighbour.
- Use "eq" on text when the excerpt shows the exact text. "contains" on text also matches every ancestor, so always combine it with a tag.
- Avoid positions and generated-looking ids or classes unless nothing else distinguishes the target.
- The excerpt marks targets with <<TARGET>>. "… N more" stands for omitted elements.
- A quoted value ending in "…" was shortened for the excerpt. Never copy the "…": use "starts_with" with the part before it, or choose another condition.

Example excerpt:
ul.products
  li [data-sku="g-1"]
    span.title "Gadget"
    button "Delete"
  li [data-sku="w-2"]
    span.title "Widget"
    button "Delete"  <<TARGET>>
Query:
{"version":1,"operation":"find","scopes":[{"op":"and","args":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"li"}},{"op":"any","relation":"children","predicate":{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Widget"}}}]}],"predicate":{"op":"and","args":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"button"}},{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Delete"}}]}}

Example excerpt:
form
  div.field
    label "Email"
    input [type="text"]  <<TARGET>>
  div.field
    label "Phone"
    input [type="text"]
Query:
{"version":1,"operation":"find","scopes":[],"predicate":{"op":"and","args":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"input"}},{"op":"any","relation":"previous_siblings","predicate":{"op":"and","args":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"label"}},{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Email"}}]}}]}}
"#;
