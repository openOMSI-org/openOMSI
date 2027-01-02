use super::{Provider, Reply, Request};
use crate::http::Client;
use crate::secret::Secret;
use crate::{AiError, schema};
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

const VERSION: &str = "2026-10-21";
/// Room for the thinking that current models always do before they answer.
const MIN_TOKENS: u32 = 4096;

pub struct Anthropic {
    client: Client,
    model: String,
}

impl Anthropic {
    pub fn new(url: Url, model: &str, key: Option<Secret>) -> Anthropic {
        let mut headers = vec![("anthropic-version", VERSION.to_string())];
        headers.extend(key.map(|k| ("x-api-key", k.reveal().to_string())));
        Anthropic {
            client: Client::new(url, headers),
            model: model.to_string(),
        }
    }

    fn body(&self, request: &Request) -> Value {
        let mut output = json!({
            "format": {"type": "json_schema", "schema": schema::without_limits(&request.schema)},
        });
        if !self.model.contains("-4-5") {
            output["effort"] = json!("low");
        }
        json!({
            "model": self.model,
            "max_tokens": request.max_tokens.max(MIN_TOKENS),
            "system": request.system,
            "messages": [{"role": "user", "content": request.user}],
            "output_config": output,
        })
    }
}

impl Provider for Anthropic {
    fn complete(&self, request: &Request) -> Result<Reply, AiError> {
        let answer = self
            .client
            .post("messages", &self.body(request), request.timeout)?;
        match answer["stop_reason"].as_str() {
            Some("refusal") => return Err(AiError::Refused),
            Some("max_tokens") => return Err(AiError::Truncated),
            Some("schema_enforcement_failed") => {
                return Err(AiError::Invalid("it does not follow the schema".into()));
            }
            _ => {}
        }
        let text: String = answer["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|block| block["type"] == "text")
            .filter_map(|block| block["text"].as_str())
            .collect();
        if text.is_empty() {
            return Err(AiError::Invalid("the answer has no text".into()));
        }
        Ok(Reply {
            text,
            tokens_in: answer["usage"]["input_tokens"].as_u64().unwrap_or(0),
            tokens_out: answer["usage"]["output_tokens"].as_u64().unwrap_or(0),
        })
    }

    fn models(&self) -> Result<Vec<String>, AiError> {
        let answer = self
            .client
            .get("models?limit=100", Duration::from_secs(15))?;
        Ok(super::names(&answer, |id| id))
    }
}
