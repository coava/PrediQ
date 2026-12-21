//! A command carries data only. It has no target, callback or query semantics.
use serde::Deserialize;
use serde_json::json;
use std::{fmt, sync::LazyLock};

pub const ACTION_SCHEMA: &str = include_str!("../../../protocol/action-v1.schema.json");
static VALIDATOR: LazyLock<jsonschema::Validator> = LazyLock::new(|| {
    let schema = serde_json::from_str(ACTION_SCHEMA).expect("embedded action schema");
    jsonschema::validator_for(&schema).expect("valid action schema")
});

#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    Click,
    Clear,
    Fill(String),
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Click => "Click",
            Self::Clear => "Clear",
            Self::Fill(_) => "Fill(<redacted>)",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("InvalidAction")]
pub struct InvalidAction;

impl Action {
    /// Serialization includes the fill payload. Do not log the returned JSON.
    pub fn to_json(&self) -> String {
        match self {
            Self::Click => json!({"version":1,"op":"click"}),
            Self::Clear => json!({"version":1,"op":"clear"}),
            Self::Fill(text) => json!({"version":1,"op":"fill","text":text}),
        }
        .to_string()
    }
    pub fn from_json(raw: &str) -> Result<Self, InvalidAction> {
        // Deserialize into a struct as well to reject duplicate object keys.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            version: u32,
            op: String,
            text: Option<String>,
        }
        let wire: Wire = serde_json::from_str(raw).map_err(|_| InvalidAction)?;
        let value = serde_json::from_str(raw).map_err(|_| InvalidAction)?;
        if wire.version != 1 || !VALIDATOR.is_valid(&value) {
            return Err(InvalidAction);
        }
        match (wire.op.as_str(), wire.text) {
            ("click", None) => Ok(Self::Click),
            ("clear", None) => Ok(Self::Clear),
            ("fill", Some(text)) => Ok(Self::Fill(text)),
            _ => Err(InvalidAction),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_command_only() {
        for action in [
            Action::Click,
            Action::Clear,
            Action::Fill("secret '東京'".into()),
            Action::Fill(String::new()),
        ] {
            let raw = action.to_json();
            assert_eq!(Action::from_json(&raw).unwrap(), action);
            assert!(!format!("{action:?}").contains("secret"));
            assert!(crate::Request::from_json(&raw).is_err());
        }
        for raw in [
            r#"[{"version":1,"op":"click"}]"#,
            r#"{"version":1,"op":"click","op":"clear"}"#,
            r#"{"version":1,"op":"click","text":null}"#,
            r#"{"version":1,"op":"click","id":"target"}"#,
            r#"{"version":1,"op":"fill"}"#,
            r#"{"version":1,"op":"fill","text":3}"#,
            r#"{"version":1,"op":"fill","text":"secret","script":"x"}"#,
            r#"{"version":1,"op":"run"}"#,
            r#"{"version":2,"op":"clear"}"#,
        ] {
            assert_eq!(Action::from_json(raw), Err(InvalidAction));
        }
    }
}
