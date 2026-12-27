use super::*;

const P: f64 = 1.0 / 170.0;

/// Frames shown `shown` refreshes apart, each started up to `late` periods late: the
/// steps given. The game's clock never strays from the wall's.
fn run(steps: &mut SteadySteps, period: f64, shown: &[u32], late: f64) -> Vec<f64> {
    let (mut wall, mut before, mut given, mut seed) = (0.0, 0.0, 0.0, 7u32);
    let owed = steps.owed;
    shown
        .iter()
        .map(|&n| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            wall += n as f64 * period;
            let at = wall + (seed >> 16) as f64 / 65_536.0 * late * period;
            let step = steps.step(at - before);
            before = at;
            given += step;
            assert!((given - at - owed).abs() < 2.0 * period, "{given} {at}");
            step
        })
        .collect()
}

fn settled(refresh: f64, period: f64) -> SteadySteps {
    let mut s = SteadySteps {
        refresh: Some(refresh),
        ..Default::default()
    };
    run(&mut s, period, &[1; 1000], 0.4);
    s
}

fn widest(steps: &[f64], n: f64) -> f64 {
    steps.iter().map(|s| (s / P - n).abs()).fold(0.0, f64::max)
}

#[test]
fn frames_started_unevenly_give_even_steps() {
    let mut s = settled(P, P);
    assert!(s.on);
    assert!(widest(&run(&mut s, P, &[1; 2000], 0.4), 1.0) < 0.03);
    // (59 reported for 59.94, 60 for 59.94)
    for reported in [59.0, 60.0] {
        let mut s = settled(P * 59.94 / reported, P);
        assert!(s.on);
        assert!(widest(&run(&mut s, P, &[1; 2000], 0.3), 1.0) < 0.05);
    }
}

#[test]
fn a_missed_refresh_counts_as_two() {
    let mut s = settled(P, P);
    let mut shown = [1; 200];
    shown[100] = 2;
    let steps = run(&mut s, P, &shown, 0.2);
    let total: f64 = steps.iter().sum();
    assert!((total / P - 201.0).abs() < 0.5, "{total}");
    assert!(
        widest(&steps[100..101], 2.0) < 0.05,
        "{:?}",
        &steps[98..103]
    );
    assert!(widest(&steps[..100], 1.0) < 0.05 && widest(&steps[101..], 1.0) < 0.05);
}

#[test]
fn any_other_pace_gives_the_time_as_measured() {
    let raw = |s: &mut SteadySteps, t: f64| (s.step(t) - t).abs() < 0.1 * t;
    // (a wrong rate reported, or a variable one)
    for period in [P * 0.5, P * 0.9, P * 1.2, P * 1.5] {
        let mut s = settled(P, period);
        assert!(!s.on && raw(&mut s, period));
    }
    let mut s = settled(P, P);
    assert!(raw(&mut s, 10.0 * P), "a long frame");
    s.refresh = None;
    assert!(raw(&mut s, 0.7 * P) && !s.on);
}
