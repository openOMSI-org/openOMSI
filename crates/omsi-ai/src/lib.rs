//! Everything between openOMSI and a language model. `docs/AI.md` explains the whole.

pub mod archive;
pub mod catalogue;
pub mod child;
pub mod config;
pub mod download;
pub mod engine;
pub mod hardware;
pub mod http;
pub mod provider;
pub mod schema;
pub mod secret;
pub mod server;
pub mod speech;
pub mod text;

use std::fmt;
use std::time::Duration;

/// Why a request gave no answer. Its text never holds a key or the text of a prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiError {
    Setup(String),
    Unreachable,
    Timeout,
    Auth,
    NotFound,
    RateLimited(Option<Duration>),
    Server(u16),
    Rejected(u16, String),
    TooLarge,
    Invalid(String),
    Refused,
    Truncated,
    Cancelled,
    Busy,
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AiError::Setup(what) => f.write_str(what),
            AiError::Unreachable => f.write_str("the AI service cannot be reached"),
            AiError::Timeout => f.write_str("the AI service took too long"),
            AiError::Auth => f.write_str("the AI service did not accept the API key"),
            AiError::NotFound => f.write_str("the AI service does not know this address or model"),
            AiError::RateLimited(_) => f.write_str("the AI service asks for fewer requests"),
            AiError::Server(status) => write!(f, "the AI service failed (HTTP {status})"),
            AiError::Rejected(status, why) if why.is_empty() => {
                write!(f, "the AI service refused the request (HTTP {status})")
            }
            AiError::Rejected(status, why) => {
                write!(
                    f,
                    "the AI service refused the request (HTTP {status}): {why}"
                )
            }
            AiError::TooLarge => f.write_str("the answer was too large"),
            AiError::Invalid(why) => write!(f, "the answer was not valid: {why}"),
            AiError::Refused => f.write_str("the model declined to answer"),
            AiError::Truncated => f.write_str("the answer was cut off"),
            AiError::Cancelled => f.write_str("cancelled"),
            AiError::Busy => f.write_str("too many requests are waiting"),
        }
    }
}

impl std::error::Error for AiError {}

impl AiError {
    /// Whether the service itself is at fault, so that asking again at once is pointless.
    pub fn is_outage(&self) -> bool {
        !matches!(
            self,
            AiError::Invalid(_)
                | AiError::Refused
                | AiError::Truncated
                | AiError::Cancelled
                | AiError::Busy
        )
    }
}
