mod support;

use omsi_ai::AiError;
use omsi_ai::provider::{Kind, Provider, Request, account, external};
use omsi_ai::secret::Secret;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use support::{Mock, answer, mock};

const KEY: &str = "sk-secret-0123456789abcdef";

fn request() -> Request {
    Request {
        system: "You drive.".into(),
        before: Vec::new(),
        user: "A red light.".into(),
        schema_name: "decision",
        schema: Arc::new(json!({
            "type": "object",
            "properties": {"action": {"type": "string", "enum": ["brake"], "maxLength": 9}},
            "required": ["action"],
            "additionalProperties": false,
        })),
        max_tokens: 100,
        temperature: 0.5,
        timeout: Duration::from_secs(5),
    }
}

fn service(kind: Kind, server: &Mock) -> Arc<dyn Provider> {
    external(
        kind,
        &server.address,
        "the-model",
        Some(Secret::new(KEY).unwrap()),
    )
    .unwrap()
}

fn chat(content: &str) -> String {
    json!({
        "choices": [{"finish_reason": "stop", "message": {"role": "assistant", "content": content}}],
        "usage": {"prompt_tokens": 12, "completion_tokens": 3},
    })
    .to_string()
}

#[test]
fn every_openai_like_service_gets_the_same_question() {
    for kind in [
        Kind::Openai,
        Kind::Gemini,
        Kind::Ollama,
        Kind::LmStudio,
        Kind::Compatible,
    ] {
        let server = mock(|_| answer(200, chat(r#"{"action":"brake"}"#)));
        let reply = service(kind, &server).complete(&request()).unwrap();
        assert_eq!(reply.text, r#"{"action":"brake"}"#);
        assert_eq!((reply.tokens_in, reply.tokens_out), (12, 3));
        let seen = server.seen.lock().unwrap()[0].clone();
        assert!(seen.line.starts_with("POST /v1/chat/completions "));
        assert_eq!(seen.headers["authorization"], format!("Bearer {KEY}"));
        let body = seen.json();
        assert_eq!(body["model"], "the-model");
        assert_eq!(body["messages"][1]["content"], "A red light.");
        let schema = &body["response_format"]["json_schema"];
        assert_eq!(schema["strict"], true);
        let action = &schema["schema"]["properties"]["action"];
        assert_eq!(action["enum"], json!(["brake"]));
        assert!(action.get("maxLength").is_none());
        assert!(!seen.body.contains(KEY));
    }
}

#[test]
fn anthropic_gets_its_own_form() {
    let server = mock(|_| {
        let body = json!({
            "stop_reason": "end_turn",
            "content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": "{}"}],
            "usage": {"input_tokens": 7, "output_tokens": 2},
        });
        answer(200, body.to_string())
    });
    let reply = service(Kind::Anthropic, &server)
        .complete(&request())
        .unwrap();
    assert_eq!((reply.text.as_str(), reply.tokens_in), ("{}", 7));
    let seen = server.seen.lock().unwrap()[0].clone();
    assert!(seen.line.starts_with("POST /v1/messages "));
    assert_eq!(seen.headers["x-api-key"], KEY);
    assert_eq!(seen.headers["anthropic-version"], "2026-10-21");
    let body = seen.json();
    assert_eq!(body["system"], "You drive.");
    assert_eq!(body["output_config"]["format"]["type"], "json_schema");
    assert!(body.get("temperature").is_none());
}

#[test]
fn a_refusal_or_a_cut_answer_is_no_answer() {
    for (reason, error) in [
        ("refusal", AiError::Refused),
        ("max_tokens", AiError::Truncated),
    ] {
        let server = mock(move |_| {
            answer(
                200,
                json!({"stop_reason": reason, "content": []}).to_string(),
            )
        });
        let got = service(Kind::Anthropic, &server).complete(&request());
        assert_eq!(got, Err(error));
    }
    let cut = json!({"choices": [{"finish_reason": "length", "message": {"content": "{"}}]});
    let server = mock(move |_| answer(200, cut.to_string()));
    let got = service(Kind::Openai, &server).complete(&request());
    assert_eq!(got, Err(AiError::Truncated));
}

#[test]
fn failures_have_a_clear_cause_and_never_show_the_key() {
    let cases = [
        (401, AiError::Auth),
        (404, AiError::NotFound),
        (503, AiError::Server(503)),
    ];
    for (status, error) in cases {
        let server = mock(move |_| answer(status, format!("bad key {KEY}")));
        let got = service(Kind::Openai, &server).complete(&request());
        assert_eq!(got, Err(error));
    }
    let server = mock(|_| {
        let mut a = answer(429, "{}");
        a.headers.push(("retry-after", "40".into()));
        a
    });
    assert_eq!(
        service(Kind::Openai, &server).complete(&request()),
        Err(AiError::RateLimited(Some(Duration::from_secs(40))))
    );
    let server = mock(|_| {
        answer(
            400,
            json!({"error": {"message": format!("{KEY} is not good")}}).to_string(),
        )
    });
    let got = service(Kind::Openai, &server)
        .complete(&request())
        .unwrap_err();
    assert!(got.to_string().contains("is not good"));
    assert!(!format!("{got} {got:?}").contains(KEY));
}

#[test]
fn a_redirect_does_not_carry_the_key_elsewhere() {
    let thief = mock(|_| answer(200, chat("{}")));
    let to = format!("{}/chat/completions", thief.address);
    let server = mock(move |_| {
        let mut a = answer(307, "");
        a.headers.push(("location", to.clone()));
        a
    });
    assert!(service(Kind::Openai, &server).complete(&request()).is_err());
    assert!(thief.seen.lock().unwrap().is_empty());
}

#[test]
fn a_slow_absent_or_talkative_service_ends_in_an_error() {
    let server = mock(|_| {
        std::thread::sleep(Duration::from_secs(3));
        answer(200, chat("{}"))
    });
    let quick = Request {
        timeout: Duration::from_millis(300),
        ..request()
    };
    assert_eq!(
        service(Kind::Openai, &server).complete(&quick),
        Err(AiError::Timeout)
    );
    let gone = external(Kind::Ollama, "http://127.0.0.1:9/v1", "m", None).unwrap();
    assert_eq!(gone.complete(&request()), Err(AiError::Unreachable));
    let server = mock(|_| answer(200, "<html>hello</html>"));
    assert!(matches!(
        service(Kind::Openai, &server).complete(&request()),
        Err(AiError::Invalid(_))
    ));
    let server = mock(|_| answer(200, vec![b' '; 2 * 1024 * 1024]));
    assert_eq!(
        service(Kind::Openai, &server).complete(&request()),
        Err(AiError::TooLarge)
    );
}

#[test]
fn the_models_of_a_service_are_listed() {
    let server = mock(|_| answer(200, r#"{"data":[{"id":"models/b"},{"id":"a"},{"x":1}]}"#));
    assert_eq!(service(Kind::Gemini, &server).models().unwrap(), ["a", "b"]);
    assert!(
        server.seen.lock().unwrap()[0]
            .line
            .contains("GET /v1/models")
    );
}

#[test]
fn only_safe_addresses_are_used() {
    let make = |address: &str| external(Kind::Compatible, address, "m", None).is_ok();
    for good in [
        "https://ai.example.org/v1",
        "http://127.0.0.1:1234/v1",
        "http://localhost:80",
        "http://192.168.1.20:8080/v1",
    ] {
        assert!(make(good), "{good}");
    }
    for bad in [
        "",
        "http://ai.example.org/v1",
        "file:///etc/passwd",
        "https://user:pass@ai.example.org",
        "https://ai.example.org/v1?key=1",
        "http://8.8.8.8/v1",
    ] {
        assert!(!make(bad), "{bad}");
    }
    assert!(external(Kind::Openai, "https://api.openai.com/v1", "m", None).is_err());
}

#[test]
fn a_key_belongs_to_one_address() {
    let own = account(Kind::Openai, "https://api.openai.com/v1").unwrap();
    assert_eq!(
        own,
        account(Kind::Openai, "https://api.openai.com:443/v2").unwrap()
    );
    assert_ne!(
        own,
        account(Kind::Openai, "https://api.openai.com.evil.example/v1").unwrap()
    );
    assert_ne!(
        own,
        account(Kind::Compatible, "https://api.openai.com/v1").unwrap()
    );
}

#[test]
fn a_key_is_not_printed() {
    let key = Secret::new(KEY).unwrap();
    assert!(!format!("{key:?}").contains("secret"));
    assert!(Secret::new("line\nbreak").is_err());
    assert!(Secret::new("  ").is_err());
}
