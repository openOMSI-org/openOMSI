//! How economically a trip was driven (#5331): its own mark beside the report's, from what
//! the driver has in hand - how hard the bus is started, how late it is braked and how long the
//! engine idles. The trip's overall mark does not know of it.

use crate::score::Tally;

/// A start or a braking harder than this (m/s²) costs fuel that a calmer one would not; it is
/// over when the bus is back under `CALM`. Well below what a passenger calls a jolt.
const HARD_START: f32 = 1.4;
const LATE_BRAKING: f32 = 1.8;
const CALM: f32 = 0.7;
/// Standing with the engine on counts from this long on: no stop with passengers is idling (s).
const IDLE_FREE: f32 = 60.0;

/// What `Career::tick` keeps from frame to frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Watch {
    /// Within a hard start (1) or a late braking (-1) counted already.
    within: i8,
    standing: f32,
}

impl Watch {
    /// One frame of `dt` s at `speed` m/s, `along` the smoothed acceleration in the way the bus
    /// goes.
    pub fn step(&mut self, dt: f32, speed: f32, along: f32, engine: bool, counted: &mut Tally) {
        let now = if along > HARD_START {
            1
        } else if along < -LATE_BRAKING {
            -1
        } else if along.abs() < CALM {
            0
        } else {
            self.within
        };
        if now != self.within {
            match now {
                1 => counted.eager_starts += 1,
                -1 => counted.late_braking += 1,
                _ => {}
            }
            self.within = now;
        }
        if speed.abs() > 0.5 || !engine {
            self.standing = 0.0;
            return;
        }
        self.standing += dt;
        if self.standing > IDLE_FREE {
            counted.idle_seconds += dt as f64;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Habit {
    Starts,
    Braking,
    Idling,
}

impl Habit {
    pub fn title(self) -> &'static str {
        match self {
            Habit::Starts => "Hard acceleration",
            Habit::Braking => "Late braking",
            Habit::Idling => "Long idling",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Habit::Starts => "To save fuel: pull away more gently",
            Habit::Braking => "To save fuel: let the bus roll up to the stop and brake less",
            Habit::Idling => "To save fuel: switch the engine off on a long wait",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eco {
    /// 0 to 100.
    pub mark: f64,
    /// Each habit's figure: how often, or for how many seconds.
    pub habits: [(Habit, f64); 3],
    /// What cost the most, when it is worth a word.
    pub worst: Option<Habit>,
}

impl Eco {
    /// None where the bus told no consumption, or hardly drove.
    pub fn of(t: &Tally) -> Option<Eco> {
        if t.consumption().is_empty() || t.metres < 500.0 {
            return None;
        }
        // (an electric bus standing uses next to nothing)
        let idle = if t.fuel_litres > 0.0 {
            t.idle_seconds
        } else {
            0.0
        };
        let habits = [
            (Habit::Starts, t.eager_starts as f64),
            (Habit::Braking, t.late_braking as f64),
            (Habit::Idling, idle),
        ];
        let km = (t.metres / 1000.0).max(1.0);
        let cost = |(habit, n): (Habit, f64)| match habit {
            Habit::Idling => 0.1 * n / 60.0 / km,
            _ => 0.15 * n / km,
        };
        let mark = 100.0 * (-habits.into_iter().map(cost).sum::<f64>()).exp();
        let worst = habits
            .into_iter()
            .max_by(|a, b| cost(*a).total_cmp(&cost(*b)))
            .filter(|_| mark < 90.0)
            .map(|(habit, _)| habit);
        Some(Eco {
            mark,
            habits,
            worst,
        })
    }

    /// The rows of the report: the mark, then the habits that cost something.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let figure = |(habit, n): &(Habit, f64)| match habit {
            Habit::Idling => format!("{}:{:02}", *n as u64 / 60, *n as u64 % 60),
            _ => format!("{n:.0}"),
        };
        let habits = self.habits.iter().filter(|h| h.1 >= 1.0);
        std::iter::once(("Eco driving", format!("{:.0} / 100", self.mark)))
            .chain(habits.map(|h| (h.0.title(), figure(h))))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trip() -> Tally {
        Tally {
            metres: 8000.0,
            fuel_litres: 3.0,
            ..Default::default()
        }
    }

    #[test]
    fn a_start_and_a_braking_are_counted_once_each() {
        let (mut w, mut t) = (Watch::default(), Tally::default());
        for along in [0.5, 1.5, 1.2, 1.6, 0.3, -1.0, -2.0, -1.5, -2.5, 0.0, 1.5] {
            w.step(0.1, 5.0, along, true, &mut t);
        }
        assert_eq!((t.eager_starts, t.late_braking), (2, 1));
    }

    #[test]
    fn only_a_long_wait_with_the_engine_on_is_idling() {
        let wait = |secs: usize, engine: bool| {
            let (mut w, mut t) = (Watch::default(), Tally::default());
            for _ in 0..secs {
                w.step(1.0, 0.0, 0.0, engine, &mut t);
            }
            t.idle_seconds
        };
        assert_eq!(wait(60, true), 0.0);
        assert_eq!(wait(180, true), 120.0);
        assert_eq!(wait(180, false), 0.0);
    }

    #[test]
    fn a_calm_trip_is_perfect_and_the_worst_habit_gets_the_tip() {
        let calm = Eco::of(&trip()).unwrap();
        assert_eq!((calm.mark, calm.worst, calm.rows().len()), (100.0, None, 1));
        let rough = Tally {
            eager_starts: 12,
            late_braking: 3,
            idle_seconds: 65.0,
            ..trip()
        };
        let eco = Eco::of(&rough).unwrap();
        assert!(eco.mark > 50.0 && eco.mark < 80.0, "{}", eco.mark);
        assert_eq!(eco.worst, Some(Habit::Starts));
        assert_eq!(eco.rows()[3].1, "1:05");
    }

    #[test]
    fn a_bus_that_tells_no_consumption_has_no_mark() {
        let silent = Tally {
            fuel_litres: 0.0,
            ..trip()
        };
        assert_eq!(Eco::of(&silent), None);
        let electric = Tally {
            energy_kwh: 9.0,
            idle_seconds: 900.0,
            ..silent
        };
        assert_eq!(Eco::of(&electric).unwrap().mark, 100.0);
    }
}
