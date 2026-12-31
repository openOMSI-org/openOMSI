//! The two-tone horn of the police cars that have none of their own, made here.

use crate::soundset::outside_vol;
use crate::{AudioEngine, Clip, VoiceId, VoiceParams};
use glam::Vec3;
use std::sync::{Arc, OnceLock};

/// How loud it is at most, within `RANGE` metres: under a car's horn (`recorded::horn`).
const VOLUME: f32 = 0.35;
const RANGE: f32 = 20.0;
/// As far as the traffic's sounds go (m), fading out over the last `FADE`.
const HEARD: f32 = 250.0;
const FADE: f32 = 150.0;
/// A horn that starts takes this long to its full level (s).
const RISE: f32 = 2.0;
/// Heard from a cab (Hz), as the traffic's horns.
const CAB_LOWPASS: f32 = 1500.0;

/// The two tones (Hz) and how long each sounds (s).
const TONES: [f64; 2] = [435.0, 580.0];
const TONE: f64 = 0.55;
/// The strength of each harmonic, how far each is shifted against the one before (rad), and
/// how hard they are driven into the soft clip.
const HARMONICS: [f64; 8] = [1.0, 0.75, 0.6, 0.42, 0.3, 0.2, 0.13, 0.08];
const SHIFT: f64 = 0.6;
const DRIVE: f64 = 1.3;
/// Each tone's rise and fall (s).
const SOFT: f64 = 0.012;
/// The street's echoes: how late (s) and how strong.
const ECHOES: [(f64, f64); 3] = [(0.031, 0.16), (0.053, 0.11), (0.089, 0.07)];
const PEAK: f64 = 24_000.0;
const RATE: u32 = 48_000;

#[derive(Default)]
pub struct Sirens {
    /// Each car's voice, and since when it sounds.
    voices: Vec<(u64, VoiceId, f32)>,
}

impl Sirens {
    pub fn is_silent(&self) -> bool {
        self.voices.is_empty()
    }

    /// Exactly `cars` (id, place) sound their horn at `now` (s). `muffled`: heard from a cab.
    pub fn update(
        &mut self,
        audio: &AudioEngine,
        cars: &[(u64, Vec3)],
        now: f32,
        muffled: bool,
        volume: f32,
    ) {
        let ear = audio.listener_position();
        let (cab, lowpass_hz) = match muffled {
            true => ((0.2 + outside_vol()).min(1.0), CAB_LOWPASS),
            false => (1.0, 0.0),
        };
        let loud = VOLUME * volume * cab;
        let gain = |at: Vec3| loud * ((HEARD - at.distance(ear)) / FADE).clamp(0.0, 1.0);
        self.voices.retain(|&(id, voice, _)| {
            let on = audio.is_playing(voice) && cars.iter().any(|c| c.0 == id && gain(c.1) > 0.0);
            if !on {
                audio.stop(voice);
            }
            on
        });
        if !audio.is_heard() {
            return;
        }
        for &(id, at) in cars.iter().filter(|c| gain(c.1) > 0.0) {
            let old = self.voices.iter().find(|v| v.0 == id);
            let since = old.map_or(now, |v| v.2);
            let params = VoiceParams {
                gain: gain(at) * ((now - since) / RISE).clamp(0.0, 1.0),
                looping: true,
                position: Some(at),
                range: RANGE,
                lowpass_hz,
                ..Default::default()
            };
            match old {
                Some(v) => audio.set_params(v.1, params),
                None => (self.voices).push((id, audio.play(two_tone(), params), since)),
            }
        }
    }
}

/// Both tones once, to be looped. Made ahead of the first call, on the thread that reads the
/// recordings (`recorded::prepare`).
pub(crate) fn two_tone() -> Arc<Clip> {
    static CLIP: OnceLock<Arc<Clip>> = OnceLock::new();
    CLIP.get_or_init(|| {
        let rate = RATE as f64;
        let n = (rate * TONE).round() as usize;
        let mut phase = 0.0;
        let mut dry = Vec::with_capacity(2 * n);
        for f in TONES {
            for k in 0..n {
                let v: f64 = (HARMONICS.iter().enumerate())
                    .map(|(h, a)| a * ((h + 1) as f64 * phase + SHIFT * h as f64).sin())
                    .sum();
                let soft = (k.min(n - 1 - k) as f64 / (SOFT * rate)).min(1.0);
                dry.push((DRIVE * v).tanh() * soft);
                phase = (phase + std::f64::consts::TAU * f / rate) % std::f64::consts::TAU;
            }
        }
        // (the end's echoes sound over the start: the loop goes on)
        let wet: Vec<f64> = (0..dry.len())
            .map(|k| {
                let echo = |(late, a): &(f64, f64)| {
                    a * dry[(k + dry.len() - (late * rate) as usize) % dry.len()]
                };
                dry[k] + ECHOES.iter().map(echo).sum::<f64>()
            })
            .collect();
        let peak = wet.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
        Arc::new(Clip {
            sample_rate: RATE,
            channels: 1,
            samples: wet.iter().map(|v| (v / peak * PEAK) as i16).collect(),
        })
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How strong `f` is in `s`.
    fn strength(s: &[i16], f: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (k, v) in s.iter().enumerate() {
            let a = std::f64::consts::TAU * f * k as f64 / RATE as f64;
            re += *v as f64 * a.cos();
            im += *v as f64 * a.sin();
        }
        re.hypot(im) / s.len() as f64
    }

    fn loudest(s: &[i16]) -> i32 {
        s.iter().map(|s| i32::from(*s).abs()).max().unwrap()
    }

    #[test]
    fn the_horn_has_two_tones_and_loops_without_a_click_or_a_gap() {
        let c = two_tone();
        let (low, high) = c.samples.split_at(c.samples.len() / 2);
        assert!(strength(low, TONES[0]) > 5.0 * strength(low, TONES[1]));
        assert!(strength(high, TONES[1]) > 5.0 * strength(high, TONES[0]));
        assert!((23_990..=24_000).contains(&loudest(&c.samples)));
        let step = |a: i16, b: i16| (i32::from(a) - i32::from(b)).abs();
        let steepest = c.samples.windows(2).map(|w| step(w[0], w[1])).max();
        assert!(step(high[high.len() - 1], low[0]) < steepest.unwrap() / 4);
        assert!(loudest(&low[..RATE as usize / 100]) > 2_000, "the echoes");
    }

    #[test]
    fn it_rises_fades_with_the_distance_and_stops() {
        let audio = AudioEngine::capture(48_000);
        let mut s = Sirens::default();
        let mut now = 0.0;
        // two updates `RISE` apart: at its full level, whether it started or went on
        let mut at = |s: &mut Sirens, x: f32, muffled, volume| {
            for _ in 0..2 {
                s.update(&audio, &[(7, Vec3::X * x)], now, muffled, volume);
                audio.render_capture(480);
                now += RISE;
            }
            s.voices.first().map(|v| audio.voice_state(v.1).unwrap().1)
        };
        let near = at(&mut s, 20.0, false, 1.0).unwrap();
        assert!((near - VOLUME).abs() < 1e-3, "{near}");
        assert!(at(&mut s, 100.0, false, 1.0).unwrap() < near * 0.21);
        assert!(at(&mut s, 200.0, false, 1.0).unwrap() < near * 0.04);
        let half = at(&mut s, 20.0, false, 0.5).unwrap();
        assert!((half - near * 0.5).abs() < 1e-3, "the traffic's volume");
        assert_eq!(s.voices.len(), 1);
        assert_eq!(at(&mut s, 260.0, false, 1.0), None, "too far");
        assert_eq!(at(&mut s, 20.0, false, 0.0), None, "the volume at 0");

        s.update(&audio, &[(7, Vec3::X * 20.0)], now, false, 1.0);
        let start = audio.voice_state(s.voices[0].1).unwrap();
        assert_eq!(start.1, 0.0, "it rises from nothing");
        s.update(&audio, &[(7, Vec3::X * 20.0)], now + 1.0, true, 1.0);
        assert!(audio.render_capture(4800).iter().any(|v| v.abs() > 0.005));
        let cab = audio.voice_state(s.voices[0].1).unwrap().0;
        assert_eq!(cab.lowpass_hz, CAB_LOWPASS);
        s.update(&audio, &[], now, false, 1.0);
        assert!(s.is_silent() && audio.voice_count() == 0, "stopped");
    }
}
