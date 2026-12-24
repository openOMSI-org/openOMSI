use super::*;
use crate::journey::TripSummary;
use clap::Parser;
use winit::keyboard::KeyCode;

fn app_with_report() -> App {
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.menus.game_panels.trip = Some(TripReport::new(TripSummary::default(), true));
    app
}

#[test]
fn the_report_has_the_mouse_and_waits_behind_the_menu() {
    let mut app = app_with_report();
    assert!(app.shell_takes_mouse());
    assert!(!app.game_panel_click(true), "the cards' clicks are off");
    app.menus.game_menu = Some(0);
    assert!(!app.trip_report_shown());
    app.menus.game_menu = None;
    assert!(app.trip_report_shown());
}

#[test]
fn escape_and_enter_close_the_report() {
    for key in [KeyCode::Escape, KeyCode::Enter] {
        let mut app = app_with_report();
        assert!(app.game_panel_key(key, None));
        assert!(app.menus.game_panels.trip.is_none());
        assert!(!app.shell_takes_mouse());
    }
}
