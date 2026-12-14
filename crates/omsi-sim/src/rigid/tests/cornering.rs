//! The realistic model's cornering stiffness: one measured bus tyre, a twin pair where the
//! axle runs one, and the axle's compliance (`tyre::side_cornering_stiffness`), against the
//! one 12 m city bus whose handling was measured (Yu 2007, Penn State).

use super::super::tyre::{
    OTHER_AXLE_COMPLIANCE, STEER_AXLE_COMPLIANCE, TWIN_PAIR, patch_stiffness,
    side_cornering_stiffness, tyre_cornering_stiffness,
};
use super::*;

/// `bus()` with twin tyres on its rear axle, as a city bus runs them (one side's contact 0.6 m,
/// as the stock NL202's).
fn bus_with_twin_rear() -> Vehicle {
    let mut definition = bus();
    definition.axles[1].max_width = 2.4;
    definition.axles[1].min_width = 1.2;
    definition
}

/// A step of `steer` at a steady `kmh` in the realistic model, the speed held by the drive:
/// the steady yaw rate against the one the steering geometry asks for (1 = the bus follows its
/// wheels), the time it takes to reach 90 % of it (s) and the highest yaw rate against the
/// steady one.
fn step_steer(definition: &Vehicle, kmh: f32, steer: f32) -> (f32, f32, f32) {
    let flat = road(1e9, 0.0);
    let mut body = RigidBody::from_definition(definition, &[]);
    body.realistic = true;
    body.place(DVec3::ZERO, 0.0);
    run(&mut body, 2.0, 0.0, 0.0, &flat);
    let speed = kmh / 3.6;
    body.velocity = body.orientation.mul_vec3(Vec3::Y) * speed;
    for wheel in body.wheels.iter_mut() {
        wheel.spin = speed / wheel.radius;
    }
    let step = 1.0 / 60.0;
    let no_brakes = vec![0.0; body.wheels.len()];
    let drive =
        |body: &RigidBody| ((speed - body.forward_speed()) * body.mass * 2.0 + 1000.0) * 0.47;
    for _ in 0..180 {
        let torque = drive(&body);
        body.step(step, torque, &no_brakes, 0.0, &flat);
    }
    let seconds = 8.0;
    let steps = (seconds / step) as usize;
    let mut yaw_rates = Vec::with_capacity(steps);
    for _ in 0..steps {
        let torque = drive(&body);
        body.step(step, torque, &no_brakes, steer, &flat);
        yaw_rates.push(body.omega.z.abs());
    }
    let steady = yaw_rates[steps - 60..].iter().sum::<f32>() / 60.0;
    let geometry = body.forward_speed() * steer * definition.inv_min_turn_radius;
    let reach = yaw_rates
        .iter()
        .position(|&yaw| yaw >= 0.9 * steady)
        .unwrap_or(steps) as f32
        * step;
    let peak = yaw_rates.iter().fold(0.0f32, |most, &yaw| most.max(yaw));
    (steady / geometry, reach, peak / steady)
}

/// The understeer gradient (°/g) of a bus with wheelbase `wheelbase` (m) that turns at
/// `yaw_over_geometry` of what its steering asks at `kmh`: (1 / that − 1) L g / v².
fn understeer_gradient(yaw_over_geometry: f32, wheelbase: f32, kmh: f32) -> f32 {
    let speed = kmh / 3.6;
    ((1.0 / yaw_over_geometry - 1.0) * wheelbase * 9.81 / (speed * speed)).to_degrees()
}

/// The tyre is the measured Michelin 12R22.5 at 100 psi: Al-Solihat 2008's Table 4.1 fit at
/// its four loads, in proportion to the load below the fitted range and no stiffer above it.
#[test]
fn a_bus_tyre_corners_as_the_measured_12r22_5_does() {
    for (load, measured) in [
        (10_000.0f32, 88_700.0f32),
        (12_200.0, 105_900.0),
        (20_000.0, 158_700.0),
        (30_000.0, 201_900.0),
    ] {
        let stiffness = tyre_cornering_stiffness(load);
        assert!(
            (stiffness - measured).abs() < 0.005 * measured,
            "{load} N: {stiffness} N/rad against {measured}"
        );
    }
    let at_the_fit = tyre_cornering_stiffness(5_000.0);
    assert!((tyre_cornering_stiffness(2_500.0) - at_the_fit / 2.0).abs() < 1.0);
    assert_eq!(
        tyre_cornering_stiffness(45_000.0),
        tyre_cornering_stiffness(30_000.0)
    );
}

/// Per newton of load the steer axle is the softest side of a bus (its linkage gives most),
/// a twin pair the stiffest, and a single tyre behind the steer axle (a tag axle) between them:
/// the stiffness of each from the measured tyre, the twin pair's factor and the compliance.
#[test]
fn the_steer_axle_is_softer_per_newton_than_a_single_or_twin_rear_axle() {
    let body = RigidBody::from_definition(&bus_with_twin_rear(), &[]);
    let (front, rear) = (&body.wheels[0], &body.wheels[2]);
    assert!(front.steered && !front.twin_tyres, "{front:?}");
    assert!(!rear.steered && rear.twin_tyres, "{rear:?}");
    let mut single_rear = rear.clone();
    single_rear.twin_tyres = false;
    let load = 25_000.0;
    let steer = side_cornering_stiffness(load, front);
    let single = side_cornering_stiffness(load, &single_rear);
    let twin = side_cornering_stiffness(load, rear);
    assert_eq!(
        steer,
        STEER_AXLE_COMPLIANCE * tyre_cornering_stiffness(load)
    );
    assert_eq!(
        single,
        OTHER_AXLE_COMPLIANCE * tyre_cornering_stiffness(load)
    );
    assert_eq!(
        twin,
        OTHER_AXLE_COMPLIANCE * TWIN_PAIR * tyre_cornering_stiffness(load / 2.0)
    );
    assert!(steer < single && single < twin, "{steer} {single} {twin}");
    // the patch's spring is that over the relaxation length
    assert!((patch_stiffness(load, front) * 0.9 * front.radius - steer).abs() < 1e-3 * steer);
}

/// The realistic bus understeers as the one measured 12 m city bus does: 2.3–5.1 °/g (Yu
/// 2007, Penn State, Table 4-4, p. 81; Yu, HVTT, p. 7) at 30 and 50 km/h. With 14 per radian
/// on every axle it steered neutrally, 0.0 °/g, whatever the constant.
#[test]
fn the_realistic_bus_understeers_as_a_measured_city_bus_does() {
    let definition = bus_with_twin_rear();
    let wheelbase = definition.axles[0].long - definition.axles[1].long;
    for kmh in [30.0, 50.0] {
        let (yaw_over_geometry, _, _) = step_steer(&definition, kmh, 0.05);
        let gradient = understeer_gradient(yaw_over_geometry, wheelbase, kmh);
        assert!(
            (2.3..=5.1).contains(&gradient),
            "{kmh} km/h: {gradient:.2} °/g (yaw {yaw_over_geometry:.3} of the steering's)"
        );
    }
}

/// The realistic bus answers a step steer at 24 km/h as the measured city bus does: 90 % of
/// its yaw rate in 0.40 s, about 4 % past it (Yu 2007, Table 4-5, p. 86). It took 0.1 s.
#[test]
fn the_realistic_bus_answers_a_step_steer_as_a_measured_city_bus_does() {
    let (_, reach, overshoot) = step_steer(&bus_with_twin_rear(), 24.0, 0.05);
    assert!((0.3..=0.5).contains(&reach), "90 % in {reach:.2} s");
    assert!(overshoot < 1.10, "overshoot {overshoot:.3}");
}

/// An axle whose block gives no `achse_minwidth` (or 0) runs single tyres: a sloppy axle block
/// in a mod does not get a twin pair's stiffness by accident.
#[test]
fn an_axle_without_a_minimum_width_runs_single_tyres() {
    let mut definition = bus_with_twin_rear();
    definition.axles[1].min_width = 0.0;
    let body = RigidBody::from_definition(&definition, &[]);
    assert!(body.wheels.iter().all(|wheel| !wheel.twin_tyres));
    let twin = RigidBody::from_definition(&bus_with_twin_rear(), &[]);
    assert!(twin.wheels[2].twin_tyres && twin.wheels[3].twin_tyres);
}

/// The steer axle runs single tyres however wide its contact: twin tyres cannot turn on a
/// kingpin. A coach's front axle 0.42 m wide a side (or a block that gives a front axle twin
/// widths) corners on its single tyres, not 1.91 times as stiffly.
#[test]
fn a_steer_axle_runs_single_tyres_however_wide() {
    for side in [0.42f32, 0.6] {
        let mut definition = bus_with_twin_rear();
        definition.axles[0].min_width = definition.axles[0].max_width - 2.0 * side;
        let body = RigidBody::from_definition(&definition, &[]);
        assert!(
            body.wheels[0].steered && !body.wheels[0].twin_tyres,
            "front {side} m a side"
        );
        assert!(body.wheels[2].twin_tyres, "rear");
    }
}

/// Behind the steer axle a side counts as a twin pair from between the widest single tyre a
/// bus runs (a 445/65R22.5, 0.445 m) and the narrowest twin pair (two 245/70R19.5, 0.516 m):
/// a 0.44 m single stays single, a 0.50 m pair is a pair.
#[test]
fn the_twin_threshold_lies_between_the_widest_single_and_the_narrowest_pair() {
    for (side, twins) in [(0.44f32, false), (0.50, true)] {
        let mut definition = bus_with_twin_rear();
        definition.axles[1].min_width = definition.axles[1].max_width - 2.0 * side;
        let body = RigidBody::from_definition(&definition, &[]);
        assert_eq!(body.wheels[2].twin_tyres, twins, "rear {side} m a side");
    }
}
