//! Version 1 of the data-only query protocol.
use crate::{Callback, Error, Result};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub const VERSION: u32 = 1;
pub const SCHEMA: &str = include_str!("../../../protocol/query-v1.schema.json");
static VALIDATOR: LazyLock<jsonschema::Validator> = LazyLock::new(|| {
    let schema = serde_json::from_str(SCHEMA).expect("embedded query schema is JSON");
    jsonschema::validator_for(&schema).expect("valid embedded query schema")
});
const MAX_BYTES: usize = 65536;
const MAX_NODES: usize = 512;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Find,
    FindAll,
    Exists,
    Count,
    Explain,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "field", rename_all = "snake_case", deny_unknown_fields)]
pub enum Field {
    Tag {},
    Text {},
    Name {},
    Value {},
    Attr { name: String },
    Enabled {},
    Visible {},
    ChildIndex {},
    TypeIndex {},
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Literal {
    String(String),
    Boolean(bool),
    Integer(i64),
    Null,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Parent,
    Children,
    Ancestors,
    Descendants,
    Siblings,
    PreviousSiblings,
    NextSiblings,
    Row,
    Cells,
    FirstAfter,
}

/// An explicit step out of the current root. See section 3.2.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Boundary {
    Shadow,
    Frame,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Expr {
    /// Valid only as a scope entry, directly after a predicate scope.
    Enter {
        boundary: Boundary,
    },
    Eq {
        left: Field,
        right: Literal,
    },
    Contains {
        left: Field,
        value: String,
    },
    StartsWith {
        left: Field,
        value: String,
    },
    HasClass {
        value: String,
    },
    And {
        args: Vec<Expr>,
    },
    Or {
        args: Vec<Expr>,
    },
    Not {
        arg: Box<Expr>,
    },
    Any {
        relation: Relation,
        predicate: Box<Expr>,
    },
    All {
        relation: Relation,
        predicate: Box<Expr>,
    },
    // Never accept or serialize executable code.
    #[serde(skip)]
    Host(Callback),
}

impl Expr {
    pub fn has_callback(&self) -> bool {
        match self {
            Self::Host(_) => true,
            Self::And { args } | Self::Or { args } => args.iter().any(Self::has_callback),
            Self::Not { arg } => arg.has_callback(),
            Self::Any { predicate, .. } | Self::All { predicate, .. } => predicate.has_callback(),
            _ => false,
        }
    }

    pub fn eq(left: Field, value: impl Into<String>) -> Self {
        Self::Eq {
            left,
            right: Literal::String(value.into()),
        }
    }

    fn validate(&self, depth: usize, budget: &mut usize) -> Result<()> {
        if depth > MAX_DEPTH || *budget == 0 {
            return Err(Error::InvalidQuery("query complexity limit".into()));
        }
        *budget -= 1;
        match self {
            Self::Enter { .. } => {
                return Err(Error::InvalidQuery(
                    "a boundary step must directly follow a predicate scope".into(),
                ));
            }
            Self::And { args } | Self::Or { args } => {
                for arg in args {
                    arg.validate(depth + 1, budget)?;
                }
            }
            Self::Any { predicate, .. }
            | Self::All { predicate, .. }
            | Self::Not { arg: predicate } => predicate.validate(depth + 1, budget)?,
            Self::Eq {
                right: Literal::Integer(i),
                ..
            } if i.unsigned_abs() > (1 << 53) - 1 => {
                return Err(Error::InvalidQuery("integer out of range".into()));
            }
            Self::Host(cb) => cb.validate()?,
            _ => {}
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub operation: Operation,
    pub scopes: Vec<Expr>,
    pub predicate: Expr,
}

impl Request {
    /// Scope entries up to and including the last boundary step.
    pub fn entered(&self) -> usize {
        self.scopes
            .iter()
            .rposition(|e| matches!(e, Expr::Enter { .. }))
            .map_or(0, |i| i + 1)
    }
    pub fn validate(&self) -> Result<()> {
        if self.version != VERSION {
            return Err(Error::ProtocolMismatch(self.version));
        }
        let mut budget = MAX_NODES;
        let mut after_predicate = false;
        for expr in &self.scopes {
            let enter = matches!(expr, Expr::Enter { .. });
            if enter && after_predicate && budget > 0 {
                budget -= 1;
            } else {
                expr.validate(1, &mut budget)?;
            }
            after_predicate = !enter;
        }
        self.predicate.validate(1, &mut budget)?;
        Ok(())
    }
    pub fn from_json(input: &str) -> Result<Self> {
        check_size(input)?;
        let request: Self =
            serde_json::from_str(input).map_err(|e| Error::InvalidQuery(e.to_string()))?;
        request.validate()?;
        check_schema(input)?;
        Ok(request)
    }
    pub fn to_json(&self) -> Result<String> {
        self.validate()?;
        let json = serde_json::to_string(self).map_err(|e| Error::InvalidQuery(e.to_string()))?;
        check_size(&json)?;
        check_schema(&json)?;
        Ok(json)
    }
}

fn check_schema(input: &str) -> Result<()> {
    let value = serde_json::from_str(input).map_err(|e| Error::InvalidQuery(e.to_string()))?;
    if !VALIDATOR.is_valid(&value) {
        return Err(Error::InvalidQuery(
            "does not conform to query-v1.schema.json".into(),
        ));
    }
    Ok(())
}

fn check_size(input: &str) -> Result<()> {
    if input.len() > MAX_BYTES {
        return Err(Error::InvalidQuery("request too large".into()));
    }
    Ok(())
}
