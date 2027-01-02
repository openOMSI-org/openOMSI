//! What the driver says into the microphone, which is open only while they hold the key. The
//! sound stays in the memory of this computer and is gone once it is understood.

use omsi_ai::AiError;
use omsi_ai::speech::Speech;
use omsi_voice::capture::Capture;
use omsi_voice::dsp;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

/// Recognition works at this rate, a third of the microphone's.
const RATE: u32 = 16_000;
const PER_SAMPLE: usize = 3;
const SHORTEST: usize = RATE as usize / 3;
const LONGEST: usize = RATE as usize * 20;
/// Quieter than this (dB) there was nobody.
const SILENCE: f32 = -52.0;
/// The first time the model is read from the disk.
const PATIENCE: Duration = Duration::from_secs(60);

/// The microphone as the player set it for the voice chat.
#[derive(Clone, Debug, Default)]
pub struct Microphone {
    pub device: String,
    pub gain: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hearing {
    Nothing,
    Listening,
    Understanding,
}

/// What the driver is to see of it: a note for some seconds, the words, or what went wrong.
#[derive(Debug, PartialEq)]
pub enum Heard {
    Note(&'static str, f32),
    Words(String),
    Failed(AiError),
}

struct Turn {
    end: Arc<AtomicBool>,
    result: Receiver<Result<String, AiError>>,
}

pub struct Ears {
    speech: Arc<dyn Speech>,
    /// Whether the driver holds a key, which ends it when they let it go.
    pub held: bool,
    turn: Option<Turn>,
}

impl Ears {
    pub fn new(speech: Arc<dyn Speech>) -> Ears {
        Ears {
            speech,
            held: false,
            turn: None,
        }
    }

    pub fn hearing(&self) -> Hearing {
        match &self.turn {
            None => Hearing::Nothing,
            Some(t) if t.end.load(Ordering::Relaxed) => Hearing::Understanding,
            Some(_) => Hearing::Listening,
        }
    }

    /// Opens the microphone until [`Ears::end`].
    pub fn begin(&mut self, microphone: Microphone, language: &str) {
        self.begin_with(language, move |end| record(&microphone, end));
    }

    /// Like [`Ears::begin`], with the sound from `record` (mono, 48 kHz).
    pub fn begin_with(
        &mut self,
        language: &str,
        record: impl FnOnce(&AtomicBool) -> Result<Vec<f32>, AiError> + Send + 'static,
    ) {
        if self.turn.is_some() {
            return;
        }
        let end = Arc::new(AtomicBool::new(false));
        let (tell, result) = channel();
        let (speech, language, ended) = (self.speech.clone(), language.to_string(), end.clone());
        let started = std::thread::Builder::new()
            .name("ai-ears".into())
            .spawn(move || {
                let sound = record(&ended);
                ended.store(true, Ordering::Relaxed);
                let words = sound.and_then(|s| match speech_in(&s) {
                    Some(wav) => speech.hear(&wav, &language, PATIENCE),
                    None => Ok(String::new()),
                });
                let _ = tell.send(words);
            });
        if started.is_ok() {
            self.turn = Some(Turn { end, result });
        }
    }

    pub fn end(&mut self) {
        if let Some(t) = &self.turn {
            t.end.store(true, Ordering::Relaxed);
        }
    }

    /// Once a frame, with whether the key is still down.
    pub fn step(&mut self, pressed: bool) -> Option<Heard> {
        if self.held && !pressed {
            self.end();
        }
        let now = self.hearing();
        Some(match (self.take(), now) {
            (None, Hearing::Nothing) => return None,
            (None, Hearing::Listening) => Heard::Note("Listening ...", 0.3),
            (None, Hearing::Understanding) => Heard::Note("One moment ...", 0.3),
            (Some(Ok(words)), _) if words.is_empty() => Heard::Note("Nothing was understood", 3.0),
            (Some(Ok(words)), _) => Heard::Words(words),
            (Some(Err(e)), _) => Heard::Failed(e),
        })
    }

    /// Throws away what is being said or understood.
    pub fn forget(&mut self) {
        self.end();
        self.turn = None;
    }

    /// The driver's words, empty when nobody spoke.
    pub fn take(&mut self) -> Option<Result<String, AiError>> {
        let words = match self.turn.as_ref()?.result.try_recv() {
            Ok(words) => words,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(AiError::Cancelled),
        };
        self.turn = None;
        Some(words)
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        self.end();
    }
}

fn record(microphone: &Microphone, end: &AtomicBool) -> Result<Vec<f32>, AiError> {
    let capture = Capture::open(&microphone.device).map_err(|e| {
        log::warn!("AI: {e}");
        AiError::Setup("Voice: the microphone cannot be used".into())
    })?;
    let mut sound = Vec::new();
    while !end.load(Ordering::Relaxed) && sound.len() < LONGEST * PER_SAMPLE {
        std::thread::sleep(Duration::from_millis(30));
        capture.take(&mut sound);
    }
    dsp::mic_gain(&mut sound, microphone.gain);
    Ok(sound)
}

/// The WAV file of a recording, unless it is too short or silent.
fn speech_in(sound: &[f32]) -> Option<Vec<u8>> {
    let samples: Vec<f32> = (sound.chunks_exact(PER_SAMPLE))
        .map(|c| c.iter().sum::<f32>() / PER_SAMPLE as f32)
        .take(LONGEST)
        .collect();
    let loudest = (samples.chunks(RATE as usize / 10))
        .map(dsp::rms_db)
        .fold(f32::MIN, f32::max);
    (samples.len() >= SHORTEST && loudest > SILENCE).then(|| wav(&samples))
}

fn wav(samples: &[f32]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + size as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + size).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&size.to_le_bytes());
    for s in samples {
        let level = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        out.extend_from_slice(&level.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_a_mere_tap_are_not_sent_to_be_understood() {
        let tone: Vec<f32> = (0..48_000).map(|k| (k as f32 * 0.04).sin() * 0.3).collect();
        assert!(speech_in(&vec![0.0; 48_000]).is_none());
        assert!(speech_in(&tone[..9_000]).is_none());
        let file = speech_in(&tone).unwrap();
        let read = omsi_audio::wav::parse_wav(&file).unwrap();
        assert_eq!((read.sample_rate, read.channels), (RATE, 1));
        assert_eq!(read.samples.len(), 16_000);
        assert!(read.samples.iter().any(|s| *s > 5_000));
    }
}
