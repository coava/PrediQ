//! The only unsafe boundary. .NET owns one SafeHandle per session and releases
//! each UTF-8 response with the same Rust allocator.
use prediq_browser::{
    Error, FirefoxSession, Result, Source,
    cdp::{CAPTURE, Cdp},
};
use serde_json::{Value, json};
use std::{
    ffi::{CStr, CString, c_char},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Mutex,
};

pub enum Backend {
    Chrome(Box<Cdp>),
    Firefox(Box<FirefoxSession>),
}
type Handle = Mutex<Backend>;

/// A capture without scopes uses one fixed request. Others enter a boundary first.
fn whole_document(request: &Value) -> bool {
    request["operation"] == "capture" && request["scopes"].as_array().is_none_or(Vec::is_empty)
}

fn reply(f: impl FnOnce() -> Result<Value>) -> *mut c_char {
    let response = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(data)) => json!({"data":data}),
        Ok(Err(err)) => json!({"error":err.diagnostic(),"message":err.to_string()}),
        Err(_) => json!({"error":{"version":1,"code":"NativeFailure"}}),
    };
    CString::new(response.to_string())
        .expect("escaped JSON")
        .into_raw()
}

/// Run the same offline verifier from .NET. No browser handle or executable input.
/// # Safety
/// Input must point to a live NUL-terminated UTF-8 JSON string for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn prediq_offline_v1(input: *const c_char) -> *mut c_char {
    reply(|| {
        let raw = unsafe { CStr::from_ptr(input) };
        let msg: Value = serde_json::from_slice(raw.to_bytes()).map_err(|_| Error::Protocol)?;
        let field = |name: &str| msg[name].as_str().ok_or(Error::Protocol);
        let op = field("op")?;
        if op == "semantic" {
            let request: prediq::semantic::Request =
                serde_json::from_value(msg).map_err(|_| Error::Protocol)?;
            if request.version != 1 {
                return Err(prediq::Error::ProtocolMismatch(request.version).into());
            }
            return prediq::semantic::resolve(
                &request.nodes,
                &request.scopes,
                &request.predicate,
                request.unique,
            )
            .map(|indices| json!(indices))
            .map_err(Error::Semantic);
        }
        if op == "codegen" {
            let raw = field("query")?;
            let code = match field("language")? {
                "rust" => prediq::codegen::rust(&prediq::Request::from_json(raw)?)?,
                "csharp" => prediq::codegen::csharp(&prediq::Request::from_json(raw)?)?,
                "rust_projected" => {
                    prediq::codegen::rust_projected(&prediq::ProjectedRequest::from_json(raw)?)?
                }
                "csharp_projected" => {
                    prediq::codegen::csharp_projected(&prediq::ProjectedRequest::from_json(raw)?)?
                }
                _ => return Err(Error::Protocol),
            };
            return Ok(Value::String(code));
        }
        if op == "validate_action" {
            return Ok(Value::String(
                prediq::Action::from_json(field("command")?)?.to_json(),
            ));
        }
        if op == "prepare" {
            return Ok(Value::String(prediq_browser::cdp::prepare(field(
                "query",
            )?)?));
        }
        if op == "query" {
            let raw = field("query")?;
            let canonical = match prediq::Request::from_json(raw) {
                Ok(query) => query.to_json()?,
                Err(original) => match prediq::ProjectedRequest::from_json(raw) {
                    Ok(query) => query.to_json()?,
                    Err(_) => return Err(original.into()),
                },
            };
            return Ok(Value::String(canonical));
        }
        let snapshot = prediq::Snapshot::from_json(field("snapshot")?, prediq::Limits::default())?;
        match op {
            "normalize" => Ok(Value::String(snapshot.to_json())),
            "replay" => Ok(snapshot.replay(field("query")?)?),
            "check" => Ok(Value::Bool(
                snapshot.check_answer(field("query")?, &msg["answer"])?,
            )),
            _ => Err(Error::Protocol),
        }
    })
}

/// # Safety
/// out must point to a writable pointer. The caller must close a successful handle once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn prediq_open_v1(headless: i32, out: *mut *mut Handle) -> *mut c_char {
    reply(|| {
        let session = Backend::Chrome(Box::new(Cdp::launch(headless != 0)?));
        unsafe { out.write(Box::into_raw(Box::new(Mutex::new(session)))) };
        Ok(Value::Null)
    })
}

/// # Safety
/// driver must be a live NUL-terminated UTF-8 path. out must be writable.
/// Close the returned handle exactly once with prediq_close_v1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn prediq_open_firefox_v1(
    driver: *const c_char,
    headless: i32,
    out: *mut *mut Handle,
) -> *mut c_char {
    reply(|| {
        let path = unsafe { CStr::from_ptr(driver) }
            .to_str()
            .map_err(|_| Error::Protocol)?;
        let firefox = FirefoxSession::firefox(path.as_ref(), headless != 0)?;
        let session = Backend::Firefox(Box::new(firefox));
        unsafe { out.write(Box::into_raw(Box::new(Mutex::new(session)))) };
        Ok(Value::Null)
    })
}

/// # Safety
/// handle must be live throughout the call. Input is a NUL-terminated UTF-8 JSON string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn prediq_call_v1(
    handle: *const Handle,
    input: *const c_char,
) -> *mut c_char {
    reply(|| {
        let raw = unsafe { CStr::from_ptr(input) };
        let msg: Value = serde_json::from_slice(raw.to_bytes()).map_err(|_| Error::Protocol)?;
        let field = |name: &str| msg[name].as_str().ok_or(Error::Protocol);
        let mut session = unsafe { &*handle }.lock().map_err(|_| Error::Protocol)?;
        let session = match &mut *session {
            Backend::Chrome(cdp) => cdp,
            Backend::Firefox(firefox) => return firefox.call(&msg),
        };
        match field("op")? {
            "navigate" => {
                session.navigate(field("url")?)?;
                Ok(Value::Null)
            }
            "title" => session.title().map(Value::String),
            "capture_with_source" => {
                let locator = field("locator")?.to_owned();
                let source = match field("kind")? {
                    "CSS" => Source::Css(locator),
                    "XPath" => Source::XPath(locator),
                    _ => return Err(Error::Protocol),
                };
                let result = session.capture_with_source(&source)?;
                if let Some(reason) = result["error"].as_str()
                    && reason != "SnapshotLimit"
                {
                    return Err(Error::Cdp(reason.into()));
                }
                Ok(result)
            }
            "query" if whole_document(&msg["request"]) => session.query(CAPTURE),
            "query" => session.query(&msg["request"].to_string()),
            "perform" => {
                let action = prediq::Action::from_json(field("command")?)?;
                session.perform(field("id")?, &action)?;
                Ok(Value::Null)
            }
            "current" => session.current(field("id")?).map(Value::Bool),
            op @ ("click" | "clear" | "text" | "read_value" | "value") => {
                session.element(op, field("id")?, msg["text"].as_str().unwrap_or_default())
            }
            _ => Err(Error::Protocol),
        }
    })
}

/// # Safety
/// The argument must be a live handle returned by open with no more calls in progress.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn prediq_close_v1(handle: *mut Handle) {
    let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(handle) })));
}

/// # Safety
/// The argument must be one unfreed response returned by open or call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn prediq_free_v1(ptr: *mut c_char) {
    drop(unsafe { CString::from_raw(ptr) });
}
