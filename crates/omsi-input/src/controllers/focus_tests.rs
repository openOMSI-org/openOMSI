use super::hot_reload_tests::no_hardware;
use super::*;
use std::time::{Duration, Instant};

/// In foreground mode the focus change itself lets the wheels go and takes them again
/// (`set_focus`), so the return asks for nothing more.
#[test]
fn foreground_focus_return_leaves_the_wheels_to_set_focus() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(false);
    c.set_focus(false);
    c.set_focus(true);
    assert!(!c.focus_returned());
}

/// In background mode the wheels are kept while another window is in front (the app keeps
/// `set_focus(true)`), and a force feedback wheel came back with its own centring spring on:
/// the return takes them again.
#[test]
fn background_focus_return_takes_the_wheels_again() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(true);
    // (what the app does when the window loses the focus in background mode)
    c.set_focus(true);
    assert!(c.focus_returned());
}

/// Not focused (background mode switched off while away), the return is `set_focus`'s.
#[test]
fn focus_return_while_let_go_asks_for_nothing() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(true);
    c.set_focus(false);
    assert!(!c.focus_returned());
}

/// With another window in front in background mode, the wheels are taken again at once,
/// and then once for each of the delays.
#[test]
fn background_focus_loss_takes_the_wheels_again_at_once_and_shortly_after() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(true);
    c.set_focus(true);
    let left = Instant::now();
    assert!(c.focus_left_at(left));
    let at = |ms| left + Duration::from_millis(ms);
    assert!(!c.away_retake_due(at(50)));
    assert!(c.away_retake_due(at(150)));
    assert!(!c.away_retake_due(at(300)));
    assert!(c.away_retake_due(at(600)));
    assert!(!c.away_retake_due(at(700)));
    assert!(c.away_retake_due(at(2600)));
    assert!(!c.away_retake_due(at(60_000)));
}

/// In foreground mode the wheels are let go with the focus: nothing is taken again.
#[test]
fn foreground_focus_loss_asks_for_nothing() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(false);
    c.set_focus(false);
    let left = Instant::now();
    assert!(!c.focus_left_at(left));
    assert!(!c.away_retake_due(left + Duration::from_secs(5)));
}

/// The window back in front, or background mode switched off meanwhile, ends the waiting.
#[test]
fn focus_return_or_the_setting_off_ends_the_waiting() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(true);
    c.set_focus(true);
    let left = Instant::now();
    c.focus_left_at(left);
    c.focus_returned();
    assert!(!c.away_retake_due(left + Duration::from_secs(5)));
    c.focus_left_at(left);
    c.set_background(false);
    assert!(!c.away_retake_due(left + Duration::from_secs(5)));
}

/// Clicking away again and again, or back before the first delay: each loss of the focus
/// starts the waiting over, and nothing is left of the one before.
#[test]
fn each_focus_loss_starts_the_waiting_over() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(true);
    c.set_focus(true);
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    c.focus_left_at(start);
    c.focus_returned();
    c.focus_left_at(at(400));
    assert!(!c.away_retake_due(at(450)));
    assert!(c.away_retake_due(at(600)));
    assert!(c.away_retake_due(at(900)));
    assert!(c.away_retake_due(at(2900)));
    assert!(!c.away_retake_due(at(4000)));
}

/// What the app calls: leaving starts the waiting in background mode only, returning ends it.
#[test]
fn the_window_leaving_and_returning_starts_and_ends_the_waiting() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(true);
    c.window_focus(false, true);
    assert!(c.away.is_some());
    c.window_focus(true, true);
    assert!(c.away.is_none());
    c.set_background(false);
    c.window_focus(false, false);
    assert!(c.away.is_none());
}

#[test]
fn without_a_wheel_the_scripts_still_read_the_force() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    let turning = |lateral_accel, script_force| FfInput {
        on: true,
        kmh: 40.0,
        lateral_accel,
        script_force,
        dt: 0.016,
        ..Default::default()
    };
    for _ in 0..60 {
        c.feedback(turning(3.0, None));
    }
    let left = c.last_ff_force();
    for _ in 0..60 {
        c.feedback(turning(-3.0, None));
    }
    let right = c.last_ff_force();
    assert!(left < -0.02 && right > 0.02, "{left} {right}");
    for _ in 0..3 {
        c.feedback(turning(-3.0, Some(-0.5)));
        // (the tremble of the road goes on, so it is not the same to the last digit)
        let own = c.last_ff_force();
        assert!((own - right).abs() < 0.1, "{own} instead of {right}");
    }
    c.set_focus(false);
    c.feedback(turning(-3.0, None));
    assert_eq!(c.last_ff_force(), 0.0);
}
