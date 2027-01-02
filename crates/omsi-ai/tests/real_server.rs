use omsi_ai::catalogue::{self, Engine};
use omsi_ai::provider::{Provider, Request};
use omsi_ai::server::{Launch, LocalServer};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Asks the engine and the first own model that are in the settings folder (`OMSI_USER_DIR`).
#[test]
#[ignore = "needs the llama.cpp engine archive or install and a .gguf file in the settings folder"]
fn the_real_engine_answers_in_the_asked_form() {
    let archive = Engine::Words.item().unwrap().to;
    if archive.is_file() {
        Engine::Words.install(&archive).unwrap();
    }
    let (id, _) = catalogue::own_models().swap_remove(0);
    for gpu in [false, true] {
        let server = LocalServer::new(Launch {
            program: Engine::Words.program().unwrap(),
            model: catalogue::model_path(&id).unwrap(),
            threads: 2,
            gpu,
            slots: 2,
            log: catalogue::folder().map(|f| f.join("server.log")),
        });
        let schema = json!({
            "type": "object",
            "properties": {"action": {"type": "string", "enum": ["brake", "wait"]}},
            "required": ["action"],
            "additionalProperties": false,
        });
        let request = Request {
            system: "Answer.".into(),
            before: Vec::new(),
            user: "Red light.".into(),
            schema_name: "decision",
            schema: Arc::new(schema.clone()),
            max_tokens: 60,
            temperature: 0.2,
            timeout: Duration::from_secs(60),
        };
        let since = Instant::now();
        server.complete(&request).map(|_| ()).unwrap();
        let first = since.elapsed();
        let since = Instant::now();
        let reply = server.complete(&request).unwrap();
        println!(
            "gpu {gpu}: start {first:?}, then {:?}: {reply:?}",
            since.elapsed()
        );
        omsi_ai::schema::parse(&reply.text, &schema).unwrap();
    }
}
