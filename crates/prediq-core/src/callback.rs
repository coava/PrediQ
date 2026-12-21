use crate::{ElementView, Error, Field, Literal, Result, Step};
use std::{
    cell::{Cell, OnceCell},
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    Interpreter,
    Projection,
    CandidateView,
    FullSnapshot,
}

/// Checked, read-only data for one callback. A declared missing value is Null.
/// Track violations even when the callback ignores an unsuccessful lookup.
pub struct Projection {
    values: BTreeMap<String, Literal>,
    undeclared: OnceCell<String>,
}

impl Projection {
    pub fn len(&self) -> usize {
        self.values.len()
    }
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
    pub fn get(&self, key: &str) -> Option<&Literal> {
        let value = self.values.get(key);
        if value.is_none() {
            self.undeclared.get_or_init(|| key.to_owned());
        }
        value
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

impl std::ops::Index<&str> for Projection {
    type Output = Literal;
    fn index(&self, key: &str) -> &Literal {
        // The recorded violation takes precedence over any callback result.
        self.get(key).unwrap_or(&Literal::Null)
    }
}
type ViewFn = dyn Fn(&ElementView<'_>) -> bool;

#[derive(Clone)]
pub enum Callback {
    Pure(Rc<ViewFn>),
    Filter(Rc<ViewFn>),
    Reads(Vec<Field>, Rc<dyn Fn(&Projection) -> bool>),
}

impl Field {
    pub fn key(&self) -> &str {
        match self {
            Self::Tag {} => "tag",
            Self::Text {} => "text",
            Self::Name {} => "name",
            Self::Enabled {} => "enabled",
            Self::Visible {} => "visible",
            Self::Value {} => "value",
            Self::ChildIndex {} => "child_index",
            Self::TypeIndex {} => "type_index",
            Self::Attr { name } => name,
        }
    }
    pub(crate) fn string<'a>(&self, e: ElementView<'a>) -> Option<&'a str> {
        match self {
            Self::Tag {} => e.tag(),
            Self::Text {} => e.text(),
            Self::Name {} => e.attr("aria-label").or_else(|| e.text()),
            Self::Value {} => e.value(),
            Self::Attr { name } => e.attr(name),
            _ => None,
        }
    }
    pub(crate) fn read(&self, e: ElementView<'_>) -> Literal {
        match self {
            Self::Visible {} => Literal::Boolean(e.is_visible()),
            Self::Enabled {} => Literal::Boolean(e.is_enabled()),
            Self::ChildIndex {} | Self::TypeIndex {} => e
                .position(matches!(self, Self::TypeIndex {}))
                .map_or(Literal::Null, |n| Literal::Integer(n as i64)),
            _ => self
                .string(e)
                .map_or(Literal::Null, |s| Literal::String(s.into())),
        }
    }
}

pub fn validate_reads(fields: &[Field]) -> Result<()> {
    if fields.is_empty() {
        return Err(Error::InvalidQuery(
            "reads() requires at least one field".into(),
        ));
    }
    let mut keys = std::collections::HashSet::new();
    for field in fields {
        let name = field.key();
        if name.is_empty()
            || name.chars().any(|c| {
                c.is_whitespace()
                    || c.is_control()
                    || c.is_ascii_uppercase()
                    || matches!(c, '"' | '\'' | '>' | '<' | '/' | '=')
            })
        {
            return Err(Error::InvalidQuery(format!(
                "invalid reads attribute {name:?}, use a lowercase HTML attribute name"
            )));
        }
        if !keys.insert(name) {
            return Err(Error::InvalidQuery(format!("duplicate reads key {name:?}")));
        }
    }
    Ok(())
}

impl Callback {
    pub(crate) fn validate(&self) -> Result<()> {
        if let Self::Reads(fields, _) = self {
            return validate_reads(fields);
        }
        Ok(())
    }
    pub fn strategy(&self) -> Strategy {
        match self {
            Self::Pure(_) => Strategy::FullSnapshot,
            Self::Filter(_) => Strategy::CandidateView,
            Self::Reads(..) => Strategy::Projection,
        }
    }
    pub fn call_projected(
        &self,
        values: Vec<Literal>,
        candidate: &str,
        step: Step,
    ) -> Result<bool> {
        let Self::Reads(fields, f) = self else {
            return Err(Error::InvalidQuery("expected reads callback".into()));
        };
        if fields.len() != values.len() {
            return Err(Error::InvalidQuery("incomplete reads projection".into()));
        }
        let projection = Projection {
            values: fields
                .iter()
                .map(|field| field.key().into())
                .zip(values)
                .collect(),
            undeclared: OnceCell::new(),
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| f(&projection)));
        if let Some(name) = projection.undeclared.get() {
            return Err(Error::PredicateError {
                step,
                candidate: candidate.into(),
                cause: format!("undeclared field {name:?}; include it in reads() or omit reads()"),
            });
        }
        callback_result(outcome, candidate, step)
    }
    pub fn call(&self, e: ElementView<'_>, step: Step) -> Result<bool> {
        if let Self::Reads(fields, _) = self {
            return self.call_projected(
                fields.iter().map(|field| field.read(e)).collect(),
                e.identity(),
                step,
            );
        }
        let denied = Cell::new(false);
        let outcome = catch_unwind(AssertUnwindSafe(|| match self {
            Self::Pure(f) => f(&e),
            Self::Filter(f) => f(&e.restrict(&denied)),
            Self::Reads(..) => unreachable!(),
        }));
        if denied.get() {
            return Err(Error::PredicateError {
                step,
                candidate: e.identity().into(),
                cause: "outside candidate view".into(),
            });
        }
        callback_result(outcome, e.identity(), step)
    }
}

fn callback_result(
    outcome: std::thread::Result<bool>,
    candidate: &str,
    step: Step,
) -> Result<bool> {
    outcome.map_err(|err| Error::PredicateError {
        step,
        candidate: candidate.into(),
        cause: err
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "callback panicked".into()),
    })
}
