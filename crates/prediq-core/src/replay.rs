//! Data-only replay. A saved answer binds the expected outcome to one canonical capture.
//! A projected query-v2 request also records its values, so an answer checks both
//! which elements were found and what was read from them.
use crate::{
    Error, Operation, Outcome, ProjectedRequest, Request, Result, Select, Snapshot, VERSION,
};
use serde_json::{Value, json};

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::SnapshotLimit => "SnapshotLimit",
            Self::InvalidSnapshot(_) => "InvalidSnapshot",
            Self::SnapshotIo(_) => "SnapshotIo",
            Self::SnapshotMismatch => "SnapshotMismatch",
            Self::InvalidAnswer => "InvalidAnswer",
            Self::EvaluationLimit => "EvaluationLimit",
            Self::InvalidQuery(_) => "InvalidQuery",
            Self::ProtocolMismatch(_) => "ProtocolMismatch",
            Self::StaleScope => "StaleScope",
            Self::NoMatch(_) => "NoMatch",
            Self::AmbiguousMatch(_) => "AmbiguousMatch",
            Self::BoundaryNotFound(_) => "BoundaryNotFound",
            Self::UnsupportedCapability(_) => "UnsupportedCapability",
            Self::PredicateError { .. } => "PredicateError",
        }
    }
    pub fn diagnostic(&self) -> Value {
        let mut result = json!({"version":VERSION,"code":self.code()});
        match self {
            Self::NoMatch(step)
            | Self::AmbiguousMatch(step)
            | Self::BoundaryNotFound(step)
            | Self::UnsupportedCapability(step) => result["step"] = json!(step),
            Self::PredicateError {
                step, candidate, ..
            } => {
                result["step"] = json!(step);
                result["candidate"] = json!(candidate);
            }
            Self::ProtocolMismatch(v) => result["received_version"] = json!(v),
            _ => {}
        }
        result
    }
    pub fn to_json(&self) -> String {
        self.diagnostic().to_string()
    }
}

impl serde::Serialize for Error {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.diagnostic().serialize(serializer)
    }
}

impl Snapshot {
    /// Evaluate a validated, portable proposal without opening a browser.
    pub fn replay(&self, query: &str) -> Result<Value> {
        let version = serde_json::from_str::<Value>(query)
            .ok()
            .and_then(|v| v["version"].as_u64());
        let (request, select) = if version == Some(2) {
            let projected = ProjectedRequest::from_json(query)?;
            (projected.request(), Some(projected.select))
        } else {
            (Request::from_json(query)?, None)
        };
        let outcome = match (self.execute_bounded(None, &request, 10_000_000), &select) {
            (Ok(Outcome::One(_) | Outcome::Many(_)), Some(select)) => {
                self.projected(&request, select)?
            }
            (result, _) => Self::outcome(result)?,
        };
        Ok(
            json!({"version":VERSION,"snapshot_id":self.fingerprint(),"operation":request.operation,"outcome":outcome}),
        )
    }

    /// Identities and values of a resolved projection, in result order.
    fn projected(&self, request: &Request, select: &Select) -> Result<Value> {
        let views = self.matched_views(None, request)?;
        let ids: Vec<_> = views.iter().map(|e| e.identity()).collect();
        let values: Vec<_> = views.iter().map(|e| select.extract(*e)).collect();
        Ok(json!({"code":"Projected","ids":ids,"values":values}))
    }

    fn outcome(result: Result<Outcome<'_>>) -> Result<Value> {
        Ok(match result {
            Ok(Outcome::One(id)) => json!({"code":"Matched","ids":[id]}),
            Ok(Outcome::Many(ids)) => json!({"code":"Collection","ids":ids}),
            Ok(Outcome::Count(count)) => json!({"code":"Count","count":count}),
            Ok(Outcome::Exists(exists)) => json!({"code":"Exists","exists":exists}),
            Ok(Outcome::Explanation(report)) => json!(report),
            Err(e @ (Error::NoMatch(_) | Error::AmbiguousMatch(_))) => e.diagnostic(),
            Err(e) => return Err(e),
        })
    }

    /// A proposal cannot change the saved operation, answer or snapshot.
    pub fn check_answer(&self, query: &str, expected: &Value) -> Result<bool> {
        if expected["version"] != VERSION
            || !expected["snapshot_id"].is_string()
            || !expected["outcome"].is_object()
            || !expected["operation"].is_string()
        {
            return Err(Error::InvalidAnswer);
        }
        if expected["snapshot_id"] != self.fingerprint() {
            return Err(Error::SnapshotMismatch);
        }
        if !matches!(
            serde_json::from_value::<Operation>(expected["operation"].clone()),
            Ok(Operation::Find | Operation::FindAll)
        ) {
            return Err(Error::InvalidAnswer);
        }
        let actual = self.replay(query)?;
        // JSON object equality ignores insertion order, which is correct for
        // the envelope. Projected records additionally require ordered keys.
        if actual != *expected {
            return Ok(false);
        }
        if let (Some(rows), Some(saved_rows)) = (
            actual["outcome"]["values"].as_array(),
            expected["outcome"]["values"].as_array(),
        ) {
            for (row, saved) in rows.iter().zip(saved_rows) {
                if let (Some(a), Some(b)) = (row.as_object(), saved.as_object())
                    && !a.keys().eq(b.keys())
                {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}
