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
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("notch"), Some(1.0));
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("notch"), Some(2.0));
    p.key(72, 0, false);
    assert_eq!(p.vehicle.var("offs"), Some(1.0));
    assert!(!p.axes.throttle_key);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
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

#[test]
fn the_games_own_driving_key_is_told_every_frame_as_a_held_one() {
    // the arrow keys, a controller's button, the touch pedals: no keyboard.cfg entry
    let mut p = notching_player();
    p.engine_key(omsi_sim::EngineAction::Throttle, true);
    assert_eq!(p.vehicle.var("notch"), Some(1.0));
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("notch"), Some(1.0));
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("notch"), Some(2.0));
    p.engine_key(omsi_sim::EngineAction::Throttle, false);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("notch"), Some(2.0), "let go, no more");
}

#[test]
fn a_keyboard_cfg_key_without_the_held_flag_is_told_once() {
    let mut p = notching_player();
    p.bindings[0].modifier = 0;
    p.key(72, 0, true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("notch"), Some(1.0));
    assert!(p.axes.throttle_key, "the pedal is still worked");
}

#[test]
fn letting_go_of_every_key_gives_the_off_of_those_held() {
    let mut p = notching_player();
    p.engine_key(omsi_sim::EngineAction::Throttle, true);
    p.release_engine_keys();
    assert_eq!(p.vehicle.var("offs"), Some(1.0));
    assert!(!p.axes.throttle_key);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("notch"), Some(1.0), "no longer told");
    // and once only
    p.release_engine_keys();
    assert_eq!(p.vehicle.var("offs"), Some(1.0));
}

#[test]
fn a_second_press_of_a_key_already_down_is_not_told_twice() {
    // the arrow key and Num8 together, or a remote sending its press again
    let mut p = notching_player();
    p.engine_key(omsi_sim::EngineAction::Throttle, true);
    p.key(72, 0, true);
    assert_eq!(p.vehicle.var("notch"), Some(1.0));
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(
        p.vehicle.var("notch"),
        Some(2.0),
        "one press, then once a frame"
    );
}

/// Stock `Inputs/keyboard.cfg` gives every pedal and wheel key the held flag (`brake` 80,
/// `steering_left` 75, ... all with 1): their triggers are told every frame as the
/// throttle's is.
#[test]
fn the_brake_and_steering_keys_of_the_stock_file_are_told_every_frame() {
    let vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:brake}\n(L.L.brakes) 1 + (S.L.brakes)\n{end}\n\
         {trigger:steering_left}\n(L.L.lefts) 1 + (S.L.lefts)\n{end}\n",
        "brakes\nlefts\n",
        "",
    );
    let kb = |action: &str, scan_code: i32| omsi_content::KeyBinding {
        action: action.into(),
        scan_code,
        modifier: omsi_content::input::KEY_HOLD,
    };
    let mut p = crate::spawn::test_player(vehicle, vec![kb("brake", 80), kb("steering_left", 75)]);
    p.key(80, 0, true);
    p.key(75, 0, true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("brakes"), Some(2.0));
    assert_eq!(p.vehicle.var("lefts"), Some(2.0));
    assert!(p.axes.brake_key && p.axes.left_key);
}

#[test]
fn a_quick_driving_tap_is_visible_to_the_next_real_frame() {
    use omsi_sim::EngineAction;
    let vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:throttle}\n1 (S.L.flag)\n{end}\n\
         {trigger:throttle_off}\n0 (S.L.flag)\n{end}\n\
         {frame}\n(L.L.flag) (S.L.seen)\n{end}\n",
        "flag\nseen\n",
        "",
    );
    let mut p = crate::spawn::test_player(vehicle, vec![]);
    p.engine_key(EngineAction::Throttle, true);
    p.engine_key(EngineAction::Throttle, false);
    assert!(!p.axes.throttle_key);
    assert_eq!(p.vehicle.var("flag"), Some(1.0));
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("seen"), Some(1.0));
    assert_eq!(p.vehicle.var("flag"), Some(0.0));
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("seen"), Some(0.0));
}

#[test]
fn pressing_again_cancels_only_the_previous_queued_off() {
    use omsi_sim::EngineAction;
    let mut p = notching_player();
    p.engine_key(EngineAction::Throttle, true);
    p.engine_key(EngineAction::Throttle, false);
    p.engine_key(EngineAction::Throttle, true);
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("offs"), Some(0.0));
    p.engine_key(EngineAction::Throttle, false);
    assert_eq!(p.vehicle.var("offs"), Some(1.0));
}

#[test]
fn focus_loss_flushes_a_queued_driving_release_without_a_frame() {
    use omsi_sim::EngineAction;
    let mut p = notching_player();
    p.engine_key(EngineAction::Throttle, true);
    p.engine_key(EngineAction::Throttle, false);
    p.release_engine_keys();
    assert_eq!(p.vehicle.var("offs"), Some(1.0));
    p.tick(1.0 / 60.0, None, true, false, 0.0, true);
    assert_eq!(p.vehicle.var("offs"), Some(1.0));
}
