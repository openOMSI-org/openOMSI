//! What the menu's lists hold and where a chosen line leads, for a few states of the game.

use super::*;
use clap::Parser;

fn app() -> App {
    crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default())
}

fn joined_client() -> App {
    let mut app = app();
    let mut lan = omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap();
    lan.role = omsi_net::Role::Client;
    app.net.lan = Some(lan);
    app
}

fn bus_with_termini() -> App {
    let mut v = crate::schedule::tests::script_test_vehicle(
        "",
        "IBIS_LinieKurs\nIBIS_TerminusCode\n",
        "SetLineTo\nMatrix_Nr\nnumber\n",
    );
    v.host.hof = Some(std::sync::Arc::new(omsi_vehicle::Hof {
        termini: [(211, "Rathaus"), (305, "Krankenhaus")]
            .into_iter()
            .map(|(code, name)| omsi_vehicle::hof::Terminus {
                code,
                texture_id: name.into(),
                strings: vec![name.to_uppercase()],
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }));
    let mut app = app();
    app.player = Some(crate::spawn::test_player(v, vec![]));
    app
}

fn actions(rows: &[(String, String)]) -> Vec<&str> {
    rows.iter().map(|r| r.1.as_str()).collect()
}

fn page(app: &App, title: &str) -> String {
    let pages = menu_pages::world_pages(app);
    let rows = &pages.iter().find(|p| p.0 == title).unwrap().1;
    actions(rows).join("|")
}

fn listed(app: &App, kind: ListKind) -> String {
    items(app, &kind)
        .into_iter()
        .map(|(label, action)| format!("{label} = {action}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_world_pages_follow_who_sets_the_clock_and_the_weather() {
    const CLOCK: &str = "#|time_sync|time_edit|hour|minute|#|clock_shift -3600|clock_shift -600|clock_shift -60|clock_shift -1|clock_shift 1|clock_shift 60|clock_shift 600|clock_shift 3600|#|clock_set 21600|clock_set 43200|clock_set 64800|clock_set 82800|#|date|";
    crate::with_test_language("ENG", || {
        let mut own = app();
        let time = page(&own, "Time");
        assert!(
            time.starts_with(CLOCK) && time.ends_with("|#|speed"),
            "{time}"
        );
        assert_eq!(
            page(&own, "Weather"),
            "#|metar_sync|metar_sun_sync|metar_src|metar_icao_edit|metar_once|#|weather|weather_custom|precipkind|wet|snow_cover|snow_road|humidity"
        );
        assert_eq!(page(&own, "Traffic and people"), "#|pax");
        assert_eq!(page(&own, "Tools"), "editor");

        own.session.weather = Some(crate::weather_setup::load_weather(&own.args));
        assert_eq!(
            page(&own, "Weather"),
            "#|metar_sync|metar_sun_sync|metar_src|metar_icao_edit|metar_once|#|weather|weather_custom|cloud_cover|visibility|precipkind|rain_amt|wet|snow_cover|snow_road|#|temp|humidity|#|wind_speed|wind_dir"
        );
        own.settings.metar_sync = true;
        own.settings.time_sync = true;
        assert_eq!(page(&own, "Time"), "#|time_sync|#|noop");
        assert_eq!(
            page(&own, "Weather"),
            "#|metar_sync|metar_sun_sync|metar_src|metar_icao_edit|metar_refresh"
        );

        let client = joined_client();
        for title in ["Time", "Weather", "Tools"] {
            assert_eq!(page(&client, title), "", "{title}");
        }
        assert_eq!(page(&client, "Traffic and people"), "#|pax");
    });
}

#[test]
fn a_list_shows_its_lines_or_says_why_it_is_empty() {
    crate::with_test_language("ENG", || {
        let empty = app();
        for (kind, rows) in [
            (
                ListKind::Lines,
                "No timetable on this map = back\nBack = back",
            ),
            (ListKind::Tours("1".into(), None), "Back = back"),
            (
                ListKind::SwitchTo,
                "There is no other vehicle to drive = back\nBack = back",
            ),
            (
                ListKind::Spots,
                "This map has no entry points = back\nBack = back",
            ),
            (
                ListKind::Numbers,
                "This bus has no list of fleet numbers = back\nBack = back",
            ),
            (
                ListKind::Destinations,
                "Search... = search\nThis bus has no depot file (.hof) with destinations = back\nBack = back",
            ),
            (
                ListKind::RouteNumbers,
                "Type a route number... = route_type\nNo route numbers in the depot file or the timetable = back\nBack = back",
            ),
        ] {
            assert_eq!(listed(&empty, kind), rows);
        }
        let mut bus = bus_with_termini();
        assert_eq!(
            listed(&bus, ListKind::Destinations),
            "Search... = search\nRoute number: -... = routes\n211  Rathaus = dest 0\n305  Krankenhaus = dest 1\nBack = back"
        );
        bus.menus.menu_search = "rat".into();
        assert_eq!(
            listed(&bus, ListKind::Destinations),
            "Search...: rat = search\n211  Rathaus = dest 0\nBack = back"
        );
    });
}

#[test]
fn the_vehicles_to_place_stand_under_their_manufacturers() {
    crate::with_test_language("ENG", || {
        let mut app = app();
        for (name, file, maker, ty) in [
            ("SD200", "a.bus", "MAN", "SD_200"),
            ("SD202", "b.bus", "MAN", "SD_202"),
            ("O405", "c.bus", "Mercedes", ""),
            ("X", "d.bus", "", ""),
        ] {
            app.menus.vehicle_list.push((name.into(), file.into()));
            app.menus
                .vehicle_meta
                .insert(file.into(), (maker.into(), ty.into()));
        }
        assert_eq!(
            listed(&app, ListKind::PlaceMaker),
            "Search... = search\nMAN  (2 models) = maker man\nMercedes  |  O405 = bus c.bus\nUnknown manufacturer  |  X = bus d.bus\nBack = back"
        );
        assert_eq!(
            listed(&app, ListKind::PlaceType("man".into())),
            "Search... = search\nSD = #\n200 = bus a.bus\n202 = bus b.bus\nBack = back"
        );
        app.menus.menu_search = "sd".into();
        assert_eq!(
            listed(&app, ListKind::PlaceMaker),
            "Search...: sd = search\nMAN  |  SD 200 = bus a.bus\nMAN  |  SD 202 = bus b.bus\nBack = back"
        );
    });
}

#[test]
fn a_line_leads_to_the_next_list() {
    let mut app = app();
    let s = |t: &str| t.to_string();
    for (kind, action, next) in [
        (ListKind::Controls, "keyboard", Some(ListKind::Keyboard(0))),
        (
            ListKind::Controls,
            "controllers",
            Some(ListKind::ControllerDevices(0)),
        ),
        (ListKind::Keyboard(1), "key_events", Some(ListKind::Events)),
        (ListKind::Keyboard(1), "back", Some(ListKind::Controls)),
        (ListKind::Events, "back", Some(ListKind::Keyboard(0))),
        (
            ListKind::Lines,
            "line 5",
            Some(ListKind::Tours(s("5"), None)),
        ),
        (ListKind::Lines, "mine", Some(ListKind::Lines)),
        (ListKind::Tours(s("5"), None), "back", Some(ListKind::Lines)),
        (
            ListKind::PlaceMaker,
            "maker man",
            Some(ListKind::PlaceType(s("man"))),
        ),
        (
            ListKind::PlaceMaker,
            "bus a.bus",
            Some(ListKind::PlaceLivery(s("a.bus"))),
        ),
        (
            ListKind::PlaceType(s("man")),
            "bus a.bus",
            Some(ListKind::PlaceLivery(s("a.bus"))),
        ),
        (
            ListKind::PlaceLivery(s("a")),
            "livery red",
            Some(ListKind::PlaceHof(s("a"), s("red"))),
        ),
        (
            ListKind::PlaceHof(s("a"), s("red")),
            "placehof x.hof",
            Some(ListKind::PlacePlate(s("a"), s("red"), s("x.hof"))),
        ),
        (
            ListKind::Destinations,
            "routes",
            Some(ListKind::RouteNumbers),
        ),
        (ListKind::Destinations, "dest 0", None),
        (ListKind::Hofs, "back", None),
        (ListKind::AdminClassic, "back", Some(ListKind::Admin)),
        (ListKind::World(1), "noop", Some(ListKind::World(1))),
        (ListKind::World(1), "preset", Some(ListKind::World(1))),
        (
            ListKind::Vehicle(0),
            "bus_font_fallback",
            Some(ListKind::Vehicle(0)),
        ),
    ] {
        assert_eq!(run(&mut app, &kind, action), next, "{kind:?} {action}");
    }
}

#[test]
fn a_line_with_a_field_starts_typing_only_when_chosen() {
    let mut app = app();
    let options = ListKind::Options(0);
    let stays = |app: &mut App, kind: &ListKind, action: &str, mv: Move| {
        assert_eq!(
            run_move(app, kind, action, mv).as_ref(),
            Some(kind),
            "{action}"
        );
    };
    stays(&mut app, &options, "ws_host_2_edit", Move::Inc);
    assert_eq!(app.menus.menu_edit_ws_host, None, "an arrow types nothing");
    for (n, action) in ["ws_host_1_edit", "ws_host_2_edit", "ws_host_3_edit"]
        .into_iter()
        .enumerate()
    {
        stays(&mut app, &options, action, Move::Next);
        assert_eq!(app.menus.menu_edit_ws_host, Some(n));
    }
    stays(&mut app, &ListKind::World(1), "metar_icao_edit", Move::Next);
    assert!(app.menus.menu_edit_icao && app.menus.menu_edit_ws_host.is_none());
    stays(
        &mut app,
        &ListKind::Vehicle(0),
        "custom_number_edit",
        Move::Next,
    );
    assert!(app.menus.menu_edit_number);
    stays(&mut app, &ListKind::Keyboard(1), "keybind g 3", Move::Dec);
    assert_eq!(app.menus.key_capture, None);
    stays(&mut app, &ListKind::Keyboard(1), "keybind g 3", Move::Next);
    assert_eq!(app.menus.key_capture, Some((true, 3)));
    app.menus.menu_edit = None;
    stays(&mut app, &ListKind::RouteNumbers, "route_type", Move::Next);
    assert_eq!(app.menus.menu_edit.as_deref(), Some(""));
    assert_eq!(run(&mut app, &ListKind::RouteNumbers, "route_type"), None);
    assert_eq!(app.menus.menu_edit, None);
}
