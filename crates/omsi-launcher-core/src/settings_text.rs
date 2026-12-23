//! Lines of the settings file that `settings_to_text` writes through here (it is at its
//! size budget).

use serde_json::Value;

fn num(v: &Value, key: &str, default: f64) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(default)
}

/// The passengers' late tolerance and stamping rejects, and AI traffic incidents.
pub(crate) fn pax_rules_text(v: &Value) -> String {
    format!(
        "pax_late_tolerance_min={}\npax_stamp_reject_percent={}\nai_double_parking={}\nai_recklessness={}\n",
        num(v, "pax_late_tolerance_min", 5.0).clamp(0.0, 120.0),
        num(v, "pax_stamp_reject_percent", 0.0).clamp(0.0, 10.0),
        num(v, "ai_double_parking", 0.0).clamp(0.0, 100.0),
        num(v, "ai_recklessness", 0.0).clamp(0.0, 100.0)
    )
}

pub(crate) fn damage_text(v: &Value) -> String {
    [
        "realistic_damage",
        "damage_lamps",
        "damage_steering",
        "damage_engine",
    ]
    .map(|key| {
        let on = v.get(key).and_then(|x| x.as_bool()).unwrap_or(true);
        format!("{key}={}\n", on as u8)
    })
    .concat()
}
