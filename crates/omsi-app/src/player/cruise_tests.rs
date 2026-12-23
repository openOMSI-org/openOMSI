use super::*;

fn drive(target: f32, start: f32, slope: f32, secs: f32) -> f32 {
    let mut c = Cruise::new(target);
    let mut v = start;
    let dt = 1.0 / 60.0;
    for _ in 0..(secs / dt) as usize {
        let (t, b) = c.pedals(v, dt);
        assert!((0.0..=1.0).contains(&t) && (0.0..=0.4).contains(&b) && (t == 0.0 || b == 0.0));
        let a = t * 6.0 - b * 25.0 - v * 0.02 - slope;
        v = (v + a * dt).max(0.0);
    }
    v
}

#[test]
fn it_holds_the_speed_on_the_flat_uphill_and_downhill() {
    for slope in [0.0, 1.5, -1.0] {
        let v = drive(50.0, 50.0, slope, 120.0);
        assert!((v - 50.0).abs() < 2.0, "slope {slope}: {v}");
    }
    assert!((drive(50.0, 40.0, 0.0, 120.0) - 50.0).abs() < 2.0);
}

#[test]
fn the_throttle_holds_still_at_the_set_speed() {
    let dt = 1.0 / 60.0;
    for (start, slope) in [(50.0, 0.0), (20.0, 0.0), (40.0, 1.5)] {
        let (mut c, mut v, mut engine) = (Cruise::new(50.0), start, 0.0);
        let mut last = None;
        for k in 0..120 * 60 {
            let (t, b) = c.pedals(v, dt);
            engine += (t - engine) * dt / 0.5;
            v += (engine * 6.0 - b * 25.0 - v * 0.02 - slope) * dt;
            if let Some(last) = last.replace(t).filter(|_| k > 60 * 60) {
                assert!((t - last).abs() < 0.01, "from {start}: {last} to {t}");
            }
        }
    }
}

#[test]
fn cresting_a_hill_releases_the_throttle() {
    let mut cruise = Cruise::new(50.0);
    let mut climbing = (0.0, 0.0);
    for _ in 0..600 {
        climbing = cruise.pedals(40.0, 1.0 / 60.0);
    }
    // Just over the target the throttle feathers down instead of being cut:
    // the bus is still climbing the hill it started over (#5008).
    let (throttle, brake) = cruise.pedals(51.0, 1.0 / 60.0);
    assert!(
        throttle > 0.0 && throttle < climbing.0,
        "{throttle} after {climbing:?}"
    );
    assert_eq!(brake, 0.0);
    let (throttle, brake) = cruise.pedals(55.0, 1.0 / 60.0);
    assert_eq!(throttle, 0.0);
    assert!(brake > 0.0);
}

fn drive_tracked(target: f32, start: f32, slope: f32, secs: f32) -> (f32, f32, f32) {
    let mut c = Cruise::new(target);
    let mut v = start;
    let dt = 1.0 / 60.0;
    let mut prev: Option<(f32, f32)> = None;
    let mut jump = 0.0f32;
    let mut tail_min = f32::MAX;
    let mut tail_max = f32::MIN;
    for i in 0..(secs / dt) as usize {
        let (t, b) = c.pedals(v, dt);
        assert!((0.0..=1.0).contains(&t) && (0.0..=0.4).contains(&b) && (t == 0.0 || b == 0.0));
        if let Some(p) = prev {
            jump = jump.max((t - p.0).abs() + (b - p.1).abs());
        }
        prev = Some((t, b));
        if i as f32 * dt >= secs - 20.0 {
            tail_min = tail_min.min(v);
            tail_max = tail_max.max(v);
        }
        let a = t * 6.0 - b * 25.0 - v * 0.02 - slope;
        v = (v + a * dt).max(0.0);
    }
    (v, jump, tail_max - tail_min)
}

#[test]
fn it_holds_speed_without_abrupt_pedal_changes() {
    // No frame may slam a pedal on or off, and the settled speed may not
    // swing: both were the surging of #5008, where the throttle vanished
    // the moment the target was reached and came back a moment later.
    // The steep uphill needs most of the integral's range to hold the target
    // (its throttle at 50 km/h is 0.85); the steep downhill needs real
    // braking, where a gentler slope settles on its own with no pedals.
    for (target, start, slope) in [
        (50.0, 50.0, 0.0),
        (50.0, 50.0, 1.5),
        (50.0, 50.0, 4.1),
        (50.0, 50.0, -2.0),
        (50.0, 40.0, 0.0),
        (50.0, 55.0, 0.0),
        (30.0, 30.0, 0.0),
        (80.0, 80.0, 0.0),
    ] {
        let (v, jump, swing) = drive_tracked(target, start, slope, 120.0);
        assert!(
            (v - target).abs() < 2.0,
            "target {target} from {start} slope {slope}: {v}"
        );
        assert!(
            jump < 0.02,
            "target {target} from {start} slope {slope}: jump {jump}"
        );
        assert!(
            swing < 1.0,
            "target {target} from {start} slope {slope}: swing {swing}"
        );
    }
}

#[test]
fn the_throttle_feathers_across_the_target_instead_of_cutting_out() {
    let mut c = Cruise::new(50.0);
    let dt = 1.0 / 60.0;
    let mut v = 50.0;
    for _ in 0..(30.0 / dt) as usize {
        let (t, b) = c.pedals(v, dt);
        let a = t * 6.0 - b * 25.0 - v * 0.02;
        v = (v + a * dt).max(0.0);
    }
    let below = c.pedals(49.9, dt);
    let above = c.pedals(50.1, dt);
    assert!(
        below.0 > 0.05,
        "holding throttle just under target: {below:?}"
    );
    assert!(
        (below.0 - above.0).abs() + (below.1 - above.1).abs() < 0.02,
        "pedals jump across the target: {below:?} vs {above:?}"
    );
}

#[test]
fn a_light_analog_brake_goes_through_and_a_firm_one_switches_it_off() {
    let mut c = Cruise::new(50.0);
    assert!(c.with_driver(40.0, 0.016, 0.0, 0.0, false).unwrap().0 > 0.0);
    assert_eq!(
        c.with_driver(40.0, 0.016, 0.0, 0.03, false),
        Some((0.0, 0.03))
    );
    assert_eq!(c.with_driver(40.0, 0.016, 0.0, 0.2, false), None);
    assert_eq!(c.with_driver(40.0, 0.016, 0.0, 0.0, true), None);
}

#[test]
fn its_pedals_shift_an_automated_manual_up() {
    use omsi_input::auto_shift::auto_shift_gear;
    let mut c = Cruise::new(50.0);
    let (t, b) = c.with_driver(47.0, 0.016, 0.0, 0.0, false).unwrap();
    assert_eq!(auto_shift_gear(2, 5, 2.8, 0.0, 0.0, 0.0, 47.0), 2);
    assert_eq!(auto_shift_gear(2, 5, 2.8, 0.0, t, b, 47.0), 3);
}

#[test]
fn its_messages_are_translated_with_the_speed_in_them() {
    let ru = |key: &str| {
        crate::_rust_i18n_try_translate("ru", key)
            .map(|t| t.into_owned())
            .unwrap_or_else(|| key.to_string())
    };
    assert_eq!(on_text(49.6, ru), "Круиз-контроль: 50 км/ч");
    assert_eq!(
        on_text(3.0, ru),
        "Круиз-контроль работает на скорости выше 5 км/ч"
    );
    assert_eq!(
        on_text(49.6, |key: &str| key.to_string()),
        "Cruise control: 50 km/h"
    );
}

#[test]
fn nonsense_in_gives_no_pedals() {
    let mut c = Cruise::new(30.0);
    assert_eq!(c.pedals(f32::NAN, 0.016), (0.0, 0.0));
    assert_eq!(c.pedals(20.0, 0.0), (0.0, 0.0));
}
