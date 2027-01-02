//! Focused checks that the mouse steering's hold is still an editable option.

use clap::Parser;

use super::{HEADING, ListKind, Move, option_do, toggle_now, toggle_set};

#[test]
fn metar_solar_sync_is_visible_in_graphics_settings_and_independent_of_weather_sync() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    for graphics in ["vanilla", "vanilla_plus", "enhanced"] {
        app.settings.graphics = graphics.into();
        let pages = crate::game_lists::menu_pages::options_pages(&app);
        let graphics = pages
            .iter()
            .find(|page| page.0 == "Advanced graphics")
            .unwrap();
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

/// The simple view: a short Graphics page in order, the essentials of the others, and the way to
/// every setting and back at the end of each page.
#[test]
fn the_simple_view_is_short_and_leads_to_the_advanced_one() {
    use crate::game_lists::settings_view::pages;
    let app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    let simple = pages(&app, true);
    let all = pages(&app, false);
    let titles = |pages: &[super::rows::Page]| pages.iter().map(|p| p.0).collect::<Vec<_>>();
    assert!(!titles(&simple).contains(&"Advanced graphics"));
    let at = titles(&all).iter().position(|t| *t == "Graphics").unwrap();
    assert_eq!(titles(&all)[at + 1], "Advanced graphics");
    for page in &simple {
        let last = page.1.last().map(|row| row.1.as_str());
        assert!(
            last.is_none_or(|id| id == "settings_view advanced"),
            "{}",
            page.0
        );
        assert!(page.1.len() <= 32, "{} has {} rows", page.0, page.1.len());
        let whole = &all.iter().find(|p| p.0 == page.0).unwrap().1;
        assert_eq!(whole.last().is_some(), last.is_some());
        assert!(
            whole
                .last()
                .is_none_or(|row| row.1 == "settings_view simple")
        );
        assert!(whole.len() >= page.1.len());
    }
    let page = |title: &str| &simple.iter().find(|p| p.0 == title).unwrap().1;
    let ids: Vec<_> = page("Graphics").iter().map(|row| row.1.as_str()).collect();
    let place = |id: &str| ids.iter().position(|i| *i == id).expect(id);
    let order = [
        "preset",
        "sel max_fps",
        "level shadows",
        "sel view_distance",
    ];
    assert!(order.map(place).is_sorted(), "{ids:?}");
    assert!(!ids.contains(&"level trees") && !ids.contains(&"sel msaa"));
    let whole = &all.iter().find(|p| p.0 == "Graphics").unwrap().1;
    assert!(whole.iter().any(|row| row.1 == "level trees"));
    let screen = page("Display and memory");
    let twice = |id: &&String| *id != HEADING && *id != "settings_view advanced";
    let mut rows = screen.iter().map(|row| &row.1).filter(twice);
    assert!(rows.all(|id| !ids.contains(&id.as_str())), "{ids:?}");
    for (title, id) in [
        ("Camera", "sel driver_character"),
        ("Display and memory", "triple_screen"),
        ("Display and memory", "fps"),
        ("Interface", "notes_page"),
        ("Interface", "developer_mode"),
    ] {
        assert!(page(title).iter().any(|row| row.1 == id), "{title}: {id}");
    }
}

/// A search looks through every page, and marks what the simple view leaves out.
#[test]
fn a_search_finds_the_settings_of_every_page() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    let kind = ListKind::Options(0);
    assert!(super::settings_view::found(&app, &kind).is_none());
    app.shell.settings_search.page = kind.key();
    app.shell.settings_search.query = "mirror".into();
    let rows = super::settings_view::found(&app, &kind).unwrap();
    for id in ["sel mirror_hud", "sel mirror_size", "volume"] {
        let found = rows
            .iter()
            .filter(|row| row.1.trim_end_matches(super::ADJUST) == id);
        assert_eq!(found.count(), 1, "{id}");
    }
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

/// The launcher's driver, passenger, navigator and touch settings are in the game's menu too,
/// and what the menu writes reads back as the value it set.
#[test]
fn the_launchers_traffic_and_touch_settings_are_in_the_game() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    app.settings.shadows = true;
    app.input.touch.enabled = true;
    let pages = crate::game_lists::menu_pages::options_pages(&app);
    let actions: Vec<&str> = pages
        .iter()
        .flat_map(|p| &p.1)
        .map(|r| r.1.as_str())
        .collect();
    for action in [
        "rear_door_boarding",
        "pax_conductor",
        "ai_reaction",
        "ai_honk_factor",
        "nav_size",
        "sel shadow_distance",
        "touch_steer_calm",
        "touch_hide_with_pad",
        "touch_pedal_length",
        "touch_pedal_deadzone",
        "sel touch_door_mode",
        "touch_on_foot_hud",
    ] {
        assert!(actions.contains(&action), "{action} is not in the menu");
    }
    for (verb, value) in [
        ("ai_reaction", 1.5),
        ("ai_honk_factor", 3.0),
        ("nav_size", 1.4),
        ("touch_pedal_length", 1.25),
        ("touch_pedal_deadzone", 0.2),
    ] {
        let (key, text) = super::options::option_set(&mut app, verb, "", value)
            .unwrap_or_else(|| panic!("{verb} sets nothing"));
        app.settings = crate::settings::Settings::from_text(&format!("{key}={text}\n"));
        let now = super::options::option_now(&app, verb, "").unwrap();
        assert!((now - value).abs() < 1e-4, "{verb}: {now}, not {value}");
    }
}

#[test]
fn the_launchers_vibration_settings_are_in_the_controller_menu() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    let rows = crate::game_controller_menu::items(&app, &ListKind::ControllerDevices(3));
    for (verb, value) in [
        ("ff_road_vib", 0.5),
        ("ff_impact_vib", 2.0),
        ("ff_engine_vib", 4.0),
        ("ff_fade", 1.5),
    ] {
        assert!(
            rows.iter().any(|r| r.1 == verb),
            "{verb} is not in the menu"
        );
        let (key, text) = super::options::option_set(&mut app, verb, "", value)
            .unwrap_or_else(|| panic!("{verb} sets nothing"));
        app.settings = crate::settings::Settings::from_text(&format!("{key}={text}\n"));
        let now = super::options::option_now(&app, verb, "").unwrap();
        assert!((now - value).abs() < 1e-4, "{verb}: {now}, not {value}");
    }
}

#[test]
fn ai_recklessness_is_visible_and_editable_in_game_settings() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    assert_eq!(app.settings.ai_recklessness, 0.0);
    let pages = crate::game_lists::menu_pages::options_pages(&app);
    assert!(
        pages
            .iter()
            .any(|page| { page.1.iter().any(|(_, action)| action == "ai_recklessness") })
    );

    assert!(option_do(&mut app, "ai_recklessness", "", Move::To(1.0)));
    assert_eq!(app.settings.ai_recklessness, 100.0);
}
