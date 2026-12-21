//! Portable queries and immutable snapshot evaluation.
#![forbid(unsafe_code)]
mod action;
pub use action::*;
mod callback;
mod evaluate;
mod protocol;
mod replay;
mod select;
pub mod semantic;
mod snapshot;
pub use select::*;

pub use callback::*;
pub use evaluate::*;
pub use protocol::*;
pub use snapshot::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", content = "index", rename_all = "snake_case")]
pub enum Step {
    Scope(usize),
    Terminal,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("snapshot exceeds configured budget")]
    SnapshotLimit,
    #[error("invalid snapshot: {0}")]
    InvalidSnapshot(String),
    #[error("unsupported protocol version {0}")]
    ProtocolMismatch(u32),
    #[error("invalid query: {0}")]
    InvalidQuery(String),
    #[error("unknown root identity")]
    StaleScope,
    #[error("no match at {0:?}")]
    NoMatch(Step),
    #[error("ambiguous match at {0:?}")]
    AmbiguousMatch(Step),
    /// The matched element has no open shadow root, or is not a frame with a document.
    #[error("no open shadow root or frame document at {0:?}")]
    BoundaryNotFound(Step),
    #[error("unsupported capability at {0:?}")]
    UnsupportedCapability(Step),
    #[error("predicate failed at {step:?} on {candidate}: {cause}")]
    PredicateError {
        step: Step,
        candidate: String,
        cause: String,
    },
    #[error("snapshot file operation failed: {0}")]
    SnapshotIo(String),
    #[error("recorded answer belongs to a different snapshot")]
    SnapshotMismatch,
    #[error("invalid recorded answer")]
    InvalidAnswer,
    #[error("offline evaluation exceeded its work budget")]
    EvaluationLimit,
}

pub type Result<T> = std::result::Result<T, Error>;
