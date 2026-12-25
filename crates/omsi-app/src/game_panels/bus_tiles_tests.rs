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

fn tick(app: &mut App, seconds: f32) {
    let p = app.player.as_mut().unwrap();
    p.vehicle.host.clock.timegap = 0.1;
    for _ in 0..(seconds * 10.0).round() as usize {
        p.tick(0.1, None, true, false, 0.0, true);
    }
}

fn var(app: &App, name: &str) -> f32 {
    app.player.as_ref().unwrap().vehicle.var(name).unwrap()
}

#[test]
fn the_kneeling_trigger_is_the_one_that_fits_the_bus_and_its_state() {
    let found = |names: &[&str], kneeling: Option<bool>| {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        kneel(&names, kneeling).cloned()
    };
    let both_ways = [
        ["cp_kneel_down_toggle", "cp_kneel_up_toggle"],
        ["cp_kneel_down", "cp_kneel_up"],
        ["cp_kneeling_toggleon", "cp_kneeling_toggleoff"],
        ["cp_kneeling_down", "cp_kneeling_up"],
        ["cp_kneeldn", "cp_kneelup"],
        ["cluster_kneeling_down", "cluster_kneeling_up"],
    ];
    for [down, up] in both_ways {
        let bus = [up, down, "cp_kneel_auto", "cp_kneel_down_toggle_off"];
        assert_eq!(found(&bus, Some(false)).as_deref(), Some(down));
        assert_eq!(found(&bus, Some(true)).as_deref(), Some(up));
        assert_eq!(found(&bus, None), None, "greyed while the state is unknown");
    }
    let all = [
        "cp_kneel_up_toggle",
        "cp_kneeling_toggle",
        "cp_kneel_down_toggle",
    ];
    assert_eq!(
        found(&all, Some(false)).as_deref(),
        Some("cp_kneel_down_toggle")
    );
    assert_eq!(found(&all, None).as_deref(), Some("cp_kneeling_toggle"));
    let one = [
        "cp_autokneel_toggle",
        "cp_kneeling_toggle_off",
        "cp_kneeling_toggle",
    ];
    assert_eq!(found(&one, None).as_deref(), Some("cp_kneeling_toggle"));
    assert_eq!(
        found(&["vdv_kneel_down", "vdv_kneel_down_off"], None).as_deref(),
        Some("vdv_kneel_down")
    );
    assert_eq!(found(&["cp_kneel_up_toggle"], Some(false)), None);
    assert_eq!(found(&["horn", "bus_dooraft"], None), None);
}

#[test]
fn a_bus_that_rises_when_let_go_too_early_kneels_and_comes_up_again() {
    let mut app = app_with(
        "{trigger:cp_kneel_down_toggle}\n-1 (S.L.cp_kneel_sw) 1 (S.L.kneel_locked)\n{end}\n\
         {trigger:cp_kneel_down_toggle_off}\n0 (S.L.cp_kneel_sw)\n\
         (L.L.kneel_timer) 5 < {if} 0 (S.L.kneel_locked) (S.L.kneel_allowed) {endif}\n{end}\n\
         {trigger:cp_kneel_up_toggle}\n1 (S.L.cp_kneel_sw) 0 (S.L.kneel_locked)\n{end}\n\
         {trigger:cp_kneel_up_toggle_off}\n0 (S.L.cp_kneel_sw)\n{end}\n\
         {frame}\n(L.L.kneel_locked) (S.L.kneel_allowed)\n\
         (L.L.kneel_allowed) {if} (L.L.kneel_timer) (L.S.Timegap) + 5 min (S.L.kneel_timer)\n\
         {else} 0 (S.L.kneel_timer) {endif}\n{end}\n",
        "cp_kneel_sw\nkneel_locked\nkneel_allowed\nkneel_timer\n",
    );
    quick_menu::toggle(&mut app);
    quick_menu::click(&mut app, "bus_kneel");
    tick(&mut app, 1.0);
    assert_eq!(var(&app, "cp_kneel_sw"), -1.0, "still held");
    tick(&mut app, 6.0);
    assert_eq!(var(&app, "cp_kneel_sw"), 0.0);
    assert_eq!(var(&app, "kneel_allowed"), 1.0);
    quick_menu::click(&mut app, "bus_kneel");
    tick(&mut app, 0.1);
    assert_eq!(var(&app, "kneel_allowed"), 0.0);
    assert_eq!(var(&app, "cp_kneel_sw"), 0.0);
}

#[test]
fn a_bus_with_its_two_names_swapped_kneels_by_its_switch() {
    let mut app = app_with(
        "{trigger:cp_kneel_up_toggle}\n1 (S.L.kneel_allowed)\n{end}\n\
         {trigger:cp_kneel_down_toggle}\n0 (S.L.kneel_allowed)\n{end}\n\
         {trigger:cp_kneeling_switch}\n(L.L.kneel_allowed) ! (S.L.kneel_allowed)\n{end}\n",
        "kneel_allowed\n",
    );
    for want in [1.0, 0.0] {
        press(&mut app, "bus_kneel");
        assert_eq!(var(&app, "kneel_allowed"), want);
    }
}

#[test]
fn a_tap_lasts_until_a_frame_has_seen_it() {
    let mut app = app_with(
        "{trigger:cp_batterietrennschalter_toggle}\n1 (S.L.button)\n{end}\n\
         {trigger:cp_batterietrennschalter_toggle_off}\n0 (S.L.button)\n{end}\n\
         {trigger:kw_wipermode_up}\n1 (S.L.lever)\n{end}\n\
         {trigger:kw_wipermode_up_off}\n0 (S.L.lever)\n{end}\n\
         {frame}\n(L.L.button) (L.L.seen) max (S.L.seen)\n\
         (L.L.lever) (L.L.lever_seen) max (S.L.lever_seen)\n{end}\n",
        "button\nseen\nlever\nlever_seen\n",
    );
    press(&mut app, "bus_battery");
    press(&mut app, "bus_wipers");
    tick(&mut app, 0.1);
    assert_eq!((var(&app, "seen"), var(&app, "button")), (1.0, 0.0));
    assert_eq!((var(&app, "lever_seen"), var(&app, "lever")), (1.0, 0.0));
}

#[test]
fn wipers_that_stop_at_the_fastest_step_go_off_again() {
    let steps = |script: &str, vars: &str, name: &str| -> Vec<f32> {
        let mut app = app_with(script, vars);
        (0..5)
            .map(|_| {
                press(&mut app, "bus_wipers");
                var(&app, name)
            })
            .collect()
    };
    let round = [1.0, 2.0, 3.0, 0.0, 1.0];
    assert_eq!(
        steps(
            "{trigger:kw_wipermode_up}\n(L.L.wiper_mode_count) 1 + 3 min (S.L.wiper_mode_count)\n{end}\n",
            "wiper_mode_count\n",
            "wiper_mode_count"
        ),
        round
    );
    assert_eq!(
        steps(
            "{trigger:kw_wipermode_up}\n(L.L.cockpit_wischerhebel) 1 + 3 min (S.L.cockpit_wischerhebel)\n{end}\n",
            "cockpit_wischerhebel\nwiper_intervall_sw\nwiper_einaus_sw\nwiper_schnell_sw\n",
            "cockpit_wischerhebel"
        ),
        round
    );
    assert_eq!(
        steps(
            "{trigger:kw_wipermode_up}\n(L.L.wiper_mode_count) 1 + 4 % (S.L.wiper_mode_count)\n{end}\n",
            "wiper_mode_count\n",
            "wiper_mode_count"
        ),
        round,
        "a lever that goes round by itself is left alone"
    );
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
    for id in [
        "bus_kneel",
        "bus_stopbrake",
        "bus_wipers",
        "bus_battery",
        "bus_lights",
        "bus_highbeam",
    ] {
        assert!(off.contains(&id), "{id}");
    }
    let app = app_with(
        "{trigger:kw_scheinwerfer_up}\n{end}\n{trigger:kw_scheinwerfer_down}\n{end}\n",
        "",
    );
    let off = quick_menu::TileState::of(&app).off;
    assert!(!off.contains(&"bus_lights") && off.contains(&"bus_battery"));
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
