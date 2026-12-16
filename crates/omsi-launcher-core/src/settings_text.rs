//! Lines of the settings file that `settings_to_text` writes through here (it is at its
//! size budget).

use serde_json::{Value, json};

fn num(v: &Value, key: &str, default: f64) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(default)
}

/// The passengers' late tolerance and stamping rejects and how often cars double-park (#2372).
pub(crate) fn pax_rules_text(v: &Value) -> String {
    format!(
        "pax_late_tolerance_min={}\npax_stamp_reject_percent={}\nai_double_parking={}\n",
        num(v, "pax_late_tolerance_min", 5.0).clamp(0.0, 120.0),
        num(v, "pax_stamp_reject_percent", 0.0).clamp(0.0, 10.0),
        num(v, "ai_double_parking", 0.0).clamp(0.0, 100.0)
    )
}

pub(crate) fn extra_defaults(v: &mut Value) {
    v["announce_arrival"] = json!(true);
    v["announce_departure"] = json!(true);
    v["announce_approach"] = json!(false);
    v["announce_approach_m"] = json!(120);
    v["live_timetable_prediction"] = json!(false);
    v["live_prediction_max_speed_kmh"] = json!(80.0);
}

pub(crate) fn is_extra_key(key: &str) -> bool {
    key.starts_with("announce_")
        || matches!(
            key,
            "live_timetable_prediction" | "live_prediction_max_speed_kmh"
        )
}

pub(crate) fn set_extra_setting(v: &mut Value, key: &str, val: &str) {
    let b = |s: &str| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )
    };
    match key {
        "announce_arrival"
        | "announce_departure"
        | "announce_approach"
        | "live_timetable_prediction" => v[key] = json!(b(val)),
        "announce_approach_m" => {
            v[key] = json!(
                val.trim()
                    .parse::<f64>()
                    .map(|x| x.clamp(0.0, 1000.0))
                    .unwrap_or(120.0)
            )
        }
        "live_prediction_max_speed_kmh" => {
            v[key] = json!(
                val.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .map(|x| x.clamp(40.0, 160.0))
                    .unwrap_or(80.0)
            )
        }
        _ => {}
    }
}

pub(crate) fn push_extra_settings(
    text: &mut String,
    b: impl Fn(&str, bool) -> u8,
    f: impl Fn(&str, f64) -> f64,
) {
    text.push_str(&format!(
        "announce_arrival={}\nannounce_departure={}\nannounce_approach={}\nannounce_approach_m={}\nlive_timetable_prediction={}\nlive_prediction_max_speed_kmh={}\n",
        b("announce_arrival", true),
        b("announce_departure", true),
        b("announce_approach", false),
        f("announce_approach_m", 120.0).clamp(0.0, 1000.0),
        b("live_timetable_prediction", false),
        f("live_prediction_max_speed_kmh", 80.0).clamp(40.0, 160.0)
    ));
}
