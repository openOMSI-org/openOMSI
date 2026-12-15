//! The MileZero radio card's settings in the launcher: its switch and its stream's volume.

use serde_json::{Value, json};

/// Off until switched on, its stream at 80 % when it plays.
pub(crate) fn defaults(v: &mut Value) {
    v["milezero"] = json!(false);
    v["milezero_volume"] = json!(0.8);
}

/// The volume as read from the settings file: within 0..1, and 80 % when it is not a number.
pub(crate) fn volume(val: &str) -> f64 {
    val.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map(|x| x.clamp(0.0, 1.0))
        .unwrap_or(0.8)
}

/// The two lines written to the settings file.
pub(crate) fn to_text(v: &Value) -> String {
    let on = v.get("milezero").and_then(|x| x.as_bool()).unwrap_or(false) as u8;
    let volume = v
        .get("milezero_volume")
        .and_then(|x| x.as_f64())
        .unwrap_or(0.8);
    format!(
        "milezero={on}\nmilezero_volume={}\n",
        volume.clamp(0.0, 1.0)
    )
}

#[cfg(test)]
#[path = "milezero_settings_tests.rs"]
mod tests;
