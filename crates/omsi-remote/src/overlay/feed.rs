use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stop {
    pub name: String,
    pub time: String,
}

/// The trip driven: only the stops the bus calls at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trip {
    pub key: String,
    pub line: String,
    pub terminus: String,
    pub stops: Vec<Stop>,
    pub next: usize,
    pub at_stop: bool,
    /// Metres to the next stop, and the same as the game writes it.
    pub distance: Option<(f64, String)>,
    pub delay: i32,
}

/// Where the game's own panels are, as fractions of its picture (left, top, right, bottom).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panels {
    pub bar: Option<[f32; 4]>,
    pub fps: Option<[f32; 4]>,
    /// The bar has its second row, with the passengers.
    pub detailed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub bus: Option<String>,
    pub map: String,
    pub trip: Option<Trip>,
    pub passengers: usize,
    /// Stops served, and those of them on time.
    pub served: (i32, i32),
    pub crashes: i32,
    pub braking: i32,
    pub tickets: i32,
    pub driven: String,
    pub driving: f64,
    pub players: Option<usize>,
    /// The short code to join with, when it may be shown to everybody.
    pub code: Option<String>,
    pub panels: Panels,
}

impl State {
    pub(super) fn trip_message(&self) -> Value {
        match &self.trip {
            Some(t) => json!({
                "key": t.key,
                "line": t.line,
                "terminus": t.terminus,
                "stops": t.stops.iter().map(|s| [&s.name, &s.time]).collect::<Vec<_>>(),
            }),
            None => Value::Null,
        }
    }

    pub(super) fn message(&self) -> Value {
        let round = |r: &[f32; 4]| r.map(|x| (f64::from(x) * 1e4).round() / 1e4);
        let run = self.trip.as_ref().map(|t| {
            json!({
                "next": t.next,
                "at": t.at_stop,
                "metres": t.distance.as_ref().map(|d| d.0.round()),
                "distance": t.distance.as_ref().map(|d| &d.1),
                "delay": t.delay,
            })
        });
        json!({
            "bus": self.bus,
            "map": self.map,
            "run": run,
            "passengers": self.passengers,
            "served": self.served.0,
            "ontime": self.served.1,
            "crashes": self.crashes,
            "braking": self.braking,
            "tickets": self.tickets,
            "driven": self.driven,
            "driving": self.driving.round(),
            "players": self.players,
            "code": self.code,
            "bar": self.panels.bar.as_ref().map(round),
            "fps": self.panels.fps.as_ref().map(round),
            "detailed": self.panels.detailed,
        })
    }
}

/// What happened between two states: alerts, each with its values.
pub(super) fn news(before: &State, now: &State, settled: bool) -> Vec<(&'static str, Value)> {
    let mut out = Vec::new();
    let served = now.served.0 - before.served.0;
    if before.bus.is_some() && served == 1 && now.served.1 - before.served.1 == 1 {
        let stop = before.trip.as_ref().and_then(|t| t.stops.get(t.next));
        if let Some(stop) = stop {
            out.push(("ontime", json!({ "stop": stop.name })));
        }
    }
    if let (Some(a), Some(b), true) = (before.players, now.players, settled) {
        if b > a {
            out.push(("player", json!({ "players": b.to_string() })));
        }
    }
    out
}

/// Whether an alert `ago` keeps a new one of `kind` from showing.
pub(super) fn silences(earlier: &str, kind: &str, ago: Duration) -> bool {
    let seconds = match (earlier, kind) {
        ("crash", "crash" | "brake") => 3,
        ("brake", "brake") => 6,
        _ => 0,
    };
    ago < Duration::from_secs(seconds)
}
