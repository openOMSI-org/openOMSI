//! The driver's logbook: the marked trips of the sessions the game wrote, the record of each
//! line and tour, and the experience they earn.

use super::Session;
use serde::{Deserialize, Serialize};

pub(crate) fn sessions() -> Vec<Session> {
    let dir = crate::data_dir().join("sessions");
    let mut out: Vec<Session> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                // (not a copy left beside its file by a game that was killed while writing)
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .filter_map(|p| std::fs::read_to_string(p).ok())
                .filter_map(|t| serde_json::from_str::<Session>(&t).ok())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.time.cmp(&a.time));
    out
}

pub(crate) fn level_of(xp: i64) -> (i64, i64) {
    let level = ((xp as f64 / 250.0).sqrt().floor() as i64) + 1;
    let next = (level * level) as i64 * 250;
    (level, next)
}

/// The speed-camera fines: of the personnel file, or without one of the sessions together.
pub(crate) fn camera_fines(
    driver: Option<&omsi_content::driver::Driver>,
    sessions: &[Session],
) -> i32 {
    driver.map_or_else(
        || sessions.iter().map(|s| s.speed_cameras).sum(),
        |d| d.speed_camera_fines,
    )
}

/// A finished trip, as `Career::log_trip` writes it.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Trip {
    pub time: u64,
    pub line: String,
    pub tour: String,
    pub terminus: String,
    pub number: usize,
    pub map: String,
    pub bus: String,
    pub metres: f64,
    pub served: i32,
    pub stops: i32,
    pub total: f64,
    pub grade: String,
    pub parts: Parts,
}

/// The marks the total is made of; none where the trip had nothing to judge it by.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Parts {
    pub punctuality: Option<f64>,
    pub smoothness: Option<f64>,
    pub safety: Option<f64>,
    pub passengers: Option<f64>,
    pub tickets: Option<f64>,
}

/// Every trip of `sessions`, the last first.
pub(crate) fn trips_of(sessions: &[Session]) -> Vec<Trip> {
    let mut trips: Vec<Trip> = sessions
        .iter()
        .filter_map(|s| s.trips.as_ref())
        .flatten()
        .cloned()
        .collect();
    trips.sort_by(|a, b| b.time.cmp(&a.time));
    trips
}

/// The best marked trip of each line and tour of a map, in the order of `trips`; of two as
/// good the first one.
pub(crate) fn records(trips: &[Trip]) -> Vec<Trip> {
    let mut best: Vec<Trip> = Vec::new();
    for t in trips {
        match best
            .iter_mut()
            .find(|b| (&b.map, &b.line, &b.tour) == (&t.map, &t.line, &t.tour))
        {
            Some(b) if t.total > b.total => *b = t.clone(),
            Some(_) => {}
            None => best.push(t.clone()),
        }
    }
    best
}

/// Experience: a point per hundred metres, and for each stop of a finished trip five times its
/// mark, so that finishing a trip never earns less than leaving it. A session without a finished
/// trip loses twenty per crash, fifty per pedestrian and one per jolt; in a finished trip they are
/// in the mark, as the tickets are. A session written before trips were kept has its old
/// formula, so that no level drops: also five per stop on time, two per ticket, one per minute.
pub(crate) fn xp_of(s: &Session) -> i64 {
    let metres = (s.metres / 100.0) as i64;
    let penalties = s.crashes as i64 * 20 + s.hurt as i64 * 50 + s.jolts as i64;
    let Some(trips) = &s.trips else {
        let on_time = (s.stops - s.early - s.late).max(0) as i64;
        let xp = metres + on_time * 5 + s.tickets as i64 * 2 + (s.seconds / 60.0) as i64;
        return (xp - penalties).max(0);
    };
    if trips.is_empty() {
        return (metres - penalties).max(0);
    }
    // (a trip begun before a saved game was loaded: only the stops this session served)
    let mut stops = s.stops;
    let marked: f64 = trips
        .iter()
        .map(|t| {
            let n = t.served.min(stops);
            stops -= n;
            5.0 * f64::from(n) * t.total / 100.0
        })
        .sum();
    metres + marked as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session file as the game wrote it before it kept the trips.
    const OLD: &str = r#"{"time": 1766000000, "driver": "Driver", "driver_file": null,
        "map": "maps/M/global.cfg", "bus": "Vehicles/A/A.bus", "line": "5", "tour": "1",
        "seconds": 1800.0, "metres": 10000.0, "stops": 20, "early": 1, "late": 2,
        "tickets": 10, "cash": 21.5, "crashes": 1, "hurt": 0, "jolts": 3, "boarded": 12,
        "served": 12, "driving": 90.0, "comfort": 100.0, "ticketing": 100.0}"#;

    fn with_trips(trips: &str) -> Session {
        let mut v: serde_json::Value = serde_json::from_str(OLD).unwrap();
        v["trips"] = serde_json::from_str(trips).unwrap();
        serde_json::from_value(v).unwrap()
    }

    fn trip(time: u64, tour: &str, total: f64) -> Trip {
        Trip {
            time,
            line: "5".into(),
            tour: tour.into(),
            total,
            ..Default::default()
        }
    }

    #[test]
    fn a_session_from_before_the_logbook_loads_and_keeps_its_experience() {
        let s: Session = serde_json::from_str(OLD).unwrap();
        assert_eq!(s.trips, None);
        assert_eq!(xp_of(&s), 100 + 17 * 5 + 20 + 30 - 20 - 3);
        assert!(trips_of(&[s]).is_empty());
    }

    #[test]
    fn a_trip_is_read_as_the_game_writes_it() {
        let text = r#"[{"time": 1766000900, "line": "5", "tour": "1", "number": 3, "terminus": "Muzealna",
            "map": "maps/M/global.cfg", "bus": "Vehicles/A/A.bus", "metres": 8000.0,
            "served": 18, "stops": 20, "total": 91.5, "grade": "Right on track",
            "parts": {"punctuality": 90.0, "smoothness": 85.0, "safety": 100.0,
                      "passengers": null, "tickets": 100.0}}]"#;
        let s = with_trips(text);
        let trips = trips_of(std::slice::from_ref(&s));
        assert_eq!(
            serde_json::to_value(&trips).unwrap(),
            serde_json::from_str::<serde_json::Value>(text).unwrap()
        );
        let again: Session = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(again.trips, s.trips);
    }

    /// The session of `OLD` (10 km, 20 stops) with one trip of so many stops, finished with `total`.
    fn finished(total: f64, served: i32) -> Session {
        with_trips(&format!(
            r#"[{{"metres": 10000.0, "served": {served}, "total": {total}}}]"#
        ))
    }

    #[test]
    fn a_finished_trip_never_earns_less_than_one_left() {
        for (crashes, jolts, tickets) in [(0, 0, 0), (0, 0, 80), (2, 9, 10)] {
            let run = |mut s: Session| {
                (s.crashes, s.jolts, s.tickets) = (crashes, jolts, tickets);
                xp_of(&s)
            };
            let left = run(with_trips("[]"));
            let mut before = left;
            for mark in 0..=100 {
                let xp = run(finished(f64::from(mark), 20));
                assert!(xp >= before, "mark {mark}: {xp} after {before}");
                before = xp;
            }
        }
    }

    #[test]
    fn a_trip_earns_by_its_mark_and_standing_still_nothing() {
        assert_eq!(xp_of(&finished(100.0, 20)), 200);
        assert_eq!(xp_of(&finished(40.0, 20)), 140);
        assert_eq!(
            xp_of(&finished(100.0, 30)),
            200,
            "begun in the session before"
        );
        let mut left = with_trips("[]");
        assert_eq!(xp_of(&left), 100 - 20 - 3);
        (left.crashes, left.jolts) = (0, 0);
        assert_eq!(xp_of(&left), 100, "neither stops nor tickets");
        left.metres = 0.0;
        assert_eq!(xp_of(&left), 0);
    }

    #[test]
    fn a_record_is_the_best_trip_of_a_line_and_tour() {
        let trips = [
            trip(4, "1", 70.0),
            trip(3, "2", 60.0),
            trip(2, "1", 95.0),
            trip(1, "1", 95.0),
        ];
        assert_eq!(records(&trips), [trip(2, "1", 95.0), trip(3, "2", 60.0)]);
    }
}
