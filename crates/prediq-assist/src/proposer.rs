//! The only part that talks to a language model. Everything it returns is
//! untrusted text until the verifier has replayed it.
use crate::{Error, Result};
use serde::Serialize;
use serde_json::{Value, json, value::RawValue};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Clone, Debug, Serialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
        }
    }
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
        }
    }
}

/// Turns a conversation into one candidate query. `schema` is the text of the JSON
/// Schema the reply must satisfy; implementations should enforce it while decoding
/// when the backend supports that. It is text because property order matters to
/// grammar-constrained decoders: forward it without re-sorting its keys. Transport failures are errors. A wrong or malformed
/// query is not: the verifier reports it back to the model.
pub trait QueryProposer {
    fn propose(&self, messages: &[Message], schema: &str) -> Result<String>;
    /// Settings that shape proposals, recorded with every run.
    fn describe(&self) -> Value {
        Value::Null
    }
}

impl<P: QueryProposer + ?Sized> QueryProposer for &P {
    fn propose(&self, messages: &[Message], schema: &str) -> Result<String> {
        (**self).propose(messages, schema)
    }
    fn describe(&self) -> Value {
        (**self).describe()
    }
}

impl<P: QueryProposer + ?Sized> QueryProposer for Box<P> {
    fn propose(&self, messages: &[Message], schema: &str) -> Result<String> {
        (**self).propose(messages, schema)
    }
    fn describe(&self) -> Value {
        (**self).describe()
    }
}

/// An API key that never appears in `Debug` output, logs or run records.
#[derive(Clone)]
pub struct ApiKey(String);

impl ApiKey {
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }
    /// Read a key from an environment variable, never from code or arguments.
    pub fn from_env(var: &str) -> Result<Self> {
        match std::env::var(var) {
            Ok(key) if !key.trim().is_empty() => Ok(Self(key.trim().to_owned())),
            _ => Err(Error::Task(format!(
                "environment variable {var} is not set"
            ))),
        }
    }
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

#[derive(Clone, Debug)]
pub struct ProposerConfig {
    /// Short name recorded with each run: `local`, `openai`, `nvidia` or `custom`.
    pub provider: String,
    /// Base URL including `/v1`, for example `http://127.0.0.1:8080/v1`.
    pub base_url: String,
    pub model: String,
    pub api_key: Option<ApiKey>,
    /// `None` leaves the server default; some reasoning models accept no other value.
    pub temperature: Option<f64>,
    pub max_tokens: u32,
    /// Request field for `max_tokens`: OpenAI uses `max_completion_tokens`.
    pub max_tokens_field: String,
    /// Ask Qwen-style chat templates to skip their reasoning phase (llama-server only).
    pub disable_thinking: bool,
    pub timeout: Duration,
}

impl Default for ProposerConfig {
    fn default() -> Self {
        Self::local()
    }
}

impl ProposerConfig {
    /// llama-server on this machine.
    pub fn local() -> Self {
        Self {
            provider: "local".into(),
            base_url: "http://127.0.0.1:8080/v1".into(),
            model: "qwen3.5-9b".into(),
            api_key: None,
            temperature: Some(0.2),
            max_tokens: 1024,
            max_tokens_field: "max_tokens".into(),
            disable_thinking: true,
            timeout: Duration::from_secs(300),
        }
    }

    /// OpenAI's API. The key comes from `OPENAI_API_KEY`.
    pub fn openai(model: impl Into<String>) -> Result<Self> {
        Ok(Self {
            provider: "openai".into(),
            base_url: "https://api.openai.com/v1".into(),
            model: model.into(),
            api_key: Some(ApiKey::from_env("OPENAI_API_KEY")?),
            temperature: None,
            max_tokens: 8192,
            max_tokens_field: "max_completion_tokens".into(),
            disable_thinking: false,
            timeout: Duration::from_secs(300),
        })
    }

    /// NVIDIA's hosted model catalog. The key comes from `NVIDIA_API_KEY`.
    pub fn nvidia(model: impl Into<String>) -> Result<Self> {
        Ok(Self {
            provider: "nvidia".into(),
            base_url: "https://integrate.api.nvidia.com/v1".into(),
            model: model.into(),
            api_key: Some(ApiKey::from_env("NVIDIA_API_KEY")?),
            temperature: Some(0.2),
            max_tokens: 8192,
            max_tokens_field: "max_tokens".into(),
            disable_thinking: false,
            timeout: Duration::from_secs(300),
        })
    }
}

/// Any server with an OpenAI-style `/chat/completions` endpoint and JSON Schema
/// response formats: llama.cpp `llama-server`, Ollama, vLLM, OpenAI or NVIDIA.
pub struct OpenAiCompatible {
    config: ProposerConfig,
    agent: ureq::Agent,
}

impl OpenAiCompatible {
    pub fn new(config: ProposerConfig) -> Self {
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .timeout_global(Some(config.timeout))
            .build()
            .into();
        Self { config, agent }
    }

    pub fn config(&self) -> &ProposerConfig {
        &self.config
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.config.base_url.trim_end_matches('/'))
    }

    fn authorized<B>(&self, request: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        match &self.config.api_key {
            Some(ApiKey(key)) => request.header("Authorization", &format!("Bearer {key}")),
            None => request,
        }
    }

    fn read(&self, url: &str, mut response: ureq::http::Response<ureq::Body>) -> Result<Value> {
        let status = response.status();
        if !status.is_success() {
            let detail = response.body_mut().read_to_string().unwrap_or_default();
            return Err(Error::Transport(format!(
                "{url}: HTTP {status}: {}",
                detail.chars().take(800).collect::<String>()
            )));
        }
        response
            .body_mut()
            .read_json()
            .map_err(|e| Error::Transport(format!("{url}: {e}")))
    }

    /// Model names the server offers, from `GET /models`.
    pub fn list_models(&self) -> Result<Vec<String>> {
        let url = self.url("models");
        let response = self
            .authorized(self.agent.get(&url))
            .call()
            .map_err(|e| Error::Transport(format!("{url}: {e}")))?;
        let reply = self.read(&url, response)?;
        let mut names: Vec<String> = reply["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["id"].as_str().map(str::to_owned))
            .collect();
        names.sort();
        Ok(names)
    }

    fn body(&self, messages: &[Message], schema: &str) -> Result<String> {
        let schema: &RawValue = serde_json::from_str(schema)
            .map_err(|e| Error::Task(format!("response schema is not JSON: {e}")))?;
        let body = ChatRequest {
            model: &self.config.model,
            messages,
            temperature: self.config.temperature,
            response_format: ResponseFormat {
                kind: "json_schema",
                json_schema: NamedSchema {
                    name: "prediq_query",
                    strict: true,
                    schema,
                },
            },
            chat_template_kwargs: self
                .config
                .disable_thinking
                .then(|| json!({"enable_thinking": false})),
        };
        let mut text = serde_json::to_string(&body).expect("serializable request");
        // The token limit's field name differs by provider. Append it as the last
        // field so the schema above stays raw text.
        text.pop();
        text.push_str(&format!(
            ",{}:{}}}",
            serde_json::to_string(&self.config.max_tokens_field).expect("field name"),
            self.config.max_tokens
        ));
        Ok(text)
    }
}

/// The schema stays raw text so its key order reaches the server unchanged.
#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [Message],
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    response_format: ResponseFormat<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chat_template_kwargs: Option<Value>,
}

#[derive(Serialize)]
struct ResponseFormat<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    json_schema: NamedSchema<'a>,
}

#[derive(Serialize)]
struct NamedSchema<'a> {
    name: &'a str,
    strict: bool,
    schema: &'a RawValue,
}

impl QueryProposer for OpenAiCompatible {
    /// Recorded with every run. Never includes the API key.
    fn describe(&self) -> Value {
        json!({
            "backend": "openai-compatible",
            "provider": self.config.provider,
            "base_url": self.config.base_url,
            "model": self.config.model,
            "temperature": self.config.temperature,
            "max_tokens": self.config.max_tokens,
            "thinking": !self.config.disable_thinking,
        })
    }

    fn propose(&self, messages: &[Message], schema: &str) -> Result<String> {
        let url = self.url("chat/completions");
        let response = self
            .authorized(self.agent.post(&url))
            .header("Content-Type", "application/json")
            .send(self.body(messages, schema)?)
            .map_err(|e| Error::Transport(format!("{url}: {e}")))?;
        let reply = self.read(&url, response)?;
        reply["choices"][0]["message"]["content"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| Error::Response(reply.to_string().chars().take(800).collect()))
    }
}
