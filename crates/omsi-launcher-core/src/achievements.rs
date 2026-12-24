//! The player's Game Center achievements and leaderboard scores, worked out from the
//! sessions the game wrote.

use super::{Session, sessions, xp_of};
use std::collections::BTreeMap;

const PREFIX: &str = "org.openomsi.openomsi.";

/// How far each achievement is (0 to 100), by its Game Center id. All the drivers of the
/// device count together: they are the same player to Game Center.
pub fn achievements() -> BTreeMap<String, f64> {
    progress(&sessions())
}

fn progress(sessions: &[Session]) -> BTreeMap<String, f64> {
    let sum = |f: fn(&Session) -> f64| sessions.iter().map(f).sum::<f64>();
    let any = |f: fn(&Session) -> bool| f64::from(u8::from(sessions.iter().any(f)));
    let km = sum(|s| s.metres) / 1000.0;
    let stops = sum(|s| f64::from(s.stops));
    let xp = sum(|s| xp_of(s) as f64);
    // (the experience at which `level_of` gives the level)
    let level = |n: f64| xp / ((n - 1.0) * (n - 1.0) * 250.0);
    [
        ("first_service", stops),
        ("km_10", km / 10.0),
        ("km_100", km / 100.0),
        ("km_1000", km / 1000.0),
        ("stops_100", stops / 100.0),
        ("stops_1000", stops / 1000.0),
        (
            "on_time",
            any(|s| s.stops >= 10 && s.early == 0 && s.late == 0),
        ),
        // (jolts only count with passengers aboard: a run that serves no stop has none)
        (
            "smooth_ride",
            any(|s| {
                s.metres >= 10_000.0 && s.stops > 0 && s.jolts == 0 && s.crashes == 0 && s.hurt == 0
            }),
        ),
        ("tickets_100", sum(|s| f64::from(s.tickets)) / 100.0),
        ("hours_10", sum(|s| s.seconds) / 36_000.0),
        ("level_10", level(10.0)),
        ("level_25", level(25.0)),
    ]
    .into_iter()
    .map(|(id, part)| (format!("{PREFIX}{id}"), part.clamp(0.0, 1.0) * 100.0))
    .collect()
}

/// The leaderboard scores, by Game Center id: the most stops on time in one run ended after
/// `after` (none without one: a challenge counts every score sent, and an old run is no
/// attempt at it), the hectometres driven since `week` and the experience. Times in seconds
/// since 1970.
pub fn scores(week: u64, after: u64) -> BTreeMap<String, i64> {
    scores_of(&sessions(), week, after)
}

fn scores_of(sessions: &[Session], week: u64, after: u64) -> BTreeMap<String, i64> {
    let on_time = sessions
        .iter()
        .filter(|s| s.time > after)
        .map(|s| i64::from(s.stops - s.early - s.late))
        .max()
        .unwrap_or(0);
    let metres: f64 = sessions
        .iter()
        .filter(|s| s.time >= week)
        .map(|s| s.metres)
        .sum();
    [
        ("on_time", on_time),
        ("week_km", (metres / 100.0) as i64),
        ("xp", sessions.iter().map(xp_of).sum()),
    ]
    .into_iter()
    .filter(|(_, score)| *score > 0)
    .map(|(id, score)| (format!("{PREFIX}leaderboard.{id}"), score))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(sessions: &[Session], id: &str) -> f64 {
        progress(sessions)[&format!("{PREFIX}{id}")]
    }

    #[test]
    fn progress_adds_up_over_sessions_and_stops_at_100() {
        assert!(progress(&[]).values().all(|p| *p == 0.0));
        let run = Session {
            metres: 6_000.0,
            stops: 30,
            late: 1,
            tickets: 25,
            seconds: 9_000.0,
            ..Default::default()
        };
        let two = [run.clone(), run];
        assert_eq!(of(&two, "first_service"), 100.0);
        assert_eq!(of(&two, "km_10"), 100.0);
        assert_eq!(of(&two, "km_100"), 12.0);
        assert_eq!(of(&two, "stops_100"), 60.0);
        assert_eq!(of(&two, "tickets_100"), 50.0);
        assert_eq!(of(&two, "hours_10"), 50.0);
    }

    #[test]
    fn a_clean_run_has_to_be_clean_in_one_session() {
        let run = Session {
            metres: 10_000.0,
            stops: 10,
            ..Default::default()
        };
        let with = |f: fn(&mut Session)| {
            let mut s = run.clone();
            f(&mut s);
            [s]
        };
        assert_eq!(of(&with(|_| ()), "on_time"), 100.0);
        assert_eq!(of(&with(|s| s.early = 1), "on_time"), 0.0);
        assert_eq!(of(&with(|s| s.stops = 9), "on_time"), 0.0);
        assert_eq!(of(&with(|_| ()), "smooth_ride"), 100.0);
        assert_eq!(of(&with(|s| s.jolts = 1), "smooth_ride"), 0.0);
        assert_eq!(of(&with(|s| s.stops = 0), "smooth_ride"), 0.0);
    }

    #[test]
    fn a_level_is_reached_when_the_profile_shows_it() {
        for (id, level) in [("level_10", 10), ("level_25", 25)] {
            let xp = (level - 1) * (level - 1) * 250;
            let run = |xp: i64| Session {
                metres: xp as f64 * 100.0,
                ..Default::default()
            };
            assert_eq!(crate::level_of(xp).0, level);
            assert_eq!(of(&[run(xp)], id), 100.0);
            assert_eq!(crate::level_of(xp - 1).0, level - 1);
            assert!(of(&[run(xp - 1)], id) < 100.0);
        }
    }

    #[test]
    fn scores_count_new_runs_and_this_week_only() {
        let run = |time, stops, late| Session {
            time,
            stops,
            late,
            metres: 1_250.0,
            ..Default::default()
        };
        let all = [run(100, 40, 0), run(200, 20, 5), run(300, 12, 0)];
        let score = |week, after, id: &str| {
            scores_of(&all, week, after)
                .get(&format!("{PREFIX}leaderboard.{id}"))
                .copied()
        };
        assert_eq!(score(0, 0, "on_time"), Some(40));
        assert_eq!(score(0, 100, "on_time"), Some(15));
        assert_eq!(score(0, 300, "on_time"), None);
        assert_eq!(score(200, 300, "week_km"), Some(25));
        assert_eq!(score(301, 0, "week_km"), None);
        assert_eq!(
            score(301, 300, "xp"),
            Some(all.iter().map(xp_of).sum::<i64>())
        );
    }

    /// Game Center knows only the ids entered in App Store Connect, from this file.
    #[test]
    fn the_app_store_connect_list_has_the_same_achievements() {
        let list: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../apple/GameCenter/achievements.json"))
                .unwrap();
        let mut ids: Vec<&str> = list.iter().map(|a| a["id"].as_str().unwrap()).collect();
        ids.sort();
        assert_eq!(ids, progress(&[]).keys().collect::<Vec<_>>());
        let points: Vec<i64> = list.iter().map(|a| a["points"].as_i64().unwrap()).collect();
        assert!(points.iter().all(|p| (1..=100).contains(p)));
        assert!(points.iter().sum::<i64>() <= 1000);
        let boards: serde_json::Value =
            serde_json::from_str(include_str!("../../../apple/GameCenter/leaderboards.json"))
                .unwrap();
        let ids = boards["leaderboards"].as_array().unwrap().iter();
        let run = Session {
            time: 1,
            stops: 1,
            metres: 1_000.0,
            ..Default::default()
        };
        assert!(
            ids.map(|b| b["id"].as_str().unwrap())
                .eq(scores_of(&[run], 0, 0).keys())
        );
    }
}
