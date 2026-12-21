//! Synchronous CDP and WebDriver adapters for PrediQ.
#![forbid(unsafe_code)]
pub mod cdp;
mod output;
mod session;
pub use output::Lookup;
use prediq::{
    Boundary, Callback, Expr, Limits, Literal, Operation, Outcome, Predicate, Request, Snapshot,
    Step, VERSION,
};
use serde_json::{Value, json};
pub use session::Session as FirefoxSession;
use std::cell::{Cell, RefCell};
enum Session {
    Chrome(Box<RefCell<cdp::Cdp>>),
    Firefox(session::Session),
}
use std::{
    path::Path,
    rc::Rc,
    thread::sleep,
    time::{Duration, Instant},
};

const SCRIPT: &str = include_str!("../../../browser-runtime/evaluate.js");
const ELEMENT: &str = "element-6066-11e4-a52e-4f735466cecf";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Semantic(#[from] prediq::semantic::Failure),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Http(#[from] ureq::Error),
    #[error(transparent)]
    Query(#[from] prediq::Error),
    #[error("WebDriver: {0}")]
    Driver(String),
    #[error("CDP: {0}")]
    Cdp(String),
    #[error(transparent)]
    InvalidAction(#[from] prediq::InvalidAction),
    #[error("action may have been dispatched, acknowledgement unavailable")]
    ActionOutcomeUnknown,
    #[error("action requires a uniquely resolved target")]
    UniqueTargetRequired,
    #[error("unsupported provider capability")]
    UnsupportedCapability,
    #[error("target disabled")]
    Disabled,
    #[error("target not editable")]
    NotEditable,
    #[error("target not visible")]
    NotVisible,
    #[error("invalid browser response")]
    Protocol,
    #[error("DOM changed during local evaluation")]
    StaleSnapshot,
    #[error("projection failed on candidate {0}")]
    ProjectionError(usize),
    #[error("lookup timed out")]
    Timeout,
}
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Query(e) => e.code(),
            Self::Semantic(e) => e.code,
            Self::Io(_) => "IoError",
            Self::Http(_) => "TransportError",
            Self::Driver(_) => "WebDriverError",
            Self::Cdp(reason) => match reason.as_str() {
                "Disabled" => "Disabled",
                "ClickIntercepted" => "ClickIntercepted",
                "NotVisible" => "NotVisible",
                "NotEditable" => "NotEditable",
                "ClearFailed" => "ClearFailed",
                _ => "CdpError",
            },
            Self::InvalidAction(_) => "InvalidAction",
            Self::ActionOutcomeUnknown => "ActionOutcomeUnknown",
            Self::UniqueTargetRequired => "UniqueTargetRequired",
            Self::UnsupportedCapability => "UnsupportedCapability",
            Self::Disabled => "Disabled",
            Self::NotEditable => "NotEditable",
            Self::NotVisible => "NotVisible",
            Self::Protocol => "ProtocolError",
            Self::StaleSnapshot => "StaleSnapshot",
            Self::Timeout => "Timeout",
            Self::ProjectionError(_) => "ProjectionError",
        }
    }
    pub fn diagnostic(&self) -> Value {
        if let Self::Semantic(e) = self {
            return json!({"version":1,"code":e.code,"step":e.step});
        }
        if let Self::Query(e) = self {
            e.diagnostic()
        } else if let Self::ProjectionError(i) = self {
            json!({"version":2,"code":self.code(),"candidate":i,"step":Step::Terminal})
        } else {
            json!({"version":VERSION,"code":self.code()})
        }
    }
    pub fn to_json(&self) -> String {
        self.diagnostic().to_string()
    }
}

/// Existing locator used only to establish an authoring example.
#[derive(Clone, Debug)]
pub enum Source {
    XPath(String),
    Css(String),
}

#[derive(Clone)]
pub struct Browser {
    session: Rc<Session>,
    scopes: Vec<Expr>,
    last_capture: Cell<Option<prediq::Strategy>>,
}
impl Browser {
    pub fn request(&self, operation: Operation, p: impl Predicate) -> Request {
        Request {
            version: VERSION,
            operation,
            scopes: self.scopes.clone(),
            predicate: p.into_predicate(),
        }
    }
    /// Capture the current document, keeping transient browser references out of the artifact.
    pub fn capture(&self) -> Result<Snapshot> {
        let response = self.evaluate(cdp::CAPTURE)?;
        Ok(Snapshot::from_json(
            response["json"].as_str().ok_or(Error::Protocol)?,
            Limits::default(),
        )?)
    }
    /// Capture the document and resolve the source in one isolated JavaScript turn.
    /// Identities are document-order decimal snapshot indices, never live handles.
    pub fn capture_with_source(&self, source: &Source) -> Result<(Snapshot, Vec<String>)> {
        let Session::Chrome(session) = self.session.as_ref() else {
            return Err(Error::UnsupportedCapability);
        };
        let response = session.borrow_mut().capture_with_source(source)?;
        if response["error"] == "SnapshotLimit" {
            return Err(prediq::Error::SnapshotLimit.into());
        }
        if let Some(reason) = response["error"].as_str() {
            return Err(Error::Cdp(reason.into()));
        }
        let snapshot = Snapshot::from_json(
            response["json"].as_str().ok_or(Error::Protocol)?,
            Limits::default(),
        )?;
        let ids = serde_json::from_value(response["ids"].clone()).map_err(|_| Error::Protocol)?;
        Ok((snapshot, ids))
    }

    pub fn explain(&self, p: impl Predicate) -> Result<Value> {
        let started = Instant::now();
        let request = self.request(Operation::Explain, p);
        request.validate()?;
        let mut result = if let Some((callback, mut typed)) = Self::projection(&request) {
            typed.operation = Operation::Explain;
            let mut report = self.evaluate(&Self::hybrid_wire(callback, typed)?)?;
            if let Some(batch) = report
                .as_object_mut()
                .ok_or(Error::Protocol)?
                .shift_remove("json")
            {
                let host = Instant::now();
                let hits = Self::filter_batch(
                    callback,
                    batch.as_str().ok_or(Error::Protocol)?,
                    false,
                    None,
                )?;
                let step = report["steps"]
                    .as_array_mut()
                    .and_then(|s| s.last_mut())
                    .ok_or(Error::Protocol)?;
                let strategy = callback.strategy();
                step["callbacks"] = json!([{"strategy":strategy,"calls":step["matches"]}]);
                step["strategy"] = json!(strategy);
                step["matches"] = json!(hits.len());
                report["host_ms"] = json!(host.elapsed().as_secs_f64() * 1000.);
                report["code"] = json!(match hits.len() {
                    0 => "NoMatch",
                    1 => "Matched",
                    _ => "MultipleMatches",
                });
            }
            report
        } else if request
            .scopes
            .iter()
            .chain([&request.predicate])
            .any(Expr::has_callback)
        {
            let (capture, rest, offset) = Self::local(&request)?;
            // The browser resolves the entered prefix, so it also explains it.
            let mut prefix = vec![];
            let mut requests = self.lookup_requests();
            if offset > 0 {
                let scopes = &request.scopes[..offset];
                let mut report = self.evaluate(
                    &json!({"version":VERSION,"operation":"explain","scopes":scopes,
                        "predicate":{"op":"and","args":[]}})
                    .to_string(),
                )?;
                let steps = report["steps"].as_array_mut().ok_or(Error::Protocol)?;
                if steps.last().is_none_or(|s| s["step"]["kind"] != "terminal") {
                    return Ok(report);
                }
                steps.pop();
                prefix.append(steps);
                requests += report["browser_requests"].as_u64().unwrap_or_default();
            }
            let snapshot = Snapshot::from_json(
                self.evaluate(&capture)?["json"]
                    .as_str()
                    .ok_or(Error::Protocol)?,
                Limits::default(),
            )?;
            let result = snapshot.execute(None, &rest);
            let Outcome::Explanation(report) = result.map_err(|e| Self::at_step(e, offset))? else {
                return Err(Error::Protocol);
            };
            let mut report = json!(report);
            for step in report["steps"].as_array_mut().into_iter().flatten() {
                if let Some(i) = step["step"]["index"].as_u64() {
                    step["step"]["index"] = json!(i as usize + offset);
                }
            }
            if let Some(steps) = report["steps"].as_array_mut() {
                steps.splice(0..0, prefix);
            }
            report["backend"] = json!("dom");
            report["capture"] = json!("full_snapshot");
            report["fallback_reason"] = json!("RequiresLocalEvaluation");
            report["browser_requests"] = json!(requests);
            report["host_ms"] = report["elapsed_ms"].take();
            report
        } else {
            self.evaluate(&request.to_json()?)?
        };
        result["elapsed_ms"] = json!(started.elapsed().as_secs_f64() * 1000.);
        Ok(result)
    }
    // One lookup for each document on the way to the last scope.
    fn lookup_requests(&self) -> u64 {
        let frame =
            |s: &&Expr| matches!(s, Expr::Enter { boundary } if *boundary == Boundary::Frame);
        1 + self.scopes.iter().filter(frame).count() as u64
    }
    /// Data transferred for the last lookup on this scope. None means a typed lookup.
    pub fn last_capture(&self) -> Option<prediq::Strategy> {
        self.last_capture.get()
    }
    pub fn chrome(headless: bool) -> Result<Self> {
        Ok(Self {
            session: Rc::new(Session::Chrome(Box::new(RefCell::new(cdp::Cdp::launch(
                headless,
            )?)))),
            scopes: vec![],
            last_capture: Cell::new(None),
        })
    }
    pub fn firefox(driver: impl AsRef<Path>, headless: bool) -> Result<Self> {
        Ok(Self {
            session: Rc::new(Session::Firefox(session::Session::firefox(
                driver.as_ref(),
                headless,
            )?)),
            scopes: vec![],
            last_capture: Cell::new(None),
        })
    }
    pub fn navigate(&self, url: &str) -> Result<()> {
        match self.session.as_ref() {
            Session::Chrome(c) => c.borrow_mut().navigate(url),
            Session::Firefox(f) => f.post("/url", json!({"url":url})).map(|_| ()),
        }
    }
    pub fn title(&self) -> Result<String> {
        match self.session.as_ref() {
            Session::Chrome(c) => c.borrow_mut().title(),
            Session::Firefox(f) => f.read_string("/title"),
        }
    }
    pub fn within(&self, p: impl Predicate) -> Self {
        let mut page = self.clone();
        page.last_capture.set(None);
        page.scopes.push(p.into_predicate());
        page
    }
    /// Enter the open shadow root of the element matched by the last `within`.
    pub fn shadow(&self) -> Self {
        self.enter(Boundary::Shadow)
    }
    /// Enter the document of the `iframe` or `frame` matched by the last `within`.
    /// Chrome and Edge only. Firefox reports `UnsupportedCapability`.
    pub fn frame(&self) -> Self {
        self.enter(Boundary::Frame)
    }
    fn enter(&self, boundary: Boundary) -> Self {
        let mut page = self.clone();
        page.last_capture.set(None);
        page.scopes.push(Expr::Enter { boundary });
        page
    }
    // Local callbacks see one root. Enter the last boundary in the browser and
    // return the capture request, the remaining lookup and its first step.
    fn local(request: &Request) -> Result<(String, Request, usize)> {
        let entered = request.entered();
        if entered == 0 {
            return Ok((cdp::CAPTURE.into(), request.clone(), 0));
        }
        let mut rest = request.clone();
        let scopes: Vec<_> = rest.scopes.drain(..entered).collect();
        if let Some(i) = scopes.iter().position(Expr::has_callback) {
            return Err(prediq::Error::UnsupportedCapability(Step::Scope(i)).into());
        }
        let capture = json!({"version":VERSION,"operation":"capture","scopes":scopes});
        Ok((capture.to_string(), rest, entered))
    }
    fn at_step(error: prediq::Error, offset: usize) -> prediq::Error {
        use prediq::Error::*;
        let shift = |step| match step {
            Step::Scope(i) => Step::Scope(i + offset),
            Step::Terminal => Step::Terminal,
        };
        match error {
            NoMatch(step) => NoMatch(shift(step)),
            AmbiguousMatch(step) => AmbiguousMatch(shift(step)),
            PredicateError {
                step,
                candidate,
                cause,
            } => PredicateError {
                step: shift(step),
                candidate,
                cause,
            },
            other => other,
        }
    }
    fn evaluate(&self, data: &str) -> Result<Value> {
        let result = match self.session.as_ref() {
            Session::Chrome(c) => c.borrow_mut().query(data)?,
            Session::Firefox(f) => f.post(
                "/execute/sync",
                json!({"script":SCRIPT,"args":[cdp::prepare(data)?]}),
            )?,
        };
        let step = match result["step"].as_u64() {
            Some(i) if (i as usize) < self.scopes.len() => Step::Scope(i as usize),
            _ => Step::Terminal,
        };
        match result["error"].as_str() {
            Some("NoMatch") => Err(prediq::Error::NoMatch(step).into()),
            Some("AmbiguousMatch") => Err(prediq::Error::AmbiguousMatch(step).into()),
            Some("BoundaryNotFound") => Err(prediq::Error::BoundaryNotFound(step).into()),
            Some("UnsupportedCapability") => Err(prediq::Error::UnsupportedCapability(step).into()),
            Some("StaleSnapshot") => Err(Error::StaleSnapshot),
            Some("SnapshotLimit") => Err(prediq::Error::SnapshotLimit.into()),
            Some(_) => Err(Error::Protocol),
            None => Ok(result),
        }
    }
    // Project a single terminal filter only when everything preceding it is portable.
    // Nested callbacks still use the checked projection over the snapshot interpreter.
    fn projection(request: &Request) -> Option<(&Callback, Request)> {
        let (typed, callback) = match &request.predicate {
            Expr::Host(cb) => (&[][..], cb),
            Expr::And { args } => {
                let (Expr::Host(cb), typed) = args.split_last()? else {
                    return None;
                };
                (typed, cb)
            }
            _ => return None,
        };
        if !matches!(callback, Callback::Reads(..) | Callback::Filter(..))
            || request.scopes.iter().chain(typed).any(Expr::has_callback)
        {
            return None;
        }
        Some((
            callback,
            Request {
                version: VERSION,
                operation: Operation::FindAll,
                scopes: request.scopes.clone(),
                predicate: Expr::And {
                    args: typed.to_vec(),
                },
            },
        ))
    }
    fn hybrid_wire(callback: &Callback, typed: Request) -> Result<String> {
        let mut wire = json!(typed);
        match callback {
            Callback::Filter(_) => wire["views"] = json!(true),
            Callback::Reads(fields, _) => wire["reads"] = json!(fields),
            _ => return Err(Error::Protocol),
        }
        Ok(wire.to_string())
    }

    // The same local evaluation is used by lookup and explain. Only lookup
    // materializes handles and needs to revalidate them after host work.
    fn filter_batch(
        callback: &Callback,
        raw: &str,
        single: bool,
        expected: Option<usize>,
    ) -> Result<Vec<usize>> {
        let mut hits = vec![];
        let mut record = |index, matched| -> Result<()> {
            if matched {
                hits.push(index);
                if single && hits.len() > 1 {
                    return Err(prediq::Error::AmbiguousMatch(Step::Terminal).into());
                }
            }
            Ok(())
        };
        if matches!(callback, Callback::Filter(_)) {
            let batch: Value = serde_json::from_str(raw).map_err(|_| Error::Protocol)?;
            if expected.is_some_and(|n| batch["nodes"].as_array().map(Vec::len) != Some(n)) {
                return Err(Error::Protocol);
            }
            let targets = batch["targets"].as_array().ok_or(Error::Protocol)?;
            if !targets.is_empty() {
                let snapshot = Snapshot::from_json(&batch["nodes"].to_string(), Limits::default())?;
                for id in targets {
                    let i = id.as_u64().ok_or(Error::Protocol)? as usize;
                    let e = snapshot.in_root(&i.to_string()).ok_or(Error::Protocol)?;
                    record(i, callback.call(e, Step::Terminal)?)?;
                }
            }
        } else {
            let rows: Vec<Vec<Value>> = serde_json::from_str(raw).map_err(|_| Error::Protocol)?;
            if expected.is_some_and(|n| rows.len() != n) {
                return Err(Error::Protocol);
            }
            for (i, row) in rows.into_iter().enumerate() {
                let values = row
                    .into_iter()
                    .map(|v| {
                        Ok(match v {
                            Value::Null => Literal::Null,
                            Value::Bool(b) => Literal::Boolean(b),
                            Value::String(s) => Literal::String(s),
                            Value::Number(n) => {
                                Literal::Integer(n.as_i64().ok_or(Error::Protocol)?)
                            }
                            _ => return Err(Error::Protocol),
                        })
                    })
                    .collect::<Result<_>>()?;
                record(
                    i,
                    callback.call_projected(values, &i.to_string(), Step::Terminal)?,
                )?;
            }
        }
        if single && hits.is_empty() {
            return Err(prediq::Error::NoMatch(Step::Terminal).into());
        }
        Ok(hits)
    }
    fn project(&self, callback: &Callback, typed: Request, single: bool) -> Result<Vec<Value>> {
        let data = Self::hybrid_wire(callback, typed)?;
        let before = self.evaluate(&data)?;
        let raw = before["json"].as_str().ok_or(Error::Protocol)?;
        let items = before["items"].as_array().ok_or(Error::Protocol)?;
        let hits = Self::filter_batch(callback, raw, single, Some(items.len()))?;
        if !hits.is_empty() && before != self.evaluate(&data)? {
            return Err(Error::StaleSnapshot);
        }
        hits.into_iter()
            .map(|i| items.get(i).cloned().ok_or(Error::Protocol))
            .collect()
    }
    fn resolve(&self, request: &Request, wait: Duration) -> Result<Vec<Element>> {
        self.last_capture.set(None);
        request.validate()?;
        let refs = if let Some((callback, typed)) = Self::projection(request) {
            self.last_capture.set(Some(callback.strategy()));
            self.project(callback, typed, request.operation == Operation::Find)?
        } else if request
            .scopes
            .iter()
            .chain([&request.predicate])
            .any(Expr::has_callback)
        {
            self.last_capture.set(Some(prediq::Strategy::FullSnapshot));
            // Conservative fallback: compare the full capture and element identities
            // after running trusted local code. Never rebind a replaced element by index.
            let (capture, rest, offset) = Self::local(request)?;
            let before = self.evaluate(&capture)?;
            let snapshot = Snapshot::from_json(
                before["json"].as_str().ok_or(Error::Protocol)?,
                Limits::default(),
            )?;
            let result = snapshot.execute(None, &rest);
            let hits = match result.map_err(|e| Self::at_step(e, offset))? {
                Outcome::One(id) => vec![id],
                Outcome::Many(ids) => ids,
                _ => return Err(Error::Protocol),
            };
            if before != self.evaluate(&capture)? {
                return Err(Error::StaleSnapshot);
            }
            hits.into_iter()
                .map(|id| {
                    let i = id.parse::<usize>().map_err(|_| Error::Protocol)?;
                    Ok(before["items"][i].clone())
                })
                .collect::<Result<Vec<_>>>()?
        } else {
            let mut wire = json!(request);
            wire["wait_ms"] = json!(wait.as_millis().min(5000));
            self.evaluate(&wire.to_string())?["items"]
                .as_array()
                .ok_or(Error::Protocol)?
                .clone()
        };
        refs.iter()
            .map(|v| {
                let id = v
                    .as_str()
                    .or_else(|| v[ELEMENT].as_str())
                    .ok_or(Error::Protocol)?;
                Ok(Element {
                    session: self.session.clone(),
                    id: id.into(),
                    origin: None,
                })
            })
            .collect()
    }
    pub fn find_all<T>(&self, p: impl Lookup<T>) -> Result<Vec<T>> {
        p.lookup(self, false)
    }
    pub fn find<T>(&self, p: impl Lookup<T>) -> Result<T> {
        p.lookup(self, true)?.pop().ok_or(Error::Protocol)
    }
    fn find_elements(&self, p: impl Predicate) -> Result<Vec<Element>> {
        let request = self.request(Operation::FindAll, p);
        match self.resolve(&request, Duration::ZERO) {
            Err(Error::Query(prediq::Error::NoMatch(_))) => Ok(vec![]),
            result => result,
        }
    }
    pub fn find_for(&self, p: impl Predicate, timeout: Duration) -> Result<Element> {
        let request = self.request(Operation::Find, p);
        let start = Instant::now();
        loop {
            match self.resolve(&request, timeout.saturating_sub(start.elapsed())) {
                Ok(mut hits) if hits.len() == 1 => {
                    let mut element = hits.pop().ok_or(Error::Protocol)?;
                    element.origin = Some(Box::new((self.clone(), request)));
                    return Ok(element);
                }
                Ok(_) => return Err(Error::Protocol),
                Err(
                    Error::Query(prediq::Error::NoMatch(_) | prediq::Error::BoundaryNotFound(_))
                    | Error::StaleSnapshot,
                ) if !timeout.is_zero() => {
                    let remaining = timeout.saturating_sub(start.elapsed());
                    if remaining.is_zero() {
                        return Err(Error::Timeout);
                    }
                    sleep(remaining.min(Duration::from_millis(100)));
                    if start.elapsed() >= timeout {
                        return Err(Error::Timeout);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
}

pub struct Element {
    session: Rc<Session>,
    id: String,
    origin: Option<Box<(Browser, Request)>>,
}
impl Element {
    /// Compare opaque live references, including their owning browser session.
    pub fn same_node(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.session, &other.session) && self.id == other.id
    }
    fn action(&self, action: &str, args: Value) -> Result<()> {
        match self.session.as_ref() {
            Session::Chrome(c) => c.borrow_mut().element(
                action,
                &self.id,
                args["text"].as_str().unwrap_or_default(),
            )?,
            Session::Firefox(f) => f.post(&format!("/element/{}/{action}", self.id), args)?,
        };
        Ok(())
    }
    fn check_target(&self) -> Result<()> {
        let (page, request) = self.origin.as_deref().ok_or(Error::UniqueTargetRequired)?;
        match page.resolve(request, Duration::ZERO) {
            Ok(hits) if hits.len() == 1 && hits[0].id == self.id => {}
            Ok(_)
            | Err(Error::Query(prediq::Error::NoMatch(_) | prediq::Error::BoundaryNotFound(_))) => {
                return Err(Error::StaleSnapshot);
            }
            // A replaced document outranks whatever its successor contains.
            Err(e @ Error::Query(_)) => {
                return Err(match self.session.as_ref() {
                    Session::Chrome(c) if matches!(c.borrow_mut().current(&self.id), Ok(false)) => {
                        Error::StaleSnapshot
                    }
                    _ => e,
                });
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }
    pub fn perform(&self, command: prediq::Action) -> Result<()> {
        self.check_target()?;
        match self.session.as_ref() {
            Session::Chrome(c) => c.borrow_mut().perform(&self.id, &command),
            Session::Firefox(session) => {
                let op = match command {
                    prediq::Action::Click => "click",
                    prediq::Action::Clear => "clear",
                    prediq::Action::Fill(text) => return session.fill(&self.id, &text).map(drop),
                };
                self.action(op, json!({})).map_err(|e| match e {
                    Error::Driver(_) => e,
                    _ => Error::ActionOutcomeUnknown,
                })
            }
        }
    }
    pub fn click(&self) -> Result<()> {
        self.perform(prediq::Action::Click)
    }
    pub fn clear(&self) -> Result<()> {
        self.perform(prediq::Action::Clear)
    }
    pub fn fill(&self, text: impl Into<String>) -> Result<()> {
        self.perform(prediq::Action::Fill(text.into()))
    }
    pub fn send_keys(&self, text: &str) -> Result<()> {
        self.check_target()?;
        self.action("value", json!({"text":text}))
    }
    pub fn text(&self) -> Result<String> {
        match self.session.as_ref() {
            Session::Chrome(c) => c
                .borrow_mut()
                .element("text", &self.id, "")?
                .as_str()
                .map(str::to_owned)
                .ok_or(Error::Protocol),
            Session::Firefox(f) => f.read_string(&format!("/element/{}/text", self.id)),
        }
    }
}
