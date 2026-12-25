//! The driver's logbook: the marked trips of the sessions the game wrote, the record of each
//! line and tour, and the experience they earn.

use super::Session;
use serde::{Deserialize, Serialize};

/// A finished trip, as `Career::log_trip` writes it.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Trip {
    pub time: u64,
    pub line: String,
    pub tour: String,
    pub terminus: String,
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

/// Experience. A marked trip earns a point per hundred metres and five per stop served, times
/// its mark: punctuality, jolts, crashes and tickets are in the mark. The other metres earn a
/// point per hundred. A session without one earns that, five per stop served on time and two
/// per ticket, minus twenty per crash, fifty per pedestrian and one per jolt; one written before
/// trips were kept also a point per minute, so that no level drops.
pub(crate) fn xp_of(s: &Session) -> i64 {
    if let Some(trips) = s.trips.as_ref().filter(|t| !t.is_empty()) {
        // (a trip begun before a saved game was loaded: only what this session drove of it)
        let (mut metres, mut stops) = (s.metres, s.stops);
        let mut xp = 0.0;
        for t in trips {
            let (m, n) = (t.metres.min(metres), t.served.min(stops));
            metres -= m;
            stops -= n;
            xp += (m / 100.0 + 5.0 * f64::from(n)) * t.total / 100.0;
        }
        return (xp + metres / 100.0) as i64;
    }
    let on_time = (s.stops - s.early - s.late).max(0) as i64;
    let minutes = if s.trips.is_none() {
        (s.seconds / 60.0) as i64
    } else {
        0
    };
    let xp = (s.metres / 100.0) as i64 + on_time * 5 + s.tickets as i64 * 2 + minutes
        - s.crashes as i64 * 20
        - s.hurt as i64 * 50
        - s.jolts as i64;
    xp.max(0)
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
        let text = r#"[{"time": 1766000900, "line": "5", "tour": "1", "terminus": "Muzealna",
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

    #[test]
    fn a_trip_earns_by_its_mark_and_standing_still_nothing() {
        let of = |total: f64, metres: f64| {
            let t = format!(r#"[{{"metres": {metres}, "served": 20, "total": {total}}}]"#);
            xp_of(&with_trips(&t))
        };
        assert_eq!(of(100.0, 10_000.0), 200);
        assert_eq!(of(50.0, 10_000.0), 100);
        assert_eq!(of(50.0, 8_000.0), 90 + 20, "the way to the first stop");
        assert_eq!(of(100.0, 40_000.0), 200, "begun in the session before");
        let mut parked = with_trips("[]");
        (parked.metres, parked.stops, parked.tickets) = (0.0, 0, 0);
        (parked.crashes, parked.jolts) = (0, 0);
        assert_eq!(xp_of(&parked), 0);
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
