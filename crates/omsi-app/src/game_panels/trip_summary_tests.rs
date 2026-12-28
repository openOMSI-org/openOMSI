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

#[test]
fn a_plugin_that_stops_takes_its_rows_out_of_the_report() {
    let plugins = omsi_plugin::Plugins::default();
    for owner in [1, 2] {
        let rows = vec![("Red light".to_string(), "135 €".to_string())];
        let mut ui = plugins.ui.borrow_mut();
        ui.set_trip_rows(owner, &format!("Plugin {owner}"), rows)
            .unwrap();
    }
    assert_eq!(added(Some(&plugins)).len(), 2);
    plugins.ui.borrow_mut().remove_owner(1);
    let left = added(Some(&plugins));
    assert_eq!((left.len(), left[0].title.as_str()), (1, "Plugin 2"));
    assert!(added(None).is_empty());
}
