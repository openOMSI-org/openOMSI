#![cfg(unix)]

mod support;

use omsi_ai::AiError;
use omsi_ai::speech::{Family, Launch, Speaker, Speech, SpeechServer};
use serde_json::Value;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;
use support::{answer, serve};

const SETTINGS: &str = "FAKE_SPEECH_SETTINGS";

/// The other side of these tests: this program again, in the part of `audiocpp_server`.
#[test]
fn fake_speech_server() {
    let Ok(file) = std::env::var(SETTINGS) else {
        return;
    };
    let settings: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let listener = std::net::TcpListener::bind(format!("127.0.0.1:{}", settings["port"])).unwrap();
    let _server = serve(listener, move |seen| match &seen.line {
        l if l.contains(" /health ") => answer(200, "{}"),
        l if l.contains(" /v1/audio/speech ") => {
            let asked = seen.json();
            if asked["input"] == "fail" {
                return answer(400, r#"{"error":{"message":"no such voice"}}"#);
            }
            answer(200, format!("RIFF {}", asked["input"].as_str().unwrap()))
        }
        l if l.contains(" /v1/audio/transcriptions ") => {
            let kind = &seen.headers["content-type"];
            let edge = kind.split_once("boundary=").unwrap().1;
            let parts: Vec<&str> = seen.body.split(&format!("--{edge}")).collect();
            if settings["models"][1]["family"] == "parakeet_tdt" {
                let told = seen.body.contains("name=\"language\"");
                return answer(200, format!(r#"{{"text":"{} {told}"}}"#, parts.len()));
            }
            let whole = parts.len() == 5 && parts[4] == "--\r\n";
            let language = parts[2].contains("name=\"language\"\r\n\r\npt\r\n");
            let sound = parts[3].ends_with("audio/wav\r\n\r\nRIFF sound\r\n");
            answer(
                200,
                format!(r#"{{"text":" Heard: {whole} {language} {sound}\n"}}"#),
            )
        }
        _ => answer(404, "{}"),
    });
    std::thread::sleep(Duration::from_secs(30));
}

fn launch(name: &str) -> Launch {
    let folder = std::env::temp_dir().join(format!("omsi-ai-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let program = folder.join("audiocpp_server");
    let me = std::env::current_exe().unwrap();
    let script = format!(
        "#!/bin/sh\n{SETTINGS}=$2 exec '{}' --exact fake_speech_server\n",
        me.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Launch {
        program,
        voice: Some((Family::Supertonic, PathBuf::from("/nowhere/voice.gguf"))),
        ears: Some((Family::Whisper, PathBuf::from("/nowhere/ears.gguf"))),
        threads: 1,
        backend: "cpu".into(),
        folder,
    }
}

const SOMEBODY: Speaker = Speaker {
    id: 4,
    female: true,
    age: 50.0,
};

#[test]
fn who_finds_out_the_language_is_not_told_it() {
    let mut launch = launch("speech-parakeet");
    launch.ears = Some((Family::Parakeet, PathBuf::from("/nowhere/ears.gguf")));
    let server = SpeechServer::new(launch.clone());
    let heard = server.hear(b"RIFF sound", "fr", Duration::from_secs(5));
    assert_eq!(heard.unwrap(), "4 false");
    server.stop();
    std::fs::remove_dir_all(&launch.folder).unwrap();
}

#[test]
fn words_become_sound_and_sound_becomes_words() {
    let launch = launch("speech");
    let server = SpeechServer::new(launch.clone());
    let patience = Duration::from_secs(5);
    assert_eq!(server.pid(), None, "nothing runs before it is needed");
    let sound = server.say("Bonjour", &SOMEBODY, "fr", patience).unwrap();
    assert_eq!(sound.wav, b"RIFF Bonjour");
    let heard = server.hear(b"RIFF sound", "pt-pt", patience).unwrap();
    assert_eq!(heard, "Heard: true true true");
    let refused = server.say("fail", &SOMEBODY, "fr", patience).unwrap_err();
    assert!(refused.to_string().contains("no such voice"), "{refused}");
    let left: Vec<_> = (std::fs::read_dir(&launch.folder).unwrap().flatten())
        .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
        .collect();
    assert!(left.is_empty(), "the settings of the server are removed");
    server.stop();
    let end = server.say("Bonjour", &SOMEBODY, "fr", patience);
    assert_eq!(end, Err(AiError::Cancelled));
    std::fs::remove_dir_all(&launch.folder).unwrap();
}
