//! Who takes a click of the left mouse button.

use crate::App;
use clap::Parser;
use winit::keyboard::KeyCode;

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
    app.menus.navigator = Some(omsi_navigator::Navigator::new(true, 0.85, "bottom-left"));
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
    app.menus.navigator = Some(omsi_navigator::Navigator::new(true, 0.85, "bottom-left"));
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

/// With a panel open in a headset the pointer is on the panel, not on the switch behind it.
#[test]
fn an_open_panel_in_a_headset_keeps_the_mouse_off_the_cab() {
    let mut app = app();
    let v = crate::schedule::tests::script_test_vehicle("", "", "");
    app.player = Some(crate::spawn::test_player(v, vec![]));
    crate::app::TEST_HEADSET.set(true);
    app.input.keys.insert(KeyCode::ControlLeft);
    for open in [true, false] {
        app.quick_menu_key();
        app.frame_game_panels(0.0, [0.0, 0.0, 1280.0, 720.0]);
        assert_eq!(app.vr_cab_covered(), open);

        app.view = "free".into();
        click_at(&mut app, 5.0, 5.0);
        assert_eq!(message(&app).is_none(), open, "the click");

        app.menus.hover_hand = true;
        app.vr_cab_covered().then(|| app.update_hover());
        assert_eq!(app.menus.hover_hand, !open, "the switch's name");

        app.view = "outside".into();
        app.input.keys.clear();
        let far = app.cam.orbit_dist(app.player.as_ref());
        app.wheel(1.0);
        assert_eq!(
            app.cam.orbit_dist(app.player.as_ref()) == far,
            open,
            "the wheel"
        );
        app.input.keys.insert(KeyCode::ControlLeft);
    }
    crate::app::TEST_HEADSET.set(false);
}
