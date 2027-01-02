use omsi_launcher_api::{Platform, call};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::Duration;

struct Page;
impl Platform for Page {
    fn renderer(&self, _: Value, _: Duration) -> Result<(Value, Vec<u8>), String> {
        Err("no renderer".into())
    }
}

/// An OpenAI-like service that answers every question with the same line.
fn service() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let (mut first, mut length) = (String::new(), 0);
            from.read_line(&mut first).unwrap();
            loop {
                let mut line = String::new();
                from.read_line(&mut line).unwrap();
                match line.to_lowercase().trim().split_once(':') {
                    Some(("content-length", n)) => length = n.trim().parse().unwrap(),
                    Some(_) => {}
                    None => break,
                }
            }
            from.read_exact(&mut vec![0; length]).unwrap();
            let body = if first.contains("/models") {
                json!({"data": [{"id": "tiny"}, {"id": "big"}]})
            } else {
                let line = json!({"line": "Good morning!"}).to_string();
                json!({"choices": [{"message": {"content": line}, "finish_reason": "stop"}]})
            }
            .to_string();
            let head = "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length:";
            let _ = write!(stream, "{head} {}\r\n\r\n{body}", body.len());
        }
    });
    address
}

/// The test runs again in a process of its own, whose settings folder is an empty one.
#[test]
fn the_page_sets_up_a_service_and_tests_it() {
    const INNER: &str = "LLM_TEST_INNER";
    if std::env::var_os(INNER).is_none() {
        let dir = std::env::temp_dir().join(format!("omsi-llm-page-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "the_page_sets_up_a_service_and_tests_it"])
            .env(INNER, "1")
            .env("OMSI_USER_DIR", &dir)
            .output()
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(out.status.success(), "{out:?}");
        return;
    }
    let ask = |cmd: &str, args: Value| call(cmd, &args, &Page);
    let first = ask("llm_state", json!({})).unwrap();
    assert_eq!(first["config"]["enabled"], false);
    assert_eq!(first["services"].as_array().unwrap().len(), 6);
    assert_eq!(first["key"], Value::Null);
    if let Some(local) = first["local"].as_object() {
        assert_eq!(local["engine"]["progress"]["state"], "absent");
        assert!(local["models"].as_array().unwrap().len() >= 3);
        assert!(local["models"][0]["progress"]["state"] == "absent");
    }
    if let Some(speech) = first["speech"].as_object() {
        assert_eq!(speech["engine"]["progress"]["state"], "absent");
        let all: Vec<&Value> = ["voices", "ears"]
            .iter()
            .flat_map(|kind| speech[*kind].as_array().unwrap())
            .collect();
        assert!(all.len() >= 3);
        for model in all {
            assert_eq!(model["progress"]["state"], "absent");
            let free = model["licence"] == "MIT" || model["licence"] == "Apache-2.0";
            assert!(free || model["terms"] != "");
        }
    }
    assert!(ask("llm_test", json!({"passengers": true})).is_err());
    assert!(ask("llm_voice_test", json!({})).is_err());

    let mut config = first["config"].clone();
    config["source"] = json!("external");
    config["external"] = json!({"provider": "compatible", "endpoint": service(), "model": "tiny"});
    config["vehicles"]["interval_s"] = json!(0.001);
    let saved = ask("llm_save", json!({"config": config})).unwrap();
    assert!(saved["config"]["vehicles"]["interval_s"].as_f64().unwrap() >= 1.0);
    assert_eq!(
        ask("llm_models", json!({})).unwrap(),
        json!(["big", "tiny"])
    );
    let tested = ask("llm_test", json!({"passengers": true})).unwrap();
    assert_eq!(tested["line"], "Good morning!");

    config["external"]["endpoint"] = json!("http://example.org/v1");
    ask("llm_save", json!({"config": config})).unwrap();
    assert!(ask("llm_models", json!({})).is_err());
    for id in ["../settings.cfg", "nothing", "file:../x.gguf"] {
        assert!(ask("llm_download", json!({"id": id})).is_err(), "{id}");
        assert!(ask("llm_remove", json!({"id": id})).is_err(), "{id}");
    }
    assert!(ask("llm_key_save", json!({"key": "two\nlines"})).is_err());
    if first["local"].is_object() {
        leftovers_are_shown_and_deleted(&ask);
    }
}

fn leftovers_are_shown_and_deleted(ask: &impl Fn(&str, Value) -> Result<Value, String>) {
    let ai = std::path::PathBuf::from(std::env::var_os("OMSI_USER_DIR").unwrap()).join("ai");
    let files = [
        ("models/mine.gguf", "file:mine.gguf", 3000),
        ("models/gone.gguf.part", "file:gone.gguf.part", 2000),
        ("engine/b1/bin/llama-server", "engine:b1", 1000),
    ];
    for (path, _, size) in files {
        std::fs::create_dir_all(ai.join(path).parent().unwrap()).unwrap();
        std::fs::write(ai.join(path), vec![0; size]).unwrap();
    }
    std::fs::write(ai.join("models/notes.txt"), "mine").unwrap();
    let state = ask("llm_state", json!({})).unwrap();
    assert_eq!(state["storage"]["used"], 6004);
    assert_eq!(state["local"]["own"][0]["id"], "file:mine.gguf");
    for (path, id, size) in files {
        let extras = ask("llm_state", json!({})).unwrap()["storage"]["extras"].clone();
        let extra = extras.as_array().unwrap().iter().find(|e| e["id"] == id);
        assert_eq!(extra.unwrap()["size"], size, "{id}");
        ask("llm_remove", json!({"id": id})).unwrap();
        assert!(!ai.join(path).exists());
    }
    for id in ["file:notes.txt", "file:mine.gguf", "engine:..", "engine:"] {
        assert!(ask("llm_remove", json!({"id": id})).is_err(), "{id}");
    }
    assert!(ai.join("models/notes.txt").exists());
    let progress = ask("llm_progress", json!({})).unwrap();
    assert_eq!(progress["engine"]["state"], "absent");
    assert_eq!(progress["qwen3.5-2b-q4"]["state"], "absent");
}
