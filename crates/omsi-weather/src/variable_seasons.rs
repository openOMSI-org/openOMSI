//! Seasons that change on a date of their own for each plant, around the map's dates.
//!
//! `global.cfg` gives every `[addseason]` one start and end day of the year, so all trees
//! turn on the same day. With `OMSI_VARIABLE_SEASONS` the days are spread over a fortnight
//! on either side of each boundary: the map still shows the date's predominant look, while
//! each plant has a fixed number (`omsi_texture::unit_hash` of its place) that decides
//! whether it already wears the next look. The plants therefore change on different days,
//! in the same order every time and for every player in a session (#4155).
//!
//! This is the by-date counterpart of the phases in [`crate::season_phase`]: a season
//! chosen there keeps its own mix, and without the switch OMSI's single change date stands.

use omsi_map::global::Season;
use omsi_texture::SeasonMix;

/// How many days before and after a map's date a plant may change.
pub const VARIANCE_DAYS: i32 = 15;

/// The share moves in quarters, not daily: the streamer reloads loaded tiles whenever it
/// changes, and 31 reloads around each boundary stalled the game at every in-game midnight.
const SHARE_STEPS: i32 = 4;

/// The mix of looks near a season boundary on `day_of_year` (1-based, as `SimClock` has it):
/// `None` away from every boundary, or when the two sides use the same texture folder.
/// `from` is the look the map shows before the date, `to` the one after it; `share` is how
/// many of the plants have changed by this day. `year` supplies the leap-year-aware length
/// used to wrap dates around the turn of the year.
pub fn mix_on(seasons: &[Season], day_of_year: i32, year: i32) -> Option<SeasonMix> {
    let year_len = omsi_sim::clock::days_in_year(year);
    let mut nearest: Option<(i32, i32, i32, i32)> = None; // (days away, delta, before, after)
    for s in seasons {
        let changes = [
            (
                s.start_day,
                kind_at(seasons, previous_day(s.start_day, year_len)),
                s.kind,
            ),
            (s.end_day, s.kind, kind_at(seasons, s.end_day)),
        ];
        for (day, before, after) in changes {
            if before == after || different_folders(before, after).is_none() {
                continue;
            }
            let Some(delta) = delta(day_of_year, day, year_len) else {
                continue;
            };
            if nearest
                .as_ref()
                .is_none_or(|(away, _, _, _)| delta.abs() < *away)
            {
                nearest = Some((delta.abs(), delta, before, after));
            }
        }
    }
    let (_, delta, before, after) = nearest?;
    let (from, to) = different_folders(before, after)?;
    let days = (delta + VARIANCE_DAYS + 1).clamp(0, 2 * VARIANCE_DAYS + 1);
    let share = (days * SHARE_STEPS / (2 * VARIANCE_DAYS + 1)) as f32 / SHARE_STEPS as f32;
    Some(SeasonMix { from, to, share })
}

/// The day of the year just before a boundary (the year's last day at the start of it).
fn previous_day(day: i32, year_len: i32) -> i32 {
    if day > 1 { day - 1 } else { year_len }
}

/// The season kind of a day, as `GlobalCfg::season_kind` has it (0 = summer).
fn kind_at(seasons: &[Season], day: i32) -> i32 {
    seasons
        .iter()
        .find(|s| day >= s.start_day && day < s.end_day)
        .map(|s| s.kind)
        .unwrap_or(0)
}

/// The two texture folders of a change, when they differ (kinds 3 and 4 share `Winter`).
fn different_folders(before: i32, after: i32) -> Option<(Option<String>, Option<String>)> {
    let folders = (
        Season::folder(before).map(String::from),
        Season::folder(after).map(String::from),
    );
    let same = match (&folders.0, &folders.1) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (None, None) => true,
        _ => false,
    };
    (!same).then_some(folders)
}

/// Signed days from `boundary` to `day`, also across the turn of the year.
fn delta(day: i32, boundary: i32, year_len: i32) -> Option<i32> {
    let d = day - boundary;
    [d, d - year_len, d + year_len]
        .into_iter()
        .find(|d| d.abs() <= VARIANCE_DAYS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn season(kind: i32, start_day: i32, end_day: i32) -> Season {
        Season {
            kind,
            start_day,
            end_day,
        }
    }

    #[test]
    fn plants_turn_over_thirty_one_days_around_a_map_date() {
        let seasons = [season(2, 250, 320)];
        let early = mix_on(&seasons, 235, 2025).unwrap();
        assert_eq!(early.from, None);
        assert_eq!(early.to.as_deref(), Some("fall"));
        assert!((0.0..0.1).contains(&early.share), "{}", early.share);
        let on_the_date = mix_on(&seasons, 250, 2025).unwrap();
        assert!(
            (0.45..0.55).contains(&on_the_date.share),
            "{}",
            on_the_date.share
        );
        let late = mix_on(&seasons, 265, 2025).unwrap();
        assert_eq!(late.share, 1.0);
        assert!(mix_on(&seasons, 234, 2025).is_none());
    }

    #[test]
    fn the_lagging_look_is_the_map_previous_one_after_the_date() {
        let seasons = [season(2, 250, 320)];
        let m = mix_on(&seasons, 320, 2025).unwrap();
        assert_eq!(m.from.as_deref(), Some("fall"));
        assert_eq!(m.to, None);
        assert!((0.45..0.55).contains(&m.share), "{}", m.share);
    }

    #[test]
    fn a_change_at_the_new_year_wraps_round() {
        let seasons = [season(1, 1, 100)];
        let m = mix_on(&seasons, 360, 2025).unwrap();
        assert_eq!(m.from, None);
        assert_eq!(m.to.as_deref(), Some("spring"));
        assert!((0.0..0.4).contains(&m.share), "{}", m.share);
    }

    #[test]
    fn a_leap_year_wraps_from_day_366() {
        assert_eq!(delta(366, 1, 366), Some(-1));
        assert_eq!(delta(366, 1, 365), Some(0));
        let seasons = [season(1, 1, 100)];
        // The extra day keeps the old year's last share: both are one day before spring.
        assert_eq!(mix_on(&seasons, 366, 2024), mix_on(&seasons, 365, 2025));
        assert_eq!(mix_on(&seasons, 366, 2024).unwrap().share, 0.25);
    }

    #[test]
    fn two_winter_kinds_share_their_folder() {
        let seasons = [season(3, 1, 100), season(4, 100, 200)];
        assert!(mix_on(&seasons, 100, 2025).is_none());
    }
}
