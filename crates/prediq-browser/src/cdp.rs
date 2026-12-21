//! Native, single-tab Chrome DevTools Protocol session.
use crate::{Error, Result};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env, fs,
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use tungstenite::{Message, WebSocket};

const INSTALL: &str = concat!(
    "globalThis.__prediqDispatch = function(op,data){function evaluate(){\n",
    include_str!("../../../browser-runtime/evaluate.js"),
    "\n}\n",
    include_str!("../../../browser-runtime/edit.js"),
    include_str!("../../../browser-runtime/cdp.js"),
    "\nreturn dispatch(op,data);}; globalThis.__prediqDispatch('capabilities');"
);
// Registered for every new document. A frame that moved to its own process may
// already have loaded by then, so it is also installed there on first use.
const GUARD: &str = include_str!("../../../browser-runtime/click-guard.js");
const LIMIT: Duration = Duration::from_secs(30);
// Stands for the top-level document wherever a frame ID is expected.
const TOP: &str = "";

/// The isolated world of one child frame. Out-of-process frames have a session.
#[derive(Clone)]
struct Frame {
    context: i64,
    session: Option<String>,
    // The element that owns the frame, and the frame holding that element.
    owner: String,
    parent: String,
}

struct Chrome {
    child: Child,
    profile: TempDir,
}

fn executable() -> Result<PathBuf> {
    if let Some(path) = env::var_os("PREDIQ_CHROME") {
        return Ok(path.into());
    }
    let mut paths = Vec::new();
    for base in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Some(dir) = env::var_os(base) {
            paths.push(PathBuf::from(dir).join("Google/Chrome/Application/chrome.exe"));
        }
    }
    paths.extend(
        [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
        ]
        .map(PathBuf::from),
    );
    paths
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| Error::Cdp("Set PREDIQ_CHROME to the Chrome executable".into()))
}

impl Chrome {
    fn launch(headless: bool) -> Result<Self> {
        let profile = tempfile::Builder::new().prefix("prediq-").tempdir()?;
        let mut command = Command::new(executable()?);
        command
            .args([
                "--remote-debugging-port=0",
                "--remote-debugging-address=127.0.0.1",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-mode",
            ])
            .arg(format!("--user-data-dir={}", profile.path().display()));
        if headless {
            command.arg("--headless");
        }
        let child = command
            .arg("about:blank")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self { child, profile })
    }
    fn connect(&mut self) -> Result<WebSocket<TcpStream>> {
        let deadline = Instant::now() + LIMIT;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        loop {
            if self.child.try_wait()?.is_some() {
                return Err(Error::Cdp("Chrome exited during launch".into()));
            }
            if Instant::now() >= deadline {
                return Err(Error::Cdp("Chrome startup timed out".into()));
            }
            sleep(Duration::from_millis(50));
            let Ok(info) = fs::read_to_string(self.profile.path().join("DevToolsActivePort"))
            else {
                continue;
            };
            let Some(port) = info.lines().next().and_then(|s| s.parse::<u16>().ok()) else {
                continue;
            };
            let Ok(mut response) = agent
                .get(format!("http://127.0.0.1:{port}/json/list"))
                .call()
            else {
                continue;
            };
            let targets: Vec<Value> = response.body_mut().read_json()?;
            let Some(id) = targets
                .iter()
                .find(|t| t["type"] == "page" && t["url"] == "about:blank")
                .and_then(|t| t["id"].as_str())
            else {
                continue;
            };
            let address = format!("ws://127.0.0.1:{port}/devtools/page/{id}");
            let stream = TcpStream::connect(("127.0.0.1", port))?;
            stream.set_read_timeout(Some(LIMIT))?;
            stream.set_write_timeout(Some(LIMIT))?;
            let (ws, _) =
                tungstenite::client(address, stream).map_err(|e| Error::Cdp(e.to_string()))?;
            return Ok(ws);
        }
    }
}

impl Drop for Chrome {
    fn drop(&mut self) {
        let end = Instant::now() + Duration::from_secs(3);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < end {
            sleep(Duration::from_millis(40));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Cdp {
    socket: WebSocket<TcpStream>,
    _chrome: Chrome,
    seq: u64,
    context: Option<i64>,
    loaded: std::collections::HashSet<String>,
    headless: bool,
    // Frame ID to world, and element identity prefix to frame ID.
    frames: HashMap<String, Frame>,
    documents: HashMap<String, String>,
    // Frame ID to session, for frames in another process.
    sessions: HashMap<String, String>,
    attached: Vec<String>,
    hold: Option<Hold>,
}

impl Cdp {
    pub fn launch(headless: bool) -> Result<Self> {
        let mut chrome = Chrome::launch(headless)?;
        let socket = chrome.connect()?;
        let mut c = Self {
            socket,
            _chrome: chrome,
            seq: 0,
            context: None,
            loaded: Default::default(),
            headless,
            frames: HashMap::new(),
            documents: HashMap::new(),
            sessions: HashMap::new(),
            attached: vec![],
            hold: None,
        };
        c.call("Page.enable", json!({}))?;
        c.call(
            "Page.addScriptToEvaluateOnNewDocument",
            json!({
                "worldName":"PrediQ.v1",
                "source":GUARD
            }),
        )?;
        c.call("Target.setAutoAttach", auto_attach(false))?;
        if headless {
            // Headless tabs may change activeElement without firing focus events.
            c.call(
                "Emulation.setFocusEmulationEnabled",
                json!({"enabled":true}),
            )?;
        }
        c.call("Page.setLifecycleEventsEnabled", json!({"enabled":true}))?;
        Ok(c)
    }
    fn receive(&mut self, deadline: Instant) -> Result<Value> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Cdp("command timed out".into()));
            }
            self.socket.get_mut().set_read_timeout(Some(left))?;
            let msg = self.socket.read().map_err(|e| Error::Cdp(e.to_string()))?;
            let Message::Text(text) = msg else { continue };
            let v: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
            match v["method"].as_str() {
                Some("Page.lifecycleEvent") if v["params"]["name"] == "load" => {
                    if let Some(loader) = v["params"]["loaderId"].as_str() {
                        self.loaded.insert(loader.to_owned());
                    }
                }
                Some("Page.frameNavigated")
                    if v["params"]["frame"]["parentId"].is_null() && v["sessionId"].is_null() =>
                {
                    self.context = None;
                    self.frames.clear();
                    self.documents.clear();
                }
                Some("Page.frameNavigated") => self.forget(&v["params"]["frame"]["id"]),
                Some("Page.frameDetached") => self.forget(&v["params"]["frameId"]),
                Some("Target.attachedToTarget") => {
                    let target = &v["params"]["targetInfo"];
                    if let (Some(session), Some(frame), Some("iframe")) = (
                        v["params"]["sessionId"].as_str(),
                        target["targetId"].as_str(),
                        target["type"].as_str(),
                    ) {
                        let parent = v["sessionId"].as_str().unwrap_or_default();
                        if let Some(hold) = &mut self.hold
                            && hold.sessions.contains(parent)
                        {
                            hold.sessions.insert(session.into());
                            if v["params"]["waitingForDebugger"] == true {
                                hold.paused.insert(frame.into());
                            } else {
                                hold.running.push(session.into());
                            }
                            return Ok(v);
                        }
                        self.retire(frame);
                        self.sessions.insert(frame.into(), session.into());
                        self.attached.push(session.into());
                    }
                }
                Some("Target.detachedFromTarget") => {
                    let gone = v["params"]["sessionId"].as_str().unwrap_or_default();
                    self.sessions.retain(|_, s| s != gone);
                    self.attached.retain(|s| s != gone);
                    let frames: Vec<_> = self
                        .frames
                        .iter()
                        .filter(|(_, f)| f.session.as_deref() == Some(gone))
                        .map(|(id, _)| id.clone())
                        .collect();
                    frames.iter().for_each(|id| self.retire(id));
                }
                _ => {}
            }
            return Ok(v);
        }
    }
    fn forget(&mut self, frame: &Value) {
        if let Some(id) = frame.as_str() {
            self.retire(id);
        }
    }
    // Identities from a retired document fall back to the top one, which
    // never issued them, so they stay stale.
    fn retire(&mut self, frame: &str) {
        self.frames.remove(frame);
        self.documents.retain(|_, owner| owner != frame);
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.call_in(None, method, params)
    }
    fn call_in(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<Value> {
        self.seq += 1;
        let mut msg = json!({"id":self.seq,"method":method,"params":params});
        if let Some(session) = session {
            msg["sessionId"] = json!(session);
        }
        self.socket
            .send(Message::Text(msg.to_string().into()))
            .map_err(|e| Error::Cdp(e.to_string()))?;
        let deadline = Instant::now() + LIMIT;
        loop {
            let mut v = self.receive(deadline)?;
            // A process that went away never answers.
            if session.is_some()
                && v["method"] == "Target.detachedFromTarget"
                && v["params"]["sessionId"].as_str() == session
            {
                return Err(Error::Cdp(format!("{method}: {DETACHED}")));
            }
            if v["id"] != self.seq {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(Error::Cdp(format!("{method}: {err}")));
            }
            return v.get_mut("result").map(Value::take).ok_or(Error::Protocol);
        }
    }
    pub fn navigate(&mut self, url: &str) -> Result<()> {
        self.loaded.clear();
        self.context = None;
        let r = self.call("Page.navigate", json!({"url":url}))?;
        if let Some(err) = r["errorText"].as_str() {
            return Err(Error::Cdp(err.to_owned()));
        }
        if let Some(loader) = r["loaderId"].as_str() {
            let deadline = Instant::now() + LIMIT;
            while !self.loaded.contains(loader) {
                self.receive(deadline)?;
            }
        }
        Ok(())
    }
    fn run(&mut self, op: &str, data: &str) -> Result<Value> {
        if self.context.is_none() {
            let frame =
                self.call("Page.getFrameTree", json!({}))?["frameTree"]["frame"]["id"].clone();
            let r = self.call(
                "Page.createIsolatedWorld",
                json!({"frameId":frame,"worldName":"PrediQ.v1"}),
            )?;
            let id = r["executionContextId"].as_i64().ok_or(Error::Protocol)?;
            let installed = self.call(
                "Runtime.evaluate",
                json!({
                    "contextId":id, "expression":INSTALL, "returnByValue":true
                }),
            )?;
            check_capabilities(&installed["result"]["value"])?;
            self.context = Some(id);
        }
        let context = self.context.ok_or(Error::Protocol)?;
        self.dispatch(None, context, op, data)
    }
    fn dispatch(
        &mut self,
        session: Option<&str>,
        context: i64,
        op: &str,
        data: &str,
    ) -> Result<Value> {
        let result = self.call_in(
            session,
            "Runtime.callFunctionOn",
            dispatch_params(context, op, data, true),
        )?;
        if let Some(ex) = result.get("exceptionDetails") {
            return Err(Error::Cdp(format!(
                "Evaluator failed: {}",
                ex["exception"]["description"]
            )));
        }
        let value = result["result"]["value"].clone();
        if value.is_null() {
            return Err(Error::Protocol);
        }
        Ok(value)
    }
    pub fn capture_with_source(&mut self, source: &crate::Source) -> Result<Value> {
        let (kind, locator) = match source {
            crate::Source::XPath(s) => ("XPath", s),
            crate::Source::Css(s) => ("CSS", s),
        };
        self.run(
            "captureWithSource",
            &json!({"kind":kind,"locator":locator,"capture":CAPTURE}).to_string(),
        )
    }

    pub fn title(&mut self) -> Result<String> {
        self.run("title", "")?
            .as_str()
            .map(str::to_owned)
            .ok_or(Error::Protocol)
    }
    pub fn query(&mut self, data: &str) -> Result<Value> {
        let prepared = prepare(data)?;
        // Quotes inside JSON strings are escaped, so this only matches a step.
        if prepared.contains(r#""boundary":"frame""#) {
            return self.query_frames(data);
        }
        self.run("query", &prepared)
    }
}

fn auto_attach(paused: bool) -> Value {
    json!({"autoAttach":true,"waitForDebuggerOnStart":paused,"flatten":true,
        "filter":[{"type":"iframe"}]})
}

fn dispatch_params(context: i64, op: &str, data: &str, by_value: bool) -> Value {
    json!({
        "executionContextId":context,
        "functionDeclaration":"function(op,data){return globalThis.__prediqDispatch(op,data)}",
        "arguments":[{"value":op},{"value":data}],"returnByValue":by_value,"awaitPromise":by_value
    })
}

fn check_capabilities(capabilities: &Value) -> Result<()> {
    if capabilities["version"] != prediq::VERSION
        || capabilities["operations"] != json!(["find", "find_all", "capture", "explain"])
        || capabilities["fields"]
            != json!([
                "id",
                "parent",
                "tag",
                "attributes",
                "text",
                "value",
                "visible",
                "enabled",
                "bounds"
            ])
    {
        return Err(prediq::Error::ProtocolMismatch(
            capabilities["version"].as_u64().unwrap_or_default() as u32,
        )
        .into());
    }
    Ok(())
}

const DETACHED: &str = "Inspected target navigated or closed";

fn mentions(error: &Error, texts: &[&str]) -> bool {
    matches!(error, Error::Cdp(reason) if texts.iter().any(|text| reason.contains(text)))
}

/// A second connection that pauses processes joining during a click to a frame.
struct Hold {
    root: String,
    sessions: std::collections::HashSet<String>,
    // Processes that existed already, whose own new frames must pause too.
    running: Vec<String>,
    paused: std::collections::HashSet<String>,
}

fn shield_source(on: bool) -> String {
    format!("{GUARD}\nglobalThis.__prediqShield({on})")
}

/// Chrome refused the command because its world, frame or process was gone.
fn refused(error: &Error) -> bool {
    mentions(
        error,
        &[
            "Cannot find context",
            "Session with given id",
            "No frame",
            "Could not find",
            "Cannot find object",
        ],
    )
}

/// As above, or the document went away while the command was running.
fn vanished(error: &Error) -> bool {
    refused(error)
        || mentions(
            error,
            &["context was destroyed", "Inspected target navigated"],
        )
}

/// Queries that enter frames run one document at a time.
impl Cdp {
    // Prepare processes that joined since the last call, including nested ones.
    fn settle(&mut self) -> Result<()> {
        while let Some(session) = self.next_attached()? {
            let mut calls = vec![
                ("Page.enable", json!({})),
                (
                    "Page.addScriptToEvaluateOnNewDocument",
                    json!({"worldName":"PrediQ.v1","source":GUARD}),
                ),
                ("Target.setAutoAttach", auto_attach(false)),
            ];
            if self.headless {
                calls.push((
                    "Emulation.setFocusEmulationEnabled",
                    json!({"enabled":true}),
                ));
            }
            for (method, params) in calls {
                match self.call_in(Some(&session), method, params) {
                    Err(e) if vanished(&e) => break,
                    result => result?,
                };
            }
        }
        Ok(())
    }

    // Paused processes would not answer, so they wait until the hold ends.
    fn next_attached(&mut self) -> Result<Option<String>> {
        if self.hold.is_some() {
            // Both connections announce a process together. Read both.
            self.call("Target.getTargetInfo", json!({}))?;
        }
        let ready = self.attached.iter().position(|s| !self.paused(s));
        Ok(ready.map(|i| self.attached.remove(i)))
    }

    fn paused(&self, session: &str) -> bool {
        self.hold.as_ref().is_some_and(|hold| {
            let mut held = self
                .sessions
                .iter()
                .filter(|(f, _)| hold.paused.contains(*f));
            held.any(|(_, s)| s == session)
        })
    }

    fn run_in(&mut self, frame: &str, op: &str, data: &str) -> Result<Value> {
        if frame == TOP {
            return self.run(op, data);
        }
        // Once a command may have taken effect, a lost document is not merely stale.
        let pressed = op == "finishClick";
        let Some(world) = self.frames.get(frame).cloned() else {
            return if pressed {
                Err(Error::ActionOutcomeUnknown)
            } else {
                Ok(json!({"error":"StaleSnapshot"}))
            };
        };
        match self.dispatch(world.session.as_deref(), world.context, op, data) {
            Err(e) if vanished(&e) => {
                self.retire(frame);
                if pressed || matches!(op, "fill" | "clear") && !refused(&e) {
                    return Err(Error::ActionOutcomeUnknown);
                }
                Ok(json!({"error":"StaleSnapshot"}))
            }
            result => result,
        }
    }

    /// Whether the document that issued an identity is still loaded.
    pub fn current(&mut self, id: &str) -> Result<bool> {
        let frame = self.document_of(id);
        Ok(self.run_in(&frame, "current", id)? == true)
    }

    // Block presses in every other document while a click goes to one frame.
    // Something can move over the frame after the last check, and only the
    // document that receives the press can stop it. Documents that load in the
    // meantime start blocked, and new processes are held until the click ends.
    // `scripts` records what `unshield` has to undo.
    fn shield(&mut self, target: &str, scripts: &mut Vec<(Option<String>, String)>) -> Result<()> {
        self.settle()?;
        self.hold()?;
        // A process may have joined just before the hold began.
        let mut done = std::collections::HashSet::new();
        loop {
            self.settle()?;
            let next = self
                .processes()
                .into_iter()
                .find(|s| !done.contains(s) && !s.as_ref().is_some_and(|s| self.paused(s)));
            let Some(session) = next else {
                return Ok(());
            };
            done.insert(session.clone());
            let added = match self.call_in(
                session.as_deref(),
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"worldName":"PrediQ.v1","source":shield_source(true)}),
            ) {
                Err(e) if vanished(&e) => continue,
                result => result?,
            };
            let script = added["identifier"].as_str().ok_or(Error::Protocol)?;
            scripts.push((session.clone(), script.to_owned()));
            for frame in self.local_frames(session.as_deref())? {
                if frame != target {
                    self.set_shield(session.as_deref(), &frame, true)?;
                }
            }
        }
    }

    // The click may have closed any of these, so failures are expected here.
    // A shield also expires, and arming a document for its own click lifts it.
    fn unshield(&mut self, scripts: Vec<(Option<String>, String)>) {
        if let Some(hold) = &self.hold {
            let root = json!({"sessionId":hold.root});
            let _ = self.call("Target.detachFromTarget", root);
            self.hold = None;
        }
        for (session, script) in scripts {
            let _ = self.call_in(
                session.as_deref(),
                "Page.removeScriptToEvaluateOnNewDocument",
                json!({"identifier":script}),
            );
            for frame in self.local_frames(session.as_deref()).unwrap_or_default() {
                let _ = self.set_shield(session.as_deref(), &frame, false);
            }
        }
    }

    // Pause every process that joins the page, until the hold is dropped. This
    // needs its own connection: closing it resumes them, but switching pausing
    // off on a connection makes Chrome abandon frames that are still loading.
    fn hold(&mut self) -> Result<()> {
        let page = self.call("Target.getTargetInfo", json!({}))?["targetInfo"]["targetId"].take();
        let attached = self.call(
            "Target.attachToTarget",
            json!({"targetId":page,"flatten":true}),
        )?;
        let root = attached["sessionId"].as_str().ok_or(Error::Protocol)?;
        self.hold = Some(Hold {
            root: root.into(),
            sessions: [root.into()].into(),
            running: vec![root.into()],
            paused: Default::default(),
        });
        while let Some(session) = self.hold.as_mut().and_then(|h| h.running.pop()) {
            match self.call_in(Some(&session), "Target.setAutoAttach", auto_attach(true)) {
                Err(e) if vanished(&e) => {}
                result => drop(result?),
            }
        }
        Ok(())
    }

    // The page's own process, then every other one that holds a frame.
    fn processes(&self) -> Vec<Option<String>> {
        std::iter::once(None)
            .chain(self.sessions.values().cloned().map(Some))
            .collect()
    }

    fn local_frames(&mut self, session: Option<&str>) -> Result<Vec<String>> {
        let tree = match self.call_in(session, "Page.getFrameTree", json!({})) {
            Err(e) if vanished(&e) => return Ok(vec![]),
            result => result?["frameTree"].take(),
        };
        let (mut frames, mut pending) = (vec![], vec![&tree]);
        while let Some(node) = pending.pop() {
            pending.extend(node["childFrames"].as_array().into_iter().flatten());
            let id = node["frame"]["id"].as_str().ok_or(Error::Protocol)?;
            frames.push(id.to_owned());
        }
        Ok(frames)
    }

    fn set_shield(&mut self, session: Option<&str>, frame: &str, on: bool) -> Result<()> {
        let mut attempt = || {
            let created = self.call_in(
                session,
                "Page.createIsolatedWorld",
                json!({"frameId":frame,"worldName":"PrediQ.v1"}),
            )?;
            let set = self.call_in(
                session,
                "Runtime.evaluate",
                json!({"contextId":created["executionContextId"],"returnByValue":true,
                    "expression":shield_source(on)}),
            )?;
            if set["result"]["value"] != true {
                return Err(Error::Protocol);
            }
            Ok(())
        };
        match attempt() {
            // A document that has gone cannot receive the press.
            Err(e) if vanished(&e) => Ok(()),
            result => result,
        }
    }

    /// The frame whose document issued an element identity.
    fn document_of(&self, id: &str) -> String {
        id.split_once('.')
            .and_then(|(document, _)| self.documents.get(document))
            .cloned()
            .unwrap_or_default()
    }

    fn world_of(&self, frame: &str) -> Option<i64> {
        if frame == TOP {
            self.context
        } else {
            self.frames.get(frame).map(|f| f.context)
        }
    }

    /// Resolve a frame element to its document. None means it has none.
    fn enter(&mut self, parent: &str, owner: &str) -> Result<Option<String>> {
        let session = self.frames.get(parent).and_then(|f| f.session.clone());
        let context = self.world_of(parent).ok_or(Error::StaleSnapshot)?;
        let node = self.call_in(
            session.as_deref(),
            "Runtime.callFunctionOn",
            dispatch_params(context, "node", owner, false),
        )?;
        let object = node["result"]["objectId"]
            .as_str()
            .ok_or(Error::StaleSnapshot)?;
        let described = self.call_in(
            session.as_deref(),
            "DOM.describeNode",
            json!({"objectId":object}),
        )?;
        self.call_in(
            session.as_deref(),
            "Runtime.releaseObject",
            json!({"objectId":object}),
        )?;
        let Some(frame) = described["node"]["frameId"].as_str().map(str::to_owned) else {
            return Ok(None);
        };
        self.settle()?;
        if self.frames.contains_key(&frame) {
            return Ok(Some(frame));
        }
        // A frame shares its parent's process unless it announced its own.
        let session = self.sessions.get(&frame).cloned().or(session);
        let created = self.call_in(
            session.as_deref(),
            "Page.createIsolatedWorld",
            json!({"frameId":frame,"worldName":"PrediQ.v1"}),
        )?;
        let context = created["executionContextId"]
            .as_i64()
            .ok_or(Error::Protocol)?;
        let installed = self.call_in(
            session.as_deref(),
            "Runtime.evaluate",
            json!({"contextId":context,"returnByValue":true,
                "expression":format!("globalThis.__prediqArm || {GUARD}\n{INSTALL}")}),
        )?;
        check_capabilities(&installed["result"]["value"])?;
        self.frames.insert(
            frame.clone(),
            Frame {
                context,
                session,
                owner: owner.into(),
                parent: parent.into(),
            },
        );
        Ok(Some(frame))
    }

    fn query_frames(&mut self, data: &str) -> Result<Value> {
        let mut wire: Value = serde_json::from_str(data).map_err(|_| Error::Protocol)?;
        let Value::Array(mut scopes) = wire["scopes"].take() else {
            return Err(Error::Protocol);
        };
        let explain = wire["operation"] == "explain";
        // The caller retries, so every attempt starts from the top document.
        wire.as_object_mut()
            .ok_or(Error::Protocol)?
            .shift_remove("wait_ms");
        let started = Instant::now();
        let fail = |code: &str, step: usize| Ok(json!({"error":code,"step":step}));
        let (mut frame, mut start, mut requests) = (TOP.to_owned(), 0, 0);
        let (mut owners, mut steps) = (vec![], vec![]);
        while let Some(length) = scopes.iter().position(|s| s["boundary"] == "frame") {
            let step = start + length;
            let rest = scopes.split_off(length + 1);
            scopes.pop();
            let owner = scopes.pop().ok_or(Error::Protocol)?;
            let mut lookup =
                json!({"version":1,"operation":"explain","scopes":scopes,"predicate":owner});
            if explain {
                let report = self.run_in(&frame, "query", &prepare(&lookup.to_string())?)?;
                requests += 1;
                if let Some(code) = report["error"].as_str() {
                    return fail(code, step - 1);
                }
                append_steps(&mut steps, &report, start, Some(step - 1));
                let code = match report["code"].as_str().ok_or(Error::Protocol)? {
                    "MultipleMatches" => "AmbiguousMatch",
                    code => code,
                }
                .to_owned();
                if code != "Matched" {
                    return Ok(combined(report, &code, steps, requests, started));
                }
            }
            lookup["operation"] = json!("find");
            let mut found = self.run_in(&frame, "query", &prepare(&lookup.to_string())?)?;
            requests += 1;
            if found["error"].is_string() {
                let inner = found["step"].as_u64().map_or(length - 1, |i| i as usize);
                found["step"] = json!(start + inner);
                return Ok(found);
            }
            let id = found["items"][0]
                .as_str()
                .ok_or(Error::Protocol)?
                .to_owned();
            self.own(&frame, &found);
            let child = match self.enter(&frame, &id) {
                Err(Error::StaleSnapshot) => return fail("StaleSnapshot", step),
                Err(e) if vanished(&e) => return fail("StaleSnapshot", step),
                result => result?,
            };
            if explain {
                steps.push(
                    json!({"step":{"kind":"scope","index":step},"strategy":"boundary",
                    "boundary":"frame","candidates":1,"matches":usize::from(child.is_some()),
                    "callbacks":[]}),
                );
            }
            let Some(child) = child else {
                if !explain {
                    return fail("BoundaryNotFound", step);
                }
                let report = json!({"version":1,"backend":"dom"});
                return Ok(combined(
                    report,
                    "BoundaryNotFound",
                    steps,
                    requests,
                    started,
                ));
            };
            owners.push(json!(id));
            frame = child;
            start = step + 1;
            scopes = rest;
        }
        let terminal = scopes.len();
        wire["scopes"] = json!(scopes);
        // A capture of a whole frame needs no scopes of its own.
        let request = if wire["operation"] == "capture" && terminal == 0 {
            CAPTURE.to_owned()
        } else {
            prepare(&wire.to_string())?
        };
        let mut result = self.run_in(&frame, "query", &request)?;
        requests += 1;
        if result["error"].is_string() {
            let inner = result["step"].as_u64().map_or(terminal, |i| i as usize);
            result["step"] = json!(start + inner);
            return Ok(result);
        }
        self.own(&frame, &result);
        if explain {
            append_steps(&mut steps, &result, start, None);
            let code = result["code"].as_str().unwrap_or_default().to_owned();
            return Ok(combined(result, &code, steps, requests, started));
        }
        // Replacing a frame element is an invalidation even for equal content.
        if let Some(inner) = result.get_mut("owners").and_then(Value::as_array_mut) {
            owners.append(inner);
        }
        result["owners"] = json!(owners);
        Ok(result)
    }

    // Remember which document issued these identities, so actions return to it.
    fn own(&mut self, frame: &str, result: &Value) {
        let ids = result["items"].as_array().into_iter().flatten();
        if frame != TOP
            && let Some((document, _)) = ids
                .filter_map(Value::as_str)
                .find_map(|s| s.split_once('.'))
        {
            self.documents.insert(document.into(), frame.into());
        }
    }

    /// Map a point in a frame's document to the page, checking every owner.
    fn page_point(&mut self, frame: &str, point: &Value) -> Result<Value> {
        let mut point = json!({"x":point["x"],"y":point["y"]});
        let mut frame = frame.to_owned();
        while frame != TOP {
            let Some(world) = self.frames.get(&frame).cloned() else {
                return Ok(json!({"error":"StaleSnapshot"}));
            };
            point["id"] = json!(world.owner);
            point = self.run_in(&world.parent, "framePoint", &point.to_string())?;
            if point.get("error").is_some() {
                break;
            }
            frame = world.parent;
        }
        Ok(point)
    }
}

fn append_steps(steps: &mut Vec<Value>, report: &Value, start: usize, terminal: Option<usize>) {
    for step in report["steps"].as_array().into_iter().flatten() {
        let mut step = step.clone();
        if let Some(i) = step["step"]["index"].as_u64() {
            step["step"]["index"] = json!(start + i as usize);
        } else if let Some(i) = terminal {
            step["step"] = json!({"kind":"scope","index":i});
        }
        steps.push(step);
    }
}

fn combined(
    mut report: Value,
    code: &str,
    steps: Vec<Value>,
    requests: usize,
    started: Instant,
) -> Value {
    report["code"] = json!(code);
    report["steps"] = json!(steps);
    report["browser_requests"] = json!(requests);
    report["elapsed_ms"] = json!(started.elapsed().as_secs_f64() * 1000.);
    report
}

pub fn prepare(data: &str) -> Result<String> {
    if data != CAPTURE {
        let mut wire: Value = serde_json::from_str(data).map_err(|_| Error::Protocol)?;
        if wire["version"] == 2 {
            prediq::ProjectedRequest::from_json(data)?;
            wire["plan"] = prediq_optimizer::dom_v1(&wire);
            return Ok(wire.to_string());
        }
        let original = wire.clone();
        let wait = wire
            .as_object_mut()
            .ok_or(Error::Protocol)?
            .remove("wait_ms");
        if let Some(ms) = &wait
            && !matches!(ms.as_u64(), Some(0..=5000))
        {
            return Err(Error::Protocol);
        }
        // A capture may first enter a boundary. Validate its scopes like a query's.
        if wire["operation"] == "capture" {
            wire["operation"] = json!("find_all");
            wire["predicate"] = json!({"op":"and","args":[]});
            let request = prediq::Request::from_json(&wire.to_string())?;
            if wait.is_some() || request.entered() != request.scopes.len() {
                return Err(Error::Protocol);
            }
            return Ok(original.to_string());
        }
        let views = wire.as_object_mut().unwrap().remove("views");
        let reads = wire.as_object_mut().ok_or(Error::Protocol)?.remove("reads");
        let request = prediq::Request::from_json(&wire.to_string())?;
        let can_capture = matches!(
            request.operation,
            prediq::Operation::FindAll | prediq::Operation::Explain
        );
        if let Some(v) = views
            && (v != true || reads.is_some() || !can_capture)
        {
            return Err(Error::Protocol);
        }
        if let Some(reads) = reads {
            let fields: Vec<prediq::Field> =
                serde_json::from_value(reads).map_err(|_| Error::Protocol)?;
            prediq::validate_reads(&fields)?;
            if !can_capture {
                return Err(Error::Protocol);
            }
        }
        if !matches!(
            request.operation,
            prediq::Operation::Find | prediq::Operation::FindAll | prediq::Operation::Explain
        ) {
            return Err(Error::Protocol);
        }
        let mut prepared = original;
        prepared["plan"] = prediq_optimizer::dom_v1(&wire);
        return Ok(prepared.to_string());
    }
    Ok(data.to_owned())
}
// A missing acknowledgement may mean the browser already applied the command.
fn dispatch_once<T>(send: impl FnOnce() -> Result<T>) -> Result<T> {
    send().map_err(|_| Error::ActionOutcomeUnknown)
}

impl Cdp {
    fn click(&mut self, id: &str) -> Result<Value> {
        let mut scripts = vec![];
        let result = self.click_once(id, &mut scripts);
        self.unshield(scripts);
        result
    }
    fn click_once(
        &mut self,
        id: &str,
        scripts: &mut Vec<(Option<String>, String)>,
    ) -> Result<Value> {
        // Leave headroom before the isolated world's five-second cleanup.
        let deadline = Instant::now() + Duration::from_secs(4);
        let frame = self.document_of(id);
        let inner = self.run_in(&frame, "click", id)?;
        if inner.get("error").is_some() {
            return Ok(inner);
        }
        // Scrolling a frame in another process into view is not synchronous.
        let settled = Instant::now() + Duration::from_millis(500);
        let point = loop {
            let point = self.page_point(&frame, &inner)?;
            let failed = point.get("error").is_some();
            if !failed && (frame == TOP || self.page_point(&frame, &inner)? == point) {
                break point;
            }
            if failed && point["error"] != "ClickIntercepted" {
                return Ok(point);
            }
            if Instant::now() >= settled {
                return Ok(if failed {
                    point
                } else {
                    json!({"error":"StaleSnapshot"})
                });
            }
            sleep(Duration::from_millis(20));
        };
        let x = point["x"].as_f64().ok_or(Error::Protocol)?;
        let y = point["y"].as_f64().ok_or(Error::Protocol)?;
        let context = self.world_of(&frame);
        self.call(
            "Input.dispatchMouseEvent",
            json!({"type":"mouseMoved","x":x,"y":y}),
        )?;
        // After a load or scroll, Chrome can briefly route input to the page
        // around a frame. Moves are harmless, so repeat until the frame sees one.
        let routed = Instant::now() + Duration::from_secs(1);
        while frame != TOP && self.run_in(&frame, "reached", "")? == false {
            if Instant::now() >= routed {
                return Ok(json!({"error":"ClickIntercepted"}));
            }
            sleep(Duration::from_millis(20));
            self.call(
                "Input.dispatchMouseEvent",
                json!({"type":"mouseMoved","x":x,"y":y}),
            )?;
        }
        if frame != TOP {
            self.shield(&frame, scripts)?;
        }
        // Hover handlers can change the hit target or navigate. Never arm a
        // replacement document or issue a press after a failed checkpoint.
        if self.world_of(&frame) != context {
            return Ok(json!({"error":"StaleSnapshot"}));
        }
        let ready = self.run_in(&frame, "checkClick", "")?;
        let last = if frame == TOP {
            point.clone()
        } else {
            self.page_point(&frame, &inner)?
        };
        if last["error"].is_string() {
            return Ok(last);
        }
        if ready != true || last != point || self.world_of(&frame) != context {
            return Ok(json!({"error":"StaleSnapshot"}));
        }
        for (kind, buttons) in [("mousePressed", 1), ("mouseReleased", 0)] {
            if self.world_of(&frame) != context || Instant::now() >= deadline {
                return Err(Error::ActionOutcomeUnknown);
            }
            self.call(
                "Input.dispatchMouseEvent",
                json!({
                    "type":kind,"x":x,"y":y,"button":"left","buttons":buttons,"clickCount":1
                }),
            )?;
        }
        if self.world_of(&frame) != context {
            return Err(Error::ActionOutcomeUnknown);
        }
        self.run_in(&frame, "finishClick", "")
    }

    pub fn perform(&mut self, id: &str, action: &prediq::Action) -> Result<()> {
        match action {
            prediq::Action::Click => self.element("click", id, "")?,
            prediq::Action::Clear => self.element("clear", id, "")?,
            prediq::Action::Fill(text) => self.element("fill", id, text)?,
        };
        Ok(())
    }
    pub fn element(&mut self, op: &str, id: &str, text: &str) -> Result<Value> {
        if !matches!(
            op,
            "text" | "read_value" | "click" | "clear" | "fill" | "value"
        ) {
            return Err(Error::Protocol);
        }
        let frame = self.document_of(id);
        let result = match op {
            "click" => dispatch_once(|| self.click(id))?,
            "fill" | "clear" => dispatch_once(|| {
                self.run_in(&frame, op, &json!({"id":id,"text":text}).to_string())
            })?,
            _ => self.run_in(&frame, op, id)?,
        };
        if let Some(err) = result["error"].as_str() {
            return Err(if err == "ActionOutcomeUnknown" {
                Error::ActionOutcomeUnknown
            } else if err == "UnsupportedCapability" {
                Error::UnsupportedCapability
            } else if err == "StaleSnapshot" {
                Error::StaleSnapshot
            } else {
                Error::Cdp(err.into())
            });
        }
        match op {
            "click" if result != true => return Err(Error::ActionOutcomeUnknown),
            "value" => {
                let session = self.frames.get(&frame).and_then(|f| f.session.clone());
                dispatch_once(|| {
                    self.call_in(session.as_deref(), "Input.insertText", json!({"text":text}))
                })?;
            }
            _ => {}
        }
        Ok(result)
    }
}
#[test]
fn acknowledgement_loss_does_not_retry() {
    let mut sent = 0;
    let result: Result<()> = dispatch_once(|| {
        sent += 1;
        Err(Error::Cdp("secret".into()))
    });
    let error = result.unwrap_err();
    assert_eq!(sent, 1);
    assert_eq!(error.code(), "ActionOutcomeUnknown");
    assert!(!error.to_string().contains("secret"));
}
pub const CAPTURE: &str = r#"{"version":1,"operation":"capture"}"#;

#[test]
#[ignore = "launches installed Chromium"]
fn retired_frames_keep_no_routes_and_cannot_confirm_a_click() -> Result<()> {
    let mut session = Cdp::launch(true)?;
    session.navigate(
        "data:text/html,<iframe srcdoc='<b>1</b>'></iframe><script>\
         f=document.querySelector('iframe');n=1;addEventListener('scroll',()=>{\
         n<6?f.srcdoc='<b>'+ ++n+'</b>':f.remove()})</script><p style='height:9999px'>",
    )?;
    let find = json!({"version":1,"operation":"find","scopes":[
        {"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"iframe"}},
        {"op":"enter","boundary":"frame"}],
        "predicate":{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"b"}}})
    .to_string();
    let mut old = vec![];
    for round in 1..=6 {
        let deadline = Instant::now() + Duration::from_secs(5);
        let id = loop {
            let found = session.query(&find)?;
            if let Some(id) = found["items"][0].as_str() {
                match session.element("text", id, "") {
                    Ok(text) if text == json!(format!("{round}")) => break id.to_owned(),
                    // The previous document, before or while it reloads.
                    Ok(_) | Err(Error::StaleSnapshot) => {}
                    Err(e) => return Err(e),
                }
            }
            assert!(Instant::now() < deadline, "{found}");
            sleep(Duration::from_millis(20));
        };
        assert_eq!(session.documents.len(), 1);
        assert!(session.current(&id)?);
        old.push(id);
        let frame = session.document_of(&old[old.len() - 1]);
        session.call("Runtime.evaluate", json!({"expression":"scrollBy(0,50)"}))?;
        if round == 6 {
            // Wait until the frame has gone, then ask it to confirm a press.
            while session.world_of(&frame).is_some() {
                assert!(Instant::now() < deadline);
                session.title()?;
            }
            assert!(matches!(
                session.run_in(&frame, "finishClick", ""),
                Err(Error::ActionOutcomeUnknown)
            ));
        }
    }
    assert!(session.documents.is_empty());
    for id in old {
        assert!(!session.current(&id)?);
        assert!(matches!(
            session.element("click", &id, ""),
            Err(Error::StaleSnapshot)
        ));
    }
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn shields_cover_documents_that_load_during_a_click() -> Result<()> {
    use std::io::{Read, Write};
    const OUTER: &str = "<script>hits=0;ups=0;onmessage=e=>e.data=='up'?ups++:hits++;\
         function add(src){const f=document.createElement('iframe');\
         f.style='position:fixed;inset:0;width:100vw;height:100vh;border:0';\
         f.src=src;document.body.append(f)}</script><body onmousedown=hits++ style=height:100vh>";
    const COVER: &str = "<body onmousedown=top.postMessage(1,'*') onclick=top.postMessage(1,'*') \
         style=height:100vh><script>top.postMessage('up','*')</script>";
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap_or(0);
                let cover = request[..n].starts_with(b"GET /cover");
                let body = if cover { COVER } else { OUTER };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    let page = |session: &mut Cdp, expression: &str| -> Result<Value> {
        let r = session.call(
            "Runtime.evaluate",
            json!({"expression":expression,"returnByValue":true}),
        )?;
        Ok(r["result"]["value"].clone())
    };
    let press = |session: &mut Cdp| -> Result<Value> {
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            session.call(
                "Input.dispatchMouseEvent",
                json!({"type":kind,"x":50,"y":50,"button":"left","clickCount":1}),
            )?;
        }
        sleep(Duration::from_millis(100));
        page(session, "hits")
    };
    // 127.0.0.1 shares the page's process. localhost gets its own.
    for host in ["127.0.0.1", "localhost"] {
        let mut session = Cdp::launch(true)?;
        session.navigate(&format!("http://127.0.0.1:{port}/"))?;
        let mut scripts = vec![];
        session.shield("another frame", &mut scripts)?;
        assert_eq!(press(&mut session)?, 0);
        page(&mut session, &format!("add('http://{host}:{port}/cover')"))?;
        // Long enough for the new frame to load and be painted if it can.
        sleep(Duration::from_millis(700));
        assert_eq!(press(&mut session)?, 0, "{host}");
        session.unshield(scripts);
        let deadline = Instant::now() + Duration::from_secs(5);
        while page(&mut session, "ups")? != 1 {
            assert!(Instant::now() < deadline, "{host} never loaded");
            sleep(Duration::from_millis(10));
        }
        sleep(Duration::from_millis(200));
        assert_eq!(press(&mut session)?, 2, "{host}");
    }
    // A frame that starts loading at any moment around a click still loads.
    let mut session = Cdp::launch(true)?;
    let mut lost = vec![];
    for round in 0..60 {
        session.navigate(&format!("http://127.0.0.1:{port}/"))?;
        let mut scripts = vec![];
        page(
            &mut session,
            &format!(
                "for(let i=0;i<6;i++)setTimeout(()=>add('http://localhost:{port}/cover'),{round}%20+i*4)"
            ),
        )?;
        session.shield("another frame", &mut scripts)?;
        sleep(Duration::from_millis(round % 12));
        session.unshield(scripts);
        let deadline = Instant::now() + Duration::from_secs(3);
        while page(&mut session, "ups")? != 6 {
            if Instant::now() > deadline {
                lost.push((round, page(&mut session, "ups")?));
                break;
            }
            sleep(Duration::from_millis(10));
        }
    }
    assert!(lost.is_empty(), "{lost:?}");
    Ok(())
}

#[test]
#[ignore = "launches installed Chromium"]
fn session_releases_handles_and_profile() -> Result<()> {
    let mut session = Cdp::launch(true)?;
    let profile = session._chrome.profile.path().to_owned();
    session.navigate("data:text/html,<button>First</button>")?;
    let before = session.query(CAPTURE)?;
    let id = before["items"][0].as_str().unwrap();
    session.navigate("data:text/html,<button>Second</button>")?;
    assert!(matches!(
        session.element("text", id, ""),
        Err(Error::StaleSnapshot)
    ));
    drop(session);
    assert!(!profile.exists());
    Ok(())
}
impl Drop for Cdp {
    fn drop(&mut self) {
        let msg = json!({"id":self.seq+1,"method":"Browser.close"});
        let _ = self.socket.send(Message::Text(msg.to_string().into()));
    }
}
