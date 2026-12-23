//! How a settings file's values are read: the spellings each switch accepts, and what is
//! read from the file outside `Settings` (the view distance).

use super::Settings;

/// `vanilla`, `vanilla_plus`, `enhanced` or `enhanced_plus` from the ways a file may spell them.
#[rustfmt::skip]
pub fn graphics_mode(v: &str) -> &'static str {
    match v.trim().to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
        "enhanced_plus" | "enhanced+" | "enhancedplus" | "enhanced_+" | "2" => "enhanced_plus",
        "enhanced" | "1" => "enhanced",
        "vanilla" | "classic" | "original" | "omsi" | "omsi2" | "omsi_2" => "vanilla",
        _ => "vanilla_plus",
    }
}

/// `gpu_texture_compression` from a settings file: on unless it says off (`0`, `off`, `no`,
/// `false`, or a test build's `disabled`).
#[rustfmt::skip]
pub fn gpu_texture_compression(v: &str) -> bool {
    !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "no" | "false" | "disabled")
}

/// The setting `cab_wheel_rotation` from a value (degrees lock to lock), as the launcher
/// reads it: under 90 (or not a number) 0, the bus's own animation; else rounded and kept
/// within 180..=1800.
#[rustfmt::skip]
pub fn cab_wheel_rotation(v: f32) -> u32 {
    if !v.is_finite() || v < 90.0 {
        0
    } else {
        v.round().clamp(180.0, 1800.0) as u32
    }
}

/// `wheel_lock` for "as the bus" (#4154): the player's wheel turns lock to lock as far as
/// the cab's steering wheel of the bus being driven (`VehicleInstance::cab_wheel_lock_to_lock`).
pub const WHEEL_LOCK_BUS: f32 = 1.0;

/// The setting `pad_type`: `xbox`, `ps4`, `ps5`, else `auto`.
#[rustfmt::skip]
pub fn pad_type(v: &str) -> &'static str {
    match v.trim().to_ascii_lowercase().as_str() {
        "xbox" => "xbox",
        "ps4" => "ps4",
        "ps5" => "ps5",
        _ => "auto",
    }
}

/// The enhanced clouds' quality from a settings file: `low`, else `high` (an `auto` written by
/// a test build reads as the default too).
#[rustfmt::skip]
pub fn cloud_quality(v: &str) -> &'static str {
    if v.trim().eq_ignore_ascii_case("low") { "low" } else { "high" }
}

/// Which lights cast shadows, from a settings file: `off` or `all`, else `street`.
#[rustfmt::skip]
pub fn light_shadows(v: &str) -> &'static str {
    match v.trim().to_ascii_lowercase().as_str() {
        "off" | "0" | "none" | "false" => "off",
        "all" | "2" | "every" | "max" => "all",
        _ => "street",
    }
}

/// The street-scale light from a settings file: `on` or `off`, else `auto`.
#[rustfmt::skip]
pub fn street_light(v: &str) -> &'static str {
    match v.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => "on",
        "off" | "0" | "false" => "off",
        _ => "auto",
    }
}

/// The rain's quality from a settings file: `medium` or `low`, else `high`.
#[rustfmt::skip]
pub fn rain_quality(v: &str) -> &'static str {
    match v.trim().to_ascii_lowercase().as_str() {
        "medium" => "medium",
        "low" => "low",
        _ => "high",
    }
}

/// `view_distance=<metres>` of the settings file: how far around the camera the map's tiles
/// are kept loaded (OMSI's "visible distance"). None when the file does not say.
#[rustfmt::skip]
pub fn view_distance() -> Option<f64> {
    let text = std::fs::read_to_string(Settings::path()?).ok()?;
    text.lines().filter_map(|l| l.trim().split_once('=')).find(|(k, _)| k.trim().eq_ignore_ascii_case("view_distance")).and_then(|(_, v)| v.trim().parse::<f64>().ok()).filter(|v| *v > 0.0).map(|v| v.min(1200.0))
}

#[rustfmt::skip]
impl Settings {
    /// The player's bus's `wearlifespan` for the maintenance condition (OMSI's table).
    pub fn wear_lifespan(&self) -> f32 {
        [1.5e6, 0.01, 0.1, 1.0, 10.0][self.maintenance.min(4) as usize]
    }
}

pub(super) fn bounded_float(value: &str, min: f32, max: f32, fallback: f32) -> f32 {
    value
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(min, max))
        .unwrap_or(fallback)
}

/// A share up to 2 (1 is full) as older files say it, or a percentage.
pub(super) fn head_tracking_sens(value: &str, fallback: f32) -> f32 {
    match value.parse::<f32>() {
        Ok(x) if x.is_finite() && x <= 2.0 => x * 100.0,
        Ok(x) if x.is_finite() => x.min(100.0),
        _ => fallback,
    }
}
