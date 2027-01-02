use omsi_ai::AiError;
use omsi_ai::config::Config;
use omsi_ai::speech::{Sound, Speaker, Speech};
use omsi_ai_voice::{Heard, Hearing, Voices};
use omsi_audio::AudioEngine;
use omsi_sim::people::PeopleSim;
use omsi_sim::people::talk::Line;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Fake {
    broken: bool,
    said: Mutex<Vec<(String, String)>>,
    stopped: AtomicBool,
}

fn tone() -> Vec<u8> {
    let samples = [0u8, 64].repeat(8_000);
    let mut wav = b"RIFF\x00\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00".to_vec();
    wav.extend_from_slice(&8_000u32.to_le_bytes());
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(b"\x02\x00\x10\x00data");
    wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    wav.extend_from_slice(&samples);
    wav
}

impl Speech for Fake {
    fn say(&self, w: &str, _: &Speaker, l: &str, _: Duration) -> Result<Sound, AiError> {
        self.said.lock().unwrap().push((w.into(), l.into()));
        if self.broken {
            return Err(AiError::Setup("the speech engine is not installed".into()));
        }
        let wav = if w == "noise" { vec![1; 100] } else { tone() };
        Ok(Sound { wav, pitch: 1.1 })
    }

    fn hear(&self, wav: &[u8], language: &str, _: Duration) -> Result<String, AiError> {
        assert!(wav.starts_with(b"RIFF"));
        Ok(format!("Bonjour ({language})"))
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

fn config(speak: bool, listen: bool) -> Config {
    let mut c = Config::default();
    c.enabled = true;
    (c.voice.speak, c.voice.listen) = (speak, listen);
    c
}

fn until(mut done: impl FnMut() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(5), "it never happens");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn line(who: u32, text: &str) -> Line {
    Line {
        who,
        text: text.into(),
        to_driver: true,
        age: 70.0,
        female: true,
    }
}

#[test]
fn a_sentence_is_heard_only_while_its_passenger_is_there() {
    let (audio, speech) = (AudioEngine::capture(48_000), Arc::new(Fake::default()));
    let people = PeopleSim::new(Path::new("/nonexistent"), 10);
    let mut voices = Voices::with(Some(speech.clone()), &config(true, false), "fr");
    voices.say(&line(1, "noise"), "fr");
    voices.say(&line(1, "Merci"), "fr");
    until(|| speech.said.lock().unwrap().len() == 3);
    for _ in 0..40 {
        voices.frame(Some(&audio), Some(&people), true);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(audio.voice_count(), 0, "nobody of this number is aboard");
    assert!(
        voices.take_failure().is_none(),
        "one bad sound ends nothing"
    );
    assert!(voices.ears.is_none());
    assert_eq!(
        speech.said.lock().unwrap()[2],
        ("Merci".into(), "fr".into())
    );
    drop(voices);
    assert!(speech.stopped.load(Ordering::Relaxed));
}

#[test]
fn a_voice_moves_with_its_passenger_and_ends_when_they_are_gone() {
    let audio = AudioEngine::capture(48_000);
    let config = config(true, false);
    let mut voices = Voices::with(Some(Arc::new(Fake::default())), &config, "fr");
    voices.say(&line(7, "Merci"), "fr");
    let at = |y: f64| move |who| (who == 7).then_some((glam::DVec3::Y * y, true));
    until(|| {
        voices.frame_at(Some(&audio), at(2.0));
        audio.voice_count() == 1
    });
    voices.frame_at(Some(&audio), at(3.0));
    assert!(audio.render_capture(4_800).iter().any(|s| s.abs() > 0.01));
    assert_eq!(audio.voice_count(), 1);
    voices.frame_at(Some(&audio), |_| None);
    audio.render_capture(4_800);
    voices.frame_at(Some(&audio), |_| None);
    assert_eq!(audio.voice_count(), 0);
}

#[test]
fn without_an_engine_it_is_told_once_and_the_game_goes_on() {
    let broken = Fake {
        broken: true,
        ..Fake::default()
    };
    let people = PeopleSim::new(Path::new("/nonexistent"), 10);
    let audio = AudioEngine::capture(48_000);
    let mut voices = Voices::with(Some(Arc::new(broken)), &config(true, false), "");
    let mut told = None;
    until(|| {
        voices.frame(Some(&audio), Some(&people), true);
        told = told.take().or_else(|| voices.take_failure());
        told.is_some()
    });
    voices.say(&line(1, "Hello"), "");
    voices.frame(Some(&audio), Some(&people), true);
    assert!(voices.take_failure().is_none());
}

#[test]
fn nothing_runs_while_it_is_off() {
    let mut voices = Voices::new(&config(false, false), "fr");
    voices.say(&line(1, "Hello"), "fr");
    assert!(voices.ears.is_none() && voices.take_failure().is_none());
}

#[test]
fn the_driver_is_understood_when_they_let_the_key_go() {
    let mut voices = Voices::with(Some(Arc::new(Fake::default())), &config(false, true), "de");
    let ears = voices.ears.as_mut().unwrap();
    let speaks = |loud: f32| {
        move |end: &AtomicBool| {
            while !end.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok((0..48_000)
                .map(|k| (k as f32 * 0.04).sin() * loud)
                .collect())
        }
    };
    let nothing = Heard::Note("Nothing was understood", 3.0);
    for (loud, last) in [(0.3, Heard::Words("Bonjour (de)".into())), (0.0, nothing)] {
        ears.held = true;
        ears.begin_with("de", speaks(loud));
        assert_eq!(ears.step(true), Some(Heard::Note("Listening ...", 0.3)));
        let mut heard = None;
        until(|| {
            heard = ears.step(false);
            heard != Some(Heard::Note("One moment ...", 0.3))
        });
        assert_eq!(heard, Some(last));
        assert_eq!(ears.hearing(), Hearing::Nothing);
        assert_eq!(ears.step(false), None);
    }
}
