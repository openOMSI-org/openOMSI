use super::*;
use clap::Parser;

#[test]
fn websocket_server_menu_offers_the_players_tour_controls() {
    for target in [
        "https://localhost",
        "http://localhost",
        "wss://localhost/ws",
        "ws://localhost/ws",
    ] {
        let args = Args::parse_from(["openomsi", "--lan-join", target]);
        let menu = game_menu_for(&args);
        assert!(menu.contains(&("duty", "Line and tour...")), "{target}");
        assert!(menu.contains(&("endduty", "End the tour")), "{target}");
        assert!(menu.contains(&("quit", "Leave the server")), "{target}");
        for local_only in ["save", "saveslot", "load", "skipstop"] {
            assert!(
                !menu.iter().any(|(id, _)| *id == local_only),
                "{target}: {local_only}"
            );
        }
    }
}

#[test]
fn solo_and_udp_menus_keep_their_existing_actions() {
    for extra in [vec![], vec!["--lan-join", "127.0.0.1:27015"]] {
        let args = Args::parse_from(std::iter::once("openomsi").chain(extra));
        let menu = game_menu_for(&args);
        assert_eq!(menu, &GAME_MENU);
        assert!(menu.contains(&("duty", "Line and tour...")));
        assert!(menu.contains(&("endduty", "End the tour")));
        assert!(menu.contains(&("quit", "End the session")));
    }
}

#[test]
fn opening_pause_settings_enters_the_searchable_settings_page() {
    let args = Args::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, crate::settings::Settings::default());
    app.menus.game_menu = Some(0);

    app.switch_pause_category(crate::shell::pause::navigation::Category::Settings);

    assert_eq!(
        app.shell.pause_category,
        crate::shell::pause::navigation::Category::Settings
    );
    assert_eq!(
        app.menus.list_kind,
        Some(crate::game_lists::ListKind::Options(0))
    );
    assert_eq!(
        app.menus
            .game_menu
            .and_then(|index| app.game_menu_items().get(index).map(|line| line.0)),
        Some("options")
    );
}

#[test]
fn camera_quick_action_opens_the_camera_settings_page() {
    let args = Args::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, crate::settings::Settings::default());

    assert!(app.game_menu_action("camera"));

    let Some(crate::game_lists::ListKind::Options(tab)) = app.menus.list_kind else {
        panic!("camera shortcut should open the options window");
    };
    let (pages, _) = crate::game_lists::page_titles(&app, &crate::game_lists::ListKind::Options(0))
        .expect("options page titles");
    assert_eq!(pages[tab], "Camera");
    assert_eq!(
        app.shell.pause_category,
        crate::shell::pause::navigation::Category::Settings
    );
}

#[test]
fn opening_vehicle_and_world_category_enters_the_combined_settings_page() {
    let args = Args::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, crate::settings::Settings::default());
    app.menus.game_menu = Some(0);

    app.switch_pause_category(crate::shell::pause::navigation::Category::World);

    assert_eq!(
        app.shell.pause_category,
        crate::shell::pause::navigation::Category::World
    );
    assert_eq!(
        app.menus.list_kind,
        Some(crate::game_lists::ListKind::World(0))
    );
    assert_eq!(
        app.menus
            .game_menu
            .and_then(|index| app.game_menu_items().get(index).map(|line| line.0)),
        Some("world")
    );
}

#[test]
fn vehicle_and_world_entries_open_the_same_combined_settings_list() {
    for id in ["vehicle", "world"] {
        let args = Args::parse_from(["openomsi"]);
        let mut app = crate::assemble_app(args, crate::settings::Settings::default());
        assert!(app.game_menu_action(id));
        assert_eq!(
            app.menus.list_kind,
            Some(crate::game_lists::ListKind::World(0))
        );
    }
}

#[test]
fn combined_settings_keep_vehicle_display_and_time_format_preferences() {
    let args = Args::parse_from(["openomsi"]);
    let app = crate::assemble_app(args, crate::settings::Settings::default());

    let (world_pages, _) =
        crate::game_lists::page_titles(&app, &crate::game_lists::ListKind::World(0))
            .expect("combined vehicle and world settings have pages");
    let display_page = world_pages
        .iter()
        .position(|title| title == "Display and driver")
        .expect("main's vehicle display page remains in the combined settings");
    let display_rows =
        crate::game_lists::items(&app, &crate::game_lists::ListKind::World(display_page));
    assert!(!display_rows.is_empty());

    let (option_pages, _) =
        crate::game_lists::page_titles(&app, &crate::game_lists::ListKind::Options(0))
            .expect("game settings have pages");
    let interface_page = option_pages
        .iter()
        .position(|title| title == "Interface")
        .expect("the interface settings page exists");
    let interface_rows =
        crate::game_lists::items(&app, &crate::game_lists::ListKind::Options(interface_page));
    assert!(
        interface_rows
            .iter()
            .any(|(_, action)| action == "sel time_format")
    );
}

#[test]
fn vehicle_selection_back_returns_to_combined_vehicle_and_world_settings() {
    let args = Args::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, crate::settings::Settings::default());
    app.menus.game_menu = Some(0);
    app.open_list(crate::game_lists::ListKind::PlaceMaker);
    let back = app
        .menus
        .admin_list
        .as_ref()
        .and_then(|rows| rows.iter().position(|row| row.1 == "back"))
        .expect("vehicle selection has a back row");

    app.chooser_pick(back);

    assert_eq!(
        app.menus.list_kind,
        Some(crate::game_lists::ListKind::World(0))
    );
}

#[test]
fn livery_selection_back_returns_to_combined_vehicle_and_world_settings() {
    let args = Args::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, crate::settings::Settings::default());
    app.menus.game_menu = Some(0);
    app.open_list(crate::game_lists::ListKind::PlaceLivery(
        "missing-bus".into(),
    ));
    let back = app
        .menus
        .admin_list
        .as_ref()
        .and_then(|rows| rows.iter().position(|row| row.1 == "back"))
        .expect("livery selection has a back row");

    app.chooser_pick(back);

    assert_eq!(
        app.menus.list_kind,
        Some(crate::game_lists::ListKind::World(0))
    );
}

#[test]
fn hof_selection_back_returns_to_combined_vehicle_and_world_settings() {
    let args = Args::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, crate::settings::Settings::default());
    app.menus.game_menu = Some(0);
    app.open_list(crate::game_lists::ListKind::PlaceHof(
        "missing-bus".into(),
        "paint".into(),
    ));
    let back = app
        .menus
        .admin_list
        .as_ref()
        .and_then(|rows| rows.iter().position(|row| row.1 == "back"))
        .expect("HOF selection has a back row");

    app.chooser_pick(back);

    assert_eq!(
        app.menus.list_kind,
        Some(crate::game_lists::ListKind::World(0))
    );
}

#[test]
fn vehicle_world_subpages_all_return_to_combined_settings() {
    let args = Args::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, crate::settings::Settings::default());
    let subpages = [
        crate::game_lists::ListKind::Drivers,
        crate::game_lists::ListKind::Numbers,
        crate::game_lists::ListKind::Liveries,
        crate::game_lists::ListKind::SwitchTo,
        crate::game_lists::ListKind::Destinations,
        crate::game_lists::ListKind::RouteNumbers,
        crate::game_lists::ListKind::Hofs,
        crate::game_lists::ListKind::Spots,
        crate::game_lists::ListKind::PlaceMaker,
        crate::game_lists::ListKind::PlaceType("maker".into()),
        crate::game_lists::ListKind::PlaceLivery("bus".into()),
        crate::game_lists::ListKind::PlaceHof("bus".into(), "paint".into()),
    ];

    for kind in subpages {
        assert_eq!(
            crate::game_lists::run(&mut app, &kind, "back"),
            Some(crate::game_lists::ListKind::World(0)),
            "back from {kind:?} should reopen combined vehicle and world settings"
        );
    }
}
