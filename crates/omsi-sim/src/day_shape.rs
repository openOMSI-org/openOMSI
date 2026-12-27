//! What the calendar does to a day's traffic and passengers: a Saturday and a Sunday without
//! the morning rush, a Friday whose afternoon rush comes earlier, school holidays with a
//! thinner one. Only with the `ai_varied_days` setting, and only where the map has no curve of
//! its own for the day: most maps have one curve for every day of the week.

use omsi_map::global::curve_at;

/// Today, as the calendar of the map has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Today {
    /// 0 Monday .. 6 Sunday.
    pub weekday: i32,
    pub holiday: bool,
    pub school_holiday: bool,
}

/// The share of an ordinary working day's traffic by the hour. Never above 1: the player's
/// traffic setting is a ceiling the frame time counts on.
const SATURDAY: [(f32, f32); 7] = [
    (0.0, 1.0),
    (4.0, 0.8),
    (7.0, 0.45),
    (10.0, 0.85),
    (13.0, 0.9),
    (18.0, 0.8),
    (22.0, 1.0),
];
const SUNDAY: [(f32, f32); 7] = [
    (0.0, 1.0),
    (4.0, 0.7),
    (7.0, 0.25),
    (10.0, 0.5),
    (14.0, 0.7),
    (18.0, 0.75),
    (22.0, 0.8),
];
const SCHOOL_HOLIDAY: [(f32, f32); 6] = [
    (5.0, 1.0),
    (7.0, 0.8),
    (10.0, 0.92),
    (13.0, 0.85),
    (17.0, 0.92),
    (20.0, 1.0),
];
/// How many hours a Friday runs ahead of the other days.
const FRIDAY_AHEAD: [(f32, f32); 4] = [(11.0, 0.0), (14.0, 1.0), (16.0, 1.0), (19.0, 0.0)];

impl Today {
    /// How much of a working day's traffic there is at `hour`.
    pub fn traffic(self, hour: f32) -> f32 {
        match self.weekday {
            _ if self.holiday => curve_at(&SUNDAY, hour),
            6 => curve_at(&SUNDAY, hour),
            5 => curve_at(&SATURDAY, hour),
            _ if self.school_holiday => curve_at(&SCHOOL_HOLIDAY, hour),
            _ => 1.0,
        }
    }

    /// The same for the people at the stops. Fewer buses run then as well, so each stop loses
    /// only half of what the streets do.
    pub fn passengers(self, hour: f32) -> f32 {
        (1.0 + self.traffic(hour)) * 0.5
    }

    /// The hour of the working day's curve that `hour` is like: on a Friday the afternoon
    /// comes up to an hour early.
    pub fn like_hour(self, hour: f32) -> f32 {
        if self.weekday == 4 && !self.holiday {
            hour + curve_at(&FRIDAY_AHEAD, hour)
        } else {
            hour
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(weekday: i32) -> Today {
        Today {
            weekday,
            ..Default::default()
        }
    }

    #[test]
    fn a_weekend_has_no_morning_rush_and_no_day_is_busier_than_a_working_one() {
        assert_eq!(day(1).traffic(7.0), 1.0);
        assert!(day(5).traffic(7.0) < 0.5);
        assert!(day(6).traffic(7.0) < day(5).traffic(7.0));
        let holiday = Today {
            holiday: true,
            ..day(1)
        };
        assert_eq!(holiday.traffic(7.0), day(6).traffic(7.0));
        let no_school = Today {
            school_holiday: true,
            ..day(1)
        };
        assert!(no_school.traffic(7.0) < 1.0);
        for d in [day(4), day(5), day(6), holiday, no_school] {
            for step in 0..96 {
                let hour = step as f32 / 4.0;
                assert!((0.0..=1.0).contains(&d.traffic(hour)), "{d:?} {hour}");
                assert!(d.passengers(hour) >= d.traffic(hour), "{d:?} {hour}");
            }
        }
    }

    #[test]
    fn a_friday_afternoon_runs_ahead_and_never_backwards() {
        assert_eq!(day(4).like_hour(8.0), 8.0);
        assert_eq!(day(4).like_hour(15.0), 16.0);
        assert_eq!(day(4).like_hour(20.0), 20.0);
        assert_eq!(day(3).like_hour(15.0), 15.0);
        let hours: Vec<f32> = (0..=240)
            .map(|i| day(4).like_hour(i as f32 / 10.0))
            .collect();
        assert!(hours.windows(2).all(|w| w[0] < w[1]));
    }
}
