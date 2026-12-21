use crate::{
    ElementView, Error, Expr, Literal, Operation, Relation, Request, Result, Snapshot, Step,
    Strategy,
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CallbackReport {
    pub strategy: Strategy,
    pub calls: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StepReport {
    pub step: Step,
    pub strategy: Strategy,
    pub candidates: usize,
    pub matches: usize,
    pub callbacks: Vec<CallbackReport>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Report {
    pub version: u32,
    pub code: &'static str,
    pub backend: &'static str,
    pub snapshot_bytes: usize,
    pub steps: Vec<StepReport>,
    #[serde(rename = "elapsed_ms", serialize_with = "elapsed_ms")]
    pub elapsed: Duration,
}

fn elapsed_ms<S: serde::Serializer>(
    elapsed: &Duration,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_f64(elapsed.as_secs_f64() * 1000.0)
}

impl Report {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("serializable report")
    }
    pub fn failing_scope(&self) -> Option<usize> {
        self.steps.iter().find_map(|s| match s.step {
            Step::Scope(i) if s.matches != 1 => Some(i),
            _ => None,
        })
    }
}

#[derive(Debug)]
pub enum Outcome<'a> {
    One(&'a str),
    Many(Vec<&'a str>),
    Exists(bool),
    Count(usize),
    Explanation(Report),
}

struct Evaluation {
    remaining: usize,
    report: StepReport,
    // The expression is borrowed and immutable for the duration of this step.
    callbacks: HashMap<*const Expr, usize>,
    results: HashMap<(usize, usize), bool>,
}

impl Evaluation {
    fn new(step: Step, expr: &Expr, remaining: usize) -> Self {
        let mut eval = Self {
            remaining,
            report: StepReport {
                step,
                strategy: Strategy::Interpreter,
                candidates: 0,
                matches: 0,
                callbacks: vec![],
            },
            callbacks: HashMap::new(),
            results: HashMap::new(),
        };
        eval.register(expr);
        eval
    }

    // Register before scanning so a callback with zero surviving candidates
    // still appears in explain, in query order.
    fn register(&mut self, expr: &Expr) {
        match expr {
            Expr::Host(cb) => {
                self.callbacks.insert(expr, self.report.callbacks.len());
                self.report.callbacks.push(CallbackReport {
                    strategy: cb.strategy(),
                    calls: 0,
                });
            }
            Expr::And { args } | Expr::Or { args } => {
                for arg in args {
                    self.register(arg);
                }
            }
            Expr::Not { arg } => self.register(arg),
            Expr::Any { predicate, .. } | Expr::All { predicate, .. } => self.register(predicate),
            _ => {}
        }
    }

    fn test(&mut self, expr: &Expr, e: ElementView<'_>) -> Result<bool> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or(Error::EvaluationLimit)?;
        Ok(match expr {
            Expr::Enter { .. } => return Err(Error::UnsupportedCapability(self.report.step)),
            Expr::Eq {
                left,
                right: Literal::String(s),
            } => left.string(e) == Some(s.as_str()),
            Expr::Eq { left, right } => left.read(e) == *right,
            Expr::Contains { left, value } => left.string(e).is_some_and(|s| s.contains(value)),
            Expr::StartsWith { left, value } => {
                left.string(e).is_some_and(|s| s.starts_with(value))
            }
            Expr::HasClass { value } => e.has_class(value),
            Expr::Not { arg } => !self.test(arg, e)?,
            Expr::And { args } | Expr::Or { args } => {
                let all = matches!(expr, Expr::And { .. });
                for arg in args {
                    if self.test(arg, e)? != all {
                        return Ok(!all);
                    }
                }
                all
            }
            Expr::Any {
                relation,
                predicate,
            }
            | Expr::All {
                relation,
                predicate,
            } => {
                let all = matches!(expr, Expr::All { .. });
                let mut visit = |item| self.test(predicate, item);
                match relation {
                    Relation::Parent => quantify(e.parent(), all, visit)?,
                    Relation::Children => quantify(e.children(), all, visit)?,
                    Relation::Ancestors => quantify(e.ancestors(), all, visit)?,
                    Relation::Descendants => quantify(e.descendants(), all, visit)?,
                    Relation::Siblings => quantify(e.siblings(), all, visit)?,
                    Relation::PreviousSiblings => quantify(e.previous_siblings(), all, visit)?,
                    Relation::NextSiblings => quantify(e.next_siblings(), all, visit)?,
                    Relation::Row => quantify(e.row(), all, visit)?,
                    Relation::Cells => quantify(e.cells(), all, visit)?,
                    Relation::FirstAfter => {
                        // The first same-tag sibling can itself be an anchor.
                        for prev in e.previous_siblings() {
                            if visit(prev)? != all {
                                return Ok(!all);
                            }
                            if prev.tag() == e.tag() {
                                break;
                            }
                        }
                        all
                    }
                }
            }
            Expr::Host(cb) => {
                let slot = self.callbacks[&std::ptr::from_ref(expr)];
                if let Some(&result) = self.results.get(&(slot, e.i)) {
                    return Ok(result);
                }
                self.report.callbacks[slot].calls += 1;
                let result = cb.call(e, self.report.step)?;
                self.results.insert((slot, e.i), result);
                result
            }
        })
    }
}

fn quantify<T>(
    items: impl IntoIterator<Item = T>,
    all: bool,
    mut test: impl FnMut(T) -> Result<bool>,
) -> Result<bool> {
    for item in items {
        if test(item)? != all {
            return Ok(!all);
        }
    }
    Ok(all)
}

impl Snapshot {
    /// Execute a single attempt. Results borrow identities from this capture.
    pub fn execute(&self, root: Option<&str>, request: &Request) -> Result<Outcome<'_>> {
        self.execute_bounded(root, request, usize::MAX)
    }
    pub(crate) fn execute_bounded(
        &self,
        root: Option<&str>,
        request: &Request,
        budget: usize,
    ) -> Result<Outcome<'_>> {
        self.evaluate_views(root, request, budget, None)
    }

    /// Preserve the active scope for local output functions. Resolution runs
    /// exactly once and finishes before any projection callback is invoked.
    pub fn matched_views<'a>(
        &'a self,
        root: Option<&str>,
        request: &Request,
    ) -> Result<Vec<ElementView<'a>>> {
        if !matches!(request.operation, Operation::Find | Operation::FindAll) {
            return Err(Error::InvalidQuery("expected a lookup".into()));
        }
        let mut views = Vec::new();
        self.evaluate_views(root, request, usize::MAX, Some(&mut views))?;
        Ok(views)
    }
    fn evaluate_views<'a>(
        &'a self,
        root: Option<&str>,
        request: &Request,
        mut budget: usize,
        mut views: Option<&mut Vec<ElementView<'a>>>,
    ) -> Result<Outcome<'a>> {
        let started = Instant::now();
        request.validate()?;
        // A snapshot records one root, so there is nothing to enter.
        if let Some(i) = request
            .scopes
            .iter()
            .position(|e| matches!(e, Expr::Enter { .. }))
        {
            return Err(Error::UnsupportedCapability(Step::Scope(i)));
        }
        let mut scope = match root {
            Some(id) => self.get(id).ok_or(Error::StaleScope)?,
            None => self.root(),
        };
        let op = request.operation;
        let explain = op == Operation::Explain;
        let mut steps = Vec::new();
        let mut hits = Vec::new();
        let mut count = 0;
        for (i, expr) in request
            .scopes
            .iter()
            .chain([&request.predicate])
            .enumerate()
        {
            let terminal = i == request.scopes.len();
            let step = if terminal {
                Step::Terminal
            } else {
                Step::Scope(i)
            };
            let mut eval = Evaluation::new(step, expr, budget);
            let mut owner = None;
            for candidate in scope.candidates(i == 0) {
                eval.report.candidates += 1;
                if !eval.test(expr, candidate)? {
                    continue;
                }
                eval.report.matches += 1;
                if !explain && (!terminal || op == Operation::Find) && eval.report.matches > 1 {
                    return Err(Error::AmbiguousMatch(step));
                }
                if !terminal {
                    owner = Some(candidate);
                } else {
                    if let Some(v) = &mut views {
                        v.push(candidate);
                    }
                    count += 1;
                    match op {
                        Operation::Find | Operation::FindAll => hits.push(candidate.identity()),
                        Operation::Exists => return Ok(Outcome::Exists(true)),
                        _ => {}
                    }
                }
            }
            let found = eval.report.matches;
            budget = eval.remaining;
            steps.push(eval.report);
            if terminal {
                break;
            }
            if found != 1 {
                if op == Operation::Find {
                    return Err(Error::NoMatch(step));
                }
                break;
            }
            scope = owner.expect("exactly one owner").scoped();
        }
        Ok(match op {
            Operation::Find => Outcome::One(
                hits.first()
                    .copied()
                    .ok_or(Error::NoMatch(Step::Terminal))?,
            ),
            Operation::FindAll => Outcome::Many(hits),
            Operation::Exists => Outcome::Exists(false),
            Operation::Count => Outcome::Count(count),
            Operation::Explain => Outcome::Explanation(Report {
                version: crate::VERSION,
                code: match steps.last().map(|s| (s.step, s.matches)) {
                    Some((_, 0)) => "NoMatch",
                    Some((_, 1)) => "Matched",
                    Some((Step::Scope(_), _)) => "AmbiguousMatch",
                    _ => "MultipleMatches",
                },
                backend: "snapshot",
                snapshot_bytes: self.bytes,
                steps,
                elapsed: started.elapsed(),
            }),
        })
    }
}
