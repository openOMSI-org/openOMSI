//! The spellings a setting's words are read from, as the game takes them.

pub(super) fn on(x: &str) -> bool {
    matches!(x.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes")
}

pub(super) fn ui_theme(x: &str) -> &'static str {
    if x.eq_ignore_ascii_case("light") {
        "light"
    } else {
        "dark"
    }
}

/// Whether a bus driven without a timetable gets passengers: `on` or `off`, else `auto`.
pub(super) fn free_drive(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "yes" | "true" | "always" => "on",
        "off" | "0" | "no" | "false" | "never" => "off",
        _ => "auto",
    }
}

/// The graphics interface, spelled in small letters: `auto` unless it is a known one.
pub(super) fn graphics_api(x: &str) -> &'static str {
    match x {
        "vulkan" => "vulkan",
        "dx12" => "dx12",
        "dx11" | "d3d11" | "angle" => "angle",
        "gl" => "gl",
        _ => "auto",
    }
}

/// The `upscaler=` setting as the game reads it: unknown words are the standard upscaler.
pub fn upscaler_word(s: &str) -> &'static str {
    match s.trim().to_ascii_lowercase().as_str() {
        "fsr1" => "fsr1",
        "dlss" => "dlss",
        "fsr3" => "fsr3",
        "fsr4" => "fsr4",
        "metalfx" => "metalfx",
        _ => "default",
    }
}

/// A window size as the settings keep it: "WxH" in pixels (each 320..16384), else "auto".
pub fn resolution_text(v: &str) -> String {
    let v = v
        .trim()
        .to_ascii_lowercase()
        .replace(' ', "")
        .replace(['*', '×'], "x");
    match v
        .split_once('x')
        .map(|(w, h)| (w.trim().parse::<u32>(), h.trim().parse::<u32>()))
    {
        Some((Ok(w), Ok(h))) if (320..=16384).contains(&w) && (240..=16384).contains(&h) => {
            format!("{w}x{h}")
        }
        _ => "auto".into(),
    }
}

/// `vanilla` (as OMSI 2), `vanilla_plus`, `enhanced` or `enhanced_plus`, from the ways a file
/// may spell them (as the game's `settings::graphics_mode`).
pub fn graphics_mode(v: &str) -> &'static str {
    match v
        .trim()
        .to_ascii_lowercase()
        .replace(['-', ' '], "_")
        .as_str()
    {
        "enhanced_plus" | "enhanced+" | "enhancedplus" | "enhanced_+" | "2" => "enhanced_plus",
        "enhanced" | "1" => "enhanced",
        "vanilla" | "classic" | "original" | "omsi" | "omsi2" | "omsi_2" => "vanilla",
        _ => "vanilla_plus",
    }
}

/// The screens drawn with a projection of their own: the main one with one on either side, or
/// with the left or the right one only (#2046).
pub fn triple_layout(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "left" => "left",
        "right" => "right",
        _ => "three",
    }
}

/// The fireworks of a map: `auto` follows the graphics style.
pub fn fireworks(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "all" => "all",
        "fewer" => "fewer",
        "off" | "none" => "off",
        _ => "auto",
    }
}

/// Normalize vehicle smoke visibility for the game, launcher and saved profiles.
pub fn vehicle_smoke(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "player" | "player_only" => "player",
        "off" | "none" => "off",
        _ => "all",
    }
}

/// When the game saves by itself: the minutes of play between two saves, `stop` (as the bus
/// comes to a stand) or `off`.
pub fn autosave(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "off" | "0" | "none" => "off",
        "1" => "1",
        "3" => "3",
        "10" => "10",
        "stop" => "stop",
        _ => "5",
    }
}

/// The wet roads' reflections: `off` or `low`, else `high` (as the game reads its `puddles`).
pub fn puddles(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "off" | "0" | "none" => "off",
        "low" => "low",
        _ => "high",
    }
}

/// How far smaller things cast shadows (#3053): `far` or `farthest`, else `normal`.
pub fn shadow_distance(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "far" => "far",
        "farthest" => "farthest",
        _ => "normal",
    }
}

/// The enhanced clouds' quality: `low`, else `high` (as the game's `settings::cloud_quality`).
pub(super) fn cloud_quality(x: &str) -> &'static str {
    if x.trim().eq_ignore_ascii_case("low") {
        "low"
    } else {
        "high"
    }
}

/// Which lights cast shadows: `off` or `all`, else `street` (as the game's `settings::light_shadows`).
pub(super) fn light_shadows(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "off" | "0" | "none" | "false" => "off",
        "all" | "2" | "every" | "max" => "all",
        _ => "street",
    }
}

/// The street-scale light: `on` or `off`, else `auto` (as the game's `settings::street_light`).
pub(super) fn street_light(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => "on",
        "off" | "0" | "false" => "off",
        _ => "auto",
    }
}

/// The phones' light mode and the headphones' 3D sound: `on` or `off`, else `auto`.
pub fn light_mode(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => "on",
        "off" | "0" | "false" => "off",
        _ => "auto",
    }
}

/// The rain's quality: `medium` or `low`, else `high` (as the game's `settings::rain_quality`).
pub(super) fn rain_quality(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "medium" => "medium",
        "low" => "low",
        _ => "high",
    }
}

/// How often the mirrors are drawn: `off`, `eco` or `full`, also from OMSI's
/// `performance_realreflexions` (none, economy, full).
pub(super) fn mirror_refresh(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => "off",
        "eco" | "economy" => "eco",
        "every" | "every_frame" => "every",
        _ => "full",
    }
}

/// How the mirrors are shaded in the Enhanced pictures: `standard` (the plain light) or
/// `enhanced` (as the window's picture).
pub(super) fn mirror_quality(x: &str) -> &'static str {
    if x.trim().eq_ignore_ascii_case("enhanced") {
        "enhanced"
    } else {
        "standard"
    }
}

pub fn perf_overlay_mode(value: &str) -> &'static str {
    match value.trim().to_ascii_lowercase().as_str() {
        "compact" | "1" | "true" | "on" => "compact",
        "detailed" | "2" => "detailed",
        _ => "off",
    }
}

/// Where the head's pose comes from (`head_tracking_source`): "opentrack", "tobii" (a Tobii
/// eye tracker read natively) or "auto" (both, opentrack's first).
pub fn head_tracking_source(v: &str) -> &'static str {
    match v.trim().to_ascii_lowercase().as_str() {
        "opentrack" | "udp" => "opentrack",
        "tobii" => "tobii",
        _ => "auto",
    }
}

/// A Tobii tracker's smoothing (`head_tracking_smoothing`, 0 to 1, 0.5) and dead zone
/// (`head_tracking_dead_zone`, 0 to 1 degrees, 0.1), in twentieths (none, or one out of its
/// reach: the default).
pub fn head_tracking_value(key: &str, v: Option<f64>) -> f64 {
    let default = if key == "head_tracking_smoothing" {
        0.5
    } else {
        0.1
    };
    v.filter(|x| x.is_finite() && (0.0..=1.0).contains(x))
        .map(|x| (x * 20.0).round() / 20.0)
        .unwrap_or(default)
}

/// #3124: the door set the passengers board through, as the settings file spells it.
pub(super) fn entry_doors(x: &str) -> &'static str {
    let x = x.trim().to_ascii_lowercase().replace([' ', '-', '/'], "_");
    match x.as_str() {
        "first" | "front" | "front_door" | "first_door" => "first",
        "first_two" | "first2" | "front_two" | "front2" | "both" => "first_two",
        "last" | "rear" | "back" | "rear_door" | "last_door" | "back_door" => "last",
        _ => "as_bus",
    }
}

/// #3466: what the passengers pay with; `pack`: as the ticket pack says.
pub(super) fn payment(x: &str) -> &'static str {
    match x.trim().to_ascii_lowercase().as_str() {
        "cash" => "cash",
        "both" => "both",
        "card" => "card",
        _ => "pack",
    }
}

/// The `units` setting's value: `metric`, `uk` or `us` (the game's `units` module).
pub(super) fn units(v: &str) -> &'static str {
    match v.trim().to_ascii_lowercase().as_str() {
        "uk" | "british" => "uk",
        "us" | "american" | "imperial" => "us",
        _ => "metric",
    }
}

/// The player's driver character: an avatar id (`Male_Adult_03`) or a safe relative `.hum` path.
pub(super) fn character(x: &str) -> String {
    let x = x.trim();
    if x.len() <= 40 && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return x.to_string();
    }
    omsi_net::human_path(x).unwrap_or_default()
}
