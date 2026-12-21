use crate::{Error, Result};
use serde_json::{Value, json};
use std::{
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

pub struct Session {
    agent: ureq::Agent,
    process: Child,
    url: String,
    connected: bool,
}

impl Session {
    pub fn firefox(driver: &Path, headless: bool) -> Result<Self> {
        let addr = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?;
        let process = Command::new(driver)
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                &addr.port().to_string(),
                "--log",
                "error",
            ])
            .stdout(Stdio::null())
            .spawn()?;
        let mut session = Self {
            process,
            url: format!("http://{addr}/session"),
            connected: false,
            agent: ureq::Agent::config_builder()
                .proxy(None)
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(60)))
                .build()
                .into(),
        };
        let start = Instant::now();
        while TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_err() {
            if session.process.try_wait()?.is_some() || start.elapsed() > Duration::from_secs(10) {
                return Err(Error::Driver("geckodriver failed to start".into()));
            }
            sleep(Duration::from_millis(50));
        }
        let args = if headless { vec!["-headless"] } else { vec![] };
        let response = session.post(
            "",
            json!({"capabilities":{"alwaysMatch":{
                "browserName":"firefox","moz:firefoxOptions":{"args":args}
            }}}),
        )?;
        let id = response["sessionId"].as_str().ok_or(Error::Protocol)?;
        session.url.push_str(&format!("/{id}"));
        session.connected = true;
        Ok(session)
    }

    /// Run the same validated commands as CDP for native language bindings.
    pub fn call(&self, msg: &Value) -> Result<Value> {
        let field = |key: &str| msg[key].as_str().ok_or(Error::Protocol);
        match field("op")? {
            "navigate" => self.post("/url", json!({"url":field("url")?})),
            "title" => self.read_string("/title").map(Value::String),
            "capture_with_source" => Err(Error::UnsupportedCapability),
            "query" => {
                let request = &msg["request"];
                let data = if request["operation"] == "capture"
                    && request["scopes"].as_array().is_none_or(Vec::is_empty)
                {
                    crate::cdp::CAPTURE.to_owned()
                } else {
                    crate::cdp::prepare(&request.to_string())?
                };
                let mut result = self.post(
                    "/execute/sync",
                    json!({"script":crate::SCRIPT,"args":[data]}),
                )?;
                for key in ["items", "owners"] {
                    if let Some(items) = result.get_mut(key).and_then(Value::as_array_mut) {
                        // An entered shadow root has no element reference.
                        for item in items.iter_mut().filter(|item| !item.is_null()) {
                            *item = Value::String(
                                item[crate::ELEMENT].as_str().ok_or(Error::Protocol)?.into(),
                            );
                        }
                    }
                }
                Ok(result)
            }
            op => {
                let id = field("id")?;
                if id.is_empty() || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
                    return Err(Error::Protocol);
                }
                let command = match op {
                    "text" => {
                        return self
                            .read_string(&format!("/element/{id}/text"))
                            .map(Value::String);
                    }
                    // WebDriver invalidates references from replaced documents itself.
                    "current" => return Ok(Value::Bool(true)),
                    "read_value" => {
                        // Password and file values stay protected, as in captures.
                        const READ: &str = "const e = arguments[0]; return {value: \
                            ['input','textarea','select'].includes(e.localName) && \
                            !['password','file'].includes(e.type) ? e.value : null};";
                        return self.post(
                            "/execute/sync",
                            json!({"script":READ,"args":[{(crate::ELEMENT):id}]}),
                        );
                    }
                    "perform" => match prediq::Action::from_json(field("command")?)? {
                        prediq::Action::Click => "click",
                        prediq::Action::Clear => "clear",
                        prediq::Action::Fill(text) => return self.fill(id, &text),
                    },
                    "value" | "click" | "clear" => op,
                    _ => return Err(Error::Protocol),
                };
                let args = if command == "value" {
                    json!({"text":field("text")?})
                } else {
                    json!({})
                };
                self.post(&format!("/element/{id}/{command}"), args)
                    .map_err(|e| match e {
                        Error::Driver(_) => e,
                        _ => Error::ActionOutcomeUnknown,
                    })
            }
        }
    }

    pub(crate) fn fill(&self, id: &str, text: &str) -> Result<Value> {
        // Send once. A driver error could contain the submitted text.
        const EDIT: &str = concat!(
            include_str!("../../../browser-runtime/edit.js"),
            "return editControl(arguments[0], 'fill', {text:arguments[1]});"
        );
        let result = self
            .post(
                "/execute/sync",
                json!({"script":EDIT,"args":[{(crate::ELEMENT):id},text]}),
            )
            .map_err(|_| Error::ActionOutcomeUnknown)?;
        if result == true {
            return Ok(result);
        }
        Err(match result["error"].as_str() {
            Some("StaleSnapshot") => Error::StaleSnapshot,
            Some("Disabled") => Error::Disabled,
            Some("NotEditable") => Error::NotEditable,
            Some("NotVisible") => Error::NotVisible,
            _ => Error::ActionOutcomeUnknown,
        })
    }

    pub(crate) fn post(&self, path: &str, body: Value) -> Result<Value> {
        let response = self
            .agent
            .post(format!("{}{path}", self.url))
            .send_json(body)?;
        let ok = response.status().is_success();
        let mut reply: Value = response
            .into_body()
            .into_with_config()
            .limit(80 * 1024 * 1024)
            .read_json()?;
        let value = reply.get_mut("value").ok_or(Error::Protocol)?.take();
        if !ok {
            return Err(Error::Driver(format!(
                "{}: {}",
                value["error"], value["message"]
            )));
        }
        Ok(value)
    }
    pub(crate) fn read_string(&self, path: &str) -> Result<String> {
        let mut response = self.agent.get(format!("{}{path}", self.url)).call()?;
        let reply: Value = response.body_mut().read_json()?;
        reply["value"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| Error::Driver(reply["value"]["error"].to_string()))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.connected {
            let _ = self.agent.delete(&self.url).call();
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
