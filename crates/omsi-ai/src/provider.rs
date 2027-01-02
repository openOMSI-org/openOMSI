pub mod anthropic;
pub mod openai;

use crate::config::{Config, Source};
use crate::secret::{self, Secret};
use crate::{AiError, http};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Openai,
    Anthropic,
    Gemini,
    Ollama,
    LmStudio,
    Compatible,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Openai,
        Kind::Anthropic,
        Kind::Gemini,
        Kind::Ollama,
        Kind::LmStudio,
        Kind::Compatible,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Openai => "openai",
            Kind::Anthropic => "anthropic",
            Kind::Gemini => "gemini",
            Kind::Ollama => "ollama",
            Kind::LmStudio => "lm_studio",
            Kind::Compatible => "compatible",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Openai => "OpenAI",
            Kind::Anthropic => "Anthropic",
            Kind::Gemini => "Google Gemini",
            Kind::Ollama => "Ollama",
            Kind::LmStudio => "LM Studio",
            Kind::Compatible => "OpenAI-compatible",
        }
    }

    pub fn default_endpoint(self) -> &'static str {
        match self {
            Kind::Openai => "https://api.openai.com/v1",
            Kind::Anthropic => "https://api.anthropic.com/v1",
            Kind::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Kind::Ollama => "http://127.0.0.1:11434/v1",
            Kind::LmStudio => "http://127.0.0.1:1234/v1",
            Kind::Compatible => "",
        }
    }

    pub fn needs_key(self) -> bool {
        matches!(self, Kind::Openai | Kind::Anthropic | Kind::Gemini)
    }
}

/// One question to a model, the same for every provider.
#[derive(Clone, Debug)]
pub struct Request {
    pub system: String,
    /// What was said before: the other side's words, and the model's answer to them.
    pub before: Vec<(String, String)>,
    pub user: String,
    pub schema_name: &'static str,
    pub schema: Arc<Value>,
    pub max_tokens: u32,
    pub temperature: f32,
    pub timeout: Duration,
}

impl Request {
    /// The conversation in the form that every service takes, without the system's words.
    fn messages(&self) -> Vec<Value> {
        let say = |role: &str, text: &str| json!({"role": role, "content": text});
        let mut list = Vec::new();
        for (theirs, answer) in &self.before {
            list.extend([say("user", theirs), say("assistant", answer)]);
        }
        list.push(say("user", &self.user));
        list
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
}

pub trait Provider: Send + Sync {
    fn complete(&self, request: &Request) -> Result<Reply, AiError>;

    fn models(&self) -> Result<Vec<String>, AiError>;

    /// Ends what the provider runs itself, so that a waiting request returns at once.
    fn stop(&self) {}
}

/// Where the key of a service is kept: a changed address never receives the old key.
pub fn account(kind: Kind, address: &str) -> Result<String, AiError> {
    let url = http::address(address)?;
    let host = url.host_str().unwrap_or_default();
    let port = url.port_or_known_default().unwrap_or_default();
    Ok(format!("{}@{host}:{port}", kind.id()))
}

/// The service `kind` at `address`.
pub fn external(
    kind: Kind,
    address: &str,
    model: &str,
    key: Option<Secret>,
) -> Result<Arc<dyn Provider>, AiError> {
    let url = http::address(address)?;
    if kind.needs_key() && key.is_none() {
        return Err(AiError::Setup(format!("{} needs an API key", kind.name())));
    }
    Ok(match kind {
        Kind::Anthropic => Arc::new(anthropic::Anthropic::new(url, model, key)),
        _ => Arc::new(openai::OpenAi::new(kind, url, model, key)),
    })
}

/// The provider of `config` with `model`, which may be another one for cars and passengers.
pub fn from_config(config: &Config, model: &str, slots: u32) -> Result<Arc<dyn Provider>, AiError> {
    if model.is_empty() {
        return Err(AiError::Setup("no model is chosen".into()));
    }
    match config.source {
        Source::Local => crate::server::provider(config, model, slots),
        Source::External => {
            let chosen = &config.external;
            let account = account(chosen.provider, chosen.address())?;
            external(
                chosen.provider,
                chosen.address(),
                model,
                secret::load(&account),
            )
        }
    }
}

fn names(answer: &Value, tidy: impl Fn(&str) -> &str) -> Vec<String> {
    let mut names: Vec<String> = answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        .map(|id| crate::text::quoted(tidy(id), 200))
        .filter(|id| !id.is_empty())
        .take(500)
        .collect();
    names.sort();
    names
}
