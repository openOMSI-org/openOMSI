//! Knuckles on the glass of a bus door, made from noise and decaying tones when first wanted,
//! as the trolleybus's sounds are: the game has no recording of it.

use crate::Clip;
use std::sync::{Arc, OnceLock};

const RATE: u32 = 44100;
/// When each rap comes (s) and how hard it is.
const RAPS: [(f32, f32); 3] = [(0.0, 0.8), (0.17, 0.7), (0.33, 1.0)];
/// The tones of a pane in its rubber: frequency (Hz), share, how fast it dies away (1/s).
const TONES: [(f32, f32, f32); 3] = [
    (210.0, 0.45, 45.0),
    (640.0, 0.35, 70.0),
    (1750.0, 0.15, 130.0),
];

/// Three raps on the door.
pub fn on_door() -> Arc<Clip> {
    static CLIP: OnceLock<Arc<Clip>> = OnceLock::new();
    CLIP.get_or_init(|| Arc::new(raps())).clone()
}

fn raps() -> Clip {
    let n = (RATE as f32 * 0.55) as usize;
    let mut seed = 0x6b6e_6f63_6b21_u64;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let noise = (seed >> 40) as f32 / (1u32 << 23) as f32 - 1.0;
            let s: f32 = RAPS
                .iter()
                .filter(|(at, _)| t >= *at)
                .map(|(at, hard)| {
                    let u = t - at;
                    let ring: f32 = TONES
                        .iter()
                        .map(|(f, k, d)| k * (std::f32::consts::TAU * f * u).sin() * (-u * d).exp())
                        .sum();
                    hard * (ring + 0.3 * noise * (-u * 500.0).exp())
                })
                .sum();
            (s.clamp(-1.0, 1.0) * 30000.0) as i16
        })
        .collect();
    Clip {
        sample_rate: RATE,
        channels: 1,
        samples,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_raps_that_can_be_heard_and_die_away() {
        let c = on_door();
        let loudest = |from: f32, to: f32| {
            c.samples[(from * RATE as f32) as usize..(to * RATE as f32) as usize]
                .iter()
                .map(|s| i32::from(*s).abs())
                .max()
                .unwrap()
        };
        for (at, _) in RAPS {
            assert!(loudest(at, at + 0.03) > 9000, "the rap at {at} s");
        }
        assert!(loudest(0.13, 0.165) < 1500, "quiet between the raps");
        assert!(loudest(0.52, 0.54) < 300, "and at the end");
    }
}
