//! Somebody crying out as they fall, sung by a few formants when first wanted, as the
//! knocking on a door is made: the voices of the ticket packs have no such line.

use crate::Clip;
use std::sync::{Arc, OnceLock};

const RATE: u32 = 44100;

struct Voice {
    seconds: f32,
    /// The pitch (Hz) as the cry begins, at its highest and as it ends.
    pitch: [f32; 3],
    /// The resonances of an open "ah": frequency, width (Hz) and strength.
    formants: [(f32, f32, f32); 4],
}

const HIGH: Voice = Voice {
    seconds: 0.75,
    pitch: [480.0, 860.0, 560.0],
    formants: [
        (950.0, 160.0, 1.0),
        (1550.0, 200.0, 0.7),
        (2950.0, 280.0, 0.45),
        (4100.0, 400.0, 0.2),
    ],
};
const LOW: Voice = Voice {
    seconds: 0.65,
    pitch: [210.0, 390.0, 230.0],
    formants: [
        (760.0, 130.0, 1.0),
        (1250.0, 160.0, 0.7),
        (2600.0, 250.0, 0.4),
        (3500.0, 350.0, 0.18),
    ],
};
/// When the pitch is at its highest, as a share of the cry.
const PEAK: f32 = 0.22;

/// A short "ah!": a woman's or a child's (`high`), or a man's.
pub fn out(high: bool) -> Arc<Clip> {
    static CLIPS: [OnceLock<Arc<Clip>>; 2] = [OnceLock::new(), OnceLock::new()];
    CLIPS[high as usize]
        .get_or_init(|| Arc::new(sing(if high { &HIGH } else { &LOW })))
        .clone()
}

fn sing(v: &Voice) -> Clip {
    let tau = std::f32::consts::TAU;
    let smooth = |x: f32| x * x * (3.0 - 2.0 * x);
    let resonance = |f: f32| -> f32 {
        v.formants
            .iter()
            .map(|(at, width, k)| k / (1.0 + ((f - at) / width).powi(2)))
            .sum()
    };
    let n = (RATE as f32 * v.seconds) as usize;
    let mut seed = 0x6372_7921_u64;
    let (mut phase, mut breath, mut jitter) = (0.0f32, 0.0f32, 0.0f32);
    let raw: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let at = i as f32 / n as f32;
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let noise = (seed >> 40) as f32 / (1u32 << 23) as f32 - 1.0;
            breath += (noise - breath) * 0.35;
            jitter += (noise - jitter) * 0.002;
            let [from, top, to] = v.pitch;
            let pitch = if at < PEAK {
                from + (top - from) * smooth(at / PEAK)
            } else {
                top + (to - top) * smooth((at - PEAK) / (1.0 - PEAK))
            } * (1.0 + 0.6 * jitter);
            phase = (phase + pitch / RATE as f32).fract();
            let voiced: f32 = (1..)
                .map(|k| (k as f32, k as f32 * pitch))
                .take_while(|(_, f)| *f < 7000.0)
                .map(|(k, f)| (tau * k * phase).sin() * resonance(f) / k.sqrt())
                .sum();
            // (a strained voice is rough)
            let rough = 1.0 - 0.22 * (0.5 + 0.5 * (tau * 73.0 * t).sin());
            let loud = (t / 0.03).min(1.0) * smooth(((1.0 - at) / 0.45).min(1.0));
            (voiced * rough + 0.25 * breath) * loud
        })
        .collect();
    let peak = raw.iter().fold(1e-6f32, |m, s| m.max(s.abs()));
    Clip {
        sample_rate: RATE,
        channels: 1,
        samples: raw.iter().map(|s| (s / peak * 28000.0) as i16).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cry_is_loud_and_dies_away_and_a_womans_is_higher() {
        let crossings = |high: bool| {
            let c = out(high);
            let loudest = |s: &[i16]| s.iter().map(|s| i32::from(*s).abs()).max().unwrap();
            let n = c.samples.len();
            assert!(loudest(&c.samples[..n / 2]) > 20000);
            assert!(loudest(&c.samples[n - 200..]) < 600);
            assert_eq!(c.samples[0], 0, "no click");
            c.samples
                .windows(2)
                .filter(|w| w[0] < 0 && w[1] >= 0)
                .count() as f32
                / n as f32
        };
        assert!(crossings(true) > crossings(false));
    }
}
