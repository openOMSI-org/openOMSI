//! Somebody crying out as they fall: the voices of the ticket packs have no such line.

use crate::Clip;
use std::sync::{Arc, OnceLock};

const HIGH: &[&[u8]] = &[
    include_bytes!("../data/cries/high-1.mp3"),
    include_bytes!("../data/cries/high-2.mp3"),
    include_bytes!("../data/cries/high-3.mp3"),
];
const LOW: &[&[u8]] = &[
    include_bytes!("../data/cries/low-1.mp3"),
    include_bytes!("../data/cries/low-2.mp3"),
];

/// Reads the cries on a thread of its own, so that the first one does not hold up the picture.
pub(crate) fn prepare() {
    std::thread::spawn(|| out(true, 0));
}

/// The cry of `speaker`, always the same one: a woman's or a child's (`high`), or a man's.
pub fn out(high: bool, speaker: u32) -> Arc<Clip> {
    static CLIPS: OnceLock<[Vec<Arc<Clip>>; 2]> = OnceLock::new();
    let clips = &CLIPS.get_or_init(|| [LOW, HIGH].map(|v| v.iter().map(|b| read(b)).collect()))
        [high as usize];
    clips[speaker as usize % clips.len()].clone()
}

fn read(bytes: &[u8]) -> Arc<Clip> {
    let w = crate::wav::parse_any(bytes).expect("a cry of the game's own");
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
    fn every_cry_can_be_read_and_is_short_and_loud() {
        for (high, n) in [(true, HIGH.len()), (false, LOW.len())] {
            for speaker in 0..n as u32 {
                let c = out(high, speaker);
                let seconds = c.samples.len() as f32 / c.channels as f32 / c.sample_rate as f32;
                assert!(
                    (0.2..2.0).contains(&seconds),
                    "{high} {speaker}: {seconds} s"
                );
                let peak = c.samples.iter().map(|s| i32::from(*s).abs()).max().unwrap();
                assert!(peak > 8000, "{high} {speaker}: {peak}");
            }
        }
    }
}
