//! The thread that has the passengers' sentences spoken, one after the other.

use omsi_ai::AiError;
use omsi_ai::speech::{Speaker, Speech};
use omsi_audio::{Clip, wav};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// A sentence that is not ready after this long no longer fits what happens.
const STALE: Duration = Duration::from_secs(8);
/// Reading the model from the disk comes before the first sentence.
const FIRST: Duration = Duration::from_secs(120);
const PATIENCE: Duration = Duration::from_secs(20);
const WAITING: usize = 3;
const LONGEST: usize = 30;
/// So many failures one after the other end the voices.
const TRIES: u32 = 3;

struct Asked {
    who: Speaker,
    words: String,
    language: String,
    since: Instant,
}

/// A sentence as it can be played.
pub struct Said {
    pub who: u32,
    pub clip: Arc<Clip>,
    pub pitch: f32,
}

pub struct Mouth {
    ask: SyncSender<Asked>,
    said: Receiver<Result<Said, AiError>>,
}

impl Mouth {
    pub fn new(speech: Arc<dyn Speech>, language: &str) -> Option<Mouth> {
        let (ask, asked) = sync_channel(WAITING);
        let (tell, said) = sync_channel(WAITING);
        let language = language.to_string();
        std::thread::Builder::new()
            .name("ai-voice".into())
            .spawn(move || work(&*speech, &language, &asked, &tell))
            .ok()?;
        Some(Mouth { ask, said })
    }

    /// Has `words` spoken; when too much waits already, this sentence is only read.
    pub fn say(&self, who: Speaker, words: &str, language: &str) {
        let _ = self.ask.try_send(Asked {
            who,
            words: words.to_string(),
            language: language.to_string(),
            since: Instant::now(),
        });
    }

    pub fn take(&self) -> Option<Result<Said, AiError>> {
        self.said.try_recv().ok()
    }
}

fn work(
    speech: &dyn Speech,
    language: &str,
    asked: &Receiver<Asked>,
    tell: &SyncSender<Result<Said, AiError>>,
) {
    let nobody = Speaker {
        id: 0,
        female: true,
        age: 30.0,
    };
    if let Err(e) = speech.say("OK.", &nobody, language, FIRST) {
        return fail(tell, e);
    }
    let mut failures = 0;
    while let Ok(a) = asked.recv() {
        if a.since.elapsed() > STALE {
            continue;
        }
        let spoken = (speech.say(&a.words, &a.who, &a.language, PATIENCE))
            .and_then(|s| Ok((clip(&s.wav)?, s.pitch)));
        match spoken {
            Ok((clip, pitch)) => {
                failures = 0;
                let who = a.who.id;
                let late = a.since.elapsed() > STALE;
                if !late && tell.send(Ok(Said { who, clip, pitch })).is_err() {
                    return;
                }
            }
            Err(e) => {
                log::warn!("AI: a sentence was not spoken: {e}");
                failures += 1;
                if failures >= TRIES || e == AiError::Cancelled {
                    return fail(tell, e);
                }
            }
        }
    }
}

fn fail(tell: &SyncSender<Result<Said, AiError>>, e: AiError) {
    if e != AiError::Cancelled {
        log::warn!("AI: the passengers stay silent for this session: {e}");
        let _ = tell.send(Err(e));
    }
}

fn clip(bytes: &[u8]) -> Result<Arc<Clip>, AiError> {
    let bad = || AiError::Invalid("there is no sound in it".into());
    let mut wav = wav::parse_wav(bytes).map_err(|_| bad())?;
    let second = wav.sample_rate as usize * wav.channels as usize;
    if second == 0 || wav.samples.is_empty() {
        return Err(bad());
    }
    wav.samples.truncate(second * LONGEST);
    Ok(Arc::new(Clip {
        sample_rate: wav.sample_rate,
        channels: wav.channels,
        samples: wav.samples,
    }))
}
