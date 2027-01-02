//! Who takes a click of the left mouse button.

use crate::App;
use clap::Parser;
use omsi_sim::ai_traffic::laws::TrafficLaws;
use winit::keyboard::KeyCode;

const LAWS: TrafficLaws = TrafficLaws {
    let_bus_out: false,
    turn_on_red: false,
    all_way_stop: false,
    default_speed_limit_kmh: 50.0,
    speeding_tolerance_kmh: 0.0,
    speeding_tolerance_percentage: 0.0,
    uncapped: true,
};

fn app() -> App {
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.menus.game_menu = None;
    app
}

fn click_at(app: &mut App, x: f32, y: f32) {
    app.input.cursor = (x, y);
    app.on_left(true);
}

fn message(app: &App) -> Option<&str> {
    app.service_msg.as_ref().map(|m| m.0.as_str())
}

/// The card lies over the city map: a click on it is not the map's.
#[test]
fn a_click_on_the_milezero_card_goes_no_further() {
    let mut app = app();
    app.settings.milezero = true;
    app.menus.navigator = Some(omsi_navigator::Navigator::new(
        true,
        0.85,
        "bottom-left",
        &LAWS,
    ));
    app.menus.navigator.as_mut().unwrap().toggle_map();
    app.menus.map_place_from = Some((glam::DVec2::ZERO, [0.0, 0.0]));
    app.input.keys.insert(KeyCode::ControlLeft);
    let mut ui = crate::ui::Ui::new().unwrap();
    ui.mz.rect = Some([0.0, 0.0, 200.0, 100.0]);
    ui.mz.play = Some([10.0, 10.0, 30.0, 30.0]);
    ui.mz.request = Some([40.0, 10.0, 60.0, 30.0]);
    ui.mz.volume = Some([10.0, 60.0, 110.0, 80.0]);
    app.ui = Some(ui);
    let play = app.sound.milezero.want_play;

    click_at(&mut app, 20.0, 20.0);
    assert_eq!(app.sound.milezero.want_play, !play);
    click_at(&mut app, 50.0, 20.0);
    assert_eq!(app.sound.milezero.typing.as_deref(), Some(""));
    click_at(&mut app, 60.0, 70.0);
    assert!(app.sound.milezero.dragging);
    assert_eq!(app.settings.milezero_volume, 0.5);
    click_at(&mut app, 150.0, 50.0);
    assert!(app.menus.map_place_from.is_some(), "the map got the click");

    click_at(&mut app, 300.0, 50.0);
    assert!(app.menus.map_place_from.is_none(), "beside the card");
}

#[test]
fn a_ctrl_click_in_the_map_camera_moves_the_bus_only() {
    let mut app = app();
    app.view = "free".into();
    app.input.keys.insert(KeyCode::ControlLeft);
    click_at(&mut app, 5.0, 5.0);
    assert_eq!(message(&app), None, "no bus to move");

    let v = crate::schedule::tests::script_test_vehicle("", "", "");
    app.player = Some(crate::spawn::test_player(v, vec![]));
    app.menus.game_menu = Some(0);
    click_at(&mut app, 5.0, 5.0);
    assert_eq!(message(&app), None, "the menu is open");
    app.menus.game_menu = None;
    app.on_left(false);
    assert_eq!(message(&app), None, "a release moves nothing");
    click_at(&mut app, 5.0, 5.0);
    assert_eq!(
        message(&app),
        Some("Ctrl+click on the ground to move the bus there")
    );
}

#[test]
fn a_click_beside_the_open_city_map_never_reaches_the_bus() {
    let mut app = app();
    app.menus.navigator = Some(omsi_navigator::Navigator::new(
        true,
        0.85,
        "bottom-left",
        &LAWS,
    ));
    app.menus.map_place_from = Some((glam::DVec2::ZERO, [0.0, 0.0]));
    app.on_left(false);
    assert!(
        app.menus.map_place_from.is_none(),
        "dropped with the map shut"
    );

    app.menus.navigator.as_mut().unwrap().toggle_map();
    app.view = "free".into();
    let v = crate::schedule::tests::script_test_vehicle("", "", "");
    app.player = Some(crate::spawn::test_player(v, vec![]));
    app.input.keys.insert(KeyCode::ControlLeft);
    click_at(&mut app, 5.0, 5.0);
    assert_eq!(message(&app), None);
}

/// The cursor is the steering wheel then, and lies over some switch or other.
#[test]
fn a_click_while_the_mouse_steers_a_moving_bus_works_no_switch() {
    let mut app = app();
    let v = crate::schedule::tests::script_test_vehicle("", "", "");
    app.player = Some(crate::spawn::test_player(v, vec![]));
    app.view = "driver".into();
    app.input.mouse_drive = true;
    for (kmh, kept) in [(0.0, false), (30.0, true), (-10.0, true)] {
        app.input.mouse_kmh = kmh;
        assert_eq!(app.click_belongs_to_steering(), kept, "{kmh} km/h");
    }
    app.input.mouse_look = true;
    assert!(!app.click_belongs_to_steering(), "looking round");
    app.input.mouse_look = false;
    app.input.mouse_drive = false;
    assert!(!app.click_belongs_to_steering(), "steering with the keys");
}
