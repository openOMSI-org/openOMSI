//! Tests of how the rear section of an articulated bus bounces on its own springs.

use super::articulation::swinging_rear;
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the axle's height does when the road under a standing rear section steps up 2 cm:
/// the seconds to its first peak, how far past the step it goes (as a share of the step) and
/// where it is three seconds later.
struct Step {
    peak_at: f32,
    overshoot: f64,
    end: f64,
}

/// `spring` and `damper` as the `.bus` file's `achse_feder` / `achse_daempfer` (0: none),
/// `load_kg` aboard, `factor` the scripts' `Axle_Springfactor`.
fn step_up(mass: f32, spring: f32, damper: f32, load_kg: f32, factor: f32, fps: f32) -> Step {
    let mut rear = swinging_rear();
    rear.def.mass = mass;
    rear.def.axles[0].spring = spring;
    rear.def.axles[0].damper = damper;
    let mut v = VehicleInstance::new(
        coupling_test_type(None),
        VehicleHost::new(Default::default()),
    );
    // (the rear section's axle follows the front's two)
    v.set_engine_var("Axle_Springfactor_2_L", factor);
    v.attach_trailer(Arc::new(rear));
    v.trailers[0].load_kg = load_kg;
    let raised = Arc::new(AtomicBool::new(false));
    let up = raised.clone();
    v.contact = Some(Arc::new(move |_x: f64, _y: f64, _top: f64| {
        crate::rigid::GroundProbe {
            below: Some(if up.load(Ordering::Relaxed) {
                0.02
            } else {
                0.0
            }),
            above: None,
        }
    }));
    let dt = 1.0 / fps;
    v.update_trailers(dt);
    v.update_trailers(dt);
    let start = v.trailers[0].axle_z.expect("on the road");
    assert!(start.abs() < 1e-9, "at rest on level road: {start}");
    raised.store(true, Ordering::Relaxed);
    let (mut most, mut peak_at, mut end) = (0.0f64, 0.0f32, 0.0f64);
    for i in 0..(3.0 * fps) as usize {
        v.update_trailers(dt);
        let z = v.trailers[0].axle_z.expect("on the road");
        assert!(z.is_finite() && z.abs() < 0.1, "the axle ran away: {z}");
        if z > most {
            (most, peak_at) = (z, (i + 1) as f32 * dt);
        }
        end = z;
    }
    Step {
        peak_at,
        overshoot: most / 0.02 - 1.0,
        end,
    }
}

/// A sprung mass with natural frequency `hz` and damping ratio `zeta` overshoots a step and
/// peaks as this.
fn expect(got: &Step, hz: f64, zeta: f64) {
    let root = (1.0 - zeta * zeta).sqrt();
    let peak_at = 0.5 / (hz * root);
    let overshoot = (-std::f64::consts::PI * zeta / root).exp();
    assert!(
        (got.peak_at as f64 - peak_at).abs() < 0.02 * peak_at,
        "peak after {} s, a {hz:.3} Hz / {zeta:.3} body peaks after {peak_at:.4} s",
        got.peak_at
    );
    assert!(
        (got.overshoot - overshoot).abs() < 0.015,
        "overshoot {}, a {hz:.3} Hz / {zeta:.3} body overshoots {overshoot:.3}",
        got.overshoot
    );
    assert!((got.end - 0.02).abs() < 0.001, "settled at {}", got.end);
}

/// The natural frequency and damping ratio of `spring` kN/m and `damper` kNs/m a wheel, two
/// wheels, under the 7.2 t test section: its axle carries what the joint does not (its
/// centre of gravity 0.4 m ahead of the axle, the joint 4.6 m ahead of it).
fn by_hand(spring: f64, damper: f64, riders_kg: f64) -> (f64, f64) {
    let carried = 7200.0 * (1.0 - 0.4 / 4.6) * (1.0 + riders_kg / 7200.0);
    let (k, c) = (2000.0 * spring, 2000.0 * damper);
    (
        (k / carried).sqrt() / std::f64::consts::TAU,
        c / (2.0 * (k * carried).sqrt()),
    )
}

/// The rear section bounces as its own `achse_feder` / `achse_daempfer` and the weight on its
/// axle make it, not at one fixed rate for every bus.
#[test]
fn the_rear_section_bounces_by_its_own_springs_and_dampers() {
    for (spring, damper) in [(120.0, 10.0), (214.0, 17.5), (400.0, 40.0)] {
        let got = step_up(7.2, spring, damper, 0.0, 1.0, 500.0);
        let (hz, zeta) = by_hand(spring as f64, damper as f64, 0.0);
        expect(&got, hz, zeta);
    }
}

/// People aboard weigh on the same springs, and the scripts' `Axle_Springfactor` (air
/// springs, kneeling) stiffens or softens them, as for the front section.
#[test]
fn riders_and_the_spring_factor_change_the_rear_sections_bounce() {
    let (hz, zeta) = by_hand(214.0, 17.5, 3000.0);
    expect(&step_up(7.2, 214.0, 17.5, 3000.0, 1.0, 500.0), hz, zeta);
    let (hz, zeta) = by_hand(214.0 * 0.6, 17.5, 0.0);
    expect(&step_up(7.2, 214.0, 17.5, 0.0, 0.6, 500.0), hz, zeta);
}

/// A file that gives no spring or damper keeps the bounce of a bus body: 1.6 Hz, damping
/// ratio 0.35.
#[test]
fn a_rear_section_without_springs_in_its_file_bounces_as_a_bus_body() {
    expect(&step_up(7.2, 0.0, 0.0, 0.0, 1.0, 500.0), 1.6, 0.35);
}

/// A very stiff, strongly damped file on a light section does not blow up at a low frame
/// rate.
#[test]
fn stiff_springs_stay_steady_at_a_low_frame_rate() {
    for fps in [20.0, 60.0] {
        let got = step_up(1.0, 3000.0, 100.0, 0.0, 1.0, fps);
        assert!(got.overshoot < 0.05, "{fps} fps: {}", got.overshoot);
        assert!((got.end - 0.02).abs() < 0.001, "{fps} fps: {}", got.end);
    }
}
