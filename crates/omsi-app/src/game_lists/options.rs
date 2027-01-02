//! The settings windows' values: what a row shows now and what changing it does.

use super::*;

mod environment;
use environment::{option_set_environment, set_announce_approach, set_connection_percent};
mod head_tracking;
use head_tracking::{set_head_tracking_option, toggle_head_tracking_invert};
mod passengers;
use passengers::toggle_set_passengers;
mod tag_preset;
pub(super) use tag_preset::*;

/// The value of the slider setting `verb` (`arg`: the seat's axis).
pub(super) fn option_now(app: &App, verb: &str, arg: &str) -> Option<f32> {
    if let Some(field) = verb.strip_prefix("vr_nav_") {
        return if app.vr_active() && app.player.is_some() {
            app.vr_nav_profile().value(field)
        } else {
            None
        };
    }
    if verb.starts_with("tag_") {
        let rb = app.player.as_ref()?.vehicle.rigid.as_ref()?;
        if verb == "tag_preset" {
            return Some(tag_preset_value(rb));
        }
        let tag = rb.tag_axle_steering?;
        return match verb {
            "tag_axle" => Some((tag.axle + 1) as f32),
            "tag_multiplier" => Some(tag.multiplier),
            "tag_fade_start" => Some(tag.fade_start_kmh),
            "tag_fade_end" => Some(tag.fade_end_kmh),
            _ => None,
        };
    }
    let s = &app.settings;
    Some(match verb {
        "speed" => s.time_speed as f32,
        "traffic" => app.session.traffic.as_ref()?.target as f32,
        "pax" => s.pax_density,
        "passenger_transfer_percent" => s.passenger_transfer_percent,
        "passenger_weight_kg" => s.passenger_weight_kg,
        "announce_approach_m" => s.announce_approach_m,
        "live_prediction_max_speed_kmh" => s.live_prediction_max_speed_kmh,
        "volume" => s.volume,
        "led_glow" => s.led_glow as f32,
        "night_brightness" => s.night_brightness,
        "fsr_sharpness" => s.fsr_sharpness,
        "dlss_sharpness" => s.dlss_sharpness,
        "reflections" => s.reflections,
        "road_glare" => s.road_glare,
        "traffic_headlights" => s.traffic_headlights,
        "led_mips" => s.led_mips,
        "ctrl_deadzone" => s.ctrl_deadzone,
        "pedal_t" => s.pedal_throttle,
        "pedal_b" => s.pedal_brake,
        "mouse_sens" => s.mouse_sens,
        "key_pedal_speed" => s.key_pedal_speed,
        "mouse_pedal_strength" => s.mouse_pedal_strength,
        "look_sens" => s.look_sens,
        "look_smoothing_ms" => s.look_smoothing_ms,
        "zoom_hold_amount" => s.zoom_hold_amount,
        "head_tracking_smoothing" => s.head_tracking_smoothing,
        "head_tracking_dead_zone" => s.head_tracking_dead_zone,
        "pad_steer_smooth" => s.pad_steer_smooth,
        "pad_steer_speed" => s.pad_steer_speed,
        "pad_deadzone" => s.pad_deadzone,
        "ui_scale" => s.ui_scale,
        "chat_size" => s.chat_size,
        "ui_opacity" => s.ui_opacity,
        "vol_ai" => s.vol_ai,
        "voice_volume" => s.voice_volume,
        "voice_mic_gain" => s.voice_mic_gain,
        "vol_scenery" => s.vol_scenery,
        "vol_traction" => s.vol_traction,
        "vol_ambient" => s.vol_ambient,
        "milezero_volume" => s.milezero_volume,
        "radio_speaker" | "radio_hiss" | "radio_dropouts" => {
            *crate::radio::fx_setting(&mut s.radio_fx.clone(), verb).1
        }
        "wheel_range" => s.wheel_range,
        "wheel_lock" => s.wheel_lock,
        "cab_wheel_rotation" => s.cab_wheel_rotation as f32,
        "triple_width_mm" => s.triple.width_mm,
        "triple_distance_mm" => s.triple.distance_mm,
        "triple_bezel_mm" => s.triple.bezel_mm,
        "triple_left_angle_deg" => s.triple.left_angle_deg,
        "triple_right_angle_deg" => s.triple.right_angle_deg,
        "triple_eye_height_mm" => s.triple.eye_height_mm,
        "fov" => {
            if s.triple.enabled && !s.vr_requested() {
                s.triple.fov_deg
            } else {
                s.fov
            }
        }
        "steer_look_angle" => s.steer_look_angle,
        "steer_look_response" => s.steer_look_response,
        "head_idle" => s.head_idle,
        "cab_wheel_shake" => s.cab_wheel_shake,
        "ff_road_vib" => s.ff_road_vib,
        "ff_impact_vib" => s.ff_impact_vib,
        "ff_engine_vib" => s.ff_engine_vib,
        "ff_fade" => s.ff_fade,
        "head_idle_pace" => s.head_idle_pace,
        "head_tracking_yaw_sens" => s.head_tracking_yaw_sens,
        "head_tracking_pitch_sens" => s.head_tracking_pitch_sens,
        "head_tracking_roll_sens" => s.head_tracking_roll_sens,
        "head_tracking_x_sens" => s.head_tracking_x_sens,
        "head_tracking_y_sens" => s.head_tracking_y_sens,
        "head_tracking_z_sens" => s.head_tracking_z_sens,
        "seat" => s.seat[arg.trim().parse::<usize>().unwrap_or(0).min(2)],
        "seat_pitch" => s.seat_pitch_deg,
        "hour" => ((app.clock.time / 3600.0) as i64).rem_euclid(24) as f32,
        "minute" => (((app.clock.time / 60.0) as i64) % 60) as f32,
        "visibility" => app.session.weather.as_ref()?.fog.0,
        "rain_amt" => {
            let w = app.session.weather.as_ref()?;
            if w.precip.first().copied().unwrap_or(0.0) < 0.5 {
                0.0
            } else {
                (w.precip.get(1).copied().unwrap_or(0.0) / 255.0).clamp(0.0, 1.0)
            }
        }
        "wet" => app.session.wetness,
        "cloud_cover" => crate::weather_setup::cover_of(app.session.weather.as_ref()?),
        "brightness" => s.brightness,
        "colour_grade" => s.colour_grade,
        "colour_saturation" => s.colour_saturation,
        "colour_contrast" => s.colour_contrast,
        "tone_mapping" => s.tone_mapping,
        "humidity" => custom_state(app).humidity,
        "temp" => app.session.weather.as_ref()?.temp.0,
        "wind_speed" => app.session.weather.as_ref()?.wind.1,
        "wind_dir" => app.session.weather.as_ref()?.wind.0.rem_euclid(360.0),
        _ if verb.starts_with("veh_") => return super::bus_state::now(app, verb),
        _ => return environment::option_now_more(app, verb, arg),
    })
}

/// Set the slider setting `verb` to `v`; the key and value to keep for the next game.
pub(super) fn option_set(
    app: &mut App,
    verb: &str,
    arg: &str,
    v: f32,
) -> Option<(&'static str, String)> {
    if let Some(field) = verb.strip_prefix("vr_nav_") {
        app.vr_nav_set(field, v);
        return None; // Stored per bus, never in the desktop settings file.
    }
    if verb.starts_with("veh_") {
        return super::bus_state::set(app, verb, v);
    }
    if verb.starts_with("tag_") {
        if !super::menu_pages::tag_axle_available(app) {
            return None;
        }
        if let Some(rb) = app.player.as_mut().and_then(|p| p.vehicle.rigid.as_mut()) {
            if verb == "tag_preset" {
                // Keep the chosen rear axle when switching between presets.
                let axle = rb.tag_axle_steering.map_or_else(
                    || rb.wheel_axle.iter().copied().max().unwrap_or(0),
                    |p| p.axle,
                );
                let defaults = match v.round() as i32 {
                    0 => None,
                    1 => Some((0.5, 10.0, 30.0)),
                    2 => Some((1.0, 15.0, 40.0)),
                    3 => Some((1.5, 15.0, 40.0)),
                    4 => Some((2.0, 15.0, 40.0)),
                    // 'Custom' is an indicator, not a destructive preset.
                    _ => return None,
                };
                rb.set_tag_axle_steering(defaults.map(
                    |(multiplier, fade_start_kmh, fade_end_kmh)| omsi_sim::rigid::TagAxleSteering {
                        axle,
                        multiplier,
                        fade_start_kmh,
                        fade_end_kmh,
                    },
                ));
                return None;
            }
            if let Some(mut profile) = rb.tag_axle_steering {
                match verb {
                    "tag_axle" => {
                        let last = rb.wheel_axle.iter().copied().max().unwrap_or(1);
                        profile.axle = (v.round().max(2.0) as usize - 1).min(last);
                    }
                    "tag_multiplier" => profile.multiplier = v.clamp(0.0, 2.0),
                    "tag_fade_start" => {
                        profile.fade_start_kmh = v.clamp(0.0, 79.0);
                        profile.fade_end_kmh =
                            profile.fade_end_kmh.max(profile.fade_start_kmh + 1.0);
                    }
                    "tag_fade_end" => {
                        profile.fade_end_kmh = v.clamp(1.0, 80.0);
                        profile.fade_start_kmh =
                            profile.fade_start_kmh.min(profile.fade_end_kmh - 1.0);
                    }
                    _ => return None,
                }
                rb.set_tag_axle_steering(Some(profile));
            }
        }
        return None; // Vehicle-local live setting, not a global preference.
    }
    match verb {
        "speed" => {
            app.settings.time_speed = v as f64;
            Some(("time_speed", app.settings.time_speed.to_string()))
        }
        "traffic" => {
            if let Some(t) = app.session.traffic.as_mut() {
                t.target = v.round() as usize;
                app.args.traffic = t.target;
            }
            None
        }
        "pax" => {
            app.settings.pax_density = v;
            Some(("pax_density", v.to_string()))
        }
        "passenger_transfer_percent" => set_connection_percent(app, v),
        "passenger_weight_kg" => {
            app.settings.passenger_weight_kg = v.clamp(20.0, 200.0);
            Some((
                "passenger_weight_kg",
                app.settings.passenger_weight_kg.to_string(),
            ))
        }
        "announce_approach_m" => set_announce_approach(app, v),
        "live_prediction_max_speed_kmh" => super::live_prediction::set_max_speed(app, v),
        "volume" => {
            app.settings.volume = v;
            Some(("volume", v.to_string()))
        }
        "led_glow" => {
            app.settings.led_glow = v.round() as _;
            Some(("led_glow", app.settings.led_glow.to_string()))
        }
        "night_brightness" => {
            app.settings.night_brightness = v.clamp(0.0, 3.0);
            Some((
                "night_brightness",
                app.settings.night_brightness.to_string(),
            ))
        }
        "fsr_sharpness" => {
            app.settings.fsr_sharpness = v.clamp(0.0, 1.0);
            Some(("fsr_sharpness", app.settings.fsr_sharpness.to_string()))
        }
        "dlss_sharpness" => {
            app.settings.dlss_sharpness = v.clamp(0.0, 1.0);
            Some(("dlss_sharpness", app.settings.dlss_sharpness.to_string()))
        }
        "reflections" => {
            app.settings.reflections = v.clamp(0.0, 1.0);
            Some(("reflections", app.settings.reflections.to_string()))
        }
        "led_mips" => {
            app.settings.led_mips = v.clamp(0.0, 4.0);
            Some(("led_mips", app.settings.led_mips.to_string()))
        }
        "ctrl_deadzone" => {
            app.settings.ctrl_deadzone = v.clamp(0.0, 0.3);
            Some(("ctrl_deadzone", app.settings.ctrl_deadzone.to_string()))
        }
        "pedal_t" => {
            app.settings.pedal_throttle = v;
            Some(("pedal_throttle", v.to_string()))
        }
        "pedal_b" => {
            app.settings.pedal_brake = v;
            Some(("pedal_brake", v.to_string()))
        }
        "look_sens" => {
            app.settings.look_sens = (v * 100.0).round() / 100.0;
            Some(("look_sens", app.settings.look_sens.to_string()))
        }
        "head_tracking_smoothing" | "head_tracking_dead_zone" => {
            set_head_tracking_option(app, verb, v)
        }
        "pad_steer_smooth" => {
            app.settings.pad_steer_smooth = v.clamp(0.0, 300.0).round();
            Some((
                "pad_steer_smooth",
                app.settings.pad_steer_smooth.to_string(),
            ))
        }
        "pad_steer_speed" => {
            app.settings.pad_steer_speed = (v.clamp(0.8, 5.0) * 10.0).round() / 10.0;
            Some(("pad_steer_speed", app.settings.pad_steer_speed.to_string()))
        }
        "pad_deadzone" => {
            app.settings.pad_deadzone = (v.clamp(0.0, 0.4) * 100.0).round() / 100.0;
            Some(("pad_deadzone", app.settings.pad_deadzone.to_string()))
        }
        "look_smoothing_ms" => {
            app.settings.look_smoothing_ms = v.round();
            Some((
                "look_smoothing_ms",
                app.settings.look_smoothing_ms.to_string(),
            ))
        }
        "zoom_hold_amount" => {
            app.settings.zoom_hold_amount = ((v * 100.0).round() / 100.0).clamp(0.15, 1.0);
            Some((
                "zoom_hold_amount",
                app.settings.zoom_hold_amount.to_string(),
            ))
        }
        "mouse_sens" => {
            app.settings.mouse_sens = (v * 100.0).round() / 100.0;
            Some(("mouse_sens", app.settings.mouse_sens.to_string()))
        }
        "key_pedal_speed" => {
            app.settings.key_pedal_speed = ((v * 100.0).round() / 100.0).clamp(0.25, 2.0);
            Some(("key_pedal_speed", app.settings.key_pedal_speed.to_string()))
        }
        "mouse_pedal_strength" => {
            app.settings.mouse_pedal_strength = ((v * 100.0).round() / 100.0).clamp(0.5, 2.0);
            Some((
                "mouse_pedal_strength",
                app.settings.mouse_pedal_strength.to_string(),
            ))
        }
        "ui_scale" => {
            app.settings.ui_scale = (v * 100.0).round() / 100.0;
            Some(("ui_scale", app.settings.ui_scale.to_string()))
        }
        "chat_size" => {
            app.settings.chat_size = ((v * 10.0).round() / 10.0).clamp(0.5, 3.0);
            Some(("chat_size", app.settings.chat_size.to_string()))
        }
        "ui_opacity" => {
            app.settings.ui_opacity = (v * 100.0).round() / 100.0;
            Some(("ui_opacity", app.settings.ui_opacity.to_string()))
        }
        "voice_volume" => {
            app.settings.voice_volume = ((v * 100.0).round() / 100.0).clamp(0.0, 2.0);
            Some(("voice_volume", app.settings.voice_volume.to_string()))
        }
        "voice_mic_gain" => {
            app.settings.voice_mic_gain = ((v * 100.0).round() / 100.0).clamp(0.0, 4.0);
            Some(("voice_mic_gain", app.settings.voice_mic_gain.to_string()))
        }
        "vol_ai" => {
            app.settings.vol_ai = (v * 100.0).round() / 100.0;
            Some(("vol_ai", app.settings.vol_ai.to_string()))
        }
        "vol_scenery" => {
            app.settings.vol_scenery = (v * 100.0).round() / 100.0;
            Some(("vol_scenery", app.settings.vol_scenery.to_string()))
        }
        "vol_traction" => {
            app.settings.vol_traction = (v * 100.0).round() / 100.0;
            if let Some(p) = app.player.as_mut() {
                if let Some(ss) = p.sounds.as_mut() {
                    ss.set_traction_gain(app.settings.vol_traction);
                }
            }
            Some(("vol_traction", app.settings.vol_traction.to_string()))
        }
        "milezero_volume" => Some(crate::radio::set_milezero_volume(&mut app.settings, v)),
        "radio_speaker" | "radio_hiss" | "radio_dropouts" => Some(crate::radio::set_fx_setting(
            &mut app.settings.radio_fx,
            verb,
            v,
        )),
        "wheel_range" => {
            app.settings.wheel_range = v.round();
            Some(("wheel_range", app.settings.wheel_range.to_string()))
        }
        "wheel_lock" => {
            app.settings.wheel_lock = if v == crate::settings::WHEEL_LOCK_BUS {
                v
            } else if v < 45.0 {
                0.0
            } else {
                v.round()
            };
            Some(("wheel_lock", app.settings.wheel_lock.to_string()))
        }
        "cab_wheel_rotation" => Some(set_cab_wheel_rotation(app, v)),
        "triple_width_mm" => {
            app.settings.triple.width_mm = v.clamp(200.0, 2000.0);
            Some(("triple_width_mm", app.settings.triple.width_mm.to_string()))
        }
        "triple_distance_mm" => {
            app.settings.triple.fov_deg = 0.0;
            remember_setting("triple_fov_deg", "0");
            app.settings.triple.distance_mm = v.clamp(200.0, 3000.0);
            Some((
                "triple_distance_mm",
                app.settings.triple.distance_mm.to_string(),
            ))
        }
        k if k.starts_with("triple_") => set_triple_option(app, k, v),
        "fov" => Some(set_camera_fov(&mut app.settings, v)),
        "steer_look_angle" => {
            app.settings.steer_look_angle = v.round();
            Some((
                "steer_look_angle",
                app.settings.steer_look_angle.to_string(),
            ))
        }
        "steer_look_response" => {
            app.settings.steer_look_response = (v * 100.0).round() / 100.0;
            Some((
                "steer_look_response",
                app.settings.steer_look_response.to_string(),
            ))
        }
        // (in hundredths)
        "vol_ambient" | "cab_wheel_shake" | "head_idle" | "head_idle_pace" | "ff_road_vib"
        | "ff_impact_vib" | "ff_engine_vib" | "ff_fade" => {
            let s = &mut app.settings;
            let (key, slot) = match verb {
                "vol_ambient" => ("vol_ambient", &mut s.vol_ambient),
                "cab_wheel_shake" => ("cab_wheel_shake", &mut s.cab_wheel_shake),
                "head_idle" => ("head_idle", &mut s.head_idle),
                "ff_road_vib" => ("ff_road_vib", &mut s.ff_road_vib),
                "ff_impact_vib" => ("ff_impact_vib", &mut s.ff_impact_vib),
                "ff_engine_vib" => ("ff_engine_vib", &mut s.ff_engine_vib),
                "ff_fade" => ("ff_fade", &mut s.ff_fade),
                _ => ("head_idle_pace", &mut s.head_idle_pace),
            };
            *slot = (v * 100.0).round() / 100.0;
            Some((key, slot.to_string()))
        }
        // the seat: kept for this bus (`bus_seats`), not for every bus (#1355)
        "head_tracking_yaw_sens" => {
            app.settings.head_tracking_yaw_sens = v.round().clamp(0.0, 100.0);
            Some((
                "head_tracking_yaw_sens",
                app.settings.head_tracking_yaw_sens.to_string(),
            ))
        }
        "head_tracking_pitch_sens" => {
            app.settings.head_tracking_pitch_sens = v.round().clamp(0.0, 100.0);
            Some((
                "head_tracking_pitch_sens",
                app.settings.head_tracking_pitch_sens.to_string(),
            ))
        }
        "head_tracking_roll_sens" => {
            app.settings.head_tracking_roll_sens = v.round().clamp(0.0, 100.0);
            Some((
                "head_tracking_roll_sens",
                app.settings.head_tracking_roll_sens.to_string(),
            ))
        }
        "head_tracking_x_sens" => {
            app.settings.head_tracking_x_sens = v.round().clamp(0.0, 100.0);
            Some((
                "head_tracking_x_sens",
                app.settings.head_tracking_x_sens.to_string(),
            ))
        }
        "head_tracking_y_sens" => {
            app.settings.head_tracking_y_sens = v.round().clamp(0.0, 100.0);
            Some((
                "head_tracking_y_sens",
                app.settings.head_tracking_y_sens.to_string(),
            ))
        }
        "head_tracking_z_sens" => {
            app.settings.head_tracking_z_sens = v.round().clamp(0.0, 100.0);
            Some((
                "head_tracking_z_sens",
                app.settings.head_tracking_z_sens.to_string(),
            ))
        }
        "seat" => {
            let k: usize = arg.trim().parse().unwrap_or(0).min(2);
            app.settings.seat[k] = (v * 100.0).round() / 100.0;
            remember_bus_seat(app);
            None
        }
        "seat_pitch" => {
            app.settings.seat_pitch_deg = v.clamp(-45.0, 45.0).round();
            remember_bus_seat(app);
            None
        }
        _ => option_set_environment(app, verb, arg, v),
    }
}

fn set_triple_option(app: &mut App, key: &str, v: f32) -> Option<(&'static str, String)> {
    let (key, field) = match key {
        "triple_bezel_mm" => ("triple_bezel_mm", &mut app.settings.triple.bezel_mm),
        "triple_left_angle_deg" => (
            "triple_left_angle_deg",
            &mut app.settings.triple.left_angle_deg,
        ),
        "triple_right_angle_deg" => (
            "triple_right_angle_deg",
            &mut app.settings.triple.right_angle_deg,
        ),
        "triple_eye_height_mm" => (
            "triple_eye_height_mm",
            &mut app.settings.triple.eye_height_mm,
        ),
        _ => return None,
    };
    let min = if key == "triple_eye_height_mm" {
        -500.0
    } else {
        0.0
    };
    let max = match key {
        "triple_bezel_mm" => 100.0,
        "triple_eye_height_mm" => 500.0,
        _ => 90.0,
    };
    *field = v.clamp(min, max);
    Some((key, field.to_string()))
}

/// The cab wheel's rotation lock to lock (`cab_wheel_rotation`): the player's bus takes it at
/// once, the AI buses keep their own wheels.
fn set_cab_wheel_rotation(app: &mut App, v: f32) -> (&'static str, String) {
    app.settings.cab_wheel_rotation = crate::settings::cab_wheel_rotation(v);
    if let Some(p) = app.player.as_mut() {
        p.vehicle
            .set_cab_wheel_rotation(app.settings.cab_wheel_rotation);
    }
    (
        "cab_wheel_rotation",
        app.settings.cab_wheel_rotation.to_string(),
    )
}

/// Whether the switch `id` is on (None: `id` is no switch).
pub(super) fn toggle_now(app: &App, id: &str) -> Option<bool> {
    if id == "tag_steering" {
        let rb = app.player.as_ref()?.vehicle.rigid.as_ref()?;
        return (rb.wheel_axle.iter().copied().max().unwrap_or(0) >= 2)
            .then_some(rb.tag_axle_steering.is_some());
    }
    let s = &app.settings;
    Some(match id {
        "passenger_connections" => s.passenger_connections,
        "passenger_hailing" => s.passenger_hailing,
        "passenger_hailing_requests" => s.passenger_hailing_requests,
        "passenger_mass" => s.passenger_mass,
        "passenger_full_bus_reaction" => s.passenger_full_bus_reaction,
        "pax_short_rides_stand" => s.pax_short_rides_stand,
        "pax_belongings" => s.pax_belongings,
        "navigator" => {
            if app.vr_active() {
                app.vr_nav_profile().enabled
            } else {
                app.menus.navigator.as_ref().is_some_and(|n| n.enabled)
            }
        }
        "nav_ai" => app.menus.navigator.as_ref().map_or(s.nav_ai, |n| n.show_ai),
        "nav_ai_cars" => app
            .menus
            .navigator
            .as_ref()
            .map_or(s.nav_ai_cars, |n| n.show_cars),
        "nav_ai_all" => app
            .menus
            .navigator
            .as_ref()
            .map_or(s.nav_ai_all, |n| n.show_ai_all),
        "nav_surface" => app
            .menus
            .navigator
            .as_ref()
            .map_or(s.nav_surface, |n| n.show_surface),
        "nav_3d" => app.menus.navigator.as_ref().map_or(s.nav_3d, |n| n.show_3d),
        "nav_classic_2d" => app
            .menus
            .navigator
            .as_ref()
            .map_or(s.nav_classic_2d, |n| n.classic_2d),
        "nav_badge" => s.nav_badge,
        "nav_widget" => app
            .menus
            .navigator
            .as_ref()
            .map_or(s.nav_widget, |n| n.widget),
        "milezero" => s.milezero,
        "shadows" => s.shadows,
        "head" => s.head_movement,
        "cam_smooth" => s.driverview_smooth,
        "extra_bus" => s.extra_bus,
        "departure_check" => s.departure_check,
        "breakdown_help" => s.breakdown_help,
        "coll_objects" => s.collision_objects,
        "coll_vehicles" => s.collision_vehicles,
        "realistic_damage" => s.realistic_damage,
        "damage_lamps" => s.damage_lamps,
        "damage_steering" => s.damage_steering,
        "damage_engine" => s.damage_engine,
        "mouse" => app.input.mouse_drive,
        "mouse_right" => s.mouse_right_off,
        "mouse_keep_cursor" => s.mouse_keep_cursor,
        "mouse_smooth" => s.mouse_smooth,
        "mouse_hold" => s.mouse_hold,
        "mouse_pedals" => s.mouse_pedals,
        "blinker_cancel" => s.blinker_cancel,
        "fps" => s.show_fps,
        "bench_log" => s.bench_log,
        "get_up" => s.get_up,
        "trip_summary" => s.trip_summary,
        "live_timetable_prediction" => s.live_timetable_prediction,
        "sim_thread" => s.sim_thread,
        "full_tank" => s.full_tank,
        "time_sync" => s.time_sync,
        "metar_sync" => s.metar_sync,
        "snow_cover" => app.session.weather.as_ref().is_some_and(|w| w.snow),
        "snow_road" => app.session.weather.as_ref().is_some_and(|w| w.snow_on_road),
        "camcoll" => s.camera_collision,
        "steer_look" => s.steer_look,
        "hands_in_cab" => s.hands_in_cab,
        "body_in_cab" => s.body_in_cab,
        "driver_like_omsi" => s.driver_like_omsi,
        "ff" => s.ff_enabled,
        "brake_hold" => s.brake_hold,
        "auto_clutch" => s.auto_clutch,
        "headtrack" => s.head_tracking,
        "tobii_edges" => s.tobii_edges,
        "head_tracking_invert_yaw" => s.head_tracking_invert_yaw,
        "head_tracking_invert_pitch" => s.head_tracking_invert_pitch,
        "head_tracking_invert_roll" => s.head_tracking_invert_roll,
        "head_tracking_invert_x" => s.head_tracking_invert_x,
        "head_tracking_invert_y" => s.head_tracking_invert_y,
        "head_tracking_invert_z" => s.head_tracking_invert_z,
        "timetable_win" => app.menus.timetable,
        "info_bar" => app.menus.info_bar,
        "hud_delay_box" => s.hud_look.delay_box,
        "developer_mode" => s.hud_look.developer,
        "nav_dynamic_arrows" => s.nav_dynamic_arrows,
        "nav_map_arrows" => s.nav_map_arrows,
        "exact_fare" => s.exact_fare,
        "pax_bad_driving" => s.pax_bad_driving,
        "pax_need_sign" => s.pax_need_sign,
        "pax_ask_early" => s.pax_ask_early,
        "cash_till" => s.cash_till,
        "pax_make_way" => s.pax_make_way,
        "pax_sway" => s.pax_sway,
        "pax_events" => s.pax_events,
        "pax_lost_property" => s.pax_lost_property,
        "pax_loud" => s.pax_loud,
        "pax_school" => s.pax_school,
        "pax_questions" => s.pax_questions,
        "pax_dynamic_demand" => s.pax_dynamic_demand,
        "pax_ride_back" => s.pax_ride_back,
        "pax_stop_numbers_exact" => s.pax_stop_numbers_exact,
        "auto_announce" => s.auto_announce,
        "announce_arrival" => s.announce_arrival,
        "announce_departure" => s.announce_departure,
        "announce_approach" => s.announce_approach,
        "announce_universal" => s.announce_universal,
        "collision_pedestrians" => s.collision_pedestrians,
        "ssao" => s.ssao,
        "ssao_cheap" => s.ssao_cheap,
        "auto_lighten" => s.auto_lighten,
        "detail_textures" => s.detail_textures,
        "clouds" => s.clouds,
        "ray_tracing" => s.ray_tracing_on,
        "rt_gi" => s.rt_gi,
        "cloud_shadows" => s.cloud_shadows,
        "light_glow" => s.light_glow,
        "volumetric_fog" => s.volumetric_fog,
        "windy_trees" => s.windy_trees,
        "moving_tree_shadows" => s.moving_tree_shadows,
        "stars_twinkle" => s.stars_twinkle,
        "rain_lights" => s.rain_lights,
        "detailed_trees" => s.detailed_trees,
        "fallen_leaves" => s.fallen_leaves,
        "sun_glow" => s.sun_glow,
        "enhanced_sky" => s.enhanced_sky,
        "road_snow" => s.road_snow,
        "procedural_dirt" => s.procedural_dirt,
        "mirror_hud_every_frame" => s.mirror_hud_every_frame,
        "mirror_hud_blinkers" => s.mirror_hud_blinkers,
        "mirror_shadows" => s.mirror_shadows,
        "mirror_particles" => s.mirror_particles,
        "ambient" => s.ambient,
        "fullscreen" => s.fullscreen,
        "vsync" => s.vsync,
        "texture_compression" => s.texture_compression,
        "gpu_texture_compression" => s.gpu_texture_compression,
        "texture_vram_saver" => s.texture_vram_saver,
        "force_minimum_loading" => s.force_minimum_loading,
        "driver" => s.driver,
        "alt_view" => s.alt_view,
        "precision_zoom" => s.precision_zoom,
        "zoom_hold_latch" => s.zoom_hold_latch,
        "others_detail" => s.others_detail,
        "flashlight_cursor" => s.flashlight_cursor,
        "software_cursor" => s.software_cursor,
        "triple_screen" => s.triple.enabled,
        "triple_hud_center" => s.triple_hud_center,
        "triple_span" => s.triple_span,
        "vr" => s.vr,
        "vr_desktop_mirror" => s.vr_desktop_mirror,
        "doppler" => s.doppler,
        "audio_surround" => s.audio_surround,
        "audio_acoustics" => s.audio_acoustics,
        "steering_linear" => s.steering_linear,
        "pad_steer_linear" => s.pad_steer_linear,
        "pad_buttons" => s.pad_buttons,
        "right_stick_look" => s.right_stick_look,
        "ctrl_background" => s.ctrl_background,
        "arrows_switch_cams" => s.arrows_switch_cams,
        "arrow_look_stays" => s.arrow_look_stays,
        "old_steering" => s.old_steering,
        "red_steer_spd" => s.red_steer_spd,
        "momentary_gears" => s.momentary_gears,
        "auto_shift" => s.auto_shift,
        "ff_invert" => s.ff_invert,
        "machine_translation" => s.machine_translation,
        "ui_scale_window" => s.ui_scale_window,
        "tooltips" => s.tooltips,
        "notes" => s.notes,
        "notes_driving" => s.notes_driving,
        "notes_script" => s.notes_script,
        "notes_trip" => s.notes_trip,
        "notes_tickets" => s.notes_tickets,
        "chat" => s.chat,
        "name_tags" => s.name_tags,
        "voice_enabled" => s.voice_enabled,
        "voice_all_off" => s.voice_all_off,
        "voice_talker_list" => s.voice_talker_list,
        _ => return environment::toggle_now_more(app, id),
    })
}

/// Switch `id` on or off; the key and value to keep for the next game.
pub(super) fn toggle_set(app: &mut App, id: &str, on: bool) -> Option<(&'static str, String)> {
    if id == "tag_steering" {
        if !super::menu_pages::tag_axle_available(app) {
            return None;
        }
        if let Some(rb) = app.player.as_mut().and_then(|p| p.vehicle.rigid.as_mut()) {
            if on {
                let rear = rb.wheel_axle.iter().copied().max().unwrap_or(0);
                rb.set_tag_axle_steering(Some(omsi_sim::rigid::TagAxleSteering {
                    axle: rear,
                    multiplier: 1.0,
                    fade_start_kmh: 15.0,
                    fade_end_kmh: 40.0,
                }));
            } else {
                rb.set_tag_axle_steering(None);
            }
        }
        return None;
    }
    let bit = (on as u8).to_string();
    toggle_set_gameplay(app, id, on, bit)
}

fn toggle_set_gameplay(
    app: &mut App,
    id: &str,
    on: bool,
    bit: String,
) -> Option<(&'static str, String)> {
    match id {
        "passenger_connections" => {
            app.settings.passenger_connections = on;
            if let Some(h) = app.session.humans.as_mut() {
                h.transfer_percent = if on
                    && app
                        .args
                        .passenger_connections_allowed(app.net.lan.is_some())
                {
                    app.settings.passenger_transfer_percent
                } else {
                    0.0
                };
            }
            Some(("passenger_connections", bit))
        }
        "passenger_mass" => {
            app.settings.passenger_mass = on;
            Some(("passenger_mass", bit))
        }
        "announce_universal"
        | "cash_till"
        | "passenger_hailing"
        | "passenger_hailing_requests"
        | "pax_need_sign"
        | "pax_make_way"
        | "pax_sway"
        | "pax_events"
        | "pax_lost_property"
        | "pax_loud"
        | "pax_school"
        | "pax_questions"
        | "pax_dynamic_demand"
        | "pax_ask_early"
        | "pax_ride_back" => toggle_set_passengers(app, id, on, bit),
        "passenger_full_bus_reaction" => {
            app.settings.passenger_full_bus_reaction = on;
            if let Some(h) = app.session.humans.as_mut() {
                h.visual_full_bus_reaction = on;
            }
            Some(("passenger_full_bus_reaction", bit))
        }
        "pax_short_rides_stand" => {
            app.settings.pax_short_rides_stand = on;
            if let Some(h) = app.session.humans.as_mut() {
                h.short_rides_stand = on;
            }
            Some(("pax_short_rides_stand", bit))
        }
        "pax_belongings" => {
            app.settings.pax_belongings = on;
            let _ = app.session.humans.as_mut().map(|h| h.belongings = on);
            Some(("pax_belongings", bit))
        }
        "navigator" => {
            if app.vr_active() {
                if app.vr_nav_profile().enabled != on {
                    app.vr_nav_adjust("enabled", 1.0);
                }
                return None;
            }
            if let Some(n) = app.menus.navigator.as_mut() {
                n.enabled = on;
            }
            app.settings.navigator = on;
            Some(("navigator", bit))
        }
        // the navigator's switches: the setting, and the navigator at once
        "nav_ai" | "nav_ai_cars" | "nav_ai_all" | "nav_surface" | "nav_classic_2d" | "nav_3d" => {
            let s = &mut app.settings;
            let (key, slot) = match id {
                "nav_ai" => ("nav_ai", &mut s.nav_ai),
                "nav_ai_cars" => ("nav_ai_cars", &mut s.nav_ai_cars),
                "nav_ai_all" => ("nav_ai_all", &mut s.nav_ai_all),
                "nav_surface" => ("nav_surface", &mut s.nav_surface),
                "nav_classic_2d" => ("nav_classic_2d", &mut s.nav_classic_2d),
                _ => ("nav_3d", &mut s.nav_3d),
            };
            *slot = on;
            if let Some(n) = app.menus.navigator.as_mut() {
                *match key {
                    "nav_ai" => &mut n.show_ai,
                    "nav_ai_cars" => &mut n.show_cars,
                    "nav_ai_all" => &mut n.show_ai_all,
                    "nav_surface" => &mut n.show_surface,
                    "nav_classic_2d" => &mut n.classic_2d,
                    _ => &mut n.show_3d,
                } = on;
            }
            Some((key, bit))
        }
        "nav_badge" => {
            app.settings.nav_badge = on;
            Some(("nav_badge", bit))
        }
        "nav_widget" => {
            if let Some(n) = app.menus.navigator.as_mut() {
                n.widget = on;
            }
            app.settings.nav_widget = on;
            Some(("nav_widget", bit))
        }
        "milezero" => {
            app.settings.milezero = on;
            Some(("milezero", bit))
        }
        "shadows" => {
            app.settings.shadows = on;
            Some(("shadows", bit))
        }
        "head" => {
            app.settings.head_movement = on;
            Some(("head_movement", bit))
        }
        "cam_smooth" => {
            app.settings.driverview_smooth = on;
            Some(("driverview_smooth", bit))
        }
        // (at once: stuck under a bridge a map made too low, the bus drives on)
        "coll_objects" => {
            app.settings.collision_objects = on;
            let cw = app
                .world
                .as_ref()
                .map(|w| w.data.peek().lists.collision.clone());
            if let Some(p) = app.player.as_mut() {
                p.vehicle.collision = cw.filter(|_| on);
            }
            Some(("collision_objects", bit))
        }
        "coll_vehicles" => {
            app.settings.collision_vehicles = on;
            Some(("collision_vehicles", bit))
        }
        "realistic_damage" | "damage_lamps" | "damage_steering" | "damage_engine" => {
            Some((app.settings.set_damage(id, on), bit))
        }
        "mouse" => {
            // (as the O key does it: switched off from the menu, the brake the mouse held
            // stayed behind and the bus rolled away - #517, #760)
            app.set_mouse_drive(on);
            None
        }
        "blinker_cancel" => {
            app.settings.blinker_cancel = on;
            if let Some(p) = app.player.as_mut() {
                p.blinker_cancel = on;
            }
            Some(("blinker_cancel", bit))
        }
        "mouse_keep_cursor" => {
            app.settings.mouse_keep_cursor = on;
            Some(("mouse_keep_cursor", bit))
        }
        "mouse_right" => {
            app.settings.mouse_right_off = on;
            Some(("mouse_right_off", bit))
        }
        "mouse_smooth" => {
            app.settings.mouse_smooth = on;
            Some(("mouse_smooth", bit))
        }
        "mouse_hold" => {
            app.settings.mouse_hold = on;
            app.sync_mouse_grab();
            Some(("mouse_hold", bit))
        }
        "mouse_pedals" => {
            app.settings.mouse_pedals = on;
            Some(("mouse_pedals", bit))
        }
        "get_up" => {
            app.settings.get_up = on;
            Some(("get_up", bit))
        }
        "trip_summary" => {
            app.settings.trip_summary = on;
            Some(("trip_summary", bit))
        }
        "live_timetable_prediction" => super::live_prediction::set_enabled(app, on, bit),
        // (taken at the next start: never in the middle of a session)
        "sim_thread" => {
            app.settings.sim_thread = on;
            Some(("sim_thread", bit))
        }
        "full_tank" => {
            app.settings.full_tank = on;
            Some(("full_tank", bit))
        }
        // the real-time sync: the clock takes the device's date and time at once (a host's
        // clock runs at real time while it is on, at its time speed again after)
        "time_sync" => {
            app.settings.time_sync = on;
            if let Some(l) = app
                .net
                .lan
                .as_mut()
                .filter(|l| l.role == omsi_net::Role::Host)
            {
                l.set_clock_speed(on, app.settings.time_speed);
            }
            app.sync_real_time();
            Some(("time_sync", bit))
        }
        _ => toggle_set_environment_and_graphics(app, id, on, bit),
    }
}

fn toggle_set_environment_and_graphics(
    app: &mut App,
    id: &str,
    on: bool,
    bit: String,
) -> Option<(&'static str, String)> {
    match id {
        "metar_sync" => {
            app.settings.metar_sync = on;
            app.session.metar_rx = None;
            app.session.metar_once = false;
            app.session.metar_next = 0.0;
            if on {
                app.session.weather_cycle = None;
                app.session.weather_blend = None;
            }
            Some(("metar_sync", bit))
        }
        "snow_cover" => {
            app.edit_weather(|w| w.set_snow(on));
            None
        }
        "snow_road" => {
            app.edit_weather(|w| w.set_snow_on_road(on));
            None
        }
        "fps" => {
            app.settings.show_fps = on;
            Some(("show_fps", bit))
        }
        "bench_log" => {
            if !on {
                app.bench_finish();
            } else if let Some(dir) = omsi_cfg::folders::user_dir() {
                app.service_msg = Some((
                    format!(
                        "{} {}",
                        omsi_ui::tr("Benchmark recording into"),
                        dir.join("benchmarks").display()
                    ),
                    6.0,
                ));
            }
            app.settings.bench_log = on;
            Some(("bench_log", bit))
        }
        "headtrack" => {
            app.settings.head_tracking = on;
            Some(("head_tracking", bit))
        }
        "tobii_edges" => {
            app.settings.tobii_edges = on;
            Some(("tobii_edges", bit))
        }
        k if k.starts_with("head_tracking_invert_") => {
            toggle_head_tracking_invert(app, id, on, bit)
        }
        "camcoll" => {
            app.settings.camera_collision = on;
            Some(("camera_collision", bit))
        }
        "steer_look" => {
            app.settings.steer_look = on;
            Some(("steer_look", bit))
        }
        "hands_in_cab" => {
            app.settings.hands_in_cab = on;
            Some(("hands_in_cab", bit))
        }
        "body_in_cab" => {
            app.settings.body_in_cab = on;
            Some(("body_in_cab", bit))
        }
        "driver_like_omsi" => {
            app.settings.driver_like_omsi = on;
            Some(("driver_like_omsi", bit))
        }
        "brake_hold" => {
            app.settings.brake_hold = on;
            Some(("brake_hold", bit))
        }
        "auto_clutch" => {
            app.settings.auto_clutch = on;
            if let Some(p) = app.player.as_mut() {
                p.vehicle.host.auto_clutch = if on { 1.0 } else { 0.0 };
            }
            Some(("auto_clutch", bit))
        }
        "ff" => {
            app.settings.ff_enabled = on;
            Some(("ff_enabled", bit))
        }
        "timetable_win" => {
            app.menus.timetable = on;
            None
        }
        "info_bar" | "hud_delay_box" => super::menu_pages::set_info_bar_switch(app, id, on, bit),
        "developer_mode" => {
            app.settings.hud_look.developer = on;
            Some(("developer_mode", bit))
        }
        "nav_dynamic_arrows" => {
            app.settings.nav_dynamic_arrows = on;
            Some(("nav_dynamic_arrows", bit))
        }
        "nav_map_arrows" => {
            app.settings.nav_map_arrows = on;
            Some(("nav_map_arrows", bit))
        }
        "exact_fare" => {
            app.settings.exact_fare = on;
            Some(("exact_fare", bit))
        }
        "pax_bad_driving" => {
            app.settings.pax_bad_driving = on;
            Some(("pax_bad_driving", bit))
        }
        "pax_stop_numbers_exact" => {
            app.settings.pax_stop_numbers_exact = on;
            // (the world's copy is read when the map index is built: a restart of the duty
            // picks it up, the loaded map keeps the numbers it was read with)
            Some(("pax_stop_numbers_exact", bit))
        }
        "auto_announce" => {
            app.settings.auto_announce = on;
            Some(("auto_announce", bit))
        }
        "announce_arrival" => {
            app.settings.announce_arrival = on;
            Some(("announce_arrival", bit))
        }
        "announce_departure" => {
            app.settings.announce_departure = on;
            Some(("announce_departure", bit))
        }
        "announce_approach" => {
            app.settings.announce_approach = on;
            Some(("announce_approach", bit))
        }
        "collision_pedestrians" => {
            app.settings.collision_pedestrians = on;
            Some(("collision_pedestrians", bit))
        }
        _ => toggle_set_graphics_and_controls(app, id, on, bit),
    }
}

/// Say that the setting `key` just changed counts from the next start.
fn from_the_next_start(app: &mut App, key: &'static str) -> &'static str {
    let msg = omsi_ui::i18n::tr_fill("Takes effect when the game starts the next time", &[]);
    app.service_msg = Some((msg, 5.0));
    key
}

/// `toggle_set`'s second half: the picture, the screens and VR, sound, the controls and the
/// interface (`bit` is the switch's value as kept).
fn toggle_set_graphics_and_controls(
    app: &mut App,
    id: &str,
    on: bool,
    bit: String,
) -> Option<(&'static str, String)> {
    match id {
        "ssao" => {
            app.settings.ssao = on;
            Some(("ssao", bit))
        }
        "ssao_cheap" => {
            app.settings.ssao_cheap = on;
            Some(("ssao_cheap", bit))
        }
        "auto_lighten" => {
            app.settings.auto_lighten = on;
            Some(("auto_lighten", bit))
        }
        "detail_textures" => {
            app.settings.detail_textures = on;
            Some(("detail_textures", bit))
        }
        "clouds" => {
            app.settings.clouds = on;
            Some(("clouds", bit))
        }
        "rt_gi" => {
            app.settings.rt_gi = on;
            Some(("rt_gi", bit))
        }
        "ray_tracing" => {
            app.settings.ray_tracing_on = on;
            app.service_msg = Some((
                omsi_ui::i18n::tr_fill("Takes effect when the game starts the next time", &[]),
                5.0,
            ));
            Some(("ray_tracing", bit))
        }
        "cloud_shadows" => {
            app.settings.cloud_shadows = on;
            Some(("cloud_shadows", bit))
        }
        "light_glow" => {
            app.settings.light_glow = on;
            Some(("light_glow", bit))
        }
        "volumetric_fog" => {
            app.settings.volumetric_fog = on;
            Some(("volumetric_fog", bit))
        }
        "windy_trees" | "rain_lights" | "detailed_trees" | "fallen_leaves" | "sun_glow"
        | "enhanced_sky" => {
            let s = &mut app.settings;
            let (key, setting) = match id {
                "windy_trees" => ("windy_trees", &mut s.windy_trees),
                "rain_lights" => ("rain_lights", &mut s.rain_lights),
                "detailed_trees" => ("detailed_trees", &mut s.detailed_trees),
                "fallen_leaves" => ("fallen_leaves", &mut s.fallen_leaves),
                "enhanced_sky" => ("enhanced_sky", &mut s.enhanced_sky),
                _ => ("sun_glow", &mut s.sun_glow),
            };
            *setting = on;
            Some((key, bit))
        }
        // (the next picture tells the road snow, see `picture_lighting`)
        "procedural_dirt" => {
            app.settings.procedural_dirt = on;
            Some(("procedural_dirt", bit))
        }
        "road_snow" => {
            app.settings.road_snow = on;
            Some(("road_snow", bit))
        }
        "mirror_hud_every_frame" => {
            app.settings.mirror_hud_every_frame = on;
            Some(("mirror_hud_every_frame", bit))
        }
        "mirror_shadows" => {
            app.settings.mirror_shadows = on;
            Some(("mirror_shadows", bit))
        }
        "mirror_particles" => {
            app.settings.mirror_particles = on;
            Some(("mirror_particles", bit))
        }
        "ambient" => {
            app.settings.ambient = on;
            Some(("ambient", bit))
        }
        "fullscreen" => {
            app.settings.fullscreen = on;
            if app.gfx.spanned {
                log::info!(
                    "triple screen: the window spans three monitors, fullscreen is left alone"
                );
            } else if let Some(w) = app.window.as_ref() {
                w.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
            }
            let default_size = app.args.size == crate::cli::DEFAULT_SIZE;
            let cap = app.settings.fullscreen_scene_cap(
                app.gfx.spanned,
                default_size,
                crate::settings::Settings::resolution().filter(|_| default_size),
            );
            if let Some(r) = app.renderer.as_mut() {
                r.options.max_scene = cap;
            }
            Some(("fullscreen", bit))
        }
        "vsync" => {
            app.settings.vsync = on;
            Some(("vsync", bit))
        }
        "texture_compression" => {
            app.settings.texture_compression = on;
            Some(("texture_compression", bit))
        }
        "gpu_texture_compression" => {
            app.settings.gpu_texture_compression = on;
            Some((from_the_next_start(app, "gpu_texture_compression"), bit))
        }
        "texture_vram_saver" => {
            app.settings.texture_vram_saver = on;
            if let Some(w) = app.world.as_ref() {
                w.set_texture_memory_saver(on);
            }
            Some(("texture_vram_saver", bit))
        }
        "force_minimum_loading" => {
            app.settings.force_minimum_loading = on;
            Some((from_the_next_start(app, "force_minimum_loading"), bit))
        }
        "driver" => {
            app.settings.driver = on;
            Some(("driver", bit))
        }
        "alt_view" => {
            app.settings.alt_view = on;
            Some(("alt_view", bit))
        }
        "zoom_hold_latch" => {
            app.settings.zoom_hold_latch = on;
            Some(("zoom_hold_latch", bit))
        }
        "others_detail" => {
            app.settings.others_detail = on;
            Some(("others_detail", bit))
        }
        "software_cursor" => {
            app.settings.software_cursor = on;
            Some(("software_cursor", bit))
        }
        "flashlight_cursor" => {
            app.settings.flashlight_cursor = on;
            Some(("flashlight_cursor", bit))
        }
        "precision_zoom" => {
            app.settings.precision_zoom = on;
            Some(("precision_zoom", bit))
        }
        "triple_screen" => {
            app.settings.triple.enabled = on;
            Some(("triple_screen", bit))
        }
        "triple_hud_center" => {
            app.settings.triple_hud_center = on;
            Some(("triple_hud_center", bit))
        }
        "triple_span" => {
            app.settings.triple_span = on;
            Some(("triple_span", bit))
        }
        "vr" => {
            app.settings.vr = on;
            Some(("vr", bit))
        }
        "vr_desktop_mirror" => {
            app.settings.vr_desktop_mirror = on;
            Some(("vr_desktop_mirror", bit))
        }
        "doppler" => {
            app.settings.doppler = on;
            Some(("doppler", bit))
        }
        "audio_surround" => {
            app.settings.audio_surround = on;
            Some(("audio_surround", bit))
        }
        "steering_linear" => {
            app.settings.steering_linear = on;
            Some(("steering_linear", bit))
        }
        "pad_steer_linear" => {
            app.settings.pad_steer_linear = on;
            Some(("pad_steer_linear", bit))
        }
        "pad_buttons" => {
            app.settings.pad_buttons = on;
            Some(("pad_buttons", bit))
        }
        "right_stick_look" => {
            app.settings.right_stick_look = on;
            Some(("right_stick_look", bit))
        }
        "ctrl_background" => {
            app.settings.ctrl_background = on;
            Some(("ctrl_background", bit))
        }
        "arrows_switch_cams" => {
            app.settings.arrows_switch_cams = on;
            Some(("arrows_switch_cams", bit))
        }
        "old_steering" => {
            app.settings.old_steering = on;
            Some(("old_steering", bit))
        }
        "red_steer_spd" => {
            app.settings.red_steer_spd = on;
            Some(("red_steer_spd", bit))
        }
        "momentary_gears" => {
            app.settings.momentary_gears = on;
            // (the bus being driven read it when it was taken over)
            if let Some(p) = app.player.as_mut() {
                p.momentary_gears = on;
            }
            Some(("momentary_gears", bit))
        }
        "auto_shift" => {
            app.settings.auto_shift = on;
            if let Some(p) = app.player.as_mut() {
                p.auto_shift = on;
            }
            Some(("auto_shift", bit))
        }
        "ff_invert" => {
            app.settings.ff_invert = on;
            Some(("ff_invert", bit))
        }
        "machine_translation" => {
            app.settings.machine_translation = on;
            crate::mt::enable(on);
            Some(("machine_translation", bit))
        }
        "ui_scale_window" => {
            app.settings.ui_scale_window = on;
            Some(("ui_scale_window", bit))
        }
        "tooltips" => {
            app.settings.tooltips = on;
            Some(("tooltips", bit))
        }
        "notes" => {
            app.settings.notes = on;
            Some(("notes", bit))
        }
        "notes_driving" => {
            app.settings.notes_driving = on;
            Some(("notes_driving", bit))
        }
        "notes_script" => {
            app.settings.notes_script = on;
            Some(("notes_script", bit))
        }
        "notes_trip" => {
            app.settings.notes_trip = on;
            Some(("notes_trip", bit))
        }
        "notes_tickets" => {
            app.settings.notes_tickets = on;
            Some(("notes_tickets", bit))
        }
        "chat" => {
            app.settings.chat = on;
            Some(("chat", bit))
        }
        "name_tags" => {
            app.settings.name_tags = on;
            Some(("name_tags", bit))
        }
        "voice_enabled" => {
            app.settings.voice_enabled = on;
            Some(("voice_enabled", bit))
        }
        "voice_all_off" => {
            app.settings.voice_all_off = on;
            Some(("voice_all_off", bit))
        }
        "voice_talker_list" => {
            app.settings.voice_talker_list = on;
            Some(("voice_talker_list", bit))
        }
        _ => environment::toggle_set_more(app, id, on, bit),
    }
}

/// Change the setting `verb` (a switch or a slider) as `mv` says; false when it is neither.
pub(crate) fn option_do(app: &mut App, verb: &str, arg: &str, mv: Move) -> bool {
    // (the weather is the METAR report's while the sync is on)
    if app.metar_locked()
        && matches!(
            verb,
            "visibility"
                | "rain_amt"
                | "wet"
                | "humidity"
                | "temp"
                | "wind_speed"
                | "wind_dir"
                | "snow_cover"
                | "snow_road"
        )
    {
        app.service_msg = Some((
            "The weather cannot be changed while the METAR sync is on".into(),
            3.0,
        ));
        return true;
    }
    if let Some(cur) = toggle_now(app, verb) {
        let on = match mv {
            Move::Next => !cur,
            Move::Inc => true,
            Move::Dec => false,
            Move::To(f) => f >= 0.5,
        };
        if on != cur {
            if is_graphics_setting(verb) {
                begin_graphics_change(app);
            }
            if let Some((k, v)) = toggle_set(app, verb, on) {
                remember_setting(k, &v);
            }
            if verb != "metar_sun_sync" {
                sync_live(app);
            }
            app.menus.list_dirty = true;
        }
        return true;
    }
    if let Some(steps) = steps_of(verb) {
        if let Some(now) = option_now(app, verb, arg) {
            let to = step_move(&steps, now, mv);
            // (a slider dragged sends the same value many times over)
            if (to - now).abs() > 1e-6 {
                if is_graphics_setting(verb) {
                    begin_graphics_change(app);
                }
                if let Some((k, v)) = option_set(app, verb, arg, to) {
                    remember_setting(k, &v);
                }
                sync_live(app);
                app.menus.list_dirty = true;
            }
        }
        return true;
    }
    false
}
