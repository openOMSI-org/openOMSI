use super::*;
use serde_json::json;

#[test]
fn closing_settings_with_a_new_frame_limit_offers_apply_or_cancel() {
    const CHILD: &str = "OPENOMSI_FRAME_LIMIT_TEST_CHILD";
    const TEST: &str = "game_lists::graphics::graphics_confirm_tests::closing_settings_with_a_new_frame_limit_offers_apply_or_cancel";
    if std::env::var_os(CHILD).is_none() {
        let home =
            std::env::temp_dir().join(format!("openomsi-frame-limit-{}", std::process::id()));
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST])
            .env(CHILD, "1")
            .env_remove("HOME")
            .env_remove("OMSI_CONTENT")
            .env("USERPROFILE", &home)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&home);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    use clap::Parser;
    use winit::keyboard::KeyCode;

    let routes: [(&str, fn(&mut App)); 3] = [
        ("Resume", |app| assert!(app.game_menu_action("resume"))),
        ("menu toggle", |app| assert!(app.game_action("open_menu"))),
        ("Escape from Options", |app| {
            app.chooser_key(KeyCode::Escape)
        }),
    ];
    let options = ListKind::Options(0);
    for (route, request_close) in routes {
        for (apply, expected) in [(false, 60), (true, 45)] {
            let mut saved = omsi_launcher_lib::get_settings().unwrap();
            saved["max_fps"] = json!(60);
            omsi_launcher_lib::save_settings(&saved).unwrap();
            let mut app =
                crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
            app.settings.max_fps = 60;
            app.perf.min_fps.lowered = vec![omsi_launcher_lib::optimise::Step {
                key: "ssao",
                to: json!(false),
                apply: omsi_launcher_lib::optimise::Apply::Now,
            }];
            app.open_game_menu();
            app.open_list(options.clone());
            dropdown_apply(&mut app, "pick max_fps 45");
            assert_eq!(app.settings.max_fps, 45, "{route}");
            assert_eq!(omsi_launcher_lib::get_settings().unwrap()["max_fps"], 60);
            // (no menu row applies or discards any more, on any options tab)
            for tab in 0..12 {
                assert!(
                    items(&app, &ListKind::Options(tab))
                        .iter()
                        .all(|(_, a)| a != "graphics_apply" && a != "graphics_discard"),
                    "{route}"
                );
            }

            request_close(&mut app);
            assert_eq!(app.menus.graphics_popup, Some(true), "{route}");
            assert_eq!(app.menus.list_kind, Some(options.clone()), "{route}");
            assert!(app.menus.game_menu.is_some(), "{route}");
            // (keep editing: popup gone, the edit still pending)
            dismiss_graphics_popup(&mut app);
            assert!(app.menus.graphics_popup.is_none(), "{route}");
            assert!(app.menus.graphics_before.is_some(), "{route}");
            assert_eq!(app.settings.max_fps, 45, "{route}");

            request_close(&mut app);
            assert_eq!(app.menus.graphics_popup, Some(true), "{route}");
            graphics_popup_choice(&mut app, apply);
            assert!(app.menus.graphics_popup.is_none(), "{route}");
            assert!(app.menus.game_menu.is_none(), "{route}: the choice resumes");
            assert!(
                app.menus.chooser.is_none(),
                "{route}: no list left over the game"
            );
            assert!(
                app.menus.list_kind.is_none(),
                "{route}: no list left over the game"
            );
            assert_eq!(app.settings.max_fps, expected, "{route}: apply={apply}");
            if !apply {
                assert_eq!(app.perf.min_fps.lowered.len(), 1, "{route}: the steps stay");
            }
            if apply {
                assert!(matches!(
                    app.menus.graphics_apply,
                    Some(GraphicsApply::Queued)
                ));
                assert!(app.menus.graphics_before.is_some());
                assert_eq!(omsi_launcher_lib::get_settings().unwrap()["max_fps"], 60);
                // Complete the asynchronous handoff without creating a GPU or event loop.
                finish_graphics_apply(&mut app);
                assert!(app.menus.graphics_apply.is_none());
                assert!(app.menus.graphics_before.is_none());
            } else {
                assert!(app.menus.graphics_apply.is_none());
            }
            assert_eq!(
                omsi_launcher_lib::get_settings().unwrap()["max_fps"],
                expected,
                "{route}: apply={apply}"
            );
        }
    }

    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.settings.max_fps = 45;
    app.paused = false;
    app.open_game_menu();
    app.open_list(options.clone());
    dropdown_apply(&mut app, "pick max_fps 60");
    assert_eq!(app.settings.max_fps, 60);

    app.close_game_menu();
    assert!(app.menus.game_menu.is_none());
    assert_eq!(app.menus.list_kind, Some(options));
    assert!(app.menus.graphics_before.is_none());
    assert!(!app.paused);
    assert_eq!(app.settings.max_fps, 45);
    assert_eq!(omsi_launcher_lib::get_settings().unwrap()["max_fps"], 45);

    app.settings.seat = [0.1, 0.2, 0.3];
    app.settings.ssao = true;
    app.perf.min_fps.lowered = vec![omsi_launcher_lib::optimise::Step {
        key: "ssao",
        to: json!(false),
        apply: omsi_launcher_lib::optimise::Apply::Now,
    }];
    apply_lowered(&mut app);
    assert!(!app.settings.ssao, "the step is laid over");
    assert_eq!(
        app.settings.seat,
        [0.1, 0.2, 0.3],
        "the driver's seat stays"
    );
}

#[test]
fn cancellation_restores_graphics_without_undoing_gameplay_settings() {
    let old = json!({"graphics":"enhanced", "msaa":2, "road_glare":0.35, "language":"PTB", "passenger_hailing":false});
    let mut edited = json!({"graphics":"vanilla", "msaa":8, "road_glare":1.6, "language":"ENG", "passenger_hailing":true});
    overlay(&mut edited, &old);
    assert_eq!(edited["graphics"], "enhanced");
    assert_eq!(edited["msaa"], 2);
    assert_eq!(edited["road_glare"], 0.35);
    assert_eq!(edited["language"], "ENG");
    assert_eq!(edited["passenger_hailing"], true);
}

#[test]
fn rebuild_preserves_active_renderer_mode_and_device_formats() {
    let mut settings =
        crate::settings::Settings::from_text("graphics=enhanced\nray_tracing=1\nmsaa=8\n");
    let active = omsi_render::RenderOptions {
        no_enhanced: true,
        gpu_texture_compression: false,
        compress_textures: false,
        max_scene: Some((1280, 720)),
        ..Default::default()
    };
    let session = crate::startup::SessionSettings::default();
    let result = session_graphics_options(&session, &settings, active);
    assert!(result.no_enhanced);
    assert!(
        !result.ray_tracing,
        "Vanilla+ cannot acquire Enhanced+ while playing"
    );
    assert!(!result.gpu_texture_compression);
    assert!(!result.compress_textures);
    assert_eq!(result.max_scene, Some((1280, 720)));

    settings.msaa = 2;
    let enhanced = crate::startup::SessionSettings {
        enhanced: true,
        ..session
    };
    let result = session_graphics_options(&enhanced, &settings, active);
    assert_eq!(
        result.msaa, 2,
        "MSAA is an option that can be rebuilt in-game"
    );
}
#[test]
fn a_window_whose_render_options_did_not_change_is_not_rebuilt() {
    let settings = crate::settings::Settings::from_text("");
    let session = crate::startup::SessionSettings::default();
    let active = omsi_render::RenderOptions {
        in_window: true,
        ..session.render_options(&settings)
    };
    assert_eq!(
        session_graphics_options(&session, &settings, active),
        active
    );
}

#[test]
fn classic_texture_policy_stays_fixed_until_restart() {
    let settings = crate::settings::Settings::from_text("graphics=vanilla\n");
    let classic = crate::startup::SessionSettings {
        classic: true,
        ..Default::default()
    };
    let active = classic.render_options(&settings);
    assert!(active.classic_only);
    let changed = crate::settings::Settings::from_text("graphics=vanilla_plus\n");
    assert!(session_graphics_options(&classic, &changed, active).classic_only);
    let plus = crate::startup::SessionSettings::default();
    assert!(!plus.render_options(&changed).classic_only);
    let enhanced = crate::startup::SessionSettings {
        enhanced: true,
        ..classic
    };
    assert!(!enhanced.render_options(&settings).classic_only);
}
