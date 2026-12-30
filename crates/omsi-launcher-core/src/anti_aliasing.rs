//! The Anti-aliasing row: `msaa` and `post_aa` as one choice, in the game's menu as on the
//! launcher's page (`aaNow` in settings-schema.js). FXAA smooths only where MSAA is off, so the
//! row shows the one that is at work.
use serde_json::{Value, json};

/// The help of the row.
pub const HELP: &str = "FXAA is fast; MSAA keeps the picture sharper. TAA blends the last few frames, so fences and trees flicker less; it replaces the render scale, needs Enhanced graphics and does not run with a headset, three screens or FSR 1. Takes effect when the game starts the next time";

/// The row's value while DLSS, FSR 3 or 4 or MetalFX smooths the edges.
pub const UPSCALER: &str = "Handled by the upscaler";

/// The row's choices: `msaa` and `post_aa` as one.
pub const CHOICES: [(&str, &str); 6] = [
    ("off", "Off"),
    ("fxaa", "FXAA"),
    ("2", "2x MSAA"),
    ("4", "4x MSAA"),
    ("8", "8x MSAA"),
    ("taa", "TAA"),
];

/// Whether TAA can run with these settings, were it chosen.
pub fn taa_offered(s: &Value) -> bool {
    let set = |key: &str| s.get(key).and_then(Value::as_bool).unwrap_or(false);
    !cfg!(any(target_os = "android", target_os = "ios"))
        && matches!(crate::effective_mode(s), "enhanced" | "enhanced_plus")
        && s.get("upscaler").and_then(Value::as_str) != Some("fsr1")
        && !set("vr")
        && !set("triple_screen")
        && !s
            .get("graphics_api")
            .and_then(Value::as_str)
            .is_some_and(api_without_taa)
}

/// The graphics APIs whose shaders cannot do TAA: OpenGL, and DirectX 11 through ANGLE. (A Mac
/// draws with Metal whatever the setting says.)
pub fn api_without_taa(api: &str) -> bool {
    !cfg!(target_os = "macos")
        && ["gl", "angle", "dx11", "d3d11"]
            .iter()
            .any(|a| api.trim().eq_ignore_ascii_case(a))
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
    fn new_setups_start_on_taa_and_older_files_keep_theirs() {
        let mut new = crate::settings_from_text(None);
        assert_eq!(chosen(&new), "2", "Vanilla+ has no TAA");
        new["graphics"] = json!("enhanced");
        assert_eq!(chosen(&new), "taa");
        let old = crate::settings_from_text(Some("version=9\ngraphics=enhanced\nmsaa=4\n"));
        assert_eq!(chosen(&old), "4");
        for (name, preset) in crate::graphics_presets() {
            let mut s = old.clone();
            for (key, value) in preset.as_object().unwrap() {
                s[key.as_str()] = value.clone();
            }
            let enhanced = preset["graphics"] == "enhanced";
            assert_eq!(chosen(&s) == "taa", enhanced, "{name}");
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
            #[cfg(not(target_os = "macos"))]
            ("graphics_api", json!("gl")),
            #[cfg(not(target_os = "macos"))]
            ("graphics_api", json!("angle")),
        ] {
            let mut other = s.clone();
            other[key] = value;
            assert_eq!(chosen(&other), "4", "{key}");
        }
        for api in ["auto", "dx12", "vulkan"] {
            s["graphics_api"] = json!(api);
            assert_eq!(chosen(&s), "taa", "{api}");
        }
    }
}
