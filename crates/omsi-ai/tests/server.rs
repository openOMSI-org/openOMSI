#![cfg(unix)]

mod support;

use omsi_ai::AiError;
use omsi_ai::provider::{Provider, Request};
use omsi_ai::server::{Launch, LocalServer};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{answer, serve};

const PORT: &str = "FAKE_AI_PORT";
const MODE: &str = "FAKE_AI_MODE";

/// The other side of these tests: this program again, in the part of `llama-server`.
#[test]
fn fake_llama_server() {
    let Ok(port) = std::env::var(PORT) else {
        return;
    };
    let mode = std::env::var(MODE).unwrap();
    if mode == "broken" {
        std::process::exit(1);
    }
    let key = std::env::var("LLAMA_API_KEY").unwrap();
    let listener = std::net::TcpListener::bind(format!("127.0.0.1:{port}")).unwrap();
    let _server = serve(listener, move |seen| {
        if seen.line.contains("/v1/health") {
            return answer(200, "{}");
        }
        if seen.headers.get("authorization") != Some(&format!("Bearer {key}")) {
            return answer(401, "{}");
        }
        if mode == "crash" {
            std::process::exit(3);
        }
        answer(
            200,
            json!({"choices": [{"message": {"content": "{}"}}]}).to_string(),
        )
    });
    std::thread::sleep(Duration::from_secs(30));
}

fn launch(mode: &str) -> Launch {
    let dir = std::env::temp_dir().join(format!("omsi-ai-server-{mode}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("llama-server");
    let me = std::env::current_exe().unwrap();
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\nwhile [ \"$1\" != --port ]; do shift; done\n{PORT}=$2 {MODE}={mode} exec '{}' --exact fake_llama_server\n",
            me.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Launch {
        program,
        model: PathBuf::from("/nowhere/model.gguf"),
        threads: 1,
        gpu: false,
        slots: 1,
        log: None,
    }
}

fn request() -> Request {
    Request {
        system: String::new(),
        before: Vec::new(),
        user: String::new(),
        schema_name: "x",
        schema: Arc::new(json!({"type": "object"})),
        max_tokens: 10,
        temperature: 0.0,
        timeout: Duration::from_secs(5),
    }
}

fn is_running(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

#[test]
fn a_server_starts_with_the_first_question_and_ends_with_its_owner() {
    let launch = launch("good");
    let server = LocalServer::new(launch.clone());
    assert_eq!(server.pid(), None);
    assert_eq!(server.complete(&request()).unwrap().text, "{}");
    let pid = server.pid().unwrap();
    server.complete(&request()).unwrap();
    assert_eq!(server.pid(), Some(pid));
    server.stop();
    assert!(!is_running(pid));
    assert_eq!(server.complete(&request()), Err(AiError::Cancelled));
    std::fs::remove_dir_all(launch.program.parent().unwrap()).unwrap();
}

#[test]
fn a_server_that_crashes_is_started_again_a_few_times_only() {
    let launch = launch("crash");
    let server = LocalServer::new(launch.clone());
    for _ in 0..3 {
        assert_eq!(server.complete(&request()), Err(AiError::Unreachable));
        std::thread::sleep(Duration::from_millis(50));
    }
    let end = server.complete(&request()).unwrap_err();
    assert!(end.to_string().contains("keeps crashing"), "{end}");
    std::fs::remove_dir_all(launch.program.parent().unwrap()).unwrap();
}

#[test]
fn a_server_that_cannot_load_its_model_says_so_at_once() {
    let launch = launch("broken");
    let since = Instant::now();
    let end = LocalServer::new(launch.clone())
        .complete(&request())
        .unwrap_err();
    assert!(end.to_string().contains("loaded the model"), "{end}");
    assert!(since.elapsed() < Duration::from_secs(10));
    std::fs::remove_dir_all(launch.program.parent().unwrap()).unwrap();
}

/// This program once more, as a game that is killed while its server runs.
#[test]
fn fake_game() {
    let Ok(file) = std::env::var("FAKE_GAME_PID_FILE") else {
        return;
    };
    let server = LocalServer::new(launch("good"));
    server.complete(&request()).unwrap();
    std::fs::write(&file, server.pid().unwrap().to_string()).unwrap();
    std::thread::sleep(Duration::from_secs(30));
}

#[test]
fn a_killed_game_leaves_no_server_behind() {
    let file = std::env::temp_dir().join(format!("omsi-ai-pid-{}", std::process::id()));
    let mut game = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fake_game"])
        .env("FAKE_GAME_PID_FILE", &file)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let since = Instant::now();
    let pid: u32 = loop {
        if let Some(pid) = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| t.parse().ok())
        {
            break pid;
        }
        assert!(since.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(is_running(pid));
    game.kill().unwrap();
    game.wait().unwrap();
    let since = Instant::now();
    while is_running(pid) {
        assert!(since.elapsed() < Duration::from_secs(5), "{pid} still runs");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_file(file).unwrap();
}
