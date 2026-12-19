use serde_json::{Value, json};

const KEYS: [&str; 5] = [
    "ai_traffic_00",
    "ai_traffic_06",
    "ai_traffic_09",
    "ai_traffic_15",
    "ai_traffic_18",
];

pub(crate) fn insert_defaults(v: &mut Value) {
    for k in KEYS {
        v[k] = json!(100);
    }
}

pub(crate) fn read_setting(v: &mut Value, k: &str, val: &str) -> bool {
    match k {
        "ai_traffic_00" | "ai_traffic_06" | "ai_traffic_09" | "ai_traffic_15" | "ai_traffic_18" => {
            let n = val
                .trim_end_matches('%')
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .unwrap_or(100.0)
                .clamp(0.0, 300.0)
                .round() as i64;
            v[k] = json!(n);
            true
        }
        // (-1: no parked cars at all, #864)
        "ai_max_parked" => {
            v[k] = json!(val.parse::<f64>().map(|x| x.max(-1.0) as i64).unwrap_or(0));
            true
        }
        "ai_max_humans" => {
            v[k] = json!(val.parse::<f64>().map(|x| x.max(1.0) as i64).unwrap_or(200));
            true
        }
        "parked_buses_drawn" => {
            v[k] = json!(val.parse::<f64>().map(|x| x.max(-1.0) as i64).unwrap_or(-1));
            true
        }
        _ => false,
    }
}

pub(crate) fn format_settings(n: &dyn Fn(&str, i64) -> i64) -> String {
    let mut out = String::new();
    for k in KEYS {
        use std::fmt::Write;
        let _ = writeln!(out, "{k}={}", n(k, 100).clamp(0, 300));
    }
    out
}
