//! The Anti-aliasing row: `msaa` and `post_aa` as one choice, in the game's menu as on the
//! launcher's page (`aaNow` in settings-schema.js). FXAA smooths only where MSAA is off, so the
//! row shows the one that is at work.
use serde_json::{Value, json};

/// The help of the row.
pub const HELP: &str = "FXAA is fast; MSAA keeps the picture sharper. TAA blends the last few frames, so fences and trees flicker less; it replaces the render scale, needs Enhanced graphics and does not run with a headset, three screens or FSR 1. Takes effect when the game starts the next time";

/// The row's value while DLSS, FSR 3 or 4 or MetalFX smooths the edges.
pub const UPSCALER: &str = "Handled by the upscaler";

/// Whether TAA can run with these settings, were it chosen.
pub fn taa_offered(s: &Value) -> bool {
    let set = |key: &str| s.get(key).and_then(Value::as_bool).unwrap_or(false);
    !cfg!(any(target_os = "android", target_os = "ios"))
        && matches!(crate::effective_mode(s), "enhanced" | "enhanced_plus")
        && s.get("upscaler").and_then(Value::as_str) != Some("fsr1")
        && !set("vr")
        && !set("triple_screen")
}

/// The choice these settings mean: `off`, `fxaa`, `taa` or the MSAA's samples.
pub fn chosen(s: &Value) -> String {
    let post = s.get("post_aa").and_then(Value::as_str);
    let samples = s.get("msaa").and_then(Value::as_i64).unwrap_or(1);
    match post {
        Some("taa") if taa_offered(s) => "taa".into(),
        _ if samples > 1 => samples.to_string(),
        Some("off") => "off".into(),
        _ => "fxaa".into(),
    }
}

/// Store a choice. (TAA leaves the MSAA as it was, for the modes TAA does not run in.)
pub fn choose(s: &mut Value, choice: &str) {
    match choice {
        "taa" => s["post_aa"] = json!("taa"),
        "off" | "fxaa" => {
            s["msaa"] = json!(1);
            s["post_aa"] = json!(choice);
        }
        samples => {
            if let Ok(n) = samples.parse::<i64>() {
                s["msaa"] = json!(n);
                s["post_aa"] = json!("fxaa");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_is_read_back_as_it_was_stored() {
        let mut s = crate::settings_from_text(Some("graphics=enhanced\nmsaa=4\npost_aa=off\n"));
        assert_eq!(chosen(&s), "4", "FXAA or not, the MSAA is at work");
        for (choice, _) in crate::game_setting_options("msaa") {
            choose(&mut s, choice);
            let kept = crate::settings_from_text(Some(&crate::settings_to_text(&s, None)));
            assert_eq!(chosen(&kept), choice);
        }
    }

    #[test]
    fn taa_gives_way_to_the_msaa_kept_beside_it() {
        let mut s = crate::settings_from_text(Some("graphics=enhanced\nmsaa=4\n"));
        choose(&mut s, "taa");
        assert_eq!(chosen(&s), "taa");
        for (key, value) in [
            ("graphics", json!("vanilla_plus")),
            ("upscaler", json!("fsr1")),
            ("vr", json!(true)),
            ("triple_screen", json!(true)),
        ] {
            let mut other = s.clone();
            other[key] = value;
            assert_eq!(chosen(&other), "4", "{key}");
        }
    }
}
