//! The touch controls' settings the game's own menus and its layout editor change. The game saves
//! them through this crate's writer, which drops a key it does not know.

use serde_json::{Value, json};

const SWITCHES: [(&str, bool); 4] = [
    ("touch_camera_return", true),
    ("touch_steer_calm", true),
    ("touch_classic_wheel", false),
    ("touch_classic_pedals", false),
];
const TEXTS: [(&str, &str); 2] = [("touch_camera_mode", "both"), ("touch_layout", "")];

pub(crate) fn defaults(v: &mut Value) {
    for (k, on) in SWITCHES {
        v[k] = json!(on);
    }
    for (k, text) in TEXTS {
        v[k] = json!(text);
    }
}

/// Whether `key` was one of these, and then read.
pub(crate) fn read(v: &mut Value, key: &str, val: &str) -> bool {
    if SWITCHES.iter().any(|(k, _)| *k == key) {
        v[key] = json!(matches!(val.trim(), "1" | "true"));
    } else if TEXTS.iter().any(|(k, _)| *k == key) {
        v[key] = json!(val.trim());
    } else {
        return false;
    }
    true
}

pub(crate) fn to_text(v: &Value) -> String {
    let switches = SWITCHES.map(|(k, def)| {
        let on = v.get(k).and_then(|x| x.as_bool()).unwrap_or(def);
        format!("{k}={}\n", on as u8)
    });
    let texts = TEXTS.map(|(k, def)| {
        let text = v.get(k).and_then(|x| x.as_str()).unwrap_or(def);
        format!("{k}={}\n", text.replace(['\n', '\r'], " "))
    });
    switches.concat() + &texts.concat()
}

#[cfg(test)]
#[path = "touch_settings_tests.rs"]
mod tests;
