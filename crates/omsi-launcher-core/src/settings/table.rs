//! One line per setting of `settings.cfg`, in the file's order: its key, its default on a
//! computer (a phone's own are in `phone_defaults`), and how its value is read and written. To
//! add a setting, add its line here; the game reads the file itself, in omsi-app's `settings`.

use super::DLSS_SHARPNESS;
use super::kinds::*;
use super::words::*;
use omsi_cfg::lang::language_code;
use omsi_cfg::upscaler_files::{frame_generation_word, quality_word};
use serde_json::{Value, json};

pub(super) fn find(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.key == key)
}

pub(super) static SETTINGS: &[Setting] = &[
    whole("msaa", 2, i64::MIN, i64::MAX, |x| x.parse().unwrap_or(0)),
    whole("anisotropy", 8, i64::MIN, i64::MAX, |x| {
        x.parse().unwrap_or(8).clamp(1, 16)
    }),
    switch("ssao", true),
    switch("shadows", true),
    whole("shadow_size", 2048, i64::MIN, i64::MAX, |x| {
        x.parse().unwrap_or(0)
    }),
    switch("navigator", true),
    level("ui_opacity", 0.85, f64::MIN, f64::MAX),
    text("navigator_corner", "bottom-left"),
    text("boarding", "auto"),
    switch("detail_textures", true),
    switch("ground_bump", false),
    switch("exact_fare", false),
    own(
        "enhanced",
        || json!(false),
        |x| json!(on(x)),
        |page| onoff(page_graphics(page) == "enhanced"),
    ),
    own(
        "graphics",
        || json!("vanilla_plus"),
        |x| json!(graphics_mode(x)),
        |page| page_graphics(page).into(),
    ),
    switch("fullscreen", false),
    switch("vsync", true),
    level("volume", 0.6, f64::MIN, f64::MAX),
    text("drive_keys", "simple"),
    text("shortcuts", ""),
    // "auto" or a fraction, as a string (the page's select) or a number
    own(
        "render_scale",
        || json!("auto"),
        |x| json!(x),
        |page| match page.get("render_scale") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            Some(Value::Number(x)) => x.to_string(),
            _ => "auto".to_string(),
        },
    ),
    // metres, or "auto" (the game's 1200 m); 2500 at most, whole ones, as the page's select has them
    own(
        "view_distance",
        || json!("auto"),
        |x| match x.parse::<f64>() {
            Ok(m) if m > 0.0 => json!((m.min(2500.0).round() as i64).to_string()),
            _ => json!("auto"),
        },
        |page| page_metres(page, "view_distance", |m| m > 0.0),
    ),
    word("language", "ENG", language_code),
    // MB, 0 = automatic (a fraction written by hand is cut, as the game does)
    whole("video_memory", 0, 0, i64::MAX, |x| cut(x).max(0)),
    switch("texture_compression", true),
    switch("chat", true),
    switch("tooltips", true),
    switch("name_tags", true),
    switch("show_fps", false),
    switch("clouds", true),
    own(
        "pax_density",
        || json!(1.0),
        |x| {
            let share = |x: f64| if x > 5.0 { x / 100.0 } else { x };
            json!(x.trim_end_matches('%').parse().map_or(1.0, share))
        },
        |page| page_number(page, "pax_density", 1.0).to_string(),
    ),
    level("vol_ai", 1.0, f64::MIN, f64::MAX),
    level("vol_scenery", 1.0, f64::MIN, f64::MAX),
    level("vol_traction", 1.0, f64::MIN, f64::MAX).unset(),
    level("vol_announce", 1.0, f64::MIN, f64::MAX).unset(),
    level("vol_own_bus", 1.0, f64::MIN, f64::MAX).unset(),
    level("vol_radio", 1.0, f64::MIN, f64::MAX).unset(),
    level("vol_wet_road", 1.0, 0.0, 1.0).unset(),
    level("vol_passengers", 1.0, f64::MIN, f64::MAX).unset(),
    number("vol_directions", 0.0, 0.0, 1.0),
    own(
        "mirror_size",
        || json!(256),
        |x| json!(x.parse().map_or(256, mirror_size)),
        |page| mirror_size(page_whole(page, "mirror_size", 256)).to_string(),
    ),
    word("audio_headphones", "auto", light_mode),
    switch("audio_acoustics", true),
    switch("doppler", true),
    // #2037: five speakers for the [3d] sounds
    switch("audio_surround", false),
    switch("driver", true),
    whole("max_fps", 0, 0, i64::MAX, cut),
    level("min_obj_size", 0.013, f64::MIN, f64::MAX),
    // (OMSI's [maxcomplexity]: 3 leaves nothing out)
    whole("object_complexity", 3, 0, 3, percent),
    own(
        "max_obj_dist",
        || json!("auto"),
        |x| match x.parse::<f64>() {
            Ok(m) => json!((m.round() as i64).to_string()),
            _ => json!("auto"),
        },
        |page| page_metres(page, "max_obj_dist", |_| true),
    ),
    word("ui_theme", "dark", ui_theme),
    // OMSI's own options (options.cfg): maintenance ([wear_lifespan]), the AI counts and the
    // share of random traffic, the real clock and calendar, collisions, head movement
    whole("maintenance", 0, 0, 4, percent),
    whole("ai_unsched_factor", 100, 0, 300, percent),
    whole("ai_traffic_00", 100, 0, 300, traffic_percent),
    whole("ai_traffic_06", 100, 0, 300, traffic_percent),
    whole("ai_traffic_09", 100, 0, 300, traffic_percent),
    whole("ai_traffic_15", 100, 0, 300, traffic_percent),
    whole("ai_traffic_18", 100, 0, 300, traffic_percent),
    whole("ai_reaction", 100, 25, 200, percent),
    whole("ai_honk_factor", 100, 25, 400, percent),
    whole("ai_max_scheduled", 0, 0, i64::MAX, percent),
    // (-1: no parked cars at all, #864)
    whole("ai_max_parked", 0, -1, i64::MAX, |x| {
        x.parse().map_or(0, |x: f64| x.max(-1.0) as i64)
    }),
    whole("ai_max_humans", 200, 1, i64::MAX, |x| {
        x.parse().map_or(200, |x: f64| x.max(1.0) as i64)
    }),
    whole("parked_buses_drawn", -1, -1, i64::MAX, |x| {
        x.parse().map_or(-1, |x: f64| x.max(-1.0) as i64)
    }),
    whole("trip_prep_minutes", 2, 0, 30, |v| {
        v.parse::<i64>().unwrap_or(2).clamp(0, 30)
    }),
    switch("use_real_time", false),
    switch("use_real_date", false),
    switch("use_real_year", false),
    switch("extra_bus", false),
    switch("departure_check", false),
    switch("breakdown_help", false),
    switch("collision_vehicles", true),
    switch("collision_objects", true),
    switch("collision_pedestrians", true),
    switch("head_movement", true),
    switch("driverview_smooth", true),
    switch("hands_in_cab", false),
    switch("body_in_cab", false),
    switch("driver_like_omsi", false),
    switch("alt_view", true),
    switch("precision_zoom", false),
    own(
        "nav_dynamic_arrows",
        || json!(false),
        |x| json!(on(x)),
        |page| page_arrows(page, "nav_dynamic_arrows"),
    ),
    own(
        "nav_map_arrows",
        || json!(false),
        |x| json!(on(x)),
        |page| page_arrows(page, "nav_map_arrows"),
    ),
    own(
        "pax_voices",
        || json!("all"),
        |x| json!(x),
        |page| match page_text(page, "pax_voices", "all") {
            x @ ("tickets" | "off") => x.into(),
            _ => "all".into(),
        },
    ),
    switch("nav_ai", true),
    switch("nav_ai_cars", true),
    switch("nav_ai_all", true),
    switch("nav_surface", true),
    switch("nav_3d", true),
    switch("nav_classic_2d", false),
    switch("nav_badge", false),
    switch("nav_widget", true),
    number("nav_size", 1.0, 0.6, 2.0),
    switch("get_up", false),
    own(
        "time_speed",
        || json!("1"),
        |x| {
            let speed = x.trim_start_matches(['x', 'X']).parse::<f64>();
            json!(speed.map_or("1".into(), |x| x.clamp(1.0, 30.0).to_string()))
        },
        |page| {
            let speed = page.get("time_speed").and_then(|x| {
                x.as_f64()
                    .or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))
            });
            speed.unwrap_or(1.0).clamp(1.0, 30.0).to_string()
        },
    ),
    text("ws_host_1", ""),
    text("ws_host_2", ""),
    text("ws_host_3", ""),
    switch("machine_translation", false),
    one_of("shadow_casters", "all", &["omsi"]),
    switch("shadow_blobs", true),
    switch("lamp_shadows", true).unset(),
    loose_number("ctrl_deadzone", 0.0, 0.0, 0.3).unset(),
    // updates from the GitHub releases: looked for when the launcher starts (and during a
    // session, said over the navigator), installed after asking (or at once)
    switch("update_check", true),
    switch("update_auto", false),
    switch("update_notify", true),
    // whether the game is counted on the website's "playing now"
    switch("presence", true),
    switch("hardware_id", true),
    // "ask" until the player answered the launcher's question
    one_of("crash_reports", "ask", &["on", "off"]),
    own(
        "reflections",
        || json!(1.0),
        |x| json!(finite(x).unwrap_or(f64::from(on(x))).clamp(0.0, 1.0)),
        |page| {
            let switched = f64::from(page_on(page, "reflections", true));
            let share = page_number(page, "reflections", switched);
            share.clamp(0.0, 1.0).to_string()
        },
    ),
    loose_number("mouse_sens", 1.0, 0.1, 3.0),
    number("mouse_pedal_strength", 1.0, 0.25, 4.0).unset(),
    own(
        "graphics_api",
        || json!("auto"),
        |x| json!(graphics_api(&x.to_ascii_lowercase())),
        |page| graphics_api(page_text(page, "graphics_api", "auto")).into(),
    ),
    own(
        "ctrl_off",
        || json!(""),
        |x| json!(x),
        |page| one_line(page_text(page, "ctrl_off", "")),
    ),
    switch("steering_linear", false),
    switch("old_steering", false),
    switch("red_steer_spd", false),
    switch("ff_invert", false),
    loose_number("wheel_range", 900.0, 90.0, 2880.0),
    own(
        "wheel_lock",
        || json!(0.0),
        |x| {
            let lock = |x: f64| x.min(2880.0) * f64::from(x >= 45.0 || x == 1.0);
            json!(x.parse().map_or(0.0, lock))
        },
        |page| {
            let lock = page_number(page, "wheel_lock", 0.0);
            lock.clamp(0.0, 2880.0).to_string()
        },
    ),
    // the cab's steering wheel model, degrees lock to lock; 0 = the bus's own animation
    own(
        "cab_wheel_rotation",
        || json!(0),
        |x| {
            let turn = finite(x).filter(|x| *x >= 90.0);
            json!(turn.map_or(0, |x| (x.round() as i64).clamp(180, 2700)))
        },
        |page| match page_whole(page, "cab_wheel_rotation", 0) {
            x if x < 90 => "0".into(),
            x => x.clamp(180, 2700).to_string(),
        },
    ),
    own(
        "fov",
        || json!(0.0),
        |x| json!(x.parse().map_or(0.0, field_of_view)),
        |page| page_number(page, "fov", 0.0).clamp(0.0, 120.0).to_string(),
    ),
    switch("camera_collision", true),
    loose_number("pedal_throttle", 1.0, 0.25, 4.0),
    loose_number("pedal_brake", 1.0, 0.25, 4.0),
    loose_number("seat_x", 0.0, -1.5, 1.5),
    loose_number("seat_y", 0.0, -1.5, 1.5),
    loose_number("seat_z", 0.0, -1.5, 1.5),
    number("seat_pitch_deg", 0.0, -45.0, 45.0),
    switch("steer_look", false),
    switch("head_tracking", false),
    number("head_tracking_yaw_sens", 100.0, 0.0, 100.0),
    number("head_tracking_pitch_sens", 100.0, 0.0, 100.0),
    number("head_tracking_roll_sens", 100.0, 0.0, 100.0),
    number("head_tracking_x_sens", 100.0, 0.0, 100.0),
    number("head_tracking_y_sens", 100.0, 0.0, 100.0),
    number("head_tracking_z_sens", 100.0, 0.0, 100.0),
    switch("head_tracking_invert_yaw", false),
    switch("head_tracking_invert_pitch", false),
    switch("head_tracking_invert_roll", false),
    switch("head_tracking_invert_x", false),
    switch("head_tracking_invert_y", false),
    switch("head_tracking_invert_z", false),
    switch("ff_enabled", true),
    switch("brake_hold", true),
    switch("auto_clutch", true),
    switch("momentary_gears", false),
    switch("auto_shift", false),
    whole("led_glow", 6, 0, 15, |x| {
        x.parse().unwrap_or(6).clamp(0, 15)
    }),
    // how much of the mip chain an LED panel is held at (a file from before it was a number
    // says 1 or 0)
    number("led_mips", 1.3, 0.0, 4.0),
    number("night_brightness", 0.0, 0.0, 3.0),
    number("nightmap_glow", 0.0, 0.0, 4.0),
    number("brightness", 1.0, 0.0, 2.0).unset(),
    number("colour_grade", 1.0, 0.0, 1.0),
    number("colour_saturation", 1.0, 0.0, 2.0),
    number("colour_contrast", 1.0, 0.5, 1.5),
    own(
        "tone_mapping",
        || json!(0.0),
        |x| json!(finite(x).unwrap_or(0.0).clamp(0.0, 3.0).round()),
        |page| {
            page_number(page, "tone_mapping", 0.0)
                .clamp(0.0, 3.0)
                .round()
                .to_string()
        },
    ),
    switch("driving_motion_blur", false),
    number("driving_motion_blur_intensity", 0.5, 0.0, 1.0),
    number("ui_scale", 1.0, 0.5, 2.0),
    switch("ui_scale_window", true),
    number("chat_size", 1.0, 0.5, 3.0),
    switch("notes", true),
    switch("notes_driving", true),
    switch("notes_script", true),
    switch("notes_trip", true),
    switch("notes_tickets", true),
    switch("notes_tickets_right", false),
    switch("notes_change", true),
    switch("notes_weather", true),
    switch("notes_view", true),
    switch("notes_controls", true),
    switch("notes_passengers", true),
    switch("notes_accidents", true),
    switch("notes_online", true),
    switch("notes_alerts", true),
    switch("notes_howto", true),
    switch("notes_other", true),
    switch("notes_plugins", true),
    switch("notes_server", true),
    switch("mouse_steering", false),
    switch("mouse_right_off", false),
    switch("mouse_keep_cursor", false),
    switch("mouse_smooth", true),
    switch("mouse_hold", true),
    switch("blinker_cancel", true),
    loose_number("ff_road_vib", 1.0, 0.0, 4.0),
    loose_number("ff_impact_vib", 1.0, 0.0, 4.0),
    loose_number("ff_engine_vib", 1.0, 0.0, 4.0),
    loose_number("ff_fade", 0.28, 0.0, 1.5),
    switch("vr", false),
    own(
        "vr_scale",
        || json!(0.65),
        |x| json!(finite(x).unwrap_or(0.65).clamp(0.5, 1.0)),
        |page| page_vr(page, "vr_scale", 0.65, 0.5, 1.0),
    ),
    own(
        "vr_head_smoothing_ms",
        || json!(0),
        |x| json!(finite(x).map_or(0, |x| x.clamp(0.0, 30.0) as i64)),
        |page| page_vr(page, "vr_head_smoothing_ms", 0.0, 0.0, 30.0),
    ),
    own(
        "vr_mirror_rate",
        || json!(16),
        |x| json!(finite(x).map_or(16, |x| x.clamp(-1.0, 360.0) as i64)),
        |page| page_vr(page, "vr_mirror_rate", 16.0, -1.0, 360.0),
    ),
    switch("vr_desktop_mirror", true),
    switch("discord_status", true),
    switch("discord_map", true),
    switch("discord_bus", true),
    switch("discord_line", true),
    switch("discord_stop", true),
    switch("discord_players", true),
    switch("discord_buttons", true),
    switch("remote_cockpit", false),
    own(
        "remote_cockpit_port",
        || json!(8642),
        |x| json!(x.parse::<u16>().ok().filter(|p| *p > 0).unwrap_or(8642)),
        |page| {
            let port = page.get("remote_cockpit_port").and_then(|x| {
                x.as_u64()
                    .or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))
            });
            let port = port.filter(|p| (1..=65535).contains(p));
            port.unwrap_or(8642).to_string()
        },
    ),
    switch("stream_overlay", false),
    whole("stream_overlay_port", 8643, 1, 65535, |x| {
        x.parse().unwrap_or(8643)
    }),
    switch("stream_overlay_offered", false),
    switch("streamer_mode", false),
    // the launcher gives the graphics card up while a game runs (off: it stays drawn)
    switch("launcher_rest", true),
    // iPhone, iPad, Mac: the cross-platform launcher (this one, drawn by the game) instead of
    // the system's own (SwiftUI); elsewhere there is only this one
    switch("cross_platform_launcher", false),
    switch("right_stick_look", true),
    // the axes with a dead zone of their own (#1344): read by the game with the same parser
    own(
        "ctrl_deadzone_axes",
        || json!(""),
        |x| json!(one_line(x).trim()),
        |page| {
            one_line(page_text(page, "ctrl_deadzone_axes", ""))
                .trim()
                .into()
        },
    ),
    switch("pad_steer_linear", false),
    switch("ctrl_background", false),
    number("pad_steer_speed", 2.0, 0.8, 5.0),
    number("pad_deadzone", 0.08, 0.0, 0.4),
    switch("pad_buttons", true),
    one_of("pad_type", "auto", &["xbox", "ps4", "ps5"]),
    one_of("touch_door_mode", "standard", &["direct"]),
    one_of("update_channel", "stable", &["beta"]),
    switch("arrows_switch_cams", false),
    switch("arrow_look_stays", true),
    switch("disable_plugins", true),
    // voice chat in multiplayer: off until switched on (the microphone is then used with a
    // talk key held, or open); the game clamps again when it reads them
    switch("voice_enabled", false),
    own(
        "voice_mode",
        || json!("ptt"),
        |x| {
            json!(if x.eq_ignore_ascii_case("open") {
                "open"
            } else {
                "ptt"
            })
        },
        |page| match one_line(page_text(page, "voice_mode", "ptt")).trim() {
            "open" => "open".into(),
            _ => "ptt".into(),
        },
    ),
    number("voice_mic_gain", 1.0, 0.0, 4.0),
    whole("voice_threshold_db", -45, -80, -10, |x| {
        finite(x).map_or(-45, |x| x.clamp(-80.0, -10.0).round() as i64)
    }),
    own(
        "voice_input_device",
        || json!(""),
        |x| json!(x),
        |page| {
            one_line(page_text(page, "voice_input_device", ""))
                .trim()
                .into()
        },
    ),
    number("voice_volume", 1.0, 0.0, 2.0),
    number("voice_volume_nearby", 1.0, 0.0, 2.0),
    number("voice_volume_radio", 1.0, 0.0, 2.0),
    whole("voice_range", 75, 5, 1000, |x| {
        finite(x).map_or(75, |x| x.clamp(5.0, 1000.0).round() as i64)
    }),
    switch("voice_talker_list", true),
    switch("voice_all_off", false),
    switch("player_collisions", false),
    // (the version of the terms of sharing mods the player agreed to; 0: none, see
    // `omsi_lan::mods::upload::TERMS`)
    whole("mod_sharing", 0, 0, 1000, |x| x.parse().unwrap_or(0)),
    own(
        "pause_quick_actions",
        || json!("default"),
        |x| json!(x),
        |page| page_text(page, "pause_quick_actions", "default").replace(['\r', '\n'], ""),
    ),
    // the interface theme's id: "openomsi" is openOMSI's own look
    own(
        "ui_theme_pack",
        || json!("openomsi"),
        |x| json!(x),
        |page| match page_text(page, "ui_theme_pack", "") {
            x if x.trim().is_empty() => "openomsi".into(),
            x => x.replace(['\r', '\n'], ""),
        },
    ),
    switch("mouse_pedals", true),
    loose_number("key_pedal_speed", 1.0, 0.25, 2.0),
    loose_number("touch_pedal_length", 1.0, 0.8, 1.6),
    loose_number("touch_pedal_deadzone", 0.15, 0.0, 0.4),
    switch("touch_on_foot_hud", false),
    one_of("touch_camera_mode", "both", &["drag", "arrows"]),
    switch("touch_camera_return", true),
    switch("touch_steer_calm", true),
    switch("touch_hide_with_pad", true),
    switch("touch_classic_wheel", false),
    switch("touch_classic_pedals", false),
    text("touch_layout", ""),
    // the window's size in pixels, "auto" to fit the screen (#904)
    own(
        "resolution",
        || json!("auto"),
        |x| json!(resolution_text(x)),
        |page| resolution_text(page_text(page, "resolution", "auto")),
    ),
    // macOS: the picture's own size in fullscreen, scaled up to the display
    own(
        "fullscreen_resolution",
        || json!("auto"),
        |x| json!(resolution_text(x)),
        |page| resolution_text(page_text(page, "fullscreen_resolution", "auto")),
    ),
    own(
        "gpu_texture_compression",
        || json!(true),
        |x| {
            let off = ["0", "off", "no", "false", "disabled"];
            json!(!off.contains(&x.to_ascii_lowercase().as_str()))
        },
        |page| onoff(page_on(page, "gpu_texture_compression", true)),
    ),
    switch("ssao_cheap", false),
    whole("min_fps", 30, 0, 240, |x| cut(x).clamp(0, 240)),
    word("cloud_quality", "high", cloud_quality),
    word("street_light", "off", street_light),
    word("light_mode", "auto", light_mode),
    switch("light_auto_found", false),
    // experimental: the traced global illumination, with the ray tracing
    switch("rt_gi", false),
    own(
        "ray_tracing",
        || json!(false),
        |x| json!(on(x)),
        |page| {
            let mode = graphics_mode(page_text(page, "graphics", "vanilla_plus"));
            onoff(page_on(page, "ray_tracing", false) || mode == "enhanced_plus")
        },
    ),
    word("light_shadows", "off", light_shadows),
    switch("cloud_shadows", false),
    switch("light_glow", false),
    switch("volumetric_fog", true),
    word("rain_quality", "high", rain_quality),
    switch("tyre_dust", false),
    switch("cold_breath", true),
    switch("fallen_leaves", true),
    switch("pigeons", true),
    switch("street_pets", true),
    switch("bird_flocks", true),
    switch("auto_lighten", true),
    word("vehicle_smoke", "all", vehicle_smoke),
    word("fireworks", "auto", fireworks),
    word("puddles", "high", puddles),
    word("shadow_distance", "normal", shadow_distance),
    number("road_glare", 1.0, 0.0, 2.0),
    number("traffic_headlights", 1.0, 0.0, 2.0),
    word("mirror_refresh", "full", mirror_refresh),
    word("mirror_quality", "standard", mirror_quality),
    number("zoom_hold_amount", 0.5, 0.15, 1.0),
    switch("zoom_hold_latch", false),
    switch("flashlight_cursor", false),
    // #1247: the game draws the cursor itself, so the system's is never moved
    switch("software_cursor", false),
    // #3154: OMSI 2's own rounding of a stop's passenger numbers until the player asks
    switch("pax_stop_numbers_exact", false),
    switch("others_detail", false),
    number("look_sens", 1.0, 0.1, 2.0),
    number("look_smoothing_ms", 0.0, 0.0, 200.0),
    number("steer_look_angle", 30.0, 0.0, 60.0),
    number("steer_look_response", 0.25, 0.05, 1.0),
    number("head_idle", 0.0, 0.0, 1.0),
    number("head_idle_pace", 1.0, 0.5, 2.0),
    // the game's menu sets it: the cab wheel shaken for the eye, #3555
    number("cab_wheel_shake", 0.0, 0.0, 2.0),
    switch("time_sync", false),
    switch("metar_sync", false),
    switch("metar_sun_sync", false),
    own(
        "metar_station",
        || json!(""),
        |x| json!(airport(x)),
        |page| airport(page_text(page, "metar_station", "")),
    ),
    number("pad_steer_smooth", 120.0, 0.0, 300.0),
    switch("triple_hud_center", true),
    switch("hud_safe_area", false),
    own(
        "triple_fov_deg",
        || json!(0.0),
        |x| json!(finite(x).map_or(0.0, field_of_view)),
        |page| field_of_view(page_number(page, "triple_fov_deg", 0.0)).to_string(),
    ),
    switch("triple_screen", false),
    word("triple_layout", "three", triple_layout),
    switch("triple_span", true),
    number("triple_width_mm", 600.0, 200.0, 2000.0).whole_default(),
    number("triple_distance_mm", 650.0, 200.0, 3000.0).whole_default(),
    number("triple_bezel_mm", 0.0, 0.0, 100.0).whole_default(),
    // the game's information bar along the top, as the last session left it (#1164)
    switch("info_bar", false),
    one_of("info_bar_detail", "detailed", &["simple"]),
    one_of("hud_style", "glass", &["classic"]),
    switch("hud_delay_box", false),
    own(
        "perf_overlay",
        || json!("off"),
        |x| json!(perf_overlay_mode(x)),
        |page| {
            let shown = page
                .get("perf_overlay")
                .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string));
            perf_overlay_mode(&shown.unwrap_or_default()).into()
        },
    ),
    number("info_size", 1.0, 0.6, 2.0),
    number("timetable_size", 1.0, 0.6, 2.0),
    number("perf_size", 1.0, 0.6, 2.0),
    text("info_at", ""),
    text("timetable_at", ""),
    text("perf_at", ""),
    // the trees' foliage bends and sways in the weather's wind
    switch("windy_trees", true),
    switch("moving_tree_shadows", false),
    switch("stars_twinkle", true),
    switch("rain_lights", true).unset(),
    switch("window_frost", false).unset(),
    switch("window_mist", true),
    switch("windshield_imperfections", false),
    switch("detailed_trees", true),
    // Vanilla and Vanilla+: the sun's glow (OMSI 2's *Sun glow*, on in its stock options.cfg)
    switch("sun_glow", true),
    // Vanilla+: the sky, the clouds and the sunlight of Enhanced (#1343)
    switch("enhanced_sky", false),
    // opt-in; off preserves the weather's classic snow on roads
    switch("road_snow", false),
    // Enhanced: road dirt where it lands, in place of the buses' own (#1386)
    switch("procedural_dirt", true),
    switch("realistic_damage", true),
    switch("damage_lamps", true),
    switch("damage_steering", true),
    switch("damage_engine", true),
    // switched in the game's Display menu, as the benchmark recording
    switch(
        "sim_thread",
        !cfg!(any(target_os = "android", target_os = "ios")),
    ),
    switch("bench_log", false),
    switch("rear_door_boarding", false),
    switch("lan_player_teleport", false),
    switch("pax_stand_near_stop", false),
    switch("texture_vram_saver", false).unset(),
    switch("force_minimum_loading", false),
    whole("start_tiles", 0, 0, 225, |x| cut(x).clamp(0, 225)),
    switch("mirror_hud_every_frame", false),
    switch("mirror_hud_blinkers", false),
    one_of("parking_aid", "off", &["sensors", "camera", "both"]),
    switch("mirror_shadows", false),
    switch("mirror_particles", false),
    whole("mirror_hud", 0, 0, 7, |x| {
        x.parse::<u8>().map_or(0, |x| x.min(7).into())
    }),
    // OMSI's [sound_maxcount] (options.cfg; 200 in the one it comes with)
    whole("sound_maxcount", 200, i64::MIN, i64::MAX, |x| {
        x.parse().unwrap_or(200)
    }),
    whole("standing_chance", 5, 0, 100, percent),
    switch("ambient", true),
    level("vol_ambient", 0.8, 0.0, 1.0),
    // the MileZero radio card, its stream at 80 % when it plays
    switch("milezero", false),
    number("milezero_volume", 0.8, 0.0, 1.0),
    level("radio_speaker", 0.0, 0.0, 1.0).unset(),
    level("radio_hiss", 0.0, 0.0, 1.0).unset(),
    level("radio_dropouts", 0.0, 0.0, 1.0).unset(),
    // an early timetable bus waits only at the stops the timetable times (off: at every stop,
    // as in OMSI; #1773)
    switch("ai_wait_timed_stops_only", false),
    // nor at those, only at its layover and its last stop (#4557)
    switch("ai_never_wait_early", false),
    // the drivers' own patience in a queue for a full stop (#4680)
    switch("ai_queue_styles", false),
    // cars overtake a slow bus on the move (#1575)
    switch("ai_overtake_buses", false),
    // the drivers of timetable buses wave first (#1074)
    switch("ai_greet", false),
    switch("ai_greet_flash", false),
    switch("ai_cyclists", true),
    // each session its own busy or quiet day, and what rain and snow change
    switch("ai_varied_days", false),
    // the AI drives on through a parked car standing in its lane, as Omsi.exe's does, for maps
    // with cars left in the lane where there is no way round (off: it stops behind it and
    // goes round it)
    switch("ai_drive_through_parked", false),
    // the game's menus switch these: saved through this page's writer, unknown they were dropped
    switch("trip_summary", true),
    switch("live_timetable_prediction", false),
    number("live_prediction_max_speed_kmh", 80.0, 40.0, 160.0),
    switch("full_tank", true),
    switch("ibis_auto_stop", false),
    switch("pax_bad_driving", true),
    switch("pax_need_sign", false),
    switch("pax_make_way", false),
    switch("pax_sway", false),
    switch("pax_events", false),
    switch("pax_lost_property", false),
    switch("pax_loud", false),
    switch("pax_school", false),
    switch("pax_questions", false),
    switch("pax_dynamic_demand", false),
    switch("pax_ask_early", false),
    switch("cash_till", false),
    switch("pax_ride_back", false),
    number("pax_late_tolerance_min", 5.0, 0.0, 120.0),
    number("pax_stamp_reject_percent", 0.0, 0.0, 10.0),
    // cars stopping with their hazards on (#2372)
    number("ai_double_parking", 0.0, 0.0, 100.0),
    number("ai_recklessness", 0.0, 0.0, 100.0),
    switch("speed_cameras", false),
    number("speed_camera_chance", 5.0, 0.0, 100.0),
    number("speed_camera_tolerance", -1.0, -1.0, 50.0),
    one_of("ai_incidents", "off", &["low", "medium", "high"]),
    word("pax_free_drive", "auto", free_drive),
    switch("pax_board_when_stopped", false),
    switch("pax_board_at_standstill", false),
    switch("passenger_connections", false),
    number("passenger_transfer_percent", 20.0, 0.0, 100.0),
    switch("passenger_hailing", false),
    switch("passenger_hailing_requests", false),
    switch("passenger_full_bus_reaction", false),
    // #4014: the riders' weight on the bus's physics
    switch("passenger_mass", true),
    number("passenger_weight_kg", 75.0, 20.0, 200.0),
    switch("passenger_weight_fixed", false),
    number("passenger_weight_spread", 0.0, 0.0, 50.0),
    switch("pax_short_rides_stand", false),
    switch("pax_belongings", true),
    // the arrival half of the stops of a depot file that keeps two recordings per stop
    switch("auto_announce", false),
    // a fare paid without a ticket (#2742); off, as OMSI has always sold tickets
    switch("pax_no_ticket", false),
    switch("pax_conductor", false),
    // which doors the passengers get in through (#3124): as the vehicle says
    word("pax_entry_doors", "as_bus", entry_doors),
    // what the fares are paid with (#3466): as the ticket pack says
    word("pax_payment", "pack", payment),
    word("autosave", "5", autosave),
    switch("announce_arrival", true),
    switch("announce_departure", true),
    switch("announce_approach", false),
    switch("announce_universal", false),
    loose_number("announce_approach_m", 120.0, 0.0, 1000.0).whole_default(),
    number("triple_left_angle_deg", 45.0, 0.0, 90.0).whole_default(),
    number("triple_right_angle_deg", 45.0, 0.0, 90.0).whole_default(),
    number("triple_eye_height_mm", 0.0, -500.0, 500.0).whole_default(),
    one_of("photo_mode", "simple", &["advanced"]),
    // human posing; the original OMSI behavior remains the default
    one_of("passenger_animation", "original", &["enhanced"]),
    // the people as drawn: the content's own, or the Rocketbox avatars (this computer only)
    one_of("character_models", "original", &["improved", "mixed"]),
    // the player's own figure, one of those avatars ("": the map's driver)
    own(
        "driver_character",
        || json!(""),
        |x| json!(character(x)),
        |page| character(page_text(page, "driver_character", "")),
    ),
    one_of("time_format", "24h", &["12h"]),
    word("units", "metric", units),
    one_of("colour_vision", "off", &["red_green", "blue_yellow"]),
    // a Tobii eye tracker read natively, beside opentrack (the game's menu switches these)
    word("head_tracking_source", "auto", head_tracking_source),
    own(
        "head_tracking_port",
        || json!("4242"),
        |x| {
            json!(
                x.parse::<u16>()
                    .ok()
                    .filter(|p| *p > 0)
                    .unwrap_or(4242)
                    .to_string()
            )
        },
        |page| {
            let port = page.get("head_tracking_port").and_then(|x| {
                x.as_u64()
                    .or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))
            });
            let port = port.filter(|p| (1..=65535).contains(p));
            port.unwrap_or(4242).to_string()
        },
    ),
    switch("tobii_edges", false),
    own(
        "head_tracking_smoothing",
        || json!(0.5),
        |x| {
            json!(head_tracking_value(
                "head_tracking_smoothing",
                x.parse().ok()
            ))
        },
        |page| {
            let value = page.get("head_tracking_smoothing").and_then(Value::as_f64);
            head_tracking_value("head_tracking_smoothing", value).to_string()
        },
    ),
    own(
        "head_tracking_dead_zone",
        || json!(0.1),
        |x| {
            json!(head_tracking_value(
                "head_tracking_dead_zone",
                x.parse().ok()
            ))
        },
        |page| {
            let value = page.get("head_tracking_dead_zone").and_then(Value::as_f64);
            head_tracking_value("head_tracking_dead_zone", value).to_string()
        },
    ),
    word("upscaler", "default", upscaler_word),
    word("upscale_quality", "quality", quality_word),
    word("frame_generation", "off", frame_generation_word),
    one_of(
        "fsr_quality",
        "quality",
        &["ultra", "balanced", "performance", "custom", "auto"],
    ),
    number("fsr_sharpness", 0.8, 0.0, 1.0),
    number("dlss_sharpness", DLSS_SHARPNESS, 0.0, 1.0),
];

/// The whole part of a number, 0 when it is none.
fn cut(x: &str) -> i64 {
    x.parse().map_or(0, |x: f64| x as i64)
}

fn percent(x: &str) -> i64 {
    cut(x.trim_end_matches('%')).max(0)
}

fn traffic_percent(x: &str) -> i64 {
    let share = finite(x.trim_end_matches('%')).unwrap_or(100.0);
    share.clamp(0.0, 300.0).round() as i64
}

fn mirror_size(x: i64) -> i64 {
    if x == 0 { 0 } else { x.clamp(64, 2048) }
}

fn field_of_view(x: f64) -> f64 {
    if x < 20.0 { 0.0 } else { x.min(120.0) }
}

fn airport(x: &str) -> String {
    let letters = x.chars().filter(|c| c.is_ascii_alphabetic());
    letters.take(4).collect::<String>().to_ascii_uppercase()
}

fn one_line(x: &str) -> String {
    x.replace(['\n', '\r'], " ")
}

fn page_vr(page: &Value, key: &str, default: f64, min: f64, max: f64) -> String {
    let number = |x: &Value| {
        x.as_f64()
            .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
    };
    let x = page.get(key).and_then(number).filter(|x| x.is_finite());
    x.unwrap_or(default).clamp(min, max).to_string()
}

fn page_metres(page: &Value, key: &str, valid: fn(f64) -> bool) -> String {
    match page.get(key) {
        Some(Value::String(s)) if s.trim().parse().is_ok_and(valid) => s.trim().to_string(),
        Some(Value::Number(x)) if x.as_f64().is_some_and(valid) => x.to_string(),
        _ => "auto".to_string(),
    }
}

/// The mode as the file names it: Enhanced+ of before is Enhanced with `ray_tracing=1`.
fn page_graphics(page: &Value) -> &'static str {
    match graphics_mode(page_text(page, "graphics", "vanilla_plus")) {
        "enhanced_plus" => "enhanced",
        mode => mode,
    }
}

/// Dynamic and map-placed arrows, each falling back to the former shared setting.
fn page_arrows(page: &Value, key: &str) -> String {
    onoff(page_on(page, key, page_on(page, "nav_arrows", false)))
}
