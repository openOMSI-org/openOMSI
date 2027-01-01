use super::Player;

fn door_button_player() -> Player {
    let mut vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:bus_doorfront0}\n1 (S.L.button)\n{end}\n\
         {trigger:bus_doorfront0_off}\n0 (S.L.button)\n{end}\n\
         {frame}\n(L.S.Timegap) 0 > {if} (L.L.button) (S.L.door_target) {endif}\n(L.S.Timegap) (S.L.gap_seen)\n{end}\n",
        "button\ndoor_target\ngap_seen\n",
        "",
    );
    vehicle.host.clock.timegap = 1.0 / 60.0;
    vehicle.set_var("gap_seen", -1.0);
    crate::spawn::test_player(vehicle, vec![])
}

fn two_door_button_player() -> Player {
    let mut vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:bus_doorfront0}\n1 (S.L.button0)\n{end}\n\
         {trigger:bus_doorfront0_off}\n0 (S.L.button0)\n{end}\n\
         {trigger:bus_doorfront1}\n1 (S.L.button1)\n{end}\n\
         {trigger:bus_doorfront1_off}\n0 (S.L.button1)\n{end}\n\
         {frame}\n(L.S.Timegap) 0 > {if} (L.L.button0) (S.L.door0_target) (L.L.button1) (S.L.door1_target) {endif}\n(L.S.Timegap) (S.L.gap_seen)\n{end}\n",
        "button0\ndoor0_target\nbutton1\ndoor1_target\ngap_seen\n",
        "",
    );
    vehicle.host.clock.timegap = 1.0 / 60.0;
    vehicle.set_var("gap_seen", -1.0);
    crate::spawn::test_player(vehicle, vec![])
}

fn high_beam_player() -> Player {
    let mut vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:kw_fernlicht_toggle}\n1 (S.L.beam)\n{end}\n\
         {trigger:kw_fernlicht_toggle_off}\n0 (S.L.beam)\n{end}\n\
         {frame}\n(L.S.Timegap) 0 > {if} (L.L.beam) (S.L.beam_target) {endif}\n(L.S.Timegap) (S.L.gap_seen)\n{end}\n",
        "beam\nbeam_target\ngap_seen\n",
        "",
    );
    vehicle.host.clock.timegap = 1.0 / 60.0;
    vehicle.set_var("gap_seen", -1.0);
    crate::spawn::test_player(vehicle, vec![])
}

fn high_beam_toggle_player() -> Player {
    let mut vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:kw_fernlicht_toggle}\n(L.L.beam) ! (S.L.beam)\n{end}\n\
         {frame}\n(L.S.Timegap) 0 > {if} (L.L.beam) (S.L.beam_target) {endif}\n(L.S.Timegap) (S.L.gap_seen)\n{end}\n",
        "beam\nbeam_target\ngap_seen\nlights_fern\n",
        "",
    );
    vehicle.host.clock.timegap = 1.0 / 60.0;
    vehicle.set_var("gap_seen", -1.0);
    crate::spawn::test_player(vehicle, vec![])
}

#[test]
fn a_high_beam_flash_tapped_within_one_frame_reaches_the_next_real_frame() {
    let mut p = high_beam_player();
    p.high_beam_flash(true);
    assert_eq!(p.vehicle.var("beam"), Some(1.0));
    p.high_beam_flash(false);
    assert_eq!(
        p.vehicle.var("gap_seen"),
        Some(-1.0),
        "the release must not run an extra zero-gap frame"
    );
    assert_eq!(
        p.vehicle.var("beam"),
        Some(1.0),
        "the `_off` waits until the real frame has seen the press"
    );

    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("beam_target"), Some(1.0));
    assert!(p.vehicle.var("gap_seen").is_some_and(|v| v > 0.0));
    assert_eq!(p.vehicle.var("beam"), Some(0.0), "the queued `_off` fired");
}

#[test]
fn a_high_beam_flash_held_over_a_frame_releases_at_once() {
    let mut p = high_beam_player();
    p.high_beam_flash(true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    let gap = p.vehicle.var("gap_seen").unwrap();
    assert!(gap > 0.0);
    assert_eq!(p.vehicle.var("beam_target"), Some(1.0));
    p.high_beam_flash(false);
    assert_eq!(
        p.vehicle.var("gap_seen"),
        Some(gap),
        "a held flash already had its frame"
    );
    assert_eq!(p.vehicle.var("beam"), Some(0.0));
}

#[test]
fn a_high_beam_flash_on_a_plain_toggle_bus_restores_the_old_state() {
    let mut p = high_beam_toggle_player();
    p.high_beam_flash(true);
    assert_eq!(p.vehicle.var("beam"), Some(1.0));
    p.high_beam_flash(false);
    assert_eq!(
        p.vehicle.var("beam"),
        Some(1.0),
        "a tap waits for its frame"
    );
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("beam_target"), Some(1.0));
    assert_eq!(
        p.vehicle.var("beam"),
        Some(0.0),
        "the toggle undid the flash"
    );

    p.high_beam_flash(true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    p.high_beam_flash(false);
    assert_eq!(
        p.vehicle.var("beam"),
        Some(0.0),
        "held flash restored at once"
    );
}

#[test]
fn a_high_beam_flash_ends_on_a_lever_that_latches_with_the_headlights_on() {
    for lamp in ["lights_fern", "C2_Fernlicht"] {
        let mut vehicle = crate::schedule::tests::script_test_vehicle(
            &format!(
                "{{trigger:kw_fernlicht_toggle}}\n(L.L.beam) ! (S.L.beam)\n{{end}}\n\
                 {{trigger:kw_fernlicht_toggle_off}}\n(L.L.headlights) ! {{if}} 0 (S.L.beam) {{endif}}\n{{end}}\n\
                 {{frame}}\n(L.L.beam) (S.L.{lamp})\n{{end}}\n"
            ),
            &format!("beam\nheadlights\n{lamp}\n"),
            "",
        );
        vehicle.host.clock.timegap = 1.0 / 60.0;
        let mut p = crate::spawn::test_player(vehicle, vec![]);
        let frame = |p: &mut Player| {
            p.tick(1.0 / 60.0, None, true, false, 0.0, true);
            p.vehicle.var(lamp)
        };
        for headlights in [1.0, 0.0] {
            p.vehicle.set_var("headlights", headlights);
            p.high_beam_flash(true);
            assert_eq!(frame(&mut p), Some(1.0));
            p.high_beam_flash(false);
            frame(&mut p);
            assert_eq!(frame(&mut p), Some(0.0), "{lamp}, headlights {headlights}");
        }
    }
}

#[test]
fn a_high_beam_flash_does_not_undo_an_already_on_plain_toggle_high_beam() {
    let mut p = high_beam_toggle_player();
    p.vehicle.set_var("beam", 1.0);
    p.vehicle.set_var("lights_fern", 1.0);
    p.high_beam_flash(true);
    assert_eq!(p.vehicle.var("beam"), Some(1.0));
    p.high_beam_flash(false);
    assert_eq!(
        p.vehicle.var("beam"),
        Some(1.0),
        "the ignored press must have no ignored release"
    );
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(
        p.vehicle.var("beam"),
        Some(1.0),
        "the bus keeps its own high beam"
    );
}

#[test]
fn a_door_trigger_tapped_within_one_frame_reaches_the_next_real_frame() {
    let mut p = door_button_player();
    p.action("bus_doorfront0", true);
    assert_eq!(p.vehicle.var("button"), Some(1.0));
    p.action("bus_doorfront0", false);
    assert_eq!(
        p.vehicle.var("door_target"),
        Some(0.0),
        "the release must not run an extra zero-gap frame (#3800)"
    );
    assert!(p.vehicle.var("gap_seen").is_some_and(|v| v < 0.0));
    assert_eq!(
        p.vehicle.var("button"),
        Some(1.0),
        "the `_off` waits until the real frame has seen the press (#3905)"
    );

    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("door_target"), Some(1.0));
    assert!(
        p.vehicle.var("gap_seen").is_some_and(|v| v > 0.0),
        "the frame script depends on a positive Timegap"
    );
    assert_eq!(
        p.vehicle.var("button"),
        Some(0.0),
        "the queued `_off` fired"
    );
}

#[test]
fn a_door_trigger_held_over_a_frame_gets_no_extra_frame_on_release() {
    let mut p = door_button_player();
    p.action("bus_doorfront0", true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    let gap = p.vehicle.var("gap_seen").unwrap();
    assert!(gap > 0.0);
    assert_eq!(p.vehicle.var("door_target"), Some(1.0));
    p.action("bus_doorfront0", false);
    assert_eq!(
        p.vehicle.var("gap_seen"),
        Some(gap),
        "a held key already had its frame (#3800)"
    );
    assert_eq!(p.vehicle.var("button"), Some(0.0));
}

#[test]
fn several_door_triggers_tapped_together_all_wait_for_the_next_frame() {
    let mut p = two_door_button_player();
    p.action("bus_doorfront0", true);
    p.action("bus_doorfront1", true);
    p.door_key_off(&vec![
        "bus_doorfront0".to_string(),
        "bus_doorfront1".to_string(),
    ]);
    assert_eq!(p.vehicle.var("button0"), Some(1.0));
    assert_eq!(p.vehicle.var("button1"), Some(1.0));

    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("door0_target"), Some(1.0));
    assert_eq!(p.vehicle.var("door1_target"), Some(1.0));
    assert!(p.vehicle.var("gap_seen").is_some_and(|v| v > 0.0));
    assert_eq!(p.vehicle.var("button0"), Some(0.0));
    assert_eq!(p.vehicle.var("button1"), Some(0.0));
    assert!(
        p.queued_trigger_releases.is_empty(),
        "all released names were consumed"
    );
}

#[test]
fn the_low_beam_alone_counts_as_headlights_on() {
    let mut vehicle =
        crate::schedule::tests::script_test_vehicle("", "lights_fern\nlights_abbl\n", "");
    vehicle.set_var("lights_abbl", 1.0);
    let p = crate::spawn::test_player(vehicle, vec![]);
    assert!(p.headlights_are_on());
    assert!(!p.high_beam_is_on());
}

#[test]
fn a_bus_without_lamp_variables_shows_its_light_switch() {
    let vehicle = || crate::schedule::tests::script_test_vehicle("", "lights_sw_licht\n", "");
    assert!(!crate::spawn::test_player(vehicle(), vec![]).headlights_are_on());
    let mut on = vehicle();
    on.set_var("lights_sw_licht", 1.0);
    assert!(crate::spawn::test_player(on, vec![]).headlights_are_on());
}
