use super::Settings;

#[test]
fn traffic_schedule_defaults_to_neutral_and_closes_at_midnight() {
    assert_eq!(
        Settings::traffic_density_curve_from_text(""),
        vec![
            (0.0, 1.0),
            (6.0, 1.0),
            (9.0, 1.0),
            (15.0, 1.0),
            (18.0, 1.0),
            (24.0, 1.0)
        ]
    );
}

#[test]
fn traffic_schedule_reads_and_bounds_percentages() {
    assert_eq!(
        Settings::traffic_density_curve_from_text(
            "ai_traffic_00=250\nai_traffic_06=not-a-number\nai_traffic_09=400%"
        ),
        vec![
            (0.0, 2.5),
            (6.0, 1.0),
            (9.0, 3.0),
            (15.0, 1.0),
            (18.0, 1.0),
            (24.0, 2.5)
        ]
    );
}

#[test]
fn selected_frame_limit_round_trips_into_game_settings() {
    let mut ui = omsi_launcher_lib::settings_from_text(None);
    ui["max_fps"] = serde_json::json!(30);
    let saved = omsi_launcher_lib::settings_to_text(&ui, None);
    assert_eq!(Settings::from_text_for_platform(&saved, true).max_fps, 30);
}

#[test]
fn fsr1_menu_settings_round_trip_into_renderer() {
    let mut ui = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(ui["upscaler"], "default");
    ui["upscaler"] = serde_json::json!("fsr1");
    ui["fsr_quality"] = serde_json::json!("balanced");
    ui["fsr_sharpness"] = serde_json::json!(0.45);
    let saved = omsi_launcher_lib::settings_to_text(&ui, None);
    let game = Settings::from_text(&saved);
    assert_eq!(game.upscaler, "fsr1");
    assert_eq!(game.fsr_quality, "balanced");
    assert!((game.fsr_sharpness - 0.45).abs() < 0.0001);
    let graphics = game.render_options();
    assert!(graphics.fsr1);
    assert!((graphics.render_scale - 0.59).abs() < 0.0001);
    assert!((graphics.fsr_sharpness - 0.45).abs() < 0.0001);
    assert_eq!(Settings::from_text(&game.to_text()), game);
    assert_eq!(
        omsi_launcher_lib::settings_from_text(Some(&saved))["fsr_quality"],
        "balanced"
    );

    // A corrupt or future setting must not enable experimental shaders.
    assert_eq!(
        Settings::from_text("upscaler=anything_else\\n").upscaler,
        "default"
    );
    let temporal = Settings::from_text("upscaler=FSR3\nupscale_quality=ultra_performance\n");
    assert_eq!(
        (
            temporal.upscaler.as_str(),
            temporal.upscale_quality.as_str()
        ),
        ("fsr3", "ultra_performance")
    );
    let mut lost = Settings::from_text("upscaler=dlss\n");
    lost.apply_safe_gpu(1);
    assert_eq!(lost.upscaler, "default");
    let mut mac = Settings::from_text("upscaler=MetalFX\n");
    assert_eq!(mac.upscaler, "metalfx");
    mac.apply_safe_gpu(1);
    assert_eq!(mac.upscaler, "default");
    assert_eq!(
        Settings::from_text("fsr_sharpness=nan\\n").fsr_sharpness,
        0.8
    );
}

/// Frame generation is read, written and turned off with the safer graphics; it runs only with
/// the upscaler it takes its depth and motion from.
#[test]
fn frame_generation_round_trips_and_needs_its_upscaler() {
    assert_eq!(Settings::default().frame_generation, "off");
    let mut s = Settings::from_text("upscaler=metalfx\nframe_generation=MetalFX\n");
    assert_eq!(s.frame_generation, "metalfx");
    assert!(s.to_text().contains("frame_generation=metalfx\n"));
    assert_eq!(
        Settings::from_text("frame_generation=dlss4x\n").frame_generation,
        "dlss4x",
        "a Windows choice is kept"
    );
    assert!(
        !Settings::from_text("upscaler=metalfx\nframe_generation=dlss4x\n").frame_generation(),
        "and not run on a Mac"
    );
    assert_eq!(
        Settings::from_text("frame_generation=warp\n").frame_generation,
        "off"
    );
    assert!(s.frame_generation(), "on with MetalFX upscaling chosen");
    s.upscaler = "fsr1".into();
    assert!(!s.frame_generation(), "not without MetalFX upscaling");
    s.upscaler = "metalfx".into();
    s.apply_safe_gpu(1);
    assert_eq!(s.frame_generation, "off");
}

#[test]
fn frame_generation_survives_the_menus() {
    for word in ["off", "fsr3", "dlss2x", "dlss3x", "dlss4x"] {
        let mut ui = omsi_launcher_lib::settings_from_text(Some("upscaler=dlss\n"));
        ui["frame_generation"] = serde_json::json!(word);
        let game = Settings::from_text(&omsi_launcher_lib::settings_to_text(&ui, None));
        assert_eq!(Settings::from_text(&game.to_text()).frame_generation, word);
    }
}

#[test]
fn fsr1_presets_keep_the_render_scale_caps() {
    let mut s = Settings::from_text("upscaler=fsr1\nfsr_quality=ultra\n");
    assert!((s.scene_render_scale() - 0.77).abs() < 0.0001);
    // (the optimiser's step down, or the safer graphics after a second lost device)
    s.apply_safe_gpu(2);
    assert!((s.scene_render_scale() - 0.75).abs() < 0.0001);
    s.render_scale = 0.5;
    assert!((s.render_options().render_scale - 0.5).abs() < 0.0001);
    // (a cap above the preset leaves it as it is; auto stays with the frame-rate governor)
    s.render_scale = 1.0;
    assert!((s.scene_render_scale() - 0.77).abs() < 0.0001);
    s.fsr_quality = "auto".into();
    assert_eq!(s.scene_render_scale(), 0.0);
}

#[test]
fn mobile_door_mode_defaults_and_round_trips() {
    assert_eq!(Settings::from_text("").touch_door_mode, "standard");
    assert_eq!(
        Settings::from_text("touch_door_mode=Direct\n").touch_door_mode,
        "direct"
    );
    assert_eq!(
        Settings::from_text("touch_door_mode=unknown\n").touch_door_mode,
        "standard"
    );
    let selected = Settings {
        touch_door_mode: "direct".into(),
        ..Default::default()
    };
    assert_eq!(
        Settings::from_text(&selected.to_text()).touch_door_mode,
        "direct"
    );
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["touch_door_mode"], "standard");
    launcher["touch_door_mode"] = serde_json::json!("direct");
    let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert_eq!(Settings::from_text(&saved).touch_door_mode, "direct");
    assert_eq!(
        omsi_launcher_lib::settings_from_text(Some(&saved))["touch_door_mode"],
        "direct"
    );
}

#[test]
fn on_foot_touch_hud_defaults_off_and_round_trips() {
    assert!(!Settings::default().touch_on_foot_hud);
    assert!(Settings::from_text("touch_on_foot_hud=1\n").touch_on_foot_hud);
    assert!(!Settings::from_text("touch_on_foot_hud=nonsense\n").touch_on_foot_hud);
    let on = Settings {
        touch_on_foot_hud: true,
        ..Default::default()
    };
    assert!(Settings::from_text(&on.to_text()).touch_on_foot_hud);
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["touch_on_foot_hud"], false);
    launcher["touch_on_foot_hud"] = serde_json::json!(true);
    let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(Settings::from_text(&saved).touch_on_foot_hud);
    assert_eq!(
        omsi_launcher_lib::settings_from_text(Some(&saved))["touch_on_foot_hud"],
        true
    );
}

/// The texture memory saver is off unless the file turns it on, and the launcher writes it.
#[test]
fn the_texture_memory_saver_is_off_until_turned_on() {
    assert!(!Settings::from_text("msaa=2\n").texture_vram_saver);
    let on = Settings {
        texture_vram_saver: true,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&on.to_text()), on);
    let launcher = omsi_launcher_lib::settings_from_text(Some("texture_vram_saver=1\n"));
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(Settings::from_text(&text).texture_vram_saver);
    let text =
        omsi_launcher_lib::settings_to_text(&omsi_launcher_lib::settings_from_text(None), None);
    assert!(!Settings::from_text(&text).texture_vram_saver);
    let mut lost = Settings::default();
    assert!(!lost.texture_vram_saver);
    lost.apply_safe_gpu(1);
    assert!(lost.texture_vram_saver);
}

/// DXT/BC on the GPU: on unless the file says off; the launcher and the game start
/// from the same defaults for the graphics settings.
#[test]
fn gpu_texture_compression_and_the_launchers_defaults() {
    assert!(Settings::default().gpu_texture_compression);
    let off = Settings {
        gpu_texture_compression: false,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&off.to_text()), off);
    assert!(!Settings::from_text("gpu_texture_compression=disabled\n").gpu_texture_compression);
    assert!(Settings::from_text("gpu_texture_compression=auto\n").gpu_texture_compression);
    assert!(!off.render_options().gpu_texture_compression);
    let launcher = omsi_launcher_lib::settings_from_text(None);
    let game = Settings::from_text(&omsi_launcher_lib::settings_to_text(&launcher, None));
    let d = Settings::default();
    assert_eq!(
        (
            game.msaa,
            game.anisotropy,
            game.ssao,
            game.shadow_size,
            game.video_memory
        ),
        (d.msaa, d.anisotropy, d.ssao, d.shadow_size, d.video_memory)
    );
    assert_eq!(
        (
            &game.mirror_refresh,
            game.gpu_texture_compression,
            &game.cloud_quality
        ),
        (
            &d.mirror_refresh,
            d.gpu_texture_compression,
            &d.cloud_quality
        )
    );
}

/// The gamepad's settings are kept and held in their ranges (a type it does not know
/// is `auto`).
#[test]
fn gamepad_settings_round_trip_and_are_clamped() {
    let d = Settings::default();
    assert_eq!(
        (
            d.pad_steer_speed,
            d.pad_deadzone,
            d.pad_type.as_str(),
            d.pad_buttons
        ),
        (2.0, 0.08, "auto", true)
    );
    let s = Settings::from_text(
        "pad_steer_speed=3.5\npad_deadzone=0.15\npad_type=PS5\npad_buttons=0\n",
    );
    let back = Settings::from_text(&s.to_text());
    assert_eq!(
        (
            back.pad_steer_speed,
            back.pad_deadzone,
            back.pad_type.as_str(),
            back.pad_buttons
        ),
        (3.5, 0.15, "ps5", false)
    );
    let wild = Settings::from_text("pad_steer_speed=0\npad_deadzone=9\npad_type=switch\n");
    assert_eq!(
        (
            wild.pad_steer_speed,
            wild.pad_deadzone,
            wild.pad_type.as_str()
        ),
        (0.8, 0.4, "auto")
    );
    assert_eq!(
        Settings::from_text("pad_steer_speed=99\n").pad_steer_speed,
        5.0
    );
}

/// The enhanced clouds' quality is kept, `high` unless the file says `low`.
#[test]
fn street_light_round_trips_and_reaches_the_renderer() {
    assert_eq!(Settings::default().street_light, "off");
    assert_eq!(
        Settings::default().render_options().street_light,
        Some(false)
    );
    for phone in [false, true] {
        let launcher = omsi_launcher_lib::settings_from_text_on(None, phone);
        assert_eq!(launcher["street_light"], "off");
        let game = Settings::from_text(&omsi_launcher_lib::settings_to_text(&launcher, None));
        assert_eq!(game.render_options().street_light, Some(false));
    }
    for (q, want) in [("auto", None), ("on", Some(true)), ("off", Some(false))] {
        let s = Settings::from_text(&format!("graphics=enhanced\nstreet_light={q}\n"));
        assert_eq!(Settings::from_text(&s.to_text()).street_light, q);
        assert_eq!(s.render_options().street_light, want);
    }
    assert_eq!(
        Settings::from_text("street_light=OFF\n").street_light,
        "off"
    );
    assert_eq!(
        Settings::from_text("street_light=broken\n").street_light,
        "auto"
    );
}

#[test]
fn cloud_quality_round_trips() {
    assert_eq!(Settings::default().cloud_quality, "high");
    for q in ["high", "low"] {
        let s = Settings::from_text(&format!("graphics=enhanced\ncloud_quality={q}\n"));
        assert_eq!(Settings::from_text(&s.to_text()).cloud_quality, q);
    }
    assert_eq!(
        Settings::from_text("cloud_quality=auto\n").cloud_quality,
        "high"
    );
    assert_eq!(
        Settings::from_text("cloud_quality=LOW\n").cloud_quality,
        "low"
    );
    assert_eq!(
        Settings::from_text("cloud_quality=broken\n").cloud_quality,
        "high"
    );
    assert_eq!(Settings::default().rain_quality, "high");
    for q in ["high", "medium", "low"] {
        let s = Settings::from_text(&format!("rain_quality={q}\n"));
        assert_eq!(Settings::from_text(&s.to_text()).rain_quality, q);
    }
    assert_eq!(
        Settings::from_text("rain_quality=ultra\n").rain_quality,
        "high"
    );
}

/// The information bar is as the last session left it (#1164); off at first.
#[test]
fn the_information_bar_is_kept_between_sessions() {
    assert!(!super::Settings::default().info_bar);
    let s = super::Settings::from_text("ambient=0\nvol_ambient=0.35\n");
    assert!(!s.ambient && (s.vol_ambient - 0.35).abs() < 1e-6);
    assert!(super::Settings::default().ambient);
    let again = super::Settings::from_text(&s.to_text());
    assert!(
        !again.ambient && (again.vol_ambient - 0.35).abs() < 1e-6,
        "kept through a save"
    );
    assert!(super::Settings::from_text("info_bar=1\n").info_bar);
    assert!(!super::Settings::from_text("info_bar=0\n").info_bar);
    assert_eq!(super::Settings::default().perf_overlay, "off");
    assert_eq!(
        super::Settings::from_text(
            &super::Settings {
                perf_overlay: "detailed".into(),
                ..Default::default()
            }
            .to_text()
        )
        .perf_overlay,
        "detailed"
    );
    assert_eq!(
        super::Settings::from_text("perf_overlay=compact\n").perf_overlay,
        "compact"
    );
}

/// The radio's effects are off until asked for, and kept through a save.
#[test]
fn the_radio_effects_are_off_at_first_and_kept() {
    assert!(super::Settings::default().radio_fx.is_off());
    let s = super::Settings::from_text("radio_speaker=0.6\nradio_hiss=2\nradio_dropouts=x\n");
    assert_eq!(
        (s.radio_fx.speaker, s.radio_fx.hiss, s.radio_fx.dropouts),
        (0.6, 1.0, 0.0)
    );
    let again = super::Settings::from_text(&s.to_text());
    assert_eq!(again.radio_fx, s.radio_fx);
}

/// The announcement volume (#4402) is full at first, kept through a save and held to 0..1.
#[test]
fn the_announcement_volume_is_full_at_first_and_kept() {
    assert_eq!(super::Settings::default().vol_announce, 1.0);
    let s = super::Settings::from_text("vol_announce=0.35\n");
    assert_eq!(s.vol_announce, 0.35);
    assert_eq!(super::Settings::from_text(&s.to_text()).vol_announce, 0.35);
    assert_eq!(
        super::Settings::from_text("vol_announce=3\n").vol_announce,
        1.0
    );
    let mut launcher = omsi_launcher_lib::settings_from_text(Some("vol_announce=0.4\n"));
    assert_eq!(launcher["vol_announce"], 0.4);
    launcher["vol_announce"] = serde_json::json!(0.25);
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert_eq!(super::Settings::from_text(&text).vol_announce, 0.25);
}

/// The own bus, radio (#4039) and passengers' (#4875) volumes are full at first, kept through a save, by the
/// launcher too, and held to 0..1.
#[test]
fn the_own_bus_and_radio_volumes_are_full_at_first_and_kept() {
    let d = super::Settings::default();
    assert_eq!((d.vol_own_bus, d.vol_radio), (1.0, 1.0));
    assert_eq!(d.vol_passengers, 1.0);
    let s = super::Settings::from_text("vol_own_bus=0.4\nvol_radio=0.9\n");
    assert_eq!((s.vol_own_bus, s.vol_radio), (0.4, 0.9));
    let again = super::Settings::from_text(&s.to_text());
    assert_eq!((again.vol_own_bus, again.vol_radio), (0.4, 0.9));
    let loud = super::Settings::from_text("vol_own_bus=2\nvol_radio=-1\n");
    assert_eq!((loud.vol_own_bus, loud.vol_radio), (1.0, 0.0));
    let mut launcher =
        omsi_launcher_lib::settings_from_text(Some("vol_radio=0.3\nvol_passengers=0.7\n"));
    assert_eq!(launcher["vol_radio"], 0.3);
    launcher["vol_own_bus"] = serde_json::json!(0.25);
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    let saved = super::Settings::from_text(&text);
    assert_eq!((saved.vol_own_bus, saved.vol_radio), (0.25, 0.3));
    assert_eq!(saved.vol_passengers, 0.7);
}

#[test]
fn mouse_pedal_strength_is_saved_and_clamped() {
    let settings = super::Settings::from_text("mouse_pedal_strength=1.5\n");
    assert_eq!(settings.mouse_pedal_strength, 1.5);
    assert_eq!(
        super::Settings::from_text(&settings.to_text()).mouse_pedal_strength,
        1.5
    );
    assert_eq!(
        super::Settings::from_text("mouse_pedal_strength=NaN\n").mouse_pedal_strength,
        1.0
    );
    assert_eq!(
        super::Settings::from_text("mouse_pedal_strength=9\n").mouse_pedal_strength,
        4.0
    );
}

#[test]
fn ultrawide_hud_is_full_window_unless_a_safe_area_is_asked_for() {
    let s = super::Settings::from_text("");
    assert!(!s.hud_safe_area);
    assert_eq!(s.hud_viewport((3440, 1440)), [0.0, 0.0, 3440.0, 1440.0]);
    assert_eq!(s.hud_viewport((5120, 1440)), [0.0, 0.0, 5120.0, 1440.0]);
    let s = super::Settings::from_text("hud_safe_area=1\n");
    assert!(s.hud_safe_area);
    if !crate::platform::MOBILE {
        assert_eq!(s.hud_viewport((3440, 1440)), [440.0, 0.0, 2560.0, 1440.0]);
        assert_eq!(s.hud_viewport((5120, 1440)), [1280.0, 0.0, 2560.0, 1440.0]);
    }
    // (a window no wider than 16:9 keeps all of it, and a phone keeps its touch controls)
    assert_eq!(s.hud_viewport((1280, 800)), [0.0, 0.0, 1280.0, 800.0]);
}

#[test]
fn triple_fov_and_hud_preferences_round_trip() {
    let s = super::Settings::from_text(
        "triple_screen=1\ntriple_hud_center=0\nhud_safe_area=1\ntriple_fov_deg=75\nfov=50\n",
    );
    assert_eq!(super::Settings::from_text(&s.to_text()), s);
    assert!(s.hud_safe_area);
    assert_eq!(s.triple.fov_deg, 75.0);
    assert_eq!(s.fov, 50.0);
    assert_eq!(
        super::Settings::from_text("triple_fov_deg=NaN\n")
            .triple
            .fov_deg,
        0.0
    );
}
#[test]
fn triple_settings_round_trip_and_reject_nonfinite_geometry() {
    let s = super::Settings::from_text(
        "triple_screen=1\ntriple_span=0\ntriple_width_mm=620\ntriple_distance_mm=700\ntriple_bezel_mm=18\ntriple_left_angle_deg=50\ntriple_right_angle_deg=40\ntriple_eye_height_mm=60\n",
    );
    assert_eq!(super::Settings::from_text(&s.to_text()), s);
    assert!(s.triple.enabled);
    assert!(!s.triple_span);
    let invalid = super::Settings::from_text(
        "triple_width_mm=NaN\ntriple_distance_mm=inf\ntriple_left_angle_deg=-30\ntriple_bezel_mm=-20\n",
    );
    assert_eq!(invalid.triple.width_mm, 600.0);
    assert_eq!(invalid.triple.distance_mm, 650.0);
    assert_eq!(invalid.triple.left_angle_deg, 0.0);
    assert_eq!(invalid.triple.bezel_mm, 0.0);
}
use super::*;

#[test]
fn route_arrow_settings_keep_legacy_defaults_and_round_trip_independently() {
    for (text, expected) in [
        ("", (false, false)),
        ("nav_arrows=1\n", (true, true)),
        ("nav_dynamic_arrows=0\nnav_arrows=1\n", (false, true)),
        ("nav_arrows=1\nnav_map_arrows=0\n", (true, false)),
    ] {
        let game = Settings::from_text(text);
        assert_eq!((game.nav_dynamic_arrows, game.nav_map_arrows), expected);
        assert_eq!(Settings::from_text(&game.to_text()), game);

        let launcher = omsi_launcher_lib::settings_from_text(Some(text));
        let saved = omsi_launcher_lib::settings_to_text(&launcher, Some(text));
        let game = Settings::from_text(&saved);
        assert_eq!((game.nav_dynamic_arrows, game.nav_map_arrows), expected);
    }
}

#[test]
fn old_files_board_automatically() {
    // the launcher's old default, written without a version
    assert_eq!(
        Settings::from_text("msaa=1\nboarding=pay\n").boarding,
        "auto"
    );
    // chosen again in a current file, it stays
    assert_eq!(
        Settings::from_text("version=2\nboarding=pay\n").boarding,
        "pay"
    );
    assert_eq!(Settings::from_text("boarding=walk\n").boarding, "walk");
    // what we write reads back the same
    let s = Settings {
        boarding: "pay".into(),
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
    let s = Settings {
        texture_compression: false,
        video_memory: 1500,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
    // (texture budgets of before: not taken for the whole card's)
    assert_eq!(
        Settings::from_text("texmemlimit=401.0\ntexture_memory=1000\n").video_memory,
        0
    );
}

#[test]
fn rear_door_boarding_reads_and_writes_back() {
    // off, as OMSI 2, on a file that says nothing about it
    assert!(!Settings::from_text("version=4\n").rear_door_boarding);
    assert!(Settings::from_text("version=4\nrear_door_boarding=1\n").rear_door_boarding);
    let s = Settings {
        rear_door_boarding: true,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
}

#[test]
fn standing_chance_is_a_percentage() {
    assert_eq!(
        Settings::from_text("standing_chance=25\n").standing_chance,
        0.25
    );
    assert_eq!(
        Settings::from_text("standing_chance=250\n").standing_chance,
        1.0
    );
    let s = Settings {
        standing_chance: 0.1,
        ..Default::default()
    };
    assert_eq!(
        Settings::from_text(&s.to_text()).standing_chance,
        s.standing_chance
    );
}

#[test]
fn photo_mode_setting_round_trip() {
    assert_eq!(Settings::default().photo_mode, "simple");
    let s = Settings::from_text("photo_mode=advanced\n");
    assert_eq!(s.photo_mode, "advanced");
    assert_eq!(Settings::from_text(&s.to_text()).photo_mode, "advanced");
    assert_eq!(Settings::from_text("photo_mode=pro\n").photo_mode, "simple");
}

#[test]
fn passenger_animation_setting_round_trip() {
    assert_eq!(Settings::default().passenger_animation, "original");
    assert_eq!(
        Settings::from_text("version=2\npassenger_animation=original\n").passenger_animation,
        "original"
    );
    assert_eq!(
        Settings::from_text("version=2\npassenger_animation=enhanced\n").passenger_animation,
        "enhanced"
    );
    assert_eq!(
        Settings::from_text("version=3\npassenger_animation=enhanced\n").passenger_animation,
        "original"
    );
    assert_eq!(
        Settings::from_text("version=4\npassenger_animation=enhanced\n").passenger_animation,
        "enhanced"
    );
    let s = Settings::from_text("version=4\npassenger_animation=enhanced\n");
    assert_eq!(Settings::from_text(&s.to_text()), s);
    assert_eq!(
        Settings::from_text("version=4\npassenger_animation=invalid\n").passenger_animation,
        "original"
    );
}

#[test]
fn graphics_modes() {
    // an old file: its vanilla renderer is Vanilla+ now, enhanced stays enhanced
    assert_eq!(Settings::from_text("enhanced=0\n").graphics, "vanilla_plus");
    assert_eq!(Settings::from_text("enhanced=1\n").graphics, "enhanced");
    let v_old = Settings::from_text("graphics=vanilla\nshadows=1\nssao=1\n");
    assert!(
        v_old.classic()
            && !v_old.shadows
            && !v_old.ssao
            && !v_old.detail_textures
            && !v_old.ground_bump
            && !v_old.enhanced
    );
    let v = Settings::from_text("version=5\ngraphics=vanilla\nshadows=1\nssao=1\n");
    assert!(
        v.classic() && v.shadows && !v.ssao && !v.detail_textures && !v.ground_bump && !v.enhanced
    );
    assert!(Settings::from_text("graphics=enhanced\nenhanced=0\n").enhanced);
    assert_eq!(graphics_mode("Vanilla+"), "vanilla_plus");
    assert_eq!(graphics_mode("OMSI 2"), "vanilla");
    assert_eq!(graphics_mode("Enhanced+"), "enhanced_plus");
    let rt = Settings::from_text("graphics=enhanced_plus\nshadows=0\nssao=0\nreflections=0\n");
    assert!(rt.enhanced && rt.ray_tracing() && !rt.shadows && rt.ssao && rt.reflections == 1.0);
    assert_eq!(
        ["1", "0", "true", "off", "0.35", "7", "x"]
            .map(|v| Settings::from_text(&format!("reflections={v}\n")).reflections),
        [1.0, 0.0, 1.0, 0.0, 0.35, 1.0, 0.0]
    );
    assert!(rt.render_options().ray_tracing && !rt.render_options().no_enhanced);
    let switched = crate::startup::SessionSettings {
        enhanced: true,
        ..Default::default()
    };
    assert!(
        Settings::default().render_options().no_enhanced
            && !switched.render_options(&Settings::default()).no_enhanced
    );
    let s = Settings {
        graphics: "enhanced".into(),
        enhanced: true,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
}

/// Ray tracing is a switch of Enhanced, not a mode of its own; the lights' shadows, the clouds' and
/// the glow are Enhanced's options, kept and read back.
#[test]
fn enhanced_options_and_ray_tracing() {
    let on = Settings::from_text(
        "graphics=enhanced\nray_tracing=1\nlight_shadows=all\ncloud_shadows=0\nlight_glow=0\nvolumetric_fog=0\n",
    );
    assert!(
        on.ray_tracing()
            && on.enhanced
            && on.graphics == "enhanced"
            && on.mode() == "enhanced_plus"
    );
    let o = on.render_options();
    assert_eq!(
        (
            o.ray_tracing,
            o.light_shadows,
            o.cloud_shadows,
            o.light_glow,
            o.volumetric_fog
        ),
        (true, 2, false, false, false)
    );
    let text = on.to_text();
    assert!(
        text.contains("graphics=enhanced\n")
            && text.contains("ray_tracing=1\n")
            && text.contains("light_shadows=all\n")
            && text.contains("volumetric_fog=0\n"),
        "{text}"
    );
    assert_eq!(Settings::from_text(&text), on);
    // without Enhanced it traces nothing; expensive light shadows are off by default
    let plain = Settings::from_text("graphics=vanilla_plus\nray_tracing=1\n");
    assert!(
        !plain.ray_tracing()
            && !plain.render_options().ray_tracing
            && plain.mode() == "vanilla_plus"
    );
    let d = Settings::default().render_options();
    assert_eq!(
        (
            d.light_shadows,
            d.cloud_shadows,
            d.light_glow,
            d.volumetric_fog,
            d.ray_tracing
        ),
        (0, false, false, true, false)
    );
    assert_eq!(
        ["off", "street", "all", "every", "x", "0"]
            .map(|v| Settings::from_text(&format!("light_shadows={v}\n")).light_shadows),
        ["off", "street", "all", "all", "street", "off"]
    );
    // a file of the days of Enhanced+ is written back as Enhanced with ray tracing
    let old = Settings::from_text("graphics=enhanced_plus\n");
    assert!(old.to_text().contains("ray_tracing=1\n") && !old.to_text().contains("enhanced_plus"));
}

#[test]
fn mirror_size_zero_disables_mirror_rendering() {
    assert_eq!(Settings::from_text("mirror_size=0\n").mirror_size, 0);
    assert_eq!(Settings::from_text("mirror_size=32\n").mirror_size, 64);
    let off = Settings {
        mirror_size: 0,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&off.to_text()).mirror_size, 0);
}

#[test]
fn mirror_refresh_reads_omsi_realreflexions_and_round_trips() {
    assert_eq!(Settings::default().mirror_refresh, "full");
    assert_eq!(
        Settings::from_text("performance_realreflexions=none\n").mirror_refresh,
        "off"
    );
    assert_eq!(
        Settings::from_text("performance_realreflexions=economy\n").mirror_refresh,
        "eco"
    );
    assert_eq!(
        Settings::from_text("performance_realreflexions=full\n").mirror_refresh,
        "full"
    );
    assert_eq!(
        Settings::from_text("mirror_refresh=nonsense\n").mirror_refresh,
        "full"
    );
    for mode in ["off", "eco", "full", "every"] {
        let s = Settings {
            mirror_refresh: mode.into(),
            ..Default::default()
        };
        assert_eq!(Settings::from_text(&s.to_text()).mirror_refresh, mode);
    }
}

#[test]
fn mirror_hud_every_frame_is_off_by_default_and_round_trips() {
    assert!(!Settings::default().mirror_hud_every_frame);
    assert!(Settings::from_text("mirror_hud_every_frame=1\n").mirror_hud_every_frame);
    for on in [false, true] {
        let s = Settings {
            mirror_hud_every_frame: on,
            ..Default::default()
        };
        assert_eq!(Settings::from_text(&s.to_text()).mirror_hud_every_frame, on);
    }
}

#[test]
fn steering_view_settings_round_trip_and_reject_invalid_values() {
    let settings = Settings {
        steer_look: true,
        steer_look_angle: 45.0,
        steer_look_response: 0.5,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&settings.to_text()), settings);
    let invalid = Settings::from_text("steer_look_angle=NaN\nsteer_look_response=NaN\n");
    assert_eq!(invalid.steer_look_angle, 30.0);
    assert_eq!(invalid.steer_look_response, 0.25);
    let clamped = Settings::from_text("steer_look_angle=999\nsteer_look_response=-1\n");
    assert_eq!(clamped.steer_look_angle, 60.0);
    assert_eq!(clamped.steer_look_response, 0.05);
}

#[test]
fn seat_pitch_round_trips_and_is_clamped() {
    let settings = Settings {
        seat_pitch_deg: -12.0,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&settings.to_text()), settings);
    assert_eq!(
        Settings::from_text("seat_pitch_deg=NaN\n").seat_pitch_deg,
        0.0
    );
    assert_eq!(
        Settings::from_text("seat_pitch_deg=90\n").seat_pitch_deg,
        45.0
    );
}

#[test]
fn vr_mirror_rates_round_trip_including_every_frame() {
    for rate in [-1.0, 0.0, 16.0, 60.0, 120.0, 240.0, 360.0] {
        let s = Settings {
            vr_mirror_rate: rate,
            ..Default::default()
        };
        assert_eq!(Settings::from_text(&s.to_text()).vr_mirror_rate, rate);
    }
    assert_eq!(
        Settings::from_text("vr_mirror_rate=NaN\n").vr_mirror_rate,
        16.0
    );
    assert_eq!(
        Settings::from_text("vr_mirror_rate=999\n").vr_mirror_rate,
        360.0
    );
}

#[test]
fn interface_size_is_read_within_its_range() {
    assert_eq!(Settings::default().ui_scale, 1.0);
    assert_eq!(Settings::from_text("ui_scale=1.25\n").ui_scale, 1.25);
    assert_eq!(Settings::from_text("ui_scale=5\n").ui_scale, 2.0);
    assert_eq!(Settings::from_text("ui_scale=0\n").ui_scale, 0.5);
    assert_eq!(Settings::from_text("ui_scale=NaN\n").ui_scale, 1.0);
    let s = Settings {
        ui_scale: 1.5,
        ui_scale_window: false,
        ui_opacity: 0.4,
        notes: false,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
    // (the opacity under its old name, the navigator's)
    assert_eq!(
        Settings::from_text("navigator_opacity=0.5\n").ui_opacity,
        0.5
    );
    assert_eq!(Settings::from_text("ui_opacity=7\n").ui_opacity, 1.0);
}

#[test]
fn discord_settings_round_trip_and_default_on() {
    assert!(Settings::default().discord_status);
    let settings = Settings {
        discord_status: false,
        discord_app_id: "123456".into(),
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&settings.to_text()), settings);
    assert_eq!(
        Settings::default().discord_show,
        crate::discord::Show::default()
    );
    let hidden = crate::discord::Show {
        map: false,
        bus: true,
        line: false,
        stop: false,
        players: true,
        buttons: false,
    };
    let settings = Settings {
        discord_show: hidden,
        ..Default::default()
    };
    assert_eq!(
        Settings::from_text(&settings.to_text()).discord_show,
        hidden
    );
}

#[test]
fn remote_cockpit_round_trips_and_is_off_by_default() {
    assert!(!Settings::default().remote_cockpit);
    let s = Settings {
        remote_cockpit: true,
        remote_cockpit_port: 9000,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
}

#[test]
fn stream_overlay_round_trips_and_is_off_by_default() {
    let off = Settings::default();
    assert!(!off.stream_overlay && !off.streamer_mode);
    let s = Settings::from_text(
        "stream_overlay=1\nstream_overlay_port=9100\nstream_overlay_offered=1\nstreamer_mode=1\n",
    );
    assert!(s.stream_overlay_offered && !off.stream_overlay_offered);
    assert!(s.stream_overlay && s.streamer_mode && s.stream_overlay_port == 9100);
    assert_eq!(Settings::from_text(&s.to_text()), s);
}

#[test]
fn voice_chat_is_off_by_default_and_round_trips() {
    let d = Settings::default();
    assert!(!d.voice_enabled && !d.voice_all_off && d.voice_mode == "ptt" && d.voice_range == 75.0);
    // an old file with the earlier switch does not turn it on
    assert!(!Settings::from_text("voice_chat=1\n").voice_enabled);
    let s = Settings {
        voice_enabled: true,
        voice_mode: "open".into(),
        voice_mic_gain: 1.5,
        voice_threshold_db: -50.0,
        voice_input_device: "USB Mic".into(),
        voice_volume: 0.8,
        voice_volume_nearby: 1.2,
        voice_volume_radio: 0.5,
        voice_range: 120.0,
        voice_talker_list: false,
        voice_all_off: true,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
    // wrong values are cut to what the voice chat takes
    let w = Settings::from_text(
        "voice_mic_gain=99\nvoice_range=1\nvoice_mode=shout\nvoice_volume=nan\nvoice_threshold_db=0\n",
    );
    assert_eq!(
        (
            w.voice_mic_gain,
            w.voice_range,
            w.voice_mode.as_str(),
            w.voice_volume,
            w.voice_threshold_db
        ),
        (4.0, 5.0, "ptt", 1.0, -10.0)
    );
}

#[test]
fn post_aa_is_read_and_written() {
    assert_eq!(Settings::from_text("enhanced=1\n").post_aa, "fxaa");
    let off = Settings::from_text("enhanced=1\npost_aa=off\n");
    assert_eq!(off.post_aa, "off");
    assert!(!off.render_options().fxaa);
    assert!(Settings::from_text("post_aa=FXAA").render_options().fxaa);
    assert_eq!(Settings::from_text("post_aa=TAA").post_aa, "taa");
    assert_eq!(Settings::from_text("post_aa=smaa").post_aa, "fxaa");
    assert_eq!(Settings::from_text(&off.to_text()), off);
}

#[test]
fn taa_runs_where_no_upscaler_does() {
    let of = |text: &str| Settings::from_text(&format!("graphics=enhanced\n{text}"));
    let temporal = |text: &str| of(text).render_options().temporal;
    let taa = Some(omsi_render::Temporal::TAA);
    assert_eq!(temporal(""), None);
    // (always at the window's size, whatever the upscalers' quality says)
    assert_eq!(temporal("post_aa=taa\nupscale_quality=performance\n"), taa);
    // (the upscaler's DLLs are not beside the test)
    assert_eq!(temporal("post_aa=taa\nupscaler=dlss\n"), taa);
    assert_eq!(temporal("post_aa=taa\nupscaler=fsr1\n"), None);
    assert_eq!(temporal("post_aa=taa\ntriple_screen=1\n"), None);
    if !cfg!(target_os = "macos") {
        for api in ["gl", "angle"] {
            let o = of(&format!("post_aa=taa\nmsaa=4\ngraphics_api={api}\n")).render_options();
            assert_eq!((o.temporal, o.msaa), (None, 4), "{api}");
        }
    }
    // (the Vanilla modes take FXAA for it, whatever the settings say of the session's mode)
    for mode in ["vanilla", "vanilla_plus"] {
        let plain = Settings::from_text(&format!("graphics={mode}\npost_aa=taa\n"));
        let o = plain.render_options();
        assert_eq!((o.temporal, o.fxaa), (None, true), "{mode}");
        let asked = crate::startup::SessionSettings { enhanced: true, ..Default::default() };
        assert_eq!(asked.render_options(&plain).temporal, taa);
    }
    let vanilla = crate::startup::SessionSettings::default();
    assert_eq!(vanilla.render_options(&of("post_aa=taa\n")).temporal, None);
    // (it asks for no graphics API and no generated frames)
    let mut s = of("post_aa=taa\nframe_generation=fsr3\n");
    assert_eq!(s.temporal_upscaling(), None);
    assert_eq!(s.frame_generation_kind(), None);
    s.apply_safe_gpu(1);
    assert_eq!((s.post_aa.as_str(), s.temporal()), ("fxaa", None));
}

#[test]
fn the_wheels_tremble_and_its_fade_out_survive_a_save() {
    let d = Settings::default();
    assert_eq!(
        (d.ff_road_vib, d.ff_impact_vib, d.ff_engine_vib, d.ff_fade),
        (1.0, 1.0, 1.0, 0.28)
    );
    let s = Settings {
        ff_road_vib: 1.5,
        ff_impact_vib: 2.0,
        ff_engine_vib: 0.0,
        ff_fade: 0.5,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
    // what the file may hold is held between none and twice as much, and a fade of
    // no more than a second - a number outside is brought back in rather than lost
    let wild = Settings::from_text("ff_road_vib=9\nff_engine_vib=-3\nff_fade=12\n");
    assert_eq!(
        (wild.ff_road_vib, wild.ff_engine_vib, wild.ff_fade),
        (4.0, 0.0, 1.5)
    );
    // a file that says nothing keeps the wheel feeling as it did out of the box
    let old = Settings::from_text("msaa=1\n");
    assert_eq!(
        (old.ff_road_vib, old.ff_engine_vib, old.ff_fade),
        (1.0, 1.0, 0.28)
    );
    // and one that says nonsense is left as it was
    let bad = Settings::from_text("ff_road_vib=loud\nff_fade=\n");
    assert_eq!((bad.ff_road_vib, bad.ff_fade), (1.0, 0.28));
}

/// The wet roads' reflections: high in a file that has none (as they were), the three
/// qualities kept through a save, a word it does not know read as high.
#[test]
fn puddles_round_trip() {
    assert_eq!(Settings::default().puddles, "high");
    assert_eq!(Settings::from_text("version=4\n").puddles, "high");
    for q in ["off", "low", "high"] {
        let s = Settings::from_text(&format!("puddles={q}\n"));
        assert_eq!(Settings::from_text(&s.to_text()).puddles, q);
    }
    assert_eq!(Settings::from_text("puddles=ultra\n").puddles, "high");
}

#[test]
fn vehicle_smoke_setting_round_trips_through_game_and_launcher() {
    assert_eq!(Settings::default().vehicle_smoke, "all");
    for mode in ["all", "player", "off"] {
        let s = Settings::from_text(&format!("vehicle_smoke={mode}\n"));
        assert_eq!(s.vehicle_smoke, mode);
        assert_eq!(Settings::from_text(&s.to_text()).vehicle_smoke, mode);
        let mut launcher = omsi_launcher_lib::settings_from_text(None);
        launcher["vehicle_smoke"] = serde_json::json!(mode);
        let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
        assert_eq!(Settings::from_text(&saved).vehicle_smoke, mode);
        assert_eq!(
            omsi_launcher_lib::settings_from_text(Some(&saved))["vehicle_smoke"],
            mode
        );
    }
    assert_eq!(
        Settings::from_text("vehicle_smoke=unknown\n").vehicle_smoke,
        "all"
    );
    assert_eq!(
        Settings::from_text("vehicle_smoke=PLAYER_ONLY\n").vehicle_smoke,
        "player"
    );
}

/// The arrival announcements of the maps that keep two recordings per stop: off out of the
/// box, and kept through the launcher's writer (the game's Gameplay page turns it on).
#[test]
fn arrival_announcements_are_off_at_first_and_kept() {
    assert!(!Settings::default().auto_announce);
    assert!(!Settings::from_text("version=4\n").auto_announce);
    assert!(Settings::from_text("auto_announce=1\n").auto_announce);
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["auto_announce"], false);
    launcher["auto_announce"] = serde_json::json!(true);
    let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(Settings::from_text(&saved).auto_announce, "{saved}");
    let on = Settings {
        auto_announce: true,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&on.to_text()), on);
}

#[test]
fn quick_actions_settings_round_trip_and_launcher_preservation() {
    let input = "pause_quick_actions=[\"save\",\"camera\"]\n";
    let game = Settings::from_text(input);
    assert_eq!(game.pause_quick_actions, "[\"save\",\"camera\"]");
    assert_eq!(
        Settings::from_text(&game.to_text()).pause_quick_actions,
        game.pause_quick_actions
    );
    let launcher = omsi_launcher_lib::settings_from_text(Some(input));
    let saved = omsi_launcher_lib::settings_to_text(&launcher, Some(input));
    assert_eq!(
        Settings::from_text(&saved).pause_quick_actions,
        game.pause_quick_actions
    );
    let empty = omsi_launcher_lib::settings_from_text(Some("pause_quick_actions=[]\n"));
    assert_eq!(
        Settings::from_text(&omsi_launcher_lib::settings_to_text(&empty, None)).pause_quick_actions,
        "[]"
    );
}

#[test]
fn quick_actions_pending_setting_is_not_lost_when_other_settings_are_saved() {
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    crate::game_lists::apply_pending(
        &mut launcher,
        &[("pause_quick_actions".into(), r#"["world","save"]"#.into())],
    );
    launcher["volume"] = serde_json::json!(0.4);
    let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert_eq!(
        Settings::from_text(&saved).pause_quick_actions,
        r#"["world","save"]"#
    );
    assert_eq!(saved.matches("pause_quick_actions=").count(), 1);
}

#[test]
fn ui_theme_uses_one_setting_and_migrates_the_old_map_switch() {
    assert_eq!(Settings::default().ui_theme, "dark");
    assert_eq!(Settings::from_text("ui_theme=light\n").ui_theme, "light");
    assert_eq!(Settings::from_text("ui_theme=dark\n").ui_theme, "dark");
    assert_eq!(Settings::from_text("ui_theme=neon\n").ui_theme, "dark");
    assert_eq!(Settings::from_text("nav_light=1\n").ui_theme, "light");
    assert_eq!(
        Settings::from_text("nav_light=1\nui_theme=dark\n").ui_theme,
        "dark"
    );
    let mut light = Settings::default();
    light.ui_theme = "light".into();
    let saved = light.to_text();
    assert!(saved.lines().any(|line| line == "ui_theme=light"));
    assert!(!saved.lines().any(|line| line.starts_with("nav_light=")));
    assert_eq!(Settings::from_text(&saved).ui_theme, "light");
}

#[test]
fn ui_theme_light_helper_is_the_only_runtime_boolean_conversion() {
    assert!(!Settings::from_text("ui_theme=dark\n").is_light_theme());
    assert!(Settings::from_text("ui_theme=light\n").is_light_theme());
}

#[test]
fn lamp_shadows_on_by_default_and_round_trip_through_the_launcher() {
    assert!(Settings::from_text("").lamp_shadows);
    let mut ui = omsi_launcher_lib::settings_from_text(None);
    assert!(Settings::from_text(&omsi_launcher_lib::settings_to_text(&ui, None)).lamp_shadows);
    ui["lamp_shadows"] = serde_json::json!(false);
    let game = Settings::from_text(&omsi_launcher_lib::settings_to_text(&ui, None));
    assert!(!game.lamp_shadows);
    assert_eq!(Settings::from_text(&game.to_text()), game);
}

/// The cab wheel's rotation: the bus's own (0) at first and in a file from before it; under 90
/// Automatic, else rounded within 180..=2700, as the launcher reads it; kept through both
/// writers.
#[test]
fn cab_wheel_rotation_defaults_to_the_bus_and_is_clamped() {
    assert_eq!(Settings::default().cab_wheel_rotation, 0);
    assert_eq!(
        Settings::from_text("version=4\nwheel_range=1080\n").cab_wheel_rotation,
        0
    );
    for (text, want) in [
        ("1080", 1080),
        ("0", 0),
        ("89", 0),
        ("-540", 0),
        ("nan", 0),
        ("bogus", 0),
        ("90", 180),
        ("120", 180),
        ("180", 180),
        ("900.4", 900),
        ("2700", 2700),
        ("5000", 2700),
    ] {
        assert_eq!(
            Settings::from_text(&format!("cab_wheel_rotation={text}\n")).cab_wheel_rotation,
            want,
            "{text}"
        );
    }
    let s = Settings {
        cab_wheel_rotation: 1080,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&s.to_text()), s);
    let mut ui = omsi_launcher_lib::settings_from_text(None);
    ui["cab_wheel_rotation"] = serde_json::json!(1080);
    assert_eq!(
        Settings::from_text(&omsi_launcher_lib::settings_to_text(&ui, None)).cab_wheel_rotation,
        1080
    );
}

#[test]
fn passenger_hailing_disabled_for_new_and_legacy_settings() {
    assert!(!Settings::default().passenger_hailing);
    assert!(!Settings::phone().passenger_hailing);
    assert!(!Settings::desktop().passenger_hailing);
    assert!(!Settings::from_text("version=1\n").passenger_hailing);
    assert!(Settings::from_text("passenger_hailing=1\n").passenger_hailing);
    assert!(!Settings::from_text("passenger_hailing=0\n").passenger_hailing);
}

#[test]
fn passenger_hailing_survives_both_settings_writers() {
    let key = "passenger_hailing";
    for phone in [false, true] {
        assert_eq!(
            omsi_launcher_lib::settings_from_text_on(None, phone)[key],
            false
        );
        for on in [false, true, false] {
            let mut settings = Settings::default();
            settings.passenger_hailing = on;
            let native = settings.to_text();
            let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), phone);
            assert_eq!(launcher[key], on);
            let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
            assert_eq!(Settings::from_text(&text).passenger_hailing, on);
            assert_eq!(
                text.lines()
                    .filter(|line| line.starts_with(&format!("{key}=")))
                    .count(),
                1
            );
        }
    }
}

#[test]
fn full_bus_reaction_defaults_off_for_desktop_phone_and_old_settings() {
    assert!(!Settings::desktop().passenger_full_bus_reaction);
    assert!(!Settings::phone().passenger_full_bus_reaction);
    assert!(!Settings::from_text("version=1\n").passenger_full_bus_reaction);
    assert!(Settings::from_text("passenger_full_bus_reaction=1\n").passenger_full_bus_reaction);
    assert!(!Settings::from_text("passenger_full_bus_reaction=0\n").passenger_full_bus_reaction);
    assert!(!Settings::desktop().pax_short_rides_stand);
    assert!(Settings::from_text("pax_short_rides_stand=1\n").pax_short_rides_stand);
    let mut on = Settings::desktop();
    on.pax_short_rides_stand = true;
    assert!(Settings::from_text(&on.to_text()).pax_short_rides_stand);
}
#[test]
fn full_bus_reaction_round_trips_through_both_settings_writers() {
    let key = "passenger_full_bus_reaction";
    for phone in [false, true] {
        for enabled in [false, true, false] {
            let mut settings = Settings::default();
            settings.passenger_full_bus_reaction = enabled;
            let text = settings.to_text();
            let mut ui = omsi_launcher_lib::settings_from_text_on(Some(&text), phone);
            assert_eq!(ui[key], enabled);
            ui[key] = serde_json::json!(enabled);
            let serialized = omsi_launcher_lib::settings_to_text(&ui, Some(&text));
            assert_eq!(
                Settings::from_text(&serialized).passenger_full_bus_reaction,
                enabled
            );
            assert_eq!(
                serialized
                    .lines()
                    .filter(|line| line.starts_with("passenger_full_bus_reaction="))
                    .count(),
                1
            );
        }
    }
}

#[test]
fn graphics_brightness_defaults_clamp_and_roundtrip() {
    let defaults = Settings::from_text("");
    assert_eq!(
        (
            defaults.road_glare,
            defaults.traffic_headlights,
            defaults.nightmap_glow,
            defaults.brightness
        ),
        (1.0, 1.0, 0.0, 1.0)
    );
    let value = Settings::from_text(
        "graphics=enhanced\nroad_glare=0.25\ntraffic_headlights=1.75\nnightmap_glow=2.5\nbrightness=0.6\n",
    );
    assert_eq!((value.road_glare, value.traffic_headlights), (0.25, 1.75));
    assert!((value.nightmap_glow - 2.5).abs() < 0.0001);
    assert!((value.brightness - 0.6).abs() < 0.0001);
    let clamped = Settings::from_text(
        "road_glare=-5\ntraffic_headlights=999\nnightmap_glow=99\nbrightness=99\n",
    );
    assert_eq!((clamped.road_glare, clamped.traffic_headlights), (0.0, 2.0));
    assert_eq!(clamped.nightmap_glow, 4.0);
    assert_eq!(clamped.brightness, 2.0);
    let invalid = Settings::from_text(
        "road_glare=NaN\ntraffic_headlights=inf\nnightmap_glow=NaN\nbrightness=NaN\n",
    );
    assert_eq!((invalid.road_glare, invalid.traffic_headlights), (1.0, 1.0));
    assert_eq!(invalid.nightmap_glow, 0.0);
    assert_eq!(invalid.brightness, 1.0);
    let mut ui = omsi_launcher_lib::settings_from_text(None);
    ui["road_glare"] = serde_json::json!(0.3);
    ui["traffic_headlights"] = serde_json::json!(1.6);
    ui["nightmap_glow"] = serde_json::json!(1.25);
    ui["brightness"] = serde_json::json!(1.75);
    let game = Settings::from_text(&omsi_launcher_lib::settings_to_text(&ui, None));
    assert!((game.road_glare - 0.3).abs() < 0.0001);
    assert!((game.traffic_headlights - 1.6).abs() < 0.0001);
    assert!((game.nightmap_glow - 1.25).abs() < 0.0001);
    assert!((game.brightness - 1.75).abs() < 0.0001);
}

#[test]
fn the_note_kinds_go_round_the_file() {
    let mut s = Settings::desktop();
    (
        s.notes_driving,
        s.notes_script,
        s.notes_trip,
        s.notes_tickets,
        s.notes_tickets_right,
    ) = (false, true, false, true, true);
    s.note_topics[omsi_hud::notes::Topic::View as usize] = false;
    let back = Settings::from_text(&s.to_text());
    assert_eq!(back.note_topics, s.note_topics);
    assert_eq!(
        (
            back.notes_driving,
            back.notes_script,
            back.notes_trip,
            back.notes_tickets,
            back.notes_tickets_right
        ),
        (false, true, false, true, true)
    );
}

/// DLSS's sharpening: 25 % unless set (the fixed amount it had before), kept through the
/// launcher's file and handed to the renderer.
#[test]
fn dlss_sharpness_round_trips_into_renderer() {
    let default = Settings::from_text("");
    assert!((default.dlss_sharpness - omsi_render::DLSS_SHARPEN).abs() < 1e-6);
    assert!((default.render_options().dlss_sharpness - 0.25).abs() < 1e-6);
    let mut ui = omsi_launcher_lib::settings_from_text(None);
    assert!((ui["dlss_sharpness"].as_f64().unwrap() - 0.25).abs() < 1e-6);
    ui["upscaler"] = serde_json::json!("dlss");
    ui["dlss_sharpness"] = serde_json::json!(0.6);
    let game = Settings::from_text(&omsi_launcher_lib::settings_to_text(&ui, None));
    assert!((game.dlss_sharpness - 0.6).abs() < 1e-6);
    assert!((game.render_options().dlss_sharpness - 0.6).abs() < 1e-6);
    assert_eq!(Settings::from_text(&game.to_text()), game);
    assert!((Settings::from_text("dlss_sharpness=7\n").dlss_sharpness - 1.0).abs() < 1e-6);
}

#[test]
fn audio_surround_is_written_on_its_own_line_by_both_writers() {
    let mut s = Settings::desktop();
    assert!(!s.audio_surround);
    s.audio_surround = true;
    let native = s.to_text();
    assert!(
        native.contains("doppler=1\naudio_surround=1\ndriver=1\n"),
        "{native:?}"
    );
    assert!(Settings::from_text(&native).audio_surround);

    let mut ui = omsi_launcher_lib::settings_from_text(None);
    ui["audio_surround"] = serde_json::json!(true);
    let saved = omsi_launcher_lib::settings_to_text(&ui, None);
    assert!(
        saved.contains("doppler=1\naudio_surround=1\ndriver=1\n"),
        "{saved:?}"
    );
    assert!(Settings::from_text(&saved).audio_surround);

    let legacy = omsi_launcher_lib::settings_to_text(&serde_json::json!({}), None);
    assert!(legacy.contains("audio_surround=0\n"), "{legacy:?}");
}

#[test]
fn display_units_and_clock_format_survive_launcher_and_game_saves() {
    for units in ["metric", "uk", "us"] {
        for time_format in ["12h", "24h"] {
            let mut settings = omsi_launcher_lib::settings_from_text(None);
            settings["units"] = serde_json::json!(units);
            settings["time_format"] = serde_json::json!(time_format);
            let saved = omsi_launcher_lib::settings_to_text(&settings, None);
            let game = Settings::from_text(&saved);
            assert_eq!(game.units, units);
            assert_eq!(game.time_format, time_format);
            let loaded = omsi_launcher_lib::settings_from_text(Some(&game.to_text()));
            assert_eq!(loaded["units"], units);
            assert_eq!(loaded["time_format"], time_format);
        }
    }
    assert_eq!(
        Settings::from_text("time_format=invalid\n").time_format,
        "24h"
    );
    assert_eq!(Settings::from_text("").time_format, "24h");
}

#[test]
fn tyre_dust_is_opt_in_and_survives_a_save() {
    assert!(!Settings::default().tyre_dust);
    let on = Settings {
        tyre_dust: true,
        ..Default::default()
    };
    assert!(Settings::from_text(&on.to_text()).tyre_dust);
    assert!(Settings::from_text("tyre_dust=1\n").tyre_dust);
    assert!(!Settings::from_text("tyre_dust=0\n").tyre_dust);
}

/// The `mouse_hold` key is offered in the settings pages and old files must load and be written
/// back unchanged (#2863).
#[test]
fn mouse_hold_is_read_and_written_back() {
    for (text, on) in [("mouse_hold=1\n", true), ("mouse_hold=0\n", false)] {
        assert_eq!(Settings::from_text(text).mouse_hold, on);
        let ui = omsi_launcher_lib::settings_from_text(Some(text));
        assert_eq!(ui["mouse_hold"].as_bool(), Some(on));
        let saved = omsi_launcher_lib::settings_to_text(&ui, Some(text));
        let expected = format!("mouse_hold={}", on as u8);
        assert!(saved.lines().any(|line| line == expected.as_str()));
        assert_eq!(Settings::from_text(&saved).mouse_hold, on);
        assert_eq!(
            omsi_launcher_lib::settings_from_text(Some(&saved))["mouse_hold"].as_bool(),
            Some(on)
        );
    }
    assert!(!Settings::from_text("mouse_hold=off\n").mouse_hold);
}

/// The MileZero volume starts at 80 % and is read within 0..1 (#milezero volume slider).
#[test]
fn the_milezero_volume_is_read_within_its_range() {
    assert_eq!(super::Settings::default().milezero_volume, 0.8);
    assert_eq!(
        super::Settings::from_text("milezero_volume=0.25\n").milezero_volume,
        0.25
    );
    assert_eq!(
        super::Settings::from_text("milezero_volume=3\n").milezero_volume,
        1.0
    );
    assert_eq!(
        super::Settings::from_text("milezero_volume=x\n").milezero_volume,
        0.8
    );
}

/// Arrow keys turn the view and retain it by default; explicit choices survive both
/// the game's and the launcher's settings files.
#[test]
fn the_arrows_view_staying_is_on_at_first_and_kept() {
    let defaults = super::Settings::default();
    assert!(!defaults.arrows_switch_cams);
    assert!(defaults.arrow_look_stays);
    let missing = super::Settings::from_text("");
    assert!(!missing.arrows_switch_cams);
    assert!(missing.arrow_look_stays);
    let launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["arrows_switch_cams"], false);
    assert_eq!(launcher["arrow_look_stays"], true);
    let text = omsi_launcher_lib::settings_to_text(&serde_json::json!({}), None);
    let saved = super::Settings::from_text(&text);
    assert!(!saved.arrows_switch_cams);
    assert!(saved.arrow_look_stays);
    for (switch, stays) in [(false, false), (false, true), (true, false), (true, true)] {
        let text = format!(
            "arrows_switch_cams={}\narrow_look_stays={}\n",
            switch as u8, stays as u8
        );
        let s = super::Settings::from_text(&text);
        let saved = super::Settings::from_text(&s.to_text());
        assert_eq!(saved.arrows_switch_cams, switch);
        assert_eq!(saved.arrow_look_stays, stays);
        let launcher = omsi_launcher_lib::settings_from_text(Some(&text));
        assert_eq!(launcher["arrows_switch_cams"], switch);
        assert_eq!(launcher["arrow_look_stays"], stays);
        let text = omsi_launcher_lib::settings_to_text(&launcher, None);
        let saved = super::Settings::from_text(&text);
        assert_eq!(saved.arrows_switch_cams, switch);
        assert_eq!(saved.arrow_look_stays, stays);
    }
}

/// The mirror panels following the indicators (#3292) are off at first and kept through the
/// game's and the launcher's files.
#[test]
fn the_mirror_panels_following_the_indicators_is_off_at_first_and_kept() {
    assert!(!super::Settings::default().mirror_hud_blinkers);
    let s = super::Settings::from_text("mirror_hud_blinkers=1\n");
    assert!(s.mirror_hud_blinkers);
    assert!(super::Settings::from_text(&s.to_text()).mirror_hud_blinkers);
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["mirror_hud_blinkers"], false);
    launcher["mirror_hud_blinkers"] = serde_json::json!(true);
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(super::Settings::from_text(&text).mirror_hud_blinkers);
}

mod ai_recklessness_tests;
/// The settings this pack adds: sharing our bus, the cheap SSAO.
mod pack_options;
mod triple_hud;

mod ai_parked;
mod character;
