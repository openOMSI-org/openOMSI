//! Voices for the passengers and ears for the driver: an audio.cpp server of our own, which
//! turns words into sound and sound into words on this computer.

use crate::catalogue::{self, Engine, Model};
use crate::child::{self, Guarded, Kept, Program};
use crate::config::Config;
use crate::http::Client;
use crate::{AiError, hardware, text};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const VOICE: &str = "voice";
const EARS: &str = "ears";
/// The models leave the memory after this long (ms) without a word.
const IDLE_MS: u32 = 300_000;
const LONGEST: usize = 300;

/// How the engine calls the kinds of models we know how to ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Supertonic,
    OmniVoice,
    QwenTts,
    Whisper,
    Parakeet,
}

impl Family {
    pub fn named(name: &str) -> Option<Family> {
        match name {
            "supertonic" => Some(Family::Supertonic),
            "omnivoice" => Some(Family::OmniVoice),
            "qwen3_tts" => Some(Family::QwenTts),
            "crisperwhisper" => Some(Family::Whisper),
            "parakeet_tdt" => Some(Family::Parakeet),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Family::Supertonic => "supertonic",
            Family::OmniVoice => "omnivoice",
            Family::QwenTts => "qwen3_tts",
            Family::Whisper => "crisperwhisper",
            Family::Parakeet => "parakeet_tdt",
        }
    }
}

/// The language without its country: `pt-pt` is `pt`, the empty code of the game is `en`.
pub fn plain(language: &str) -> &str {
    match language.split(['-', '_']).next() {
        None | Some("") => "en",
        Some(code) => code,
    }
}

/// Who speaks. The same person always gets the same voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speaker {
    pub id: u32,
    pub female: bool,
    pub age: f32,
}

/// A WAV file and how much faster it is to be played: that makes a voice higher.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub wav: Vec<u8>,
    pub pitch: f32,
}

fn draw(id: u32, salt: u32, of: u32) -> u32 {
    let mixed = (id ^ salt.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B);
    (mixed >> 16) % of
}

/// The languages Qwen3-TTS has a code for; it finds out the others by itself.
const QWEN: [&str; 10] = ["zh", "en", "fr", "de", "it", "ja", "ko", "pt", "ru", "es"];

/// A voice in words, which stays the same for the same person.
fn described(who: &Speaker) -> String {
    let person = match (who.age, who.female) {
        (a, true) if a < 13.0 => "a little girl of about ten",
        (a, false) if a < 13.0 => "a little boy of about ten",
        (a, true) if a < 20.0 => "a teenage girl",
        (a, false) if a < 20.0 => "a teenage boy",
        (a, true) if a < 40.0 => "a young woman of about thirty",
        (a, false) if a < 40.0 => "a young man of about thirty",
        (a, true) if a < 65.0 => "a middle-aged woman of about fifty",
        (a, false) if a < 65.0 => "a middle-aged man of about fifty",
        (_, true) => "an old woman of about seventy-five, a little slow and husky",
        (_, false) => "an old man of about seventy-five, a little slow and hoarse",
    };
    let pick = |salt: u32, of: [&'static str; 4]| of[draw(who.id, salt, 4) as usize];
    let pitch = pick(5, ["low", "medium", "medium", "rather high"]);
    let sound = pick(6, ["warm", "clear", "soft", "slightly rough"]);
    let manner = pick(7, ["calm", "friendly", "lively", "matter-of-fact"]);
    let scene = "Everyday talk on a bus, natural, not an announcer or an actor.";
    format!("The voice of {person}: {pitch} in pitch for that age, {sound}, {manner}. {scene}")
}

/// What the engine is asked for one sentence, and the pitch it is played at.
fn request(family: Family, words: &str, who: &Speaker, language: &str) -> (Value, f32) {
    let mut body = json!({"model": VOICE, "input": words, "language": plain(language)});
    if family == Family::QwenTts {
        if !QWEN.contains(&plain(language)) {
            body["language"] = json!("Auto");
        }
        body["instruct"] = json!(described(who));
        body["seed"] = json!(who.id);
        body["max_tokens"] = json!(60 + 4 * words.chars().count());
        return (body, 1.0);
    }
    let old = who.age >= 65.0;
    let pace = if old { 0.9 } else { 1.0 };
    if family == Family::OmniVoice {
        if plain(language) == "tl" {
            body["language"] = json!("fil");
        }
        let age = match who.age {
            a if a < 13.0 => "child",
            a if a < 20.0 => "teenager",
            a if a < 40.0 => "young adult",
            a if a < 65.0 => "middle-aged",
            _ => "elderly",
        };
        let (sex, pitches) = if who.female {
            ("female", ["moderate pitch", "high pitch", "low pitch"])
        } else {
            ("male", ["low pitch", "moderate pitch", "very low pitch"])
        };
        let pitch = match who.age {
            a if a < 20.0 => "high pitch",
            _ => pitches[draw(who.id, 5, 3) as usize],
        };
        body["instruct"] = json!(format!("{sex}, {age}, {pitch}"));
        body["seed"] = json!(who.id);
        body["num_inference_steps"] = json!(16);
        body["speed"] = json!(pace);
        return (body, 1.0);
    }
    let letter = if who.female { 'F' } else { 'M' };
    body["voice"] = json!(format!("{letter}{}", draw(who.id, 5, 5) + 1));
    let own = draw(who.id, 6, 7) as f32 * 0.01 - 0.03;
    let pitch = match who.age {
        a if a < 13.0 => 1.22,
        a if a < 20.0 => 1.08 + own,
        _ if old => 0.95 + own,
        _ => 1.0 + own,
    };
    body["speed"] = json!((1.05 * pace / pitch * 100.0).round() / 100.0);
    (body, pitch)
}

/// How the speech server is started.
#[derive(Clone, Debug)]
pub struct Launch {
    pub program: PathBuf,
    pub voice: Option<(Family, PathBuf)>,
    pub ears: Option<(Family, PathBuf)>,
    pub threads: u32,
    /// `cpu`, `vulkan` or `metal`.
    pub backend: String,
    /// Where its settings and its log are kept.
    pub folder: PathBuf,
}

impl Launch {
    fn settings(&self, port: u16) -> Value {
        let model = |id: &str, task: &str, (family, path): &(Family, PathBuf)| json!({"id": id, "family": family.name(), "path": path, "task": task, "mode": "offline"});
        let voice = self.voice.iter().map(|m| model(VOICE, "tts", m));
        let ears = self.ears.iter().map(|m| model(EARS, "asr", m));
        json!({
            "host": "127.0.0.1",
            "port": port,
            "backend": self.backend,
            "threads": self.threads,
            "lazy_load": true,
            "max_loaded_models": 0,
            "idle_unload_ms": IDLE_MS,
            "log_request_body": false,
            "models": voice.chain(ears).collect::<Vec<_>>(),
        })
    }
}

/// The chosen model, or the first one that is there while none is chosen.
fn pick(
    models: &[Model],
    chosen: &str,
    here: impl Fn(&str) -> Option<PathBuf>,
) -> Option<(Family, PathBuf)> {
    let fits = |m: &&Model| chosen.is_empty() || m.id == chosen;
    (models.iter().filter(fits)).find_map(|m| Family::named(&m.family).zip(here(&m.id)))
}

/// Something that speaks and understands speech.
pub trait Speech: Send + Sync {
    /// `words` spoken by `who`.
    fn say(
        &self,
        words: &str,
        who: &Speaker,
        language: &str,
        patience: Duration,
    ) -> Result<Sound, AiError>;

    /// The words in a WAV file of somebody speaking `language`.
    fn hear(&self, wav: &[u8], language: &str, patience: Duration) -> Result<String, AiError>;

    fn stop(&self) {}
}

pub struct SpeechServer {
    launch: Launch,
    kept: Kept<Arc<Client>>,
}

impl SpeechServer {
    pub fn new(launch: Launch) -> SpeechServer {
        SpeechServer {
            launch,
            kept: Kept::default(),
        }
    }

    /// The server for what the player chose; an error says what is missing.
    pub fn from_config(config: &Config) -> Result<SpeechServer, AiError> {
        let program = (Engine::Speech.program())
            .ok_or_else(|| AiError::Setup("the speech engine is not installed".into()))?;
        let here = |id: &str| catalogue::model_path(id).filter(|p| p.is_file());
        let models = catalogue::get();
        let voice = &config.voice;
        let build = Engine::Speech.build().map_or("", |b| &b.backend);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
        Ok(SpeechServer::new(Launch {
            program,
            voice: (config.speaks())
                .then(|| {
                    pick(&models.voices, &voice.model, here).ok_or_else(|| {
                        AiError::Setup("the chosen voice model is not downloaded".into())
                    })
                })
                .transpose()?,
            ears: (config.listens())
                .then(|| pick(&models.ears, &voice.ears, here))
                .flatten(),
            threads: hardware::threads(config.local.threads, cores),
            backend: if voice.gpu { build } else { "cpu" }.to_string(),
            folder: catalogue::folder()
                .ok_or_else(|| AiError::Setup("no settings folder".into()))?,
        }))
    }

    fn start(&self) -> Result<(Guarded, Arc<Client>), AiError> {
        let failed = |e: std::io::Error| AiError::Setup(format!("the speech engine: {e}"));
        let (port, address) = child::free_address()?;
        let file = self.launch.folder.join(format!("speech-{port}.json"));
        std::fs::write(&file, self.launch.settings(port).to_string()).map_err(failed)?;
        let program = Program {
            path: self.launch.program.clone(),
            args: vec!["--config".into(), file.clone().into(), "--no-ui".into()],
            env: Vec::new(),
            log: Some(self.launch.folder.join("speech.log")),
        };
        let child = self.kept.start(&program, &address);
        let _ = std::fs::remove_file(&file);
        Ok((child?, Arc::new(Client::new(address, Vec::new()))))
    }

    pub fn pid(&self) -> Option<u32> {
        self.kept.pid()
    }
}

impl Speech for SpeechServer {
    fn say(
        &self,
        words: &str,
        who: &Speaker,
        language: &str,
        patience: Duration,
    ) -> Result<Sound, AiError> {
        let (family, _) = (self.launch.voice.as_ref())
            .ok_or_else(|| AiError::Setup("no voice is chosen".into()))?;
        let words = text::quoted(words, LONGEST);
        let (body, pitch) = request(*family, &words, who, language);
        let client = self.kept.client(|| self.start())?;
        let wav = client.post_for_sound("v1/audio/speech", &body, patience)?;
        Ok(Sound { wav, pitch })
    }

    fn hear(&self, wav: &[u8], language: &str, patience: Duration) -> Result<String, AiError> {
        let (family, _) = (self.launch.ears.as_ref())
            .ok_or_else(|| AiError::Setup("no speech recognition model is downloaded".into()))?;
        let client = self.kept.client(|| self.start())?;
        let fields = [("model", EARS), ("language", plain(language))];
        // (Parakeet hears by itself which language it is)
        let known = 2 - usize::from(*family == Family::Parakeet);
        let answer = client.upload("v1/audio/transcriptions", &fields[..known], wav, patience)?;
        let words = (answer["text"].as_str())
            .ok_or_else(|| AiError::Invalid("there is no text in it".into()))?;
        Ok(text::quoted(words, LONGEST))
    }

    fn stop(&self) {
        self.kept.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(id: u32, female: bool, age: f32) -> Speaker {
        Speaker { id, female, age }
    }

    #[test]
    fn a_designed_voice_fits_sex_and_age_and_stays_the_same() {
        let ask = |s: &Speaker, l: &str| request(Family::OmniVoice, "Hi", s, l).0;
        let old = ask(&who(7, true, 72.0), "fr");
        let text = old["instruct"].as_str().unwrap();
        assert!(text.starts_with("female, elderly, "), "{text}");
        assert_eq!(old, ask(&who(7, true, 72.0), "fr"));
        assert!(old["speed"].as_f64().unwrap() < 1.0);
        let boy = ask(&who(7, false, 10.0), "tl");
        assert_eq!(boy["instruct"], "male, child, high pitch");
        assert_eq!(boy["language"], "fil");
        assert_eq!(ask(&who(1, true, 30.0), "zh-tw")["language"], "zh");
    }

    #[test]
    fn a_described_voice_is_the_same_persons_every_time() {
        let ask = |s: &Speaker, l: &str| request(Family::QwenTts, "Bonjour", s, l).0;
        let old = ask(&who(7, true, 72.0), "fr");
        let text = old["instruct"].as_str().unwrap();
        assert!(text.contains("an old woman"), "{text}");
        assert_eq!(old, ask(&who(7, true, 72.0), "fr"));
        assert_eq!((&old["language"], &old["seed"]), (&json!("fr"), &json!(7)));
        assert!(old.get("speed").is_none(), "the engine refuses it");
        assert!(old["max_tokens"].as_u64().unwrap() < 200);
        let boy = ask(&who(7, false, 10.0), "pl");
        assert!(boy["instruct"].as_str().unwrap().contains("little boy"));
        assert_eq!(boy["language"], "Auto");
        let others: std::collections::HashSet<String> = (0..40)
            .map(|id| ask(&who(id, true, 30.0), "en")["instruct"].to_string())
            .collect();
        assert!(others.len() > 10, "{}", others.len());
    }

    #[test]
    fn ready_made_voices_differ_between_people_and_ages() {
        let ask = |s: &Speaker| request(Family::Supertonic, "Hi", s, "");
        let voices: std::collections::HashSet<String> = (0..40)
            .map(|id| ask(&who(id, true, 30.0)).0["voice"].to_string())
            .collect();
        assert_eq!(voices.len(), 5);
        assert!(voices.iter().all(|v| v.starts_with("\"F")));
        let (body, pitch) = ask(&who(3, false, 30.0));
        assert!(body["voice"].as_str().unwrap().starts_with('M'));
        assert_eq!(body["language"], "en");
        assert!(ask(&who(3, false, 9.0)).1 > pitch + 0.1);
        assert!(ask(&who(3, false, 80.0)).1 < pitch);
    }

    #[test]
    fn a_downloaded_model_is_taken_while_none_is_chosen() {
        let ears = &catalogue::get().ears;
        let (first, last) = (&ears[0].id, &ears[1].id);
        let only_last = |id: &str| (id == last).then(|| PathBuf::from(id));
        let path = |chosen: &str| pick(ears, chosen, only_last).map(|m| m.1);
        assert_eq!(path(""), Some(last.into()));
        assert_eq!(path(last), Some(last.into()));
        assert_eq!(path(first), None, "the player chose another one");
        assert_eq!(pick(ears, "", |_| None), None);
    }

    #[test]
    fn only_what_is_chosen_is_loaded_and_only_this_computer_is_served() {
        let launch = Launch {
            program: PathBuf::new(),
            voice: None,
            ears: Some((Family::Whisper, "/m/w.gguf".into())),
            threads: 2,
            backend: "cpu".into(),
            folder: PathBuf::new(),
        };
        let settings = launch.settings(1234);
        assert_eq!(settings["host"], "127.0.0.1");
        assert_eq!(settings["models"].as_array().unwrap().len(), 1);
        assert_eq!(settings["models"][0]["family"], "crisperwhisper");
        let server = SpeechServer::new(launch);
        let none = server.say("Hi", &who(1, true, 30.0), "fr", Duration::from_secs(1));
        assert!(matches!(none, Err(AiError::Setup(_))) && server.pid().is_none());
    }
}
