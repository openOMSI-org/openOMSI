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
    text.lines().filter_map(|l| l.trim().split_once('=')).find(|(k, _)| k.trim().eq_ignore_ascii_case("view_distance")).and_then(|(_, v)| v.trim().parse::<f64>().ok()).filter(|v| *v > 0.0)
}

fn bounded_float(value: &str, min: f32, max: f32, fallback: f32) -> f32 {
    value
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(min, max))
        .unwrap_or(fallback)
}

pub(super) fn live_prediction_max_speed_kmh(v: &str) -> f32 {
    bounded_float(v, 40.0, 160.0, 80.0)
}

impl Settings {
    pub(super) fn read_triple_setting(&mut self, key: &str, v: &str) {
        match key {
            "triple_fov_deg" => {
                self.triple.fov_deg = v
                    .parse::<f32>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .map(|x| if x < 20.0 { 0.0 } else { x.min(120.0) })
                    .unwrap_or(self.triple.fov_deg)
            }
            "triple_width_mm" => {
                self.triple.width_mm = bounded_float(v, 200.0, 2000.0, self.triple.width_mm)
            }
            "triple_distance_mm" => {
                self.triple.distance_mm = bounded_float(v, 200.0, 3000.0, self.triple.distance_mm)
            }
            "triple_bezel_mm" => {
                self.triple.bezel_mm = bounded_float(v, 0.0, 100.0, self.triple.bezel_mm)
            }
            "triple_left_angle_deg" => {
                self.triple.left_angle_deg = bounded_float(v, 0.0, 90.0, self.triple.left_angle_deg)
            }
            "triple_right_angle_deg" => {
                self.triple.right_angle_deg =
                    bounded_float(v, 0.0, 90.0, self.triple.right_angle_deg)
            }
            "triple_eye_height_mm" => {
                self.triple.eye_height_mm =
                    bounded_float(v, -500.0, 500.0, self.triple.eye_height_mm)
            }
            _ => {}
        }
    }

    /// One of Enhanced's light options as a settings file says it (`ray_tracing`, `light_shadows`,
    /// `cloud_shadows`, `light_glow`, `volumetric_fog`).
    pub(super) fn set_light_option(&mut self, key: &str, v: &str) {
        let on = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes");
        match key {
            "ray_tracing" | "rt" => self.ray_tracing_on = on,
            "rt_gi" => self.rt_gi = on,
            "light_shadows" => self.light_shadows = light_shadows(v).into(),
            "cloud_shadows" => self.cloud_shadows = on,
            "volumetric_fog" => self.volumetric_fog = on,
            _ => self.light_glow = on,
        }
    }

    pub(super) fn settle_after_reading(&mut self, graphics: Option<String>, version: u32) {
        // `graphics` decides; a file without it (older builds) says only `enhanced`, and
        // its vanilla renderer is what is now called Vanilla+
        self.graphics = graphics.unwrap_or_else(|| {
            if self.enhanced {
                "enhanced"
            } else {
                "vanilla_plus"
            }
            .to_string()
        });
        // (a file of the days of Enhanced+ names it as a mode: it is Enhanced with ray tracing on)
        if self.graphics == "enhanced_plus" {
            self.graphics = "enhanced".to_string();
            self.ray_tracing_on = true;
        }
        self.enhanced = self.graphics == "enhanced";
        // Ray tracing traces the ambient occlusion and the reflections: they belong to it and
        // cannot be switched off apart. Sun shadows stay a separate choice in every mode (#2743).
        if self.ray_tracing() {
            self.ssao = true;
            self.reflections = 1.0;
        }
        if self.classic() {
            self.ssao = false;
            self.detail_textures = false;
            self.ground_bump = false;
        }
        // Files older than version 2 say `boarding=pay` because that was the launcher's
        // default, not because anybody chose it: passengers then stood at the cash desk
        // waiting for a driver who did not know he had to sell them a ticket.
        if version < 2 && self.boarding == "pay" {
            log::info!(
                "settings: boarding=pay from an old settings file taken as auto (choose pay again in the launcher to keep it)"
            );
            self.boarding = "auto".into();
        }
        if version == 3 && self.passenger_animation == "enhanced" {
            log::info!(
                "settings: passenger_animation=enhanced from a version 3 settings file taken as Original OMSI (choose Natural again to keep it)"
            );
            self.passenger_animation = "original".into();
        }
        // Files older than version 5 may carry `graphics=vanilla` with `shadows=1` because that
        // was the launcher default while Vanilla forced sun shadows off (#2743).
        if version < 5 && self.classic() && self.shadows {
            log::info!(
                "settings: shadows=1 with graphics=vanilla from a version < 5 settings file taken as off (turn Sun shadows on again to keep it)"
            );
            self.shadows = false;
        }
        self.passenger_mass_from_old_file(version);
    }
}
