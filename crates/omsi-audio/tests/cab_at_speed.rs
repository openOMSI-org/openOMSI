//! In a process of its own: the origin of the places is one for the whole program.

use glam::DVec3;
use omsi_audio::place::{hear_from, near, world};
use omsi_audio::{AudioEngine, Clip, Listener, VoiceParams};
use std::sync::Arc;

const TICK_S: f64 = 1.0 / 60.0;
const SPEED: f64 = 15.0;

/// The lowest and highest sample of a bell beside the driver's ear: 240 pictures a second of a
/// bus going north from `start`, stepped at 60.
fn bell_heard(start: DVec3) -> (f32, f32) {
    let engine = AudioEngine::capture(48_000);
    let clip = Arc::new(Clip {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![16_384; 48_000],
    });
    let bus = |ticks: f64| start + DVec3::Y * ticks * TICK_S * SPEED;
    let bell = |ticks: u32| VoiceParams {
        looping: true,
        position: Some(near(bus(ticks.into()) + DVec3::new(0.3, 0.7, 1.5))),
        range: 0.5,
        doppler: false,
        vehicle: Some(near(bus(ticks.into()))),
        ..Default::default()
    };
    hear_from(start);
    let id = engine.play(clip, bell(0));
    let mut heard = Vec::new();
    for frame in 1..480u32 {
        if frame % 4 == 0 {
            engine.set_params(id, bell(frame / 4));
            heard.extend(engine.render_capture(100));
        }
        let drawn = bus(f64::from(frame) / 4.0 - 1.0);
        engine.set_listener(Listener {
            position: near(drawn + DVec3::new(0.0, 0.0, 1.5)),
            vehicle: Some(near(drawn)),
            ..Default::default()
        });
        heard.extend(engine.render_capture(100));
    }
    let left = heard.iter().step_by(2).skip(4_800);
    left.fold((f32::MAX, 0.0), |(a, b), s| (a.min(*s), b.max(*s)))
}

#[test]
fn a_sound_in_the_cab_is_steady_at_speed_wherever_the_map_lies() {
    let spandau = DVec3::new(887_991.8, 4_197_635.0, 32.0);
    for start in [DVec3::new(300.0, 20.0, 5.0), spandau] {
        let (low, high) = bell_heard(start);
        assert!(low > 0.0 && high < low * 1.01, "{start}: {low} to {high}");
        assert!((world(near(start)) - start).length() < 1e-3);
    }
}
