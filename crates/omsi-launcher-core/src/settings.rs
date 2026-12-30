//! The settings (the game's ~/.openomsi/settings.cfg) as the launcher's page has them: each
//! setting is a line of `table.rs`; here are the rules between them, old files and the presets.

mod kinds;
mod omsi_options;
mod table;
mod words;

pub use omsi_options::{OmsiOptions, omsi_options, option_presets};
pub use words::{
    autosave, graphics_mode, head_tracking_source, head_tracking_value, light_mode,
    perf_overlay_mode, post_aa_word, puddles, resolution_text, shadow_distance, triple_layout,
    upscaler_word, vehicle_smoke,
};

use crate::{data_dir, find_game, load_config_raw, root};
use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::Path;
use table::SETTINGS;

/// DLSS's sharpening after it as the game has it by default (`omsi_render::DLSS_SHARPEN`,
/// which this crate does not depend on).
pub const DLSS_SHARPNESS: f64 = 0.25;

pub fn get_settings() -> Result<Value> {
    let text = settings_file(&data_dir().join("settings.cfg"))?;
    let mut v = settings_from_text(text.as_deref());
    // (what the page may offer beside the upscalers that are always there; not a setting)
    let game_dir =
        find_game(&load_config_raw().game).and_then(|g| g.parent().map(Path::to_path_buf));
    v["temporal_upscalers"] = json!(
        game_dir.map_or_else(omsi_cfg::upscaler_files::of_the_system, |d| {
            omsi_cfg::upscaler_files::available(&d)
        })
    );
    v["frame_generators"] = json!(omsi_cfg::upscaler_files::frame_generation_choices());
    // (the wgpu game's frame generation, from its DLLs beside the game; a Mac's needs no file)
    let game_dir =
        find_game(&load_config_raw().game).and_then(|g| g.parent().map(Path::to_path_buf));
    v["frame_generation_choices"] = json!(omsi_cfg::upscaler_files::wgpu_frame_generation_choices(
        game_dir.as_deref().unwrap_or(Path::new(""))
    ));
    // no settings of our own yet: start from what the player set in OMSI 2
    if text.is_none() {
        if let Some(o) = root().ok().and_then(|r| omsi_options(&r)) {
            if let (Some(dst), Some(src)) = (v.as_object_mut(), o.settings.as_object()) {
                for (k, x) in src {
                    dst.insert(k.clone(), x.clone());
                }
            }
            v["imported_from_omsi"] = json!(true);
        }
    }
    Ok(v)
}

/// The settings file's text, None when there is none. One that cannot be read just now is an
/// error: taken for none, the next save put the defaults in its place.
fn settings_file(p: &Path) -> Result<Option<String>> {
    match std::fs::read(p) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", p.display())),
    }
}

pub fn save_settings(v: &Value) -> Result<()> {
    let p = data_dir().join("settings.cfg");
    let old = settings_file(&p)?;
    let text = consent_counted(settings_to_text(v, old.as_deref()), old.as_deref());
    omsi_cfg::write_whole(&p, text.as_bytes())?;
    Ok(())
}

const CONSENT_EPOCH: &str = "crash_reports_epoch";

/// A "No" to crash reports that is taken back begins a new epoch, in the same write as the new
/// answer: the games of the epochs before stay refused, whatever the clock says.
fn consent_counted(text: String, old: Option<&str>) -> String {
    let refused = |text| settings_from_text(text)["crash_reports"] == "off";
    if !refused(old) || refused(Some(&text)) {
        return text;
    }
    let epoch = crash_reports_epoch(&text).saturating_add(1);
    let kept = text.lines().filter(|l| !l.starts_with(CONSENT_EPOCH));
    let mut counted: String = kept.flat_map(|l| [l, "\n"]).collect();
    let _ = writeln!(counted, "{CONSENT_EPOCH}={epoch}");
    counted
}

/// How often a "No" to crash reports was taken back; `u64::MAX`, for which nothing is ever sent,
/// when it cannot be read.
pub fn crash_reports_epoch(text: &str) -> u64 {
    let epoch = text.lines().rev().find_map(|l| {
        let (key, epoch) = l.split_once('=')?;
        (key.trim() == CONSENT_EPOCH).then_some(epoch)
    });
    epoch.map_or(0, |e| e.trim().parse().unwrap_or(u64::MAX))
}

/// Other spellings the game reads for a key the launcher writes: they are read here too and
/// dropped when the file is written again (the game takes the last line of them, so a kept
/// `lang=` would undo the page's `language=`).
// (`navigator_opacity`: the opacity was the navigator's before it was the whole interface's)
const SETTING_ALIASES: &[(&str, &str)] = &[
    ("af", "anisotropy"),
    ("ambient_occlusion", "ssao"),
    ("fractal", "detail_textures"),
    ("lang", "language"),
    ("texmemlimit", "texture_memory"),
    ("navigator_opacity", "ui_opacity"),
    ("gear_buttons_hold", "momentary_gears"),
    ("performance_minobjsize", "min_obj_size"),
    ("performance_maxobjdist", "max_obj_dist"),
    ("maxfps", "max_fps"),
    ("renderer", "graphics"),
    ("mouseover", "tooltips"),
    ("nametags", "name_tags"),
    ("fps", "show_fps"),
    ("rt", "ray_tracing"),
    ("aipassfactor", "pax_density"),
    ("sound_doppler", "doppler"),
    ("performance_realreflexions", "mirror_refresh"),
    ("wear_lifespan", "maintenance"),
    ("aiunschedfactor", "ai_unsched_factor"),
    ("aimaxcountscheduled", "ai_max_scheduled"),
    ("aimaxhumans", "ai_max_humans"),
    ("aimaxcountparked", "ai_max_parked"),
    ("driverview_moving", "head_movement"),
    ("real_time_sync", "time_sync"),
    ("envmap", "reflections"),
    ("window_size", "resolution"),
    ("automatic_clutch", "auto_clutch"),
];

/// Keys of before that are dropped when the file is written again: `texture_memory=` (and
/// OMSI's `texmemlimit=`, its alias) was the textures' budget, which `video_memory=` - all
/// the game holds on the card - replaced; kept, a 401 or a 1000 meant for the textures would
/// be taken for something else by whoever reads it next.
const RETIRED_SETTINGS: &[&str] = &["texture_memory", "nav_light", "mx_graphics"];

fn setting_key(k: &str) -> String {
    let k = k.trim().to_ascii_lowercase();
    SETTING_ALIASES
        .iter()
        .find(|(alias, _)| *alias == k)
        .map(|(_, key)| key.to_string())
        .unwrap_or(k)
}

/// The graphics mode a settings page's `v` draws with, ray tracing counted as a mode of its own:
/// `vanilla`, `vanilla_plus`, `enhanced`, or `enhanced_plus` for Enhanced with Real-Time Ray
/// Tracing on (what the code that tunes for the traced picture asks).
pub fn effective_mode(v: &Value) -> &'static str {
    let g = graphics_mode(
        v.get("graphics")
            .and_then(|x| x.as_str())
            .unwrap_or("vanilla_plus"),
    );
    if g == "enhanced"
        && v.get("ray_tracing")
            .and_then(|x| x.as_bool())
            .unwrap_or(false)
    {
        "enhanced_plus"
    } else {
        g
    }
}

/// The Graphics settings' quality presets: Low, Medium, High, Extra, Max and Ultra, shared by the
/// launcher and the game's options. A preset sets the graphics mode as well - Low is Vanilla (as
/// OMSI 2 draws), Medium Vanilla+ (the defaults), High and above Enhanced - and, in Enhanced, how
/// much of its light is switched on: High enables the street lamps' shadows, Extra the clouds' shadow, the
/// glow of lights, the street light and the reflections in full, Max every light's shadows and the
/// mirrors drawn as the picture, Ultra Real-Time Ray Tracing on top of all of it. Each is a step up in cost and the
/// light's own shadows (cached tiles, a handful of passes) are far from the dearest of them. The
/// texture memory is left as it is.
pub fn graphics_presets() -> [(&'static str, Value); 6] {
    // per level: Low, Medium, High, Extra, Max, Ultra
    let graphics = [
        "vanilla",
        "vanilla_plus",
        "enhanced",
        "enhanced",
        "enhanced",
        "enhanced",
    ];
    let msaa = [1, 2, 2, 4, 4, 4];
    let scale = ["0.75", "auto", "auto", "auto", "auto", "auto"];
    let anisotropy = [2, 8, 8, 8, 16, 16];
    let shadow = [512, 2048, 2048, 2048, 4096, 4096];
    let mirror = [128, 256, 256, 512, 512, 512];
    let refresh = ["eco", "full", "full", "full", "full", "full"];
    let view = ["300", "auto", "auto", "auto", "2000", "2000"];
    let obj_size = [0.03, 0.013, 0.013, 0.01, 0.005, 0.005];
    let obj_dist = ["300", "auto", "auto", "auto", "1500", "1500"];
    let rain = ["low", "high", "high", "high", "high", "high"];
    let light_shadows = ["off", "off", "street", "street", "all", "all"];
    let street_light = ["off", "off", "off", "auto", "on", "on"];
    let puddles = ["off", "high", "low", "high", "high", "high"];
    let mirror_quality = [
        "standard", "standard", "standard", "standard", "enhanced", "enhanced",
    ];
    std::array::from_fn(|i| {
        let low = i == 0;
        let preset = json!({
            "graphics": graphics[i], "ray_tracing": i == 5, "msaa": msaa[i], "anisotropy": anisotropy[i],
            "shadow_size": shadow[i], "clouds": true, "rain_quality": rain[i], "windy_trees": !low, "detailed_trees": !low,
            "view_distance": view[i], "min_obj_size": obj_size[i], "max_obj_dist": obj_dist[i], "object_complexity": if low { 1 } else { 3 },
            "mirror_size": mirror[i], "mirror_refresh": refresh[i], "mirror_quality": mirror_quality[i], "render_scale": scale[i],
            "detail_textures": !low, "ssao": !low, "shadows": !low, "reflections": 1.0, "road_glare": 1.0, "traffic_headlights": 1.0,
            "light_shadows": light_shadows[i], "cloud_shadows": i >= 3, "light_glow": i >= 3, "volumetric_fog": true,
            "street_light": street_light[i], "puddles": puddles[i],
        });
        let mut preset = preset;
        // (Low is Vanilla, which draws no ambient occlusion or detail grain: it leaves them as
        // they are. Sun shadows are a separate choice: Low starts them off, the other presets on)
        if low {
            for k in ["ssao", "detail_textures"] {
                preset.as_object_mut().map(|o| o.remove(k));
            }
            // (its speed is the smaller render scale, which TAA would take the place of)
            preset["post_aa"] = json!("fxaa");
        }
        // (its MSAA is for where TAA does not run)
        if graphics[i] == "enhanced" {
            preset["post_aa"] = json!("taa");
        }
        (
            ["Low", "Medium", "High", "Extra", "Max", "Ultra"][i],
            preset,
        )
    })
}

/// Dynamic and map-placed arrows, each falling back to the former shared setting.
pub fn route_arrows_from_text(text: &str) -> (bool, bool) {
    let mut legacy = false;
    let mut dynamic = None;
    let mut map = None;
    for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
        let on = || {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        };
        match key.trim().to_ascii_lowercase().as_str() {
            "nav_arrows" => legacy = on(),
            "nav_dynamic_arrows" => dynamic = Some(on()),
            "nav_map_arrows" => map = Some(on()),
            _ => {}
        }
    }
    (dynamic.unwrap_or(legacy), map.unwrap_or(legacy))
}

/// A phone's defaults where they are not a computer's.
fn phone_defaults() -> [(&'static str, Value); 15] {
    [
        ("ai_cyclists", json!(false)),
        ("anisotropy", json!(4)),
        ("ssao", json!(false)),
        ("shadow_size", json!(1024)),
        ("mirror_size", json!(128)),
        ("max_fps", json!(60)),
        ("max_obj_dist", json!("900")),
        ("pax_density", json!(0.7)),
        ("navigator_corner", json!("top-center")),
        ("mirror_refresh", json!("eco")),
        ("detail_textures", json!(false)),
        ("sim_thread", json!(false)),
        ("min_fps", json!(0)),
        ("audio_acoustics", json!(false)),
        ("audio_headphones", json!("off")),
    ]
}

/// The page's view of a `settings.cfg` text (None: no file yet, the game's defaults).
pub fn settings_from_text(text: Option<&str>) -> Value {
    settings_from_text_on(text, cfg!(any(target_os = "android", target_os = "ios")))
}

pub fn settings_from_text_on(text: Option<&str>, phone: bool) -> Value {
    let mut v = json!({});
    for setting in SETTINGS {
        if let Some(default) = setting.default() {
            v[setting.key] = default;
        }
    }
    if phone {
        for (key, default) in phone_defaults() {
            v[key] = default;
        }
    } else {
        v["sim_thread"] = json!(true);
    }
    // read here, never written
    v["nav_light"] = json!(false);
    v["discord_app_id"] = json!("");
    // Only fresh installs opt in; existing settings files retain enabled plugins.
    v["disable_plugins"] = json!(text.is_none());
    // (and only they start on TAA: a file from before it keeps the anti-aliasing it had)
    if text.is_none() {
        v["post_aa"] = json!("taa");
    }
    let Some(text) = text else { return v };

    let mut version = 0;
    let mut graphics = None;
    let mut theme = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, x)) = line.split_once('=') else {
            continue;
        };
        // (as the game: OMSI's limit of 30 brought along from a PC is not a phone's)
        let pc_limit = phone && key.trim().eq_ignore_ascii_case("maxfps");
        let x = match x.trim() {
            x if pc_limit && x.parse::<f32>().is_ok_and(|fps| fps as u32 == 30) => "60",
            x => x,
        };
        let key = setting_key(key);
        match key.as_str() {
            "version" => version = x.parse::<i64>().unwrap_or(0),
            "graphics" => graphics = Some(graphics_mode(x)),
            "ui_theme" => theme = Some(words::ui_theme(x)),
            "nav_light" => v["nav_light"] = json!(words::on(x)),
            "discord_app_id" => v["discord_app_id"] = json!(x),
            // (no number leaves it as it was)
            "video_memory" if x.parse::<f64>().is_err() => {}
            _ => {
                if let Some(setting) = table::find(&key) {
                    v[setting.key] = setting.read(x);
                }
            }
        }
    }
    let (dynamic_arrows, map_arrows) = route_arrows_from_text(text);
    v["nav_dynamic_arrows"] = json!(dynamic_arrows);
    v["nav_map_arrows"] = json!(map_arrows);
    let light = v["nav_light"] == true;
    v["ui_theme"] = json!(theme.unwrap_or(if light { "light" } else { "dark" }));
    settle_graphics(&mut v, graphics);
    migrate(&mut v, version, phone);
    v
}

/// `graphics` decides; a file without it (older builds) says only `enhanced`, and its vanilla
/// renderer is what is now Vanilla+.
fn settle_graphics(v: &mut Value, graphics: Option<&str>) {
    let mut mode = graphics.unwrap_or(if v["enhanced"] == true {
        "enhanced"
    } else {
        "vanilla_plus"
    });
    // (a file of the days of Enhanced+ names it as a mode: it is Enhanced with ray tracing on)
    if mode == "enhanced_plus" {
        v["ray_tracing"] = json!(true);
        mode = "enhanced";
    }
    v["graphics"] = json!(mode);
    v["enhanced"] = json!(mode == "enhanced");
}

/// What files of older versions say that nobody chose (as the game's `settle_after_reading`).
fn migrate(v: &mut Value, version: i64, phone: bool) {
    // before version 2 the launcher wrote its old default `boarding=pay` for everybody
    // (passengers then waited at the cash desk for the driver): the game reads that as auto
    if version < 2 && v["boarding"] == "pay" {
        v["boarding"] = json!("auto");
    }
    if version == 3 && v["passenger_animation"] == "enhanced" {
        v["passenger_animation"] = json!("original");
    }
    if version < 5 && v["graphics"] == "vanilla" && v["shadows"] == true {
        v["shadows"] = json!(false);
    }
    // before version 6 the launcher wrote `passenger_mass=0` for everybody; OMSI 2 always
    // weighs the people aboard, so the game reads that as on
    if version < 6 {
        v["passenger_mass"] = json!(true);
    }
    // before version 7 the launcher wrote its default `sim_thread=0` for everybody
    if version < 7 && !phone {
        v["sim_thread"] = json!(true);
    }
    // before version 8 the launcher wrote its default `min_fps=0` for everybody
    if version < 8 && !phone && v["min_fps"] == 0 {
        v["min_fps"] = json!(30);
    }
    // before version 9 the launcher wrote its defaults `audio_acoustics=0` and
    // `audio_headphones=0` for everybody
    if version < 9 && !phone {
        v["audio_acoustics"] = json!(true);
        if v["audio_headphones"] == "off" {
            v["audio_headphones"] = json!("auto");
        }
    }
    // before version 10 the launcher wrote its default `discord_status=0` for everybody
    if version < 10 {
        v["discord_status"] = json!(true);
    }
}

/// The `settings.cfg` text for the page's values `v`; the lines of the `old` file that the
/// page does not manage (keys of newer games, hand-written switches) are kept.
pub fn settings_to_text(v: &Value, old: Option<&str>) -> String {
    let mut text = "# openOMSI settings (written by the launcher)\nversion=10\n".to_string();
    for setting in SETTINGS {
        let _ = writeln!(text, "{}={}", setting.key, setting.write(v));
    }
    for line in old.unwrap_or("").lines() {
        let line = line.trim();
        if line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = setting_key(key);
        let written = key == "version" || table::find(&key).is_some();
        if !written && !RETIRED_SETTINGS.contains(&key.as_str()) {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod touch_tests;

#[cfg(test)]
mod colour_tests;

#[cfg(test)]
mod file_tests {
    use super::{
        consent_counted, crash_reports_epoch, settings_file, settings_from_text_on,
        settings_to_text,
    };

    #[test]
    fn a_no_taken_back_begins_a_new_epoch_with_the_new_answer() {
        let change = |old: Option<&str>, answer: &str| {
            let mut page = settings_from_text_on(old, false);
            page["crash_reports"] = answer.into();
            consent_counted(settings_to_text(&page, old), old)
        };
        let epoch = |text: &str| crash_reports_epoch(text);
        assert_eq!(epoch(&change(None, "on")), 0, "never refused");
        let no = change(None, "off");
        assert_eq!(epoch(&no), 0);
        assert_eq!(epoch(&change(Some(&no), "off")), 0, "still refused");
        let yes = change(Some(&no), "on");
        assert_eq!(epoch(&yes), 1);
        assert_eq!(epoch(&change(Some(&yes), "on")), 1, "another setting");
        let again = change(Some(&change(Some(&yes), "off")), "on");
        assert_eq!(epoch(&again), 2);
        assert_eq!(again.matches("crash_reports_epoch").count(), 1);
        // the settings put back to their defaults ask again, and what was refused stays so
        let reset = change(Some(&no), "ask");
        assert_eq!(epoch(&change(Some(&reset), "on")), 1);
        let spoilt = "crash_reports=off\ncrash_reports_epoch=many\n";
        assert_eq!(epoch(&change(Some(spoilt), "on")), u64::MAX);
    }

    #[test]
    fn an_old_name_does_not_undo_the_players_choice() {
        let old = "version=7\nrt=1\nmaxfps=30\nfuture=1\n";
        let mut page = settings_from_text_on(Some(old), false);
        assert_eq!(
            (&page["ray_tracing"], &page["max_fps"]),
            (&true.into(), &30.into())
        );
        page["ray_tracing"] = false.into();
        page["max_fps"] = 60.into();
        let text = settings_to_text(&page, Some(old));
        assert!(text.contains("\nray_tracing=0\n") && text.contains("\nmax_fps=60\n"));
        assert!(!text.contains("\nrt=") && !text.contains("\nmaxfps="));
        assert!(text.contains("\nfuture=1\n"));
    }

    #[test]
    fn a_pcs_limit_of_30_is_60_on_a_phone() {
        let read = |text, phone| settings_from_text_on(Some(text), phone)["max_fps"].clone();
        assert_eq!(read("maxfps=30\n", true), 60);
        assert_eq!(read("maxfps=30\n", false), 30);
        assert_eq!(read("maxfps=45\n", true), 45);
        assert_eq!(read("max_fps=30\n", true), 30, "chosen on the phone");
    }

    #[test]
    fn only_a_missing_settings_file_counts_as_none() {
        let d = std::env::temp_dir().join(format!("openomsi_settings_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("settings.cfg");
        assert!(settings_file(&f).unwrap().is_none());
        std::fs::write(&f, b"name=J\xfcrgen\nfov=60\n").unwrap();
        assert!(settings_file(&f).unwrap().unwrap().contains("fov=60"));
        assert!(settings_file(&d).is_err(), "there, but not readable");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
