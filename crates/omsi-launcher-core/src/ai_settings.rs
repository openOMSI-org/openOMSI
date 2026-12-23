//! The AI traffic's switches in the launcher's Traffic section: each off until switched on.

use serde_json::{Value, json};

/// - `ai_wait_timed_stops_only`: an early timetable bus waits only at the stops the timetable
///   times (off: at every stop, as in OMSI; #1773);
/// - `ai_never_wait_early`: nor at those, only at its layover and its last stop (#4557);
/// - `ai_queue_styles`: the drivers' own patience in a queue for a full stop (#4680);
/// - `ai_drive_through_parked`: the AI drives on through a parked car standing in its lane,
///   as Omsi.exe's does, for maps with cars left in the lane where there is no way round
///   (off: it stops behind it and goes round it).
pub(crate) const SWITCHES: [&str; 4] = [
    "ai_wait_timed_stops_only",
    "ai_never_wait_early",
    "ai_queue_styles",
    "ai_drive_through_parked",
];

pub(crate) fn defaults(v: &mut Value) {
    for k in SWITCHES {
        v[k] = json!(false);
    }
    v["ai_double_parking"] = json!(0.0); // cars stopping with their hazards on (#2372)
    v["ai_recklessness"] = json!(0.0); // optional AI driver violations (#4901)
}

/// Their lines in the settings file.
pub(crate) fn to_text(v: &Value) -> String {
    SWITCHES
        .iter()
        .map(|k| {
            let on = v.get(*k).and_then(|x| x.as_bool()).unwrap_or(false);
            format!("{k}={}\n", on as u8)
        })
        .collect()
}
