//! The tests of `menu_pages.rs`, in a file of their own as that file is at its size cap.

use super::shown_in_mode;
use crate::game_lists::{mode_of_session, text_in_mode};
use crate::startup::SessionSettings;

#[test]
fn graphics_rows_follow_the_sessions_mode() {
    let keys = [
        "shadows",
        "shadow_size",
        "ssao",
        "shadow_casters",
        "detail_textures",
        "ground_bump",
        "night_brightness",
        "nightmap_glow",
        "led_glow",
        "led_mips",
        "reflections",
        "road_glare",
        "traffic_headlights",
        "mirror_quality",
        "cloud_quality",
        "street_light",
        "msaa",
        "ray_tracing",
        "light_shadows",
        "cloud_shadows",
        "light_glow",
        "volumetric_fog",
        "road_snow",
    ];
    let shown = |mode: &str| {
        keys.iter()
            .filter(|k| shown_in_mode(mode, k))
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shown("vanilla"),
        [
            "shadows",
            "shadow_size",
            "shadow_casters",
            "reflections",
            "traffic_headlights",
            "msaa"
        ]
    );
    assert_eq!(
        shown("vanilla_plus"),
        [
            "shadows",
            "shadow_size",
            "ssao",
            "shadow_casters",
            "detail_textures",
            "reflections",
            "traffic_headlights",
            "msaa",
            "road_snow"
        ]
    );
    assert_eq!(shown("enhanced"), keys);
    assert_eq!(
        shown("Enhanced+"),
        [
            "shadows",
            "shadow_size",
            "shadow_casters",
            "detail_textures",
            "ground_bump",
            "night_brightness",
            "nightmap_glow",
            "led_glow",
            "led_mips",
            "road_glare",
            "traffic_headlights",
            "mirror_quality",
            "cloud_quality",
            "street_light",
            "msaa",
            "ray_tracing",
            "light_shadows",
            "cloud_shadows",
            "light_glow",
            "volumetric_fog",
            "road_snow"
        ]
    );
}
#[test]
fn the_running_sessions_mode_decides_what_else_it_forces() {
    // (a version 5 file: sun shadows in Vanilla are the player's own choice, #2743; an
    // older file's shadows=1 was only the launcher's default and is migrated to off)
    let file = "version=5\ngraphics=vanilla\nshadows=1\nssao=1\ndetail_textures=1\nground_bump=1\n";
    assert!(crate::settings::Settings::from_text(file).shadows);
    assert!(!crate::settings::Settings::from_text(file).ground_bump);
    let old = "graphics=vanilla\nshadows=1\nssao=1\ndetail_textures=1\n";
    assert!(!crate::settings::Settings::from_text(old).shadows);
    let s = text_in_mode(file, "vanilla_plus");
    assert_eq!(s.graphics, "vanilla_plus");
    assert!(s.shadows && s.ssao && s.detail_textures && s.ground_bump && !s.classic());
    let s = text_in_mode(
        "graphics=enhanced_plus\nshadows=0\nssao=0\nreflections=0\n",
        "vanilla",
    );
    assert!(!s.ray_tracing() && !s.enhanced && !s.shadows && !s.ssao && s.reflections == 0.0);
    let s = text_in_mode("graphics=vanilla\nshadows=0\n", "enhanced_plus");
    assert!(s.ray_tracing() && s.enhanced && !s.shadows && s.ssao && s.reflections == 1.0);
}

#[test]
fn the_sessions_mode_comes_from_how_the_game_was_started() {
    let session = |enhanced_plus, enhanced, classic| SessionSettings {
        enhanced_plus,
        enhanced,
        classic,
        ..Default::default()
    };
    assert_eq!(
        mode_of_session(&session(false, false, true), "vanilla"),
        "vanilla"
    );
    assert_eq!(
        mode_of_session(&session(false, false, false), "vanilla_plus"),
        "vanilla_plus"
    );
    assert_eq!(
        mode_of_session(&session(false, true, false), "enhanced"),
        "enhanced"
    );
    assert_eq!(
        mode_of_session(&session(false, true, false), "enhanced_plus"),
        "enhanced_plus"
    );
    assert_eq!(
        mode_of_session(&session(false, true, false), "vanilla"),
        "enhanced"
    );
    assert_eq!(
        mode_of_session(&session(true, true, false), "vanilla"),
        "enhanced_plus"
    );
    assert_eq!(
        mode_of_session(&session(false, false, false), "enhanced"),
        "vanilla_plus"
    );
}

#[test]
fn windshield_imperfections_defaults_off_and_round_trips() {
    use crate::settings::Settings;
    assert!(!Settings::default().windshield_imperfections);
    assert!(!Settings::phone().windshield_imperfections);
    assert!(!Settings::from_text("").windshield_imperfections);
    assert!(!Settings::from_text("windshield_imperfections=0\n").windshield_imperfections);
    assert!(Settings::from_text("windshield_imperfections=1\n").windshield_imperfections);
    let on = Settings {
        windshield_imperfections: true,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&on.to_text()), on);
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["windshield_imperfections"], false);
    launcher["windshield_imperfections"] = serde_json::json!(true);
    let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(Settings::from_text(&saved).windshield_imperfections);
    assert_eq!(
        omsi_launcher_lib::settings_from_text(Some(&saved))["windshield_imperfections"],
        true
    );
    assert!(omsi_launcher_lib::GRAPHICS_PROFILE_KEYS.contains(&"windshield_imperfections"));
}

#[test]
fn window_mist_defaults_on_and_round_trips() {
    use crate::settings::Settings;
    assert!(Settings::default().window_mist);
    assert!(Settings::from_text("").window_mist);
    assert!(!Settings::from_text("window_mist=0\n").window_mist);
    let off = Settings {
        window_mist: false,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&off.to_text()), off);
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["window_mist"], true);
    launcher["window_mist"] = serde_json::json!(false);
    let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(!Settings::from_text(&saved).window_mist);
    assert!(omsi_launcher_lib::GRAPHICS_PROFILE_KEYS.contains(&"window_mist"));
}
