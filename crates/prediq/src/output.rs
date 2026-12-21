use crate::{ElementView, Operation, Predicate, ProjectedRequest, Query, Request, Select, VERSION};
use serde_json::Value;

type ViewFn = Box<dyn Fn(ElementView<'_>) -> Value>;
pub struct Selected {
    query: Query,
    output: Option<Select>,
    local: Option<ViewFn>,
    transforms: Vec<Box<dyn Fn(Value) -> Value>>,
}
impl Query {
    pub fn select(self, output: impl Into<Select>) -> Selected {
        Selected {
            query: self,
            output: Some(output.into()),
            local: None,
            transforms: vec![],
        }
    }
    pub fn select_callback(self, f: impl Fn(ElementView<'_>) -> Value + 'static) -> Selected {
        Selected {
            query: self,
            output: None,
            local: Some(Box::new(f)),
            transforms: vec![],
        }
    }
}
use crate::{Outcome, Page};
use std::panic::{AssertUnwindSafe, catch_unwind};

#[derive(Debug, thiserror::Error)]
pub enum SelectError {
    #[error(transparent)]
    Query(#[from] crate::Error),
    #[error("projection failed on candidate {0}")]
    ProjectionError(usize),
}
impl SelectError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Query(e) => e.code(),
            Self::ProjectionError(_) => "ProjectionError",
        }
    }
    pub fn diagnostic(&self) -> Value {
        match self {
            Self::Query(e) => e.diagnostic(),
            Self::ProjectionError(i) => {
                serde_json::json!({"version":2,"code":self.code(),"candidate":i,"step":crate::Step::Terminal})
            }
        }
    }
}

pub fn project_value(i: usize, f: impl FnOnce() -> Value) -> Result<Value, SelectError> {
    let value = catch_unwind(AssertUnwindSafe(f)).map_err(|_| SelectError::ProjectionError(i))?;
    fn scalar(v: &Value) -> bool {
        match v {
            Value::String(_) | Value::Null | Value::Bool(_) => true,
            Value::Number(n) => n.as_i64().is_some_and(|x| x.unsigned_abs() < (1 << 53)),
            _ => false,
        }
    }
    if scalar(&value)
        || value
            .as_object()
            .is_some_and(|o| !o.is_empty() && o.values().all(scalar))
    {
        Ok(value)
    } else {
        Err(SelectError::ProjectionError(i))
    }
}

pub trait SnapshotLookup<'a> {
    type Item;
    type Failure;
    fn resolve(
        self,
        page: &Page<'a>,
        operation: Operation,
    ) -> Result<Vec<Self::Item>, Self::Failure>;
}
impl<'a, P: Predicate> SnapshotLookup<'a> for P {
    type Item = &'a str;
    type Failure = crate::Error;
    fn resolve(self, page: &Page<'a>, operation: Operation) -> crate::Result<Vec<Self::Item>> {
        match page.run(operation, self)? {
            Outcome::One(id) => Ok(vec![id]),
            Outcome::Many(ids) => Ok(ids),
            _ => Err(crate::Error::InvalidQuery("expected a lookup".into())),
        }
    }
}
impl<'a> SnapshotLookup<'a> for Selected {
    type Item = Value;
    type Failure = SelectError;
    fn resolve(self, page: &Page<'a>, operation: Operation) -> Result<Vec<Value>, SelectError> {
        if let Some(output) = &self.output {
            output.validate()?;
        }
        let request = page.request(operation, &self.query);
        page.snapshot
            .matched_views(page.root, &request)?
            .into_iter()
            .enumerate()
            .map(|(i, e)| project_value(i, || self.on_view(e)))
            .collect()
    }
}
impl Selected {
    pub fn host_stages(&self) -> usize {
        self.transforms.len() + usize::from(self.local.is_some())
    }
    pub fn query(&self) -> &Query {
        &self.query
    }
    pub fn output(&self) -> Option<&Select> {
        self.output.as_ref()
    }
    pub fn then(mut self, f: impl Fn(Value) -> Value + 'static) -> Self {
        self.transforms.push(Box::new(f));
        self
    }
    pub fn to_json(&self, operation: Operation) -> crate::Result<String> {
        if self.local.is_some() || !self.transforms.is_empty() {
            return Err(crate::Error::InvalidQuery(
                "local transform cannot be serialized".into(),
            ));
        }
        ProjectedRequest::new(
            Request {
                version: VERSION,
                operation,
                scopes: vec![],
                predicate: (&self.query).into_predicate(),
            },
            self.output.clone().unwrap(),
        )
        .to_json()
    }
    pub fn transform(&self, mut v: Value) -> Value {
        for f in &self.transforms {
            v = f(v);
        }
        v
    }
    pub fn on_view(&self, e: ElementView<'_>) -> Value {
        self.transform(match &self.output {
            Some(s) => s.extract(e),
            None => self.local.as_ref().unwrap()(e),
        })
    }
}
