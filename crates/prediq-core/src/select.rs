//! Value-only output descriptors. Local functions are never serialized.
use crate::{Error, Expr, Field, Operation, Request, Result, VERSION, validate_reads};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, sync::LazyLock};

pub const SELECT_SCHEMA: &str = include_str!("../../../protocol/query-v2.schema.json");
static VALIDATOR: LazyLock<jsonschema::Validator> = LazyLock::new(|| {
    let schema = serde_json::from_str(SELECT_SCHEMA).expect("embedded v2 schema");
    jsonschema::validator_for(&schema).expect("valid v2 schema")
});

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputField {
    pub key: String,
    pub source: Field,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Select {
    Scalar { source: Field },
    Record { fields: Vec<OutputField> },
}

impl From<Field> for Select {
    fn from(source: Field) -> Self {
        Self::Scalar { source }
    }
}

impl Select {
    pub fn record(fields: impl IntoIterator<Item = (impl Into<String>, Field)>) -> Self {
        Self::Record {
            fields: fields
                .into_iter()
                .map(|(key, source)| OutputField {
                    key: key.into(),
                    source,
                })
                .collect(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Scalar { source } => validate_reads(std::slice::from_ref(source)),
            Self::Record { fields } => {
                let mut keys = HashSet::new();
                if !(1..=128).contains(&fields.len()) {
                    return Err(Error::InvalidQuery(
                        "expected 1 to 128 output fields".into(),
                    ));
                }
                for f in fields {
                    if f.key.is_empty() || f.key.chars().count() > 128 || !keys.insert(&f.key) {
                        return Err(Error::InvalidQuery(
                            "invalid or duplicate output key".into(),
                        ));
                    }
                    validate_reads(std::slice::from_ref(&f.source))?;
                }
                Ok(())
            }
        }
    }
    pub fn extract(&self, e: crate::ElementView<'_>) -> Value {
        fn read(f: &Field, e: crate::ElementView<'_>) -> Value {
            match f.read(e) {
                crate::Literal::Null => Value::Null,
                crate::Literal::String(s) => s.into(),
                crate::Literal::Boolean(b) => b.into(),
                crate::Literal::Integer(n) => n.into(),
            }
        }
        match self {
            Self::Scalar { source } => read(source, e),
            Self::Record { fields } => Value::Object(
                fields
                    .iter()
                    .map(|f| (f.key.clone(), read(&f.source, e)))
                    .collect(),
            ),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectedRequest {
    pub version: u32,
    pub operation: Operation,
    pub scopes: Vec<Expr>,
    pub predicate: Expr,
    pub select: Select,
}
impl ProjectedRequest {
    pub fn new(request: Request, select: Select) -> Self {
        Self {
            version: 2,
            operation: request.operation,
            scopes: request.scopes,
            predicate: request.predicate,
            select,
        }
    }
    pub fn request(&self) -> Request {
        Request {
            version: VERSION,
            operation: self.operation,
            scopes: self.scopes.clone(),
            predicate: self.predicate.clone(),
        }
    }
    pub fn from_json(raw: &str) -> Result<Self> {
        if raw.len() > 65536 {
            return Err(Error::InvalidQuery("query exceeds byte budget".into()));
        }
        let q: Self = serde_json::from_str(raw).map_err(|e| Error::InvalidQuery(e.to_string()))?;
        if q.version != 2 {
            return Err(Error::ProtocolMismatch(q.version));
        }
        q.request().validate()?;
        q.select.validate()?;
        let data = serde_json::from_str(raw).map_err(|e| Error::InvalidQuery(e.to_string()))?;
        if !VALIDATOR.is_valid(&data) {
            return Err(Error::InvalidQuery("invalid projected query".into()));
        }
        Ok(q)
    }
    pub fn to_json(&self) -> Result<String> {
        self.request().validate()?;
        let raw = serde_json::to_string(self).map_err(|e| Error::InvalidQuery(e.to_string()))?;
        Self::from_json(&raw)?;
        Ok(raw)
    }
}
