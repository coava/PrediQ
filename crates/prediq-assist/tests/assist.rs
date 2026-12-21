use prediq::{Limits, Operation, Snapshot};
use prediq_assist::*;
use serde_json::Value;
use std::cell::RefCell;

const CUSTOMERS: &str = include_str!("../../../conformance/customers.json");
const ALEX_QUERY: &str = include_str!("../../../conformance/alex.query.json");
const ANSWER: &str = include_str!("../../../conformance/alex.answer.json");

fn capture() -> Snapshot {
    Snapshot::from_json(CUSTOMERS, Limits::default()).unwrap()
}

fn answer() -> Value {
    serde_json::from_str(ANSWER).unwrap()
}

/// Returns scripted replies and records every conversation it was shown.
struct Scripted {
    replies: RefCell<Vec<String>>,
    seen: RefCell<Vec<Vec<Message>>>,
}

impl Scripted {
    fn new(replies: &[&str]) -> Self {
        Self {
            replies: RefCell::new(replies.iter().rev().map(|r| r.to_string()).collect()),
            seen: RefCell::new(Vec::new()),
        }
    }
}

impl QueryProposer for Scripted {
    fn propose(&self, messages: &[Message], schema: &str) -> Result<String> {
        assert!(schema.contains(r#""operation":{"enum":["find"]}"#));
        self.seen.borrow_mut().push(messages.to_vec());
        Ok(self.replies.borrow_mut().pop().expect("script exhausted"))
    }
}

const ANY_EDIT: &str = r#"{"version":1,"operation":"find","scopes":[],"predicate":{"op":"and","args":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"button"}},{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Edit"}}]}}"#;

#[test]
fn feedback_loop_reaches_a_verified_query() {
    let s = capture();
    let task = Task::from_answer(&s, &answer(), Some("Edit for alex@example.test".into())).unwrap();
    let proposer = Scripted::new(&["not json", ANY_EDIT, ALEX_QUERY]);
    let proposal = Assistant::new(&proposer).propose(&task).unwrap();

    let labels: Vec<_> = proposal
        .attempts
        .iter()
        .map(|a| a.verdict.label())
        .collect();
    assert_eq!(labels, ["invalid", "ambiguous", "verified"]);
    let Verdict::Ambiguous { matches, .. } = &proposal.attempts[1].verdict else {
        panic!("expected ambiguity")
    };
    assert_eq!(matches, &["pat-edit", "alex-edit"]);

    // The verified query is canonical and passes the recorded answer check.
    assert_eq!(proposal.record.snapshot_id, s.fingerprint());
    assert_eq!(proposal.record.max_attempts, 3);
    assert_eq!(proposal.record.targets, ["alex-edit"]);
    assert_eq!(proposal.transcript.last().unwrap().content, ALEX_QUERY);
    assert!(proposal.attempts[2].feedback.is_none());
    let query = proposal.query.unwrap();
    assert!(s.check_answer(&query, &answer()).unwrap());

    // The third conversation carries both failures back to the model.
    let seen = proposer.seen.borrow();
    let last = &seen[2];
    assert_eq!(last.len(), 6);
    assert!(last[3].content.contains("rejected"));
    assert!(last[5].content.contains("matched 2"));
    assert!(last[5].content.contains("(TARGET)"));
}

#[test]
fn an_unverified_proposal_is_never_returned_as_a_query() {
    let s = capture();
    let task = Task::from_answer(&s, &answer(), None).unwrap();
    let wrong = ALEX_QUERY.replace("alex@example.test", "pat@example.test");
    let proposer = Scripted::new(&[ANY_EDIT, &wrong]);
    let mut assistant = Assistant::new(&proposer);
    assistant.max_attempts = 2;
    let proposal = assistant.propose(&task).unwrap();
    assert!(!proposal.is_verified());
    assert!(proposal.query.is_none());
    assert_eq!(
        proposal.attempts[1].verdict,
        Verdict::WrongTarget {
            matches: vec!["pat-edit".into()]
        }
    );
}

#[test]
fn a_proposal_cannot_change_the_operation() {
    let s = capture();
    let task = Task::from_answer(&s, &answer(), None).unwrap();
    let all = ALEX_QUERY.replace("\"find\"", "\"find_all\"");
    assert!(matches!(verify(&task, &all), Verdict::Invalid { .. }));
}

#[test]
fn excerpts_mark_targets_without_leaking_snapshot_identities() {
    let s = capture();
    let excerpt = render_context(&s, &["alex-edit".into()], &ContextOptions::default());
    assert!(excerpt.contains("button [data-status=\"active\"] \"Edit\"  <<TARGET>>"));
    assert!(excerpt.contains("\"pat@example.test\""), "{excerpt}");
    assert_eq!(excerpt.matches(TARGET_MARK).count(), 1);
    for identity in ["alex-edit", "pat-edit", "alex-email", "pat-action"] {
        assert!(!excerpt.contains(identity), "{identity} leaked:\n{excerpt}");
    }
}

#[test]
fn tasks_reject_foreign_answers_and_unknown_targets() {
    let s = capture();
    let mut foreign = answer();
    foreign["snapshot_id"] = "sha256:other".into();
    assert!(Task::from_answer(&s, &foreign, None).is_err());
    assert!(Task::new(&s, Operation::Find, vec!["nobody".into()], None).is_err());
    assert!(Task::new(&s, Operation::Count, vec!["alex-edit".into()], None).is_err());
}

#[test]
fn response_schema_pins_the_operation_and_drops_builder_metadata() {
    let text = response_schema(Operation::FindAll);
    let schema: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(schema["properties"]["operation"]["enum"][0], "find_all");
    assert!(!text.contains("oneOf") && !text.contains("\"const\""));
    assert!(schema.get("x-builders").is_none());
    assert!(schema["$defs"]["expr"].is_object());
    // Proposals never enter shadow roots or frames.
    assert!(
        !text.contains("boundary")
            && !text.contains("prefixItems")
            && schema["$defs"].get("scope").is_none()
    );
    // Constrained decoders emit properties in schema order: keep the file's order
    // so the model chooses an operator before writing its operands.
    let order = |keys: &[&str]| {
        let at: Vec<_> = keys
            .iter()
            .map(|k| text.find(&format!("\"{k}\"")).unwrap())
            .collect();
        at.windows(2).all(|w| w[0] < w[1])
    };
    assert!(order(&["version", "operation", "scopes", "predicate"]));
    let eq = text.find(r#"{"op":{"enum":["eq"]},"left":{"$ref""#);
    assert!(eq.is_some(), "expression operands must follow op");
}

/// Needs a running server, for example
/// `llama-server -m Qwen3.5-9B-Q8_0.gguf -ngl 99 --jinja --port 8080`.
#[test]
#[ignore]
fn live_model_finds_alex_edit() {
    let s = capture();
    let task = Task::from_answer(&s, &answer(), None).unwrap();
    let mut config = ProposerConfig::default();
    if let Ok(url) = std::env::var("PREDIQ_LLM_URL") {
        config.base_url = url;
    }
    let proposal = Assistant::new(OpenAiCompatible::new(config))
        .propose(&task)
        .unwrap();
    assert!(proposal.is_verified(), "{proposal:#?}");
}

#[test]
fn api_keys_never_reach_debug_output_or_run_records() {
    let mut config = ProposerConfig::local();
    config.api_key = Some(ApiKey::new("sk-secret-value"));
    assert!(!format!("{config:?}").contains("sk-secret-value"));
    let proposer = OpenAiCompatible::new(config);
    assert!(!proposer.describe().to_string().contains("sk-secret-value"));
    assert!(ApiKey::from_env("PREDIQ_TEST_UNSET_KEY_VARIABLE").is_err());
}

/// Conditions about the target written as a list of scopes: scope 0 ("a button
/// labelled Edit") finds the target itself. The feedback must name that mistake.
#[test]
fn feedback_names_a_scope_that_matches_the_target_itself() {
    let s = capture();
    let task = Task::from_answer(&s, &answer(), None).unwrap();
    let scoped = r#"{"version":1,"operation":"find","scopes":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"button"}}],"predicate":{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Edit"}}}"#;
    let verdict = verify(&task, scoped);
    assert_eq!(verdict.label(), "ambiguous");
    let note = feedback(&task, &verdict);
    assert!(note.contains("matches the TARGET itself"), "{note}");
    assert!(note.contains("\"predicate\""), "{note}");

    // A scope that is a real owner keeps the ordinary advice.
    let row = r#"{"version":1,"operation":"find","scopes":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"tr"}}],"predicate":{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Edit"}}}"#;
    let note = feedback(&task, &verify(&task, row));
    assert!(!note.contains("TARGET itself"), "{note}");
}

/// A page that renders the same users panel twice, as Discourse does with its topic
/// map: at the top of the page and again inside the first post.
const TWIN_PANELS: &str = r#"[
  {"id":"page","tag":"main"},
  {"id":"top","parent":"page","tag":"div","attributes":{"class":"topic-header"}},
  {"id":"top-map","parent":"top","tag":"section","attributes":{"class":"map"}},
  {"id":"top-users","parent":"top-map","tag":"div","attributes":{"class":"users"}},
  {"id":"top-ada","parent":"top-users","tag":"a","text":"ada","attributes":{"href":"/u/ada"}},
  {"id":"post","parent":"page","tag":"article","attributes":{"id":"post_1"}},
  {"id":"post-body","parent":"post","tag":"div"},
  {"id":"post-map","parent":"post-body","tag":"section","attributes":{"class":"map"}},
  {"id":"post-users","parent":"post-map","tag":"div","attributes":{"class":"users"}},
  {"id":"post-ada","parent":"post-users","tag":"a","text":"ada","attributes":{"href":"/u/ada"}}
]"#;

fn twin_feedback(s: &Snapshot, target: &str, query: &str) -> String {
    let task = Task::new(s, Operation::Find, vec![target.into()], None).unwrap();
    let verdict = verify(&task, query);
    assert_eq!(verdict.label(), "ambiguous");
    feedback(&task, &verdict)
}

/// Exact copies cannot be told apart by their own conditions or their contents, so
/// the feedback must point at the enclosing element where the copies first differ.
#[test]
fn feedback_for_exact_copies_names_the_enclosing_element() {
    let s = Snapshot::from_json(TWIN_PANELS, Limits::default()).unwrap();
    let link = r#"{"version":1,"operation":"find","scopes":[],"predicate":{"op":"eq","left":{"field":"attr","name":"href"},"right":{"type":"string","value":"/u/ada"}}}"#;
    let panel = r#"{"version":1,"operation":"find","scopes":[{"op":"has_class","value":"users"}],"predicate":{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"a"}}}"#;

    // The predicate step: the target link has a twin.
    let note = twin_feedback(&s, "post-ada", link);
    assert!(note.contains("exact copies"), "{note}");
    let (mine, copy) = note.split_once("while a copy").unwrap();
    assert!(
        mine.contains("- main > article#post_1 containing"),
        "{note}"
    );
    assert!(
        copy.contains("- main > div.topic-header containing"),
        "{note}"
    );
    // Not the ordinary advice, which suggests a descendant test that cannot work.
    assert!(!note.contains(r#""relation":"descendants""#), "{note}");

    // A scope step: the panel holding the target has a twin. The other copy is the
    // target this time, so the hint names the top header and contrasts the post.
    let note = twin_feedback(&s, "top-ada", panel);
    assert!(note.contains("exact copies"), "{note}");
    let (mine, copy) = note.split_once("while a copy").unwrap();
    assert!(
        mine.contains("- main > div.topic-header containing"),
        "{note}"
    );
    assert!(copy.contains("article#post_1"), "{note}");

    // Never a snapshot identity.
    for id in [
        "post-ada", "top-ada", "post-map", "top-map", "\"post\"", "\"top\"",
    ] {
        assert!(!note.contains(id), "{id} leaked: {note}");
    }
}

/// Rows that differ only by a neighbouring label: the copies are the Edit buttons,
/// and the enclosing row is shown with the text that tells it apart.
#[test]
fn feedback_for_copied_buttons_shows_the_owning_row_and_its_text() {
    let s = capture();
    let task = Task::from_answer(&s, &answer(), None).unwrap();
    let note = feedback(&task, &verify(&task, ANY_EDIT));
    assert!(note.contains("exact copies"), "{note}");
    let (mine, copy) = note.split_once("while a copy").unwrap();
    assert!(mine.contains("alex@example.test"), "{note}");
    assert!(copy.contains("pat@example.test"), "{note}");
}

const EXTRACT_ALEX: &str = r#"{"version":2,"operation":"find","scopes":[{"op":"and","args":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"tr"}},{"op":"any","relation":"descendants","predicate":{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"alex@example.test"}}}]}],"predicate":{"op":"eq","left":{"field":"text"},"right":{"type":"string","value":"Edit"}},"select":{"kind":"record","fields":[{"key":"label","source":{"field":"text"}},{"key":"status","source":{"field":"attr","name":"data-status"}}]}}"#;

fn extraction_task(s: &Snapshot) -> Task<'_> {
    let answer = s.replay(EXTRACT_ALEX).unwrap();
    assert_eq!(answer["outcome"]["code"], "Projected");
    Task::from_answer(s, &answer, None).unwrap()
}

#[test]
fn extraction_tasks_need_the_right_elements_and_the_right_values() {
    let s = capture();
    let task = extraction_task(&s);
    assert!(task.is_extraction());
    assert_eq!(task.record_keys().unwrap(), ["label", "status"]);

    // The prompt states the output shape but never the expected values.
    let prompt = task_prompt(&task, &ContextOptions::default());
    assert!(prompt.contains(r#""label", "status""#), "{prompt}");
    assert!(!prompt.contains("\"active\"}"), "{prompt}");

    let v1 = ALEX_QUERY;
    let wrong_field = EXTRACT_ALEX.replace(
        r#"{"field":"attr","name":"data-status"}"#,
        r#"{"field":"tag"}"#,
    );
    let proposer = Scripted::new(&[v1, &wrong_field, EXTRACT_ALEX]);
    let proposal = Assistant::new(&proposer).propose(&task).unwrap();
    let labels: Vec<_> = proposal
        .attempts
        .iter()
        .map(|a| a.verdict.label())
        .collect();
    assert_eq!(labels, ["invalid", "wrong_values", "verified"]);
    assert!(
        proposal.attempts[0]
            .feedback
            .as_ref()
            .unwrap()
            .contains("\"version\":2")
    );

    let Verdict::WrongValues { fields, returned } = &proposal.attempts[1].verdict else {
        panic!("expected wrong values")
    };
    assert_eq!(fields, &["status"]);
    assert_eq!(returned[0]["status"], "button");
    let note = proposal.attempts[1].feedback.as_ref().unwrap();
    assert!(
        note.contains("status") && note.contains("\"button\""),
        "{note}"
    );
    // The element's own attributes are visible page content and may appear, but
    // the verifier never states the expected values: they are not in the verdict.
    let recorded = serde_json::to_string(&proposal.attempts[1].verdict).unwrap();
    assert!(!recorded.contains("active"), "{recorded}");
    assert!(!note.contains("expected"), "{note}");

    assert_eq!(proposal.record.schema_version, 2);
    let query = proposal.query.unwrap();
    assert!(query.contains(r#""select""#));
    assert!(
        s.check_answer(&query, &s.replay(EXTRACT_ALEX).unwrap())
            .unwrap()
    );
}

#[test]
fn extraction_schema_adds_select_and_keeps_the_pinned_operation() {
    let v2 = extraction_schema(Operation::Find);
    assert!(v2.contains(r#""select""#));
    assert!(v2.contains(r#""operation":{"enum":["find"]}"#));
    assert!(!v2.contains("oneOf") && !v2.contains("\"const\""));
    assert!(!response_schema(Operation::Find).contains(r#""select""#));
}

#[test]
fn ordinary_tasks_reject_projected_queries() {
    let s = capture();
    let task = Task::from_answer(&s, &answer(), None).unwrap();
    let verdict = verify(&task, EXTRACT_ALEX);
    assert_eq!(verdict.label(), "invalid");
}

#[test]
fn extraction_values_must_keep_the_requested_field_order() {
    let s = capture();
    let task = extraction_task(&s);
    let swapped = EXTRACT_ALEX.replace(
        r#"[{"key":"label","source":{"field":"text"}},{"key":"status","source":{"field":"attr","name":"data-status"}}]"#,
        r#"[{"key":"status","source":{"field":"attr","name":"data-status"}},{"key":"label","source":{"field":"text"}}]"#,
    );
    assert_ne!(swapped, EXTRACT_ALEX);
    let verdict = verify(&task, &swapped);
    let Verdict::WrongValues { fields, .. } = &verdict else {
        panic!("reordered fields must not verify: {verdict:?}")
    };
    assert_eq!(fields, &["(keys or their order)"]);
    assert!(verify(&task, EXTRACT_ALEX).is_verified());
}

/// A tab bar like Gitea's: the role is on the bar and the data-text on a span inside
/// the link, so a model that copies either onto the link matches nothing.
const TAB_BAR: &str = r#"[
  {"id":"page","tag":"main"},
  {"id":"bar","parent":"page","tag":"nav","attributes":{"role":"navigation","aria-expanded":"false"}},
  {"id":"tab-code","parent":"bar","tag":"a","attributes":{"href":"/repo"}},
  {"id":"tab-code-label","parent":"tab-code","tag":"span","text":"Code","attributes":{"data-text":"Code"}},
  {"id":"tab-wiki","parent":"bar","tag":"a","attributes":{"href":"/repo/wiki"}},
  {"id":"tab-wiki-label","parent":"tab-wiki","tag":"span","text":"Wiki","attributes":{"data-text":"Wiki"}},
  {"id":"side","parent":"page","tag":"aside","attributes":{"id":"topics"}},
  {"id":"side-link","parent":"side","tag":"a","text":"wiki","attributes":{"href":"/topics/wiki"}}
]"#;

fn no_match_feedback(query: &str) -> String {
    let s = Snapshot::from_json(TAB_BAR, Limits::default()).unwrap();
    let task = Task::new(&s, Operation::Find, vec!["tab-wiki".into()], None).unwrap();
    let verdict = verify(&task, query);
    assert_eq!(verdict.label(), "no_match");
    let note = feedback(&task, &verdict);
    for id in ["page", "bar", "tab-code", "tab-wiki", "side"] {
        assert!(
            !note.contains(&format!("\"{id}\"")),
            "identity {id} leaked: {note}"
        );
    }
    note
}

const ROLE: &str = r#"{"op":"eq","left":{"field":"attr","name":"role"},"right":{"type":"string","value":"navigation"}}"#;
const EXPANDED: &str = r#"{"op":"eq","left":{"field":"attr","name":"aria-expanded"},"right":{"type":"string","value":"false"}}"#;
const WIKI_LABEL: &str = r#"{"op":"eq","left":{"field":"attr","name":"data-text"},"right":{"type":"string","value":"Wiki"}}"#;

fn link_with(scopes: &str, extra: &[&str]) -> String {
    let mut args = vec![
        r#"{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"a"}}"#,
        r#"{"op":"eq","left":{"field":"attr","name":"href"},"right":{"type":"string","value":"/repo/wiki"}}"#,
    ];
    args.extend_from_slice(extra);
    format!(
        r#"{{"version":1,"operation":"find","scopes":[{scopes}],"predicate":{{"op":"and","args":[{}]}}}}"#,
        args.join(",")
    )
}

#[test]
fn feedback_for_no_match_names_the_unmet_condition_and_where_its_value_is() {
    let note = no_match_feedback(&link_with("", &[ROLE]));
    assert!(
        note.contains(&format!(
            "The predicate: the TARGET does not meet\n- {ROLE}."
        )),
        "{note}"
    );
    assert!(note.contains("It has no attribute role."), "{note}");
    assert!(note.contains("on an element that contains it:\n  - main > nav [aria-expanded=\"false\" role=\"navigation\"]"), "{note}");
    // Tag and href hold, so only the borrowed attribute is named.
    assert_eq!(note.matches("\n- {").count(), 1, "{note}");

    let note = no_match_feedback(&link_with("", &[WIKI_LABEL]));
    assert!(note.contains("on an element inside it:"), "{note}");
    assert!(note.contains("span [data-text=\"Wiki\"]"), "{note}");
}

#[test]
fn feedback_for_no_match_names_every_unmet_condition_at_once() {
    // Two attributes copied from the bar: removing either alone still matches nothing.
    let note = no_match_feedback(&link_with("", &[ROLE, EXPANDED]));
    assert!(note.contains(&format!("- {ROLE}.")), "{note}");
    assert!(note.contains(&format!("- {EXPANDED}.")), "{note}");
}

#[test]
fn feedback_for_no_match_names_a_scope_that_does_not_hold_the_target() {
    let topics = r#"{"op":"and","args":[{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"aside"}},{"op":"eq","left":{"field":"attr","name":"id"},"right":{"type":"string","value":"topics"}}]}"#;
    let note = no_match_feedback(&link_with(topics, &[]));
    assert!(
        note.contains("Scope 0: the element around the TARGET that fits it best"),
        "{note}"
    );
    assert!(
        note.contains("not around it:\n  - main > aside#topics"),
        "{note}"
    );
    // The predicate's own conditions hold for the target.
    assert!(
        !note.contains("The predicate: the TARGET does not meet"),
        "{note}"
    );
}
