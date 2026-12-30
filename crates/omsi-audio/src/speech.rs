//! Speech by the system's voices (#5343): Windows' own, whose sound is handed back as a clip,
//! so that it plays through the game's mixer at the volume asked for. Elsewhere there is none.

use crate::mixer::Clip;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// What came of a text.
pub enum Spoken {
    Clip(Arc<Clip>),
    /// The system has no voice for the language.
    NoVoice,
}

/// Speaks on a thread of its own: a sentence takes some tenths of a second to make.
pub struct Speaker {
    texts: Sender<(String, String)>,
    made: Receiver<Spoken>,
}

impl Speaker {
    /// None where the game knows of no voices.
    pub fn new() -> Option<Speaker> {
        if !cfg!(windows) {
            return None;
        }
        let (texts, asked) = channel::<(String, String)>();
        let (done, made) = channel();
        let work = move || {
            for (text, language) in asked {
                if done.send(say(&text, &language)).is_err() {
                    return;
                }
            }
        };
        let thread = std::thread::Builder::new().name("speech".into());
        thread.spawn(work).ok()?;
        Some(Speaker { texts, made })
    }

    /// Have `text` spoken in `language` (`de`, `pt-pt`; empty: English).
    pub fn say(&self, text: String, language: &str) {
        let _ = self.texts.send((text, language.to_string()));
    }

    pub fn take(&self) -> Option<Spoken> {
        self.made.try_recv().ok()
    }
}

/// How well a voice of `voice` (`de-DE`) speaks the game's `language`; none: not at all.
#[cfg_attr(not(windows), allow(dead_code))]
fn fits(voice: &str, language: &str) -> Option<u8> {
    let voice = voice.to_lowercase();
    // (the game's own names for some)
    let wanted = match language {
        "" => "en",
        "pt" => "pt-br",
        "zh" => "zh-cn",
        "tl" => "fil",
        other => other,
    };
    let first = |s: &str| s.split('-').next().unwrap_or_default().to_string();
    match () {
        _ if voice == wanted => Some(2),
        _ if first(&voice) == first(wanted) => Some(1),
        _ => None,
    }
}

#[cfg(windows)]
fn say(text: &str, language: &str) -> Spoken {
    match windows_voice(text, language) {
        Ok(Some(clip)) => Spoken::Clip(clip),
        Ok(None) => Spoken::NoVoice,
        Err(e) => {
            log::warn!("speech: {e:#}");
            Spoken::NoVoice
        }
    }
}

#[cfg(not(windows))]
fn say(_: &str, _: &str) -> Spoken {
    Spoken::NoVoice
}

#[cfg(windows)]
fn windows_voice(text: &str, language: &str) -> anyhow::Result<Option<Arc<Clip>>> {
    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    use windows::Storage::Streams::DataReader;
    let voices = SpeechSynthesizer::AllVoices()?;
    let mut best = None;
    for k in 0..voices.Size()? {
        let voice = voices.GetAt(k)?;
        let fit = fits(&voice.Language()?.to_string(), language);
        if fit > best.as_ref().and_then(|b: &(Option<u8>, _)| b.0) {
            best = Some((fit, voice));
        }
    }
    let Some((_, voice)) = best else {
        return Ok(None);
    };
    let speaker = SpeechSynthesizer::new()?;
    speaker.SetVoice(&voice)?;
    let stream = speaker.SynthesizeTextToStreamAsync(&text.into())?.join()?;
    let size = u32::try_from(stream.Size()?)?;
    let reader = DataReader::CreateDataReader(&stream)?;
    reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes)?;
    let w = crate::wav::parse_wav(&bytes)?;
    Ok(Some(Arc::new(Clip {
        sample_rate: w.sample_rate,
        channels: w.channels,
        samples: w.samples,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_of_the_language() {
        assert_eq!(fits("de-DE", "de"), Some(1));
        assert_eq!(fits("en-GB", ""), Some(1));
        assert_eq!(
            (fits("pt-BR", "pt"), fits("pt-PT", "pt")),
            (Some(2), Some(1))
        );
        assert_eq!(fits("pt-PT", "pt-pt"), Some(2));
        assert_eq!(fits("fr-FR", "de"), None);
    }
}
