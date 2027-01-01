//! The game's own recordings: the AI vehicles' horns, the knocking on a bus door, a trolleybus's
//! gear, the bodywork scraping along something and glass cracking (where they come from: `data/sounds/CREDITS.txt`).

use crate::Clip;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

macro_rules! sounds {
    ($($file:literal),+) => {
        &[$(include_bytes!(concat!("../data/sounds/", $file)) as &[u8]),+]
    };
}

#[derive(Clone, Copy)]
pub enum Sound {
    CarHorn,
    HeavyHorn,
    Knock,
    /// Bodywork sliding along something: a loop.
    Scrape,
    /// A shoe sliding along the wire: a loop.
    TrolleyHiss,
    TrolleyArc,
    /// A shoe meeting the wire, a pole its stop.
    TrolleyThud,
    TrolleyContactor,
    TrolleyFrog,
    /// The pole latching on its hook, or the hook letting go.
    TrolleyHook,
    /// A pane cracking where it was hit.
    Glass,
}

/// In the order of `Sound`. (The loops are FLAC: an MP3 adds silence at its ends.)
const FILES: [&[&[u8]]; 11] = [
    sounds!["horn-1.mp3", "horn-2.mp3", "horn-3.mp3", "horn-4.mp3"],
    sounds!["heavy-1.mp3", "heavy-2.mp3"],
    sounds![
        "knock-1.mp3",
        "knock-2.mp3",
        "knock-3.mp3",
        "knock-4.mp3",
        "knock-5.mp3"
    ],
    sounds!["scrape.flac"],
    sounds!["trolley-hiss.flac"],
    sounds!["trolley-arc.mp3"],
    sounds!["trolley-thud.mp3"],
    sounds!["trolley-contactor-1.mp3", "trolley-contactor-2.mp3"],
    sounds!["trolley-frog-1.mp3", "trolley-frog-2.mp3"],
    sounds!["trolley-hook-1.mp3", "trolley-hook-2.mp3"],
    sounds![
        "glass-1.mp3",
        "glass-2.mp3",
        "glass-3.mp3",
        "glass-4.mp3",
        "glass-5.mp3",
        "glass-6.mp3",
        "glass-7.mp3",
        "glass-8.mp3"
    ],
];

/// Reads the recordings on a thread of its own, so that the first one does not hold up the picture.
pub(crate) fn prepare() {
    std::thread::spawn(|| {
        all(Sound::Knock);
        crate::siren::two_tone();
    });
}

/// Every recording of `sound`.
pub fn all(sound: Sound) -> &'static [Arc<Clip>] {
    static CLIPS: OnceLock<[Vec<Arc<Clip>>; FILES.len()]> = OnceLock::new();
    &CLIPS.get_or_init(|| FILES.map(|v| v.iter().map(|b| read(b)).collect()))[sound as usize]
}

/// One of `clips`, another one each time; None where there is none.
pub fn next_of(clips: &[Arc<Clip>]) -> Option<Arc<Clip>> {
    static TURN: AtomicUsize = AtomicUsize::new(0);
    let turn = TURN.fetch_add(1, Ordering::Relaxed);
    clips.get(turn % clips.len().max(1)).cloned()
}

/// The horn of AI vehicle `id`, always the same one; `heavy`: a bus or a lorry.
pub fn horn(heavy: bool, id: u64) -> Arc<Clip> {
    let horns = all(if heavy {
        Sound::HeavyHorn
    } else {
        Sound::CarHorn
    });
    horns[(id % horns.len() as u64) as usize].clone()
}

fn read(bytes: &[u8]) -> Arc<Clip> {
    let w = crate::wav::parse_any(bytes).expect("a sound of the game's own");
    Arc::new(Clip {
        sample_rate: w.sample_rate,
        channels: w.channels,
        samples: w.samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_recording_can_be_read_and_heard() {
        for (i, bytes) in FILES.iter().flat_map(|f| f.iter()).enumerate() {
            let c = read(bytes);
            let seconds = c.frames() as f32 / c.sample_rate as f32;
            assert!((0.2..5.0).contains(&seconds), "{i}: {seconds} s");
            let peak = c.samples.iter().map(|s| i32::from(*s).abs()).max().unwrap();
            assert!(peak > 2500, "{i}: {peak}");
        }
    }

    #[test]
    fn the_loops_have_no_gap() {
        for sound in [Sound::Scrape, Sound::TrolleyHiss] {
            let c = &all(sound)[0];
            let edge = c.sample_rate as usize / 50;
            let loud = |s: &[i16]| s.iter().any(|s| s.unsigned_abs() > 100);
            assert!(loud(&c.samples[..edge]) && loud(&c.samples[c.samples.len() - edge..]));
        }
    }

    #[test]
    fn a_sound_with_several_recordings_changes_each_time() {
        let hooks = all(Sound::TrolleyHook);
        assert!((0..20).any(|_| Arc::ptr_eq(&next_of(hooks).unwrap(), &hooks[1])));
        assert!(next_of(&[]).is_none());
    }
}
