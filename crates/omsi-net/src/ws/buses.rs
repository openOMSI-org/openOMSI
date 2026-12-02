//! The AI timetable buses a dedicated server shares at `GET /buses`: the same kind of
//! read-only web-map data as the players' `GET /players`, but no driver's name or address.

use super::json_str;

/// One AI timetable bus as `GET /buses` tells it: a web map draws it beside the players
/// ([`super::PlayerInfo`]), but it has no driver's name or address to share.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AiBusInfo {
    /// The simulation's id for this bus, told as `ai-<id>` to keep it apart from players.
    pub id: u64,
    /// Vehicle file (`Vehicles/…/….bus`).
    pub bus: String,
    pub line: String,
    /// The timetable tour, `<line>/<tour>` (empty for none).
    pub tour: String,
    /// The trip's terminus, as the bus's destination blind says it.
    pub destination: String,
    /// The timetable trip (`.ttp`) file, empty for a bus not driving one now.
    pub trip: String,
    /// The map object of its next stop, and that stop's index in the trip.
    pub next_stop_id: Option<i64>,
    pub next_stop_index: i32,
    /// Seconds behind (positive) or ahead of the timetable.
    pub delay_s: f64,
    /// World metres (x east, y north), heading (degrees, clockwise from north) and speed.
    pub x: f64,
    pub y: f64,
    pub heading: f64,
    pub speed_kmh: f32,
    /// The bus's fleet number, as its `number` script variable says it.
    pub number: String,
}

impl AiBusInfo {
    pub fn to_json(&self) -> String {
        let num = |v: f64, digits: usize| {
            if v.is_finite() {
                format!("{v:.digits$}")
            } else {
                "null".into()
            }
        };
        let (next, index) = match self.next_stop_id {
            Some(id) => (
                id.to_string(),
                if self.next_stop_index >= 0 {
                    self.next_stop_index.to_string()
                } else {
                    "null".into()
                },
            ),
            None => ("null".into(), "null".into()),
        };
        format!(
            "{{\"id\":\"ai-{}\",\"ai\":true,\"bus\":{},\"line\":{},\"tour\":{},\"destination\":{},\"x\":{},\"y\":{},\"heading\":{},\"speed_kmh\":{},\"trip\":{},\"next_stop_id\":{},\"next_stop_index\":{},\"delay_s\":{},\"number\":{}}}",
            self.id,
            json_str(&self.bus),
            json_str(&self.line),
            json_str(&self.tour),
            json_str(&self.destination),
            num(self.x, 1),
            num(self.y, 1),
            num(self.heading, 1),
            num(self.speed_kmh as f64, 1),
            json_str(&self.trip),
            next,
            index,
            num(self.delay_s, 1),
            json_str(&self.number)
        )
    }
}

/// `GET /buses`: a JSON array of the AI timetable buses.
pub fn ai_buses_json(buses: &[AiBusInfo]) -> String {
    format!(
        "[{}]",
        buses
            .iter()
            .map(AiBusInfo::to_json)
            .collect::<Vec<_>>()
            .join(",")
    )
}
