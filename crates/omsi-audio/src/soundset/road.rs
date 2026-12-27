//! The road as the sound configurations hear it.
//!
//! `StreetCond` is above 1 under snow, and a snowfall soaks the road as rain does, in a frost
//! too. The stock configurations fade `WetLane_1.wav` in up to 1 and `WetLane_2.wav` up to 2,
//! so every snowy road rolled with the full hiss of a rainy one, where OMSI 2 is quiet. The
//! sound sets read the liquid water on it instead; the scripts, the HTML pages, the grip and
//! the dirt keep `StreetCond` as it is.

use std::sync::atomic::{AtomicU32, Ordering};

use omsi_vehicle::SoundEntry;

/// The air's temperature (°C, bits of an f32) while the roads are under snow; NaN: no snow.
static SNOW_TEMPERATURE: AtomicU32 = AtomicU32::new(0x7fc0_0000);

/// The settings' share of the wet road's hiss (bits of an f32; 0 here is the file's 1).
static WET_VOLUME: AtomicU32 = AtomicU32::new(0);

/// How loud the tyres on a wet road are, 0 .. 1 (`vol_wet_road`, #5189), for all sound sets.
pub fn set_wet_road_volume(share: f32) {
    WET_VOLUME.store((1.0 - share.clamp(0.0, 1.0)).to_bits(), Ordering::Relaxed);
}

pub(super) fn wet_volume() -> f32 {
    1.0 - f32::from_bits(WET_VOLUME.load(Ordering::Relaxed))
}

/// An entry that is silent on a dry road and heard on a wet one (`WetLane_1.wav`, the
/// splashes): what the wet road slider turns down.
pub(super) fn is_wet_road(def: &SoundEntry) -> bool {
    def.vol_curves.iter().any(|c| {
        c.variable.trim().eq_ignore_ascii_case("StreetCond") && super::curve(&c.points, 0.0) <= 0.0
    })
}

/// Tell the sound sets that the roads are under snow, with the air's temperature (°C), or
/// `None` without snow. One weather for all of them: the player's bus, the traffic's and the
/// LAN players'.
pub fn set_snowy_road(temperature: Option<f32>) {
    SNOW_TEMPERATURE.store(temperature.unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
}

/// Variable `name` of value `v` as a sound configuration reads it.
pub(super) fn heard(name: &str, v: Option<f32>) -> Option<f32> {
    let t = f32::from_bits(SNOW_TEMPERATURE.load(Ordering::Relaxed));
    if t.is_nan() || !name.trim().eq_ignore_ascii_case("StreetCond") {
        return v;
    }
    v.map(|cond| water_on_snow(cond, t))
}

/// The liquid water on a snowy road, 0 .. 1: none in a frost, the slush's above 0 °C.
fn water_on_snow(street_cond: f32, temperature: f32) -> f32 {
    if temperature <= 0.0 {
        0.0
    } else {
        (street_cond - 1.0).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ctx, eval, globals};
    use super::*;
    use omsi_vehicle::VolCurve;

    /// The stock `WetLane_1.wav` and `WetLane_2.wav` on a road of `street_cond`: how loud.
    fn wet_lanes(street_cond: f32, snow: Option<f32>) -> (f32, f32) {
        set_snowy_road(snow);
        let var = |n: &str| {
            let v = n.eq_ignore_ascii_case("StreetCond").then_some(street_cond);
            heard(n, v)
        };
        let lane = |points: &[(f32, f32)]| {
            let def = SoundEntry {
                volume: 1.0,
                vol_curves: vec![VolCurve {
                    variable: "StreetCond".into(),
                    points: points.to_vec(),
                }],
                ..Default::default()
            };
            eval(&ctx(4, false), def, &var).gain
        };
        let gains = (
            lane(&[(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)]),
            lane(&[(1.0, 0.0), (2.0, 1.0)]),
        );
        set_snowy_road(None);
        gains
    }

    /// A snowfall at -7 °C (`StreetCond` 2) rolled as on a rainy road.
    #[test]
    fn a_frozen_snowy_road_is_not_wet_to_the_sounds() {
        let _turn = globals();
        let quiet = |(a, b): (f32, f32)| a < 0.01 && b < 0.01;
        assert!(quiet(wet_lanes(2.0, Some(-7.0))), "a snowfall in a frost");
        assert!(quiet(wet_lanes(1.0, Some(-7.0))), "snow lying in a frost");
        assert!(quiet(wet_lanes(1.0, Some(2.0))), "snow with no water on it");
        assert!(wet_lanes(2.0, Some(1.0)).0 > 0.9, "slush hisses");
        assert!(wet_lanes(1.0, None).0 > 0.9, "a soaked road hisses");
        assert!(quiet(wet_lanes(0.0, None)), "a dry road");
    }

    #[test]
    fn the_slider_turns_down_the_wet_road_alone() {
        let _turn = globals();
        let entry = |variable: &str, points: &[(f32, f32)]| SoundEntry {
            volume: 1.0,
            vol_curves: vec![VolCurve {
                variable: variable.into(),
                points: points.to_vec(),
            }],
            ..Default::default()
        };
        let wet = |_: &str| Some(1.0);
        let gain = |def| eval(&ctx(4, false), def, &wet).gain;
        set_wet_road_volume(0.25);
        let lane = gain(entry("StreetCond", &[(0.0, 0.0), (1.0, 1.0)]));
        let dry = gain(entry("StreetCond", &[(0.0, 1.0), (2.0, 1.0)]));
        let other = gain(entry("Velocity", &[(0.0, 0.0), (1.0, 1.0)]));
        set_wet_road_volume(1.0);
        assert!((lane - 0.25).abs() < 1e-3, "{lane}");
        assert!(
            (dry - 1.0).abs() < 1e-3 && (other - 1.0).abs() < 1e-3,
            "{dry} {other}"
        );
    }

    #[test]
    fn only_the_state_of_the_road_is_heard_otherwise() {
        let _turn = globals();
        set_snowy_road(Some(-7.0));
        assert_eq!(heard("streetcond", Some(2.0)), Some(0.0), "in any case");
        assert_eq!(heard("StreetCond", None), None);
        assert_eq!(heard("Velocity", Some(40.0)), Some(40.0));
        set_snowy_road(None);
        assert_eq!(heard("StreetCond", Some(2.0)), Some(2.0));
    }
}
