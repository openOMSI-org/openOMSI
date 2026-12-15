//! Focused checks that the mouse steering's hold is still an editable option.

use clap::Parser;

use super::{Move, option_do, toggle_now, toggle_set};

#[test]
fn metar_solar_sync_is_visible_in_graphics_settings_and_independent_of_weather_sync() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    for graphics in ["vanilla", "vanilla_plus", "enhanced"] {
        app.settings.graphics = graphics.into();
        let pages = crate::game_lists::menu_pages::options_pages(&app);
        let graphics = pages.iter().find(|page| page.0 == "Graphics").unwrap();
        assert!(
            graphics
                .1
                .iter()
                .any(|(_, action)| action == "metar_sun_sync")
        );
    }
    assert_eq!(toggle_now(&app, "metar_sun_sync"), Some(false));
    assert_eq!(
        toggle_set(&mut app, "metar_sun_sync", true),
        Some(("metar_sun_sync", "1".into()))
    );
    assert_eq!(toggle_now(&app, "metar_sun_sync"), Some(true));
    assert!(!app.settings.metar_sync);
    assert_eq!(
        toggle_set(&mut app, "metar_sun_sync", false),
        Some(("metar_sun_sync", "0".into()))
    );
}

/// `mouse_hold` changes the cursor's hold and is offered in the driving options (#2863).
#[test]
fn mouse_hold_is_an_editable_option() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    app.settings.mouse_hold = true;
    assert_eq!(toggle_now(&app, "mouse_hold"), Some(true));
    assert_eq!(
        toggle_set(&mut app, "mouse_hold", false),
        Some(("mouse_hold", "0".to_string()))
    );
    assert!(!app.settings.mouse_hold);
    assert!(option_do(&mut app, "mouse_hold", "", Move::Next));
    assert!(app.settings.mouse_hold);
}

#[test]
fn controls_settings_link_opens_keyboard_and_controller_setup() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    let pages = crate::game_lists::menu_pages::options_pages(&app);
    let controls_tab = pages.iter().position(|page| page.0 == "Controls").unwrap();
    assert!(
        pages[controls_tab]
            .1
            .iter()
            .any(|(_, action)| action == "controls")
    );
    assert_eq!(
        super::run_move(
            &mut app,
            &super::ListKind::Options(controls_tab),
            "controls",
            super::Move::Next,
        ),
        Some(super::ListKind::Controls)
    );
    let binding_actions: Vec<_> = super::items(&app, &super::ListKind::Controls)
        .into_iter()
        .map(|(_, action)| action)
        .collect();
    assert!(binding_actions.iter().any(|action| action == "keyboard"));
    assert!(binding_actions.iter().any(|action| action == "controllers"));
}
