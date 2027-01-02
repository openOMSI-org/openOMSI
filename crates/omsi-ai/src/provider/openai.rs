use super::{Kind, Provider, Reply, Request};
use crate::http::Client;
use crate::secret::Secret;
use crate::{AiError, schema};
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

/// The chat interface of OpenAI, which Gemini, Ollama, LM Studio and llama.cpp offer as well.
pub struct OpenAi {
    kind: Kind,
    own_server: bool,
    client: Client,
    model: String,
}

impl OpenAi {
    pub fn new(kind: Kind, url: Url, model: &str, key: Option<Secret>) -> OpenAi {
        let headers = key
            .map(|k| ("authorization", format!("Bearer {}", k.reveal())))
            .into_iter()
            .collect();
        OpenAi {
            kind,
            own_server: false,
            client: Client::new(url, headers),
            model: model.to_string(),
        }
    }

    /// The llama.cpp server that openOMSI started itself.
    pub fn own_server(url: Url, model: &str, key: Secret) -> OpenAi {
        OpenAi {
            own_server: true,
            ..OpenAi::new(Kind::Compatible, url, model, Some(key))
        }
    }

    fn body(&self, request: &Request) -> Value {
        let rules = if self.own_server {
            (*request.schema).clone()
        } else {
            schema::without_limits(&request.schema)
        };
        let mut messages = vec![json!({"role": "system", "content": request.system})];
        messages.extend(request.messages());
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "response_format": {
                "type": "json_schema",
                "json_schema": {"name": request.schema_name, "strict": true, "schema": rules},
            },
        });
        match self.kind {
            Kind::Openai => {
                body["max_completion_tokens"] = json!(request.max_tokens.max(1024));
            }
            Kind::Gemini => {
                body["max_tokens"] = json!(request.max_tokens.max(1024));
                body["reasoning_effort"] = json!("low");
            }
            _ => {
                body["max_tokens"] = json!(request.max_tokens);
                body["temperature"] = json!(request.temperature);
            }
        }
        if self.kind == Kind::Ollama {
            body["reasoning_effort"] = json!("none");
        }
        if self.own_server {
            body["chat_template_kwargs"] = json!({"enable_thinking": false});
            body["cache_prompt"] = json!(true);
        }
        body
    }
}

impl Provider for OpenAi {
    fn complete(&self, request: &Request) -> Result<Reply, AiError> {
        let answer = self
            .client
            .post("chat/completions", &self.body(request), request.timeout)?;
        let choice = &answer["choices"][0];
        if choice["message"]["refusal"]
            .as_str()
            .is_some_and(|r| !r.is_empty())
        {
            return Err(AiError::Refused);
        }
        match choice["finish_reason"].as_str() {
            Some("length") => return Err(AiError::Truncated),
            Some("content_filter") => return Err(AiError::Refused),
            _ => {}
        }
        let text = choice["message"]["content"]
            .as_str()
            .ok_or_else(|| AiError::Invalid("the answer has no text".into()))?;
        Ok(Reply {
            text: text.to_string(),
            tokens_in: answer["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
            tokens_out: answer["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        })
    }

    fn models(&self) -> Result<Vec<String>, AiError> {
        let answer = self.client.get("models", Duration::from_secs(15))?;
        Ok(super::names(&answer, |id| {
            id.strip_prefix("models/").unwrap_or(id)
        }))
    }
}
