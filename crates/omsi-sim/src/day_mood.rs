//! How busy the session's day is: one draw from the session's seed that weighs on the random
//! traffic and on the people waiting at the stops, and what rain or snow adds to it.

use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering};

/// Never above 1: the player's traffic setting is a ceiling the frame time counts on.
pub const TRAFFIC_BAND: RangeInclusive<f32> = 0.8..=1.0;
pub const PASSENGER_BAND: RangeInclusive<f32> = 0.85..=1.15;
/// While rain or snow falls: some leave the car at home, more take the bus.
pub const WET_TRAFFIC: f32 = 0.9;
pub const WET_PASSENGERS: f32 = 1.1;

static NEUTRAL: AtomicBool = AtomicBool::new(false);

/// Timed and offscreen runs keep to a mood of 1, so that two builds are compared on one day.
pub fn keep_neutral(on: bool) {
    NEUTRAL.store(on, Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayMood {
    traffic: f32,
    passengers: f32,
}

impl Default for DayMood {
    fn default() -> Self {
        Self {
            traffic: 1.0,
            passengers: 1.0,
        }
    }
}

impl DayMood {
    /// The running session's; neutral without a session seed (tests, tools).
    pub fn of_session() -> Self {
        match omsi_script::session_seed() {
            Some(seed) if !NEUTRAL.load(Ordering::Relaxed) => Self::from_seed(seed),
            _ => Self::default(),
        }
    }

    pub fn from_seed(seed: u64) -> Self {
        let draw = omsi_script::mix_seed(seed ^ 0x6461_795f_6d6f_6f64);
        let busy = (draw >> 40) as f32 / (1u64 << 24) as f32;
        let within = |band: RangeInclusive<f32>| {
            (band.start() + (band.end() - band.start()) * busy).clamp(*band.start(), *band.end())
        };
        Self {
            traffic: within(TRAFFIC_BAND),
            passengers: within(PASSENGER_BAND),
        }
    }

    pub fn traffic(self, wet: bool) -> f32 {
        self.traffic * if wet { WET_TRAFFIC } else { 1.0 }
    }

    pub fn passengers(self, wet: bool) -> f32 {
        self.passengers * if wet { WET_PASSENGERS } else { 1.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_gives_one_mood_inside_the_bands_and_seeds_differ() {
        for seed in 1..=2000 {
            let mood = DayMood::from_seed(seed);
            assert_eq!(mood, DayMood::from_seed(seed));
            assert!(TRAFFIC_BAND.contains(&mood.traffic(false)), "{mood:?}");
            assert!(PASSENGER_BAND.contains(&mood.passengers(false)), "{mood:?}");
            assert!(mood.traffic(true) <= 1.0, "{mood:?}");
        }
        assert_ne!(DayMood::from_seed(1), DayMood::from_seed(2));
    }

    #[test]
    fn rain_thins_the_traffic_and_fills_the_stops() {
        let mood = DayMood::default();
        assert_eq!((mood.traffic(false), mood.passengers(false)), (1.0, 1.0));
        assert_eq!(mood.traffic(true), WET_TRAFFIC);
        assert_eq!(mood.passengers(true), WET_PASSENGERS);
    }
}
