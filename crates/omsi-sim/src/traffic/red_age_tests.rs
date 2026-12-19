//! When a red light counts as just come on (a late red a reckless driver may run, #4901):
//! dated through the phases and the wrap, and by game time while the clock is held.

/// A red counts as just come on only for a short while after it starts: within the
/// window at its start (the boundary included), never for a long-standing red, and
/// never while another aspect shows.
#[test]
fn turned_red_within_a_short_window_after_it_starts() {
    use crate::traffic::TrafficLightController;
    // green 20 s, yellow 3 s, red 17 s of a 40 s cycle: the red starts at 23 s
    let mut c = TrafficLightController::new(vec![vec![(6, 20.0), (9, 3.0), (0, 17.0)]], 40.0);
    let mut at = |t: f64, secs: f64| {
        c.time = t;
        c.turned_red_within(0, secs)
    };
    assert!(!at(22.5, 1.0), "still yellow");
    assert!(at(23.5, 1.0), "half a second in");
    assert!(at(24.0, 1.0), "exactly at the window's end");
    assert!(!at(24.5, 1.0), "past the window");
    assert!(!at(39.0, 1.0), "a long-standing red");
    assert!(at(39.0, 20.0), "inside a wider window");
    assert!(!at(10.0, 1.0), "green");
}

/// A red that began before the cycle wrapped is still dated from before the wrap,
/// and a blink of another aspect inside the window does not hide it.
#[test]
fn turned_red_within_sees_past_the_wrap_and_short_intervening_phases() {
    use crate::traffic::TrafficLightController;
    // red 5 s, green 20 s, yellow 3 s, red 2 s (30 s cycle): one red run of 7 s
    // across the wrap, from 28 s to 5 s
    let mut c =
        TrafficLightController::new(vec![vec![(0, 5.0), (6, 20.0), (9, 3.0), (0, 2.0)]], 30.0);
    let mut at = |t: f64, secs: f64| {
        c.time = t;
        c.turned_red_within(0, secs)
    };
    assert!(at(0.5, 3.0), "2.5 s since the wrap-spanning red began");
    assert!(!at(0.5, 1.0));
    assert!(!at(4.5, 6.0), "6.5 s in: outside a 6 s window");
    assert!(at(4.5, 7.0));

    // red 20 s, a 0.4 s green, red again: the second red is 0.5 s old at 20.9 s,
    // although 1 s ago the light also showed red
    let mut c = TrafficLightController::new(vec![vec![(0, 20.0), (6, 0.4), (0, 9.6)]], 30.0);
    c.time = 20.9;
    assert!(c.turned_red_within(0, 1.0));
    c.time = 19.9;
    assert!(
        !c.turned_red_within(0, 1.0),
        "the first red has stood 19.9 s"
    );

    // red-and-yellow is not the red after it: the red starts when it ends
    let mut c = TrafficLightController::new(vec![vec![(6, 20.0), (3, 2.0), (0, 8.0)]], 30.0);
    c.time = 21.5;
    assert!(!c.turned_red_within(0, 1.0), "red-and-yellow");
    c.time = 22.5;
    assert!(c.turned_red_within(0, 1.0), "half a second of red");
}

/// A red held at a stop point ages by game time, not by the stopped cycle clock: once
/// it has shown for longer than the window it is no longer a late red, also after the
/// clock moves on, and the next red after a green is new again.
#[test]
fn a_red_held_at_a_stop_point_does_not_stay_new() {
    use crate::traffic::TrafficLightController;
    // green 20 s, yellow 3 s, red 17 s; the clock waits at 23.5 s while light 0 is asked
    let mut c = TrafficLightController::from_program(
        vec![(vec![(6, 20.0), (9, 3.0), (0, 17.0)], None)],
        Some(40.0),
        &[[0.0, 23.5, 0.0]],
        &[],
    );
    c.time = 22.9;
    c.request[0] = true;
    let mut clock = 0.0;
    while clock < 10.0 {
        c.advance(0.1);
        clock += 0.1;
    }
    assert!(
        c.held && (c.time - 23.5).abs() < 1e-3,
        "holding at {}",
        c.time
    );
    assert!(
        !c.turned_red_within(0, 1.0),
        "half a second of red on the clock, but nine seconds of it in the game"
    );
    c.request[0] = false;
    c.advance(0.1);
    assert!(!c.held);
    assert!(!c.turned_red_within(0, 1.0), "still the same old red");
    while c.state(0) != 6 {
        c.advance(0.1);
    }
    c.advance(0.1);
    c.time = 23.0;
    c.advance(0.4);
    assert!(
        c.turned_red_within(0, 1.0),
        "the next red, not held, is new"
    );
}

/// Two red phases in a row are one red: its age runs from the first of them.
#[test]
fn consecutive_red_phases_are_dated_from_the_first() {
    use crate::traffic::TrafficLightController;
    // green 20 s, yellow 3 s, red 4 s, red 13 s: the red starts at 23 s
    let mut c =
        TrafficLightController::new(vec![vec![(6, 20.0), (9, 3.0), (0, 4.0), (0, 13.0)]], 40.0);
    c.time = 27.5;
    assert!(
        !c.turned_red_within(0, 1.0),
        "half a second into the second red phase"
    );
    assert!(c.turned_red_within(0, 4.5), "4.5 s since the red began");
    c.time = 23.5;
    assert!(c.turned_red_within(0, 1.0));
}

/// A jump that skips the phases between two reds leaves the lamps red: the red is as old
/// as the game time it has shown, not as old as the phase the clock lands in.
#[test]
fn a_red_kept_across_a_jump_keeps_its_age() {
    use crate::traffic::TrafficLightController;
    // red 51.5 s, a bus phase (green) 10 s, red 18.5 s; the clock jumps from 51.5 s to
    // 61.5 s when no bus asks, so light 0 stays red throughout
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 51.5), (6, 10.0), (0, 18.5)], None)],
        Some(80.0),
        &[],
        &[[0.0, 51.5, 1.0, 61.5]],
    );
    c.time = 40.0;
    let mut clock = 0.0;
    while clock < 13.0 {
        c.advance(0.1);
        assert_ne!(c.state(0), 6, "the bus phase was skipped");
        clock += 0.1;
    }
    assert!(
        c.time > 61.5 && c.time < 64.0,
        "past the jump at {}",
        c.time
    );
    assert!(
        !c.turned_red_within(0, 2.0),
        "1.5 s into the phase after the jump, but red for over 60 s"
    );
}

/// A change of program dates its reds by the new program's clock: a red the old program
/// held for long is not carried over onto a red the new one has just begun.
#[test]
fn a_new_program_does_not_inherit_the_old_reds_age() {
    use crate::traffic::{LightProgram, TimedProgram, TrafficLightController};
    // the old program holds light 0's red at a stop point while it is asked
    let mut c = TrafficLightController::from_program(
        vec![(vec![(6, 20.0), (9, 3.0), (0, 17.0)], None)],
        Some(40.0),
        &[[0.0, 23.5, 0.0]],
        &[],
    );
    c.time = 22.9;
    c.request[0] = true;
    let mut clock = 0.0;
    while clock < 10.0 {
        c.advance(0.1);
        clock += 0.1;
    }
    assert!(
        !c.turned_red_within(0, 1.0),
        "the old red has shown for 9 s"
    );
    // the new program starts with red
    c.set_time_programs(vec![TimedProgram {
        from: 0.0,
        to: 43_200.0,
        program: LightProgram::from_parts(
            vec![(vec![(0, 5.0), (6, 25.0)], None)],
            Some(30.0),
            &[],
            &[],
        ),
    }]);
    c.request[0] = false;
    assert!(c.select_time_program(0.5));
    c.advance(0.1);
    assert_eq!(c.state(0), 0);
    assert!(
        c.turned_red_within(0, 1.0),
        "the new program's red has shown 0.6 s"
    );
}
