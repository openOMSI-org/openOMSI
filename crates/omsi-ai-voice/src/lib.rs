//! Between the speech models (`omsi_ai::speech`), the game's sound and the microphone. Nothing
//! here waits: sentences are spoken and understood on threads of their own.

mod ears;
mod mouth;

pub use ears::{Ears, Heard, Hearing, Microphone};

use glam::DVec3;
use mouth::Mouth;
use omsi_ai::AiError;
use omsi_ai::config::Config;
use omsi_ai::speech::{Speaker, Speech, SpeechServer};
use omsi_audio::{AudioEngine, VoiceId, VoiceParams};
use omsi_sim::people::PeopleSim;
use omsi_sim::people::talk::Line;
use std::sync::Arc;

/// A voice is at its full volume as far (m) as this.
const RANGE: f32 = 3.0;

struct Playing {
    voice: VoiceId,
    who: u32,
    pitch: f32,
}

pub struct Voices {
    speech: Option<Arc<dyn Speech>>,
    mouth: Option<Mouth>,
    pub ears: Option<Ears>,
    volume: f32,
    playing: Vec<Playing>,
    failure: Option<AiError>,
}

impl Voices {
    /// What the player chose; nothing runs when that is neither a voice nor the microphone.
    pub fn new(config: &Config, language: &str) -> Voices {
        if !config.speaks() && !config.listens() {
            return Self::with(None, config, language);
        }
        match SpeechServer::from_config(config) {
            Ok(server) => Self::with(Some(Arc::new(server)), config, language),
            Err(e) => {
                log::warn!("AI: no voices for this session: {e}");
                let mut voices = Self::with(None, config, language);
                voices.failure = Some(e);
                voices
            }
        }
    }

    pub fn with(speech: Option<Arc<dyn Speech>>, config: &Config, language: &str) -> Voices {
        let speaks = speech.clone().filter(|_| config.speaks());
        let listens = speech.clone().filter(|_| config.listens());
        Voices {
            speech,
            mouth: speaks.and_then(|s| Mouth::new(s, language)),
            ears: listens.map(Ears::new),
            volume: config.voice.volume,
            playing: Vec::new(),
            failure: None,
        }
    }

    /// Why nobody is heard, told once.
    pub fn take_failure(&mut self) -> Option<AiError> {
        self.failure.take()
    }

    /// Whether the passengers can be heard.
    pub fn speak(&self) -> bool {
        self.mouth.is_some()
    }

    pub fn say(&mut self, line: &Line, language: &str) {
        let who = Speaker {
            id: line.who,
            female: line.female,
            age: line.age,
        };
        if let Some(mouth) = &self.mouth {
            mouth.say(who, &line.text, language);
        }
    }

    /// Once a frame: begins what is ready to be heard and lets every voice stay with its
    /// passenger. `inside` is whether the player listens from inside the bus.
    pub fn frame(&mut self, audio: Option<&AudioEngine>, people: Option<&PeopleSim>, inside: bool) {
        self.frame_at(audio, |who| {
            let person = people?.people.iter().find(|p| p.id == who)?;
            let aboard = person.inside(omsi_sim::people::BusId::Player);
            Some((person.position, aboard && inside))
        });
    }

    /// Like [`Voices::frame`], with where somebody is and whether that is beside the listener.
    pub fn frame_at(
        &mut self,
        audio: Option<&AudioEngine>,
        find: impl Fn(u32) -> Option<(DVec3, bool)>,
    ) {
        let ready = self.mouth.as_ref().and_then(Mouth::take);
        if ready.is_none() && self.playing.is_empty() {
            return;
        }
        let Some(audio) = audio else {
            return;
        };
        let volume = self.volume;
        let place = |who: u32, pitch: f32| {
            let (at, beside) = find(who)?;
            Some(params(at, pitch, volume).in_the_cab(beside))
        };
        self.playing.retain(|p| {
            let on = audio.is_playing(p.voice);
            match place(p.who, p.pitch) {
                Some(now) if on => audio.set_params(p.voice, now),
                _ if on => audio.stop(p.voice),
                _ => {}
            }
            on
        });
        match ready {
            Some(Ok(said)) => {
                if let Some(now) = place(said.who, said.pitch) {
                    self.playing.push(Playing {
                        voice: audio.play(said.clip, now),
                        who: said.who,
                        pitch: said.pitch,
                    });
                }
            }
            Some(Err(e)) => {
                self.mouth = None;
                self.failure = Some(e);
            }
            None => {}
        }
    }
}

impl Drop for Voices {
    fn drop(&mut self) {
        if let Some(speech) = self.speech.take() {
            speech.stop();
        }
    }
}

fn params(at: DVec3, pitch: f32, gain: f32) -> VoiceParams {
    VoiceParams {
        gain,
        pitch,
        position: Some(at.as_vec3()),
        doppler: false,
        range: RANGE,
        ..VoiceParams::default()
    }
}
