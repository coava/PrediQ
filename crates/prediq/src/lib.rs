//! PrediQ's Rust query builders and in-memory backend.
#![forbid(unsafe_code)]
pub mod codegen;
pub use prediq_core::semantic;
mod output;
mod query;
pub use output::*;

pub use prediq_core::{
    ACTION_SCHEMA, Action, Boundary, Callback, ElementView, Error, Expr, Field, InvalidAction,
    Limits, Literal, Operation, Outcome, Projection, Relation, Report, Request, Result, SCHEMA,
    SNAPSHOT_SCHEMA, SNAPSHOT_VERSION, Snapshot, Step, Strategy, VERSION, validate_reads,
};
pub use prediq_core::{OutputField, ProjectedRequest, SELECT_SCHEMA, Select};
pub use query::*;

/// A deferred search over a single, immutable snapshot.
#[derive(Clone)]
pub struct Page<'a> {
    snapshot: &'a Snapshot,
    root: Option<&'a str>,
    scopes: Vec<Expr>,
}

impl<'a> Page<'a> {
    pub fn new(snapshot: &'a Snapshot) -> Self {
        Self {
            snapshot,
            root: None,
            scopes: Vec::new(),
        }
    }

    pub fn at(snapshot: &'a Snapshot, id: &'a str) -> Self {
        Self {
            root: Some(id),
            ..Self::new(snapshot)
        }
    }

    pub fn within(&self, predicate: impl Predicate) -> Self {
        let mut page = self.clone();
        page.scopes.push(predicate.into_predicate());
        page
    }

    /// Enter the open shadow root of the last scope. Snapshots record one root,
    /// so evaluating such a query offline reports `UnsupportedCapability`.
    pub fn shadow(&self) -> Self {
        self.enter(Boundary::Shadow)
    }
    /// Enter the document of the last scope's frame, with the same offline limit.
    pub fn frame(&self) -> Self {
        self.enter(Boundary::Frame)
    }
    fn enter(&self, boundary: Boundary) -> Self {
        let mut page = self.clone();
        page.scopes.push(Expr::Enter { boundary });
        page
    }

    pub fn request(&self, operation: Operation, predicate: impl Predicate) -> Request {
        Request {
            version: VERSION,
            operation,
            scopes: self.scopes.clone(),
            predicate: predicate.into_predicate(),
        }
    }

    fn run(&self, op: Operation, predicate: impl Predicate) -> Result<Outcome<'a>> {
        self.snapshot
            .execute(self.root, &self.request(op, predicate))
    }

    pub fn find<Q: SnapshotLookup<'a>>(
        &self,
        query: Q,
    ) -> std::result::Result<Q::Item, Q::Failure> {
        Ok(query
            .resolve(self, Operation::Find)?
            .pop()
            .expect("unique result"))
    }
    pub fn find_all<Q: SnapshotLookup<'a>>(
        &self,
        query: Q,
    ) -> std::result::Result<Vec<Q::Item>, Q::Failure> {
        query.resolve(self, Operation::FindAll)
    }
    pub fn exists(&self, predicate: impl Predicate) -> Result<bool> {
        let Outcome::Exists(found) = self.run(Operation::Exists, predicate)? else {
            unreachable!()
        };
        Ok(found)
    }
    pub fn count(&self, predicate: impl Predicate) -> Result<usize> {
        let Outcome::Count(count) = self.run(Operation::Count, predicate)? else {
            unreachable!()
        };
        Ok(count)
    }
    pub fn explain(&self, predicate: impl Predicate) -> Result<Report> {
        let Outcome::Explanation(report) = self.run(Operation::Explain, predicate)? else {
            unreachable!()
        };
        Ok(report)
    }
}
