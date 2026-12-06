use super::Player;

/// A tram controller notched like the Rathgeber M5.65's (#4616): the throttle key steps it
/// up, `steering_neutral` (Num5) steps it down.
fn notching_player() -> Player {
    let vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:throttle}\n(L.L.notch) 1 + (S.L.notch)\n{end}\n\
         {trigger:throttle_off}\n(L.L.offs) 1 + (S.L.offs)\n{end}\n\
         {trigger:steering_neutral}\n(L.L.notch) 1 - (S.L.notch)\n{end}\n",
        "notch\noffs\n",
        "",
    );
    let kb = |action: &str, scan_code: i32| omsi_content::KeyBinding {
        action: action.into(),
        scan_code,
        modifier: omsi_content::input::KEY_HOLD,
    };
    crate::spawn::test_player(
        vehicle,
        vec![kb("throttle", 72), kb("steering_neutral", 76)],
    )
}

#[test]
fn the_throttle_key_reaches_the_scripts_trigger_and_still_works_the_pedal() {
    let mut p = notching_player();
    p.key(72, 0, true);
    assert_eq!(p.vehicle.var("notch"), Some(1.0));
    assert!(p.axes.throttle_key, "the pedal is still worked");
    // held, as every held key of keyboard.cfg, it is told again each frame after the
    // one of its press
    p.tick(1.0 / 60.0, None, true, false, 0.0);
    assert_eq!(p.vehicle.var("notch"), Some(1.0));
    p.tick(1.0 / 60.0, None, true, false, 0.0);
    assert_eq!(p.vehicle.var("notch"), Some(2.0));
    p.key(72, 0, false);
    assert_eq!(p.vehicle.var("offs"), Some(1.0));
    assert!(!p.axes.throttle_key);
    p.tick(1.0 / 60.0, None, true, false, 0.0);
    assert_eq!(p.vehicle.var("notch"), Some(2.0), "let go, no more");

    p.key(76, 0, true);
    assert_eq!(
        p.vehicle.var("notch"),
        Some(1.0),
        "steering_neutral notches down"
    );
}

#[test]
fn a_driving_key_let_go_that_was_never_down_gives_no_off() {
    let mut p = notching_player();
    p.engine_key(omsi_sim::EngineAction::Throttle, false);
    assert_eq!(p.vehicle.var("offs"), Some(0.0));
}
