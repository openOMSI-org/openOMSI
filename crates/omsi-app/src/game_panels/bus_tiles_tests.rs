use super::*;
use crate::game_panels::quick_menu;
use winit::keyboard::KeyCode as K;

fn app_with(script: &str, vars: &str) -> App {
    let args = <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, Default::default());
    let bus = crate::schedule::tests::script_test_vehicle(script, vars, "");
    app.player = Some(crate::spawn::test_player(bus, vec![]));
    app
}

#[test]
fn the_kneeling_trigger_is_found_under_the_names_buses_give_it() {
    let found = |names: &[&str]| {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        kneel(&names).cloned()
    };
    assert_eq!(
        found(&[
            "cp_autokneel_toggle",
            "cp_kneeling_toggle_off",
            "cp_kneeling_toggle"
        ]),
        Some("cp_kneeling_toggle".into())
    );
    assert_eq!(
        found(&["VDV_Kneel_down", "VDV_Kneel_down_off"]),
        Some("VDV_Kneel_down".into())
    );
    assert_eq!(found(&["horn", "bus_dooraft"]), None);
}

#[test]
fn a_tile_works_the_bus_and_lights_up_and_the_menu_stays() {
    let mut app = app_with(
        "{trigger:cp_kneeling_toggle}\n(L.L.cp_kneeling_sw) ! (S.L.cp_kneeling_sw)\n{end}\n\
         {trigger:bus_dooraft}\n(L.L.bremse_halte_sw) ! (S.L.bremse_halte_sw)\n{end}\n\
         {trigger:kw_wipermode_up}\n1 (S.L.wiper_sw)\n{end}\n",
        "cp_kneeling_sw\nbremse_halte_sw\nwiper_sw\n",
    );
    quick_menu::toggle(&mut app);
    for id in ["bus_kneel", "bus_stopbrake", "bus_wipers"] {
        assert!(!quick_menu::TileState::of(&app).lit.contains(&id), "{id}");
        quick_menu::click(&mut app, id);
        assert!(quick_menu::TileState::of(&app).lit.contains(&id), "{id}");
    }
    quick_menu::click(&mut app, "bus_kneel");
    assert!(!quick_menu::TileState::of(&app).lit.contains(&"bus_kneel"));
    assert!(app.menus.game_panels.quick.is_some());
}

#[test]
fn what_the_bus_does_not_have_is_greyed() {
    let app = app_with("{trigger:horn}\n{end}\n", "");
    let off = quick_menu::TileState::of(&app).off;
    assert!(off.contains(&"bus_kneel") && off.contains(&"bus_stopbrake"));
    assert!(!off.contains(&"bus_wipers"));
}

#[test]
fn a_gamepad_walks_the_menu_and_closes_it() {
    let mut app = app_with(
        "{trigger:kw_wipermode_up}\n(L.L.wiper_sw) 1 + (S.L.wiper_sw)\n{end}\n",
        "wiper_sw\n",
    );
    app.menus.game_panels.quick = Some(quick_menu::QuickMenu {
        page: 2,
        mouse_kept: true,
        ..Default::default()
    });
    quick_menu::pad(&mut app, K::Enter);
    quick_menu::pad(&mut app, K::Enter);
    let bus = &app.player.as_ref().unwrap().vehicle;
    assert_eq!(bus.var("wiper_sw"), Some(2.0));
    quick_menu::pad(&mut app, K::ArrowRight);
    let chosen = app.menus.game_panels.quick.as_ref().unwrap().chosen();
    assert_eq!(chosen, Some("bus_hazard"));
    quick_menu::pad(&mut app, K::Escape);
    assert!(app.menus.game_panels.quick.is_none());
}
