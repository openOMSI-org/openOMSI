//! The realistic model's cornering stiffness: one measured bus tyre, a twin pair where the
//! axle runs one, and the steering's give (`tyre::side_cornering_stiffness`), against the one
//! 12 m city bus whose handling was measured (Yu 2007, Penn State).

use super::super::tyre::{patch_stiffness, side_cornering_stiffness, tyre_cornering_stiffness};
use super::*;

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

/// Per newton of load the steer axle is the softest side of a bus (its steering gives), a twin
/// pair the stiffest, and a single tyre behind the steer axle (a tag axle) between them. Behind
/// the steer axle an axle keeps what its tyres have.
#[test]
fn the_steer_axle_is_softer_per_newton_than_a_single_or_twin_rear_axle() {
    let body = RigidBody::from_definition(&bus(), &[]);
    let (front, rear) = (&body.wheels[0], &body.wheels[2]);
    assert!(front.steered && !front.twin_tyres, "{front:?}");
    assert!(!rear.steered && rear.twin_tyres, "{rear:?}");
    let mut single_rear = rear.clone();
    single_rear.twin_tyres = false;
    let load = 25_000.0;
    let steer = side_cornering_stiffness(load, front);
    let single = side_cornering_stiffness(load, &single_rear);
    let twin = side_cornering_stiffness(load, rear);
    assert!(steer < single && single < twin, "{steer} {single} {twin}");
    assert_eq!(single, tyre_cornering_stiffness(load));
    assert_eq!(twin, 1.91 * tyre_cornering_stiffness(load / 2.0));
    // the patch's spring is that over the relaxation length
    assert!((patch_stiffness(load, front) * 0.9 * front.radius - steer).abs() < 1e-3 * steer);
}

/// The steer axle keeps what a truck handbook calculates for its reference vehicle (Fancher et
/// al. 1986, UMTRI-86-12, Fig. 2.3.8, p. 80): 0.70 of its tyres' stiffness at 12 000 lb, from
/// which the steering's give was taken, and 0.725 at 10 000 lb, which was not used for it.
#[test]
fn the_steer_axle_keeps_the_share_a_truck_handbook_gives() {
    let body = RigidBody::from_definition(&bus(), &[]);
    let front = &body.wheels[0];
    assert!(front.steered);
    for (axle_load_lb, share) in [(12_000.0f32, 0.70f32), (10_000.0, 0.725)] {
        let side_load = axle_load_lb * 4.448 / 2.0;
        let kept = side_cornering_stiffness(side_load, front) / tyre_cornering_stiffness(side_load);
        assert!(
            (kept - share).abs() < 0.01,
            "{axle_load_lb} lb: {kept:.3} against {share}"
        );
    }
}

/// The bus of the tests understeers within what the one measured 12 m city bus showed, at 30 and
/// 50 km/h: from 2.3 °/g, the least of its first report (2.3 and 3.6 in right and left turns, Yu
/// 2007, Penn State, Table 4-4, p. 80), to 5.1, the most of its second (3.2 and 5.1, Yu, HVTT,
/// p. 7). With 14 per radian on every axle it steered neutrally, 0.0 °/g, whatever the constant.
#[test]
fn the_realistic_bus_understeers_as_a_measured_city_bus_does() {
    let definition = bus();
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

/// The measured city bus itself (Yu 2007, Penn State, Table 4-6, p. 91: 12 372 kg, its axles
/// 4.057 m ahead of and 2.171 m behind its centre of gravity, 130 760 kg m² in yaw) understeers
/// as it did in its circles, 2.3 to 5.1 °/g (see the test above), at the 24 km/h of its step
/// steers. It lies near the lower end. No number in the law comes from that bus, but that only the
/// steer axle gives was chosen knowing how it comes out here: a check that the law is plausible,
/// no proof of it. Its springs, tyre diameter and height of the centre of gravity are not stated
/// there and are those of `bus()`.
///
/// The law misses that bus's step steer: 90 % of the yaw rate in 0.25 s with the wheel turned at
/// once, against the 0.40 s measured (Table 4-5, p. 85), outside a fifth either way of it.
#[test]
fn the_measured_city_bus_understeers_as_it_did() {
    let mut definition = bus();
    definition.mass = 12.372;
    definition.moment_of_inertia[1] = 130.76;
    definition.axles[0].long = 4.057;
    definition.axles[1].long = -2.171;
    definition.rot_pnt_long = -2.171;
    definition.cog = Some([0.0, 0.0, definition.cog_height]);
    let (yaw_over_geometry, _, _) = step_steer(&definition, 24.0, 0.05);
    let gradient = understeer_gradient(yaw_over_geometry, 4.057 + 2.171, 24.0);
    assert!(
        (2.3..=5.1).contains(&gradient),
        "{gradient:.2} °/g (yaw {yaw_over_geometry:.3} of the steering's)"
    );
}

/// The bus takes time to answer a step steer at 24 km/h: 90 % of its yaw rate comes later than
/// the 0.1 s it took with 14 per radian on every axle, and no later than the 0.40 s of the
/// measured city bus (Yu 2007, Table 4-5, p. 85), whose driver took half a second to turn the
/// wheel. The model answers faster than that bus did (see the test above); 0.15 s is a chosen limit.
#[test]
fn the_realistic_bus_takes_time_to_answer_a_step_steer() {
    let (_, reach, overshoot) = step_steer(&bus(), 24.0, 0.05);
    assert!((0.15..=0.40).contains(&reach), "90 % in {reach:.3} s");
    assert!(overshoot < 1.10, "overshoot {overshoot:.3}");
}

/// Twin tyres by the axle's role, not its width: a city bus's driven axle runs twins whatever
/// its block's contact width says (a 2.55 / 2.05 m band read as one tyre), its
/// steer axle singles however wide.
#[test]
fn a_city_buss_driven_axle_runs_twins_and_its_steer_axle_singles() {
    for (max, min) in [(2.55f32, 2.05), (2.4, 1.2)] {
        let mut definition = bus();
        definition.axles[1].max_width = max;
        definition.axles[1].min_width = min;
        definition.axles[0].min_width = definition.axles[0].max_width - 1.2;
        let body = RigidBody::from_definition(&definition, &[]);
        assert!(
            body.wheels[0].steered && !body.wheels[0].twin_tyres,
            "front, {max}/{min}"
        );
        assert!(
            body.wheels[2].twin_tyres && body.wheels[3].twin_tyres,
            "rear, {max}/{min}"
        );
    }
}

/// The axle's role alone decides its tyres, not what the vehicle weighs.
#[test]
fn a_light_vehicle_is_shod_as_a_heavy_one() {
    for mass in [1.5f32, 4.8, 5.2, 18.0] {
        let mut definition = bus();
        definition.mass = mass;
        let body = RigidBody::from_definition(&definition, &[]);
        assert!(
            (body.wheels.iter()).all(|wheel| wheel.twin_tyres != wheel.steered),
            "{mass} t"
        );
    }
}

/// On three axles: a non-driven axle behind the driven one (a tag axle) runs singles; one
/// ahead of it (an articulated bus's centre axle) twins; and on a part with no driven axle of
/// its own (a pusher's front section) the axles behind the steer axle twin.
#[test]
fn a_tag_axle_runs_singles_and_a_centre_axle_twins() {
    let mut tag = bus();
    let mut third = tag.axles[1].clone();
    third.long -= 1.4;
    third.driven = false;
    tag.axles.push(third);
    let body = RigidBody::from_definition(&tag, &[]);
    assert!(body.wheels[2].twin_tyres, "drive axle");
    assert!(!body.wheels[4].twin_tyres, "tag axle");
    let mut centre = tag.clone();
    centre.axles[1].driven = false;
    centre.axles[2].driven = true;
    let body = RigidBody::from_definition(&centre, &[]);
    assert!(
        body.wheels[2].twin_tyres && body.wheels[4].twin_tyres,
        "centre and drive axle"
    );
    let mut pusher_front = bus();
    pusher_front.axles[1].driven = false;
    let body = RigidBody::from_definition(&pusher_front, &[]);
    assert!(body.wheels[2].twin_tyres, "a pusher front's centre axle");
}

/// A solo bus whose file has a front coupling as well steers with its front axle all the same:
/// single tyres there, twins on the driven one. Any vehicle may have that coupling, so it does
/// not make one a rear section.
#[test]
fn a_solo_bus_with_a_front_coupling_keeps_single_tyres_on_its_steer_axle() {
    let mut definition = bus();
    definition.coupling_front = Some(omsi_vehicle::vehicle::Coupling {
        pos: [0.0, 6.0, 0.4],
    });
    let body = RigidBody::from_definition(&definition, &[]);
    let twins =
        |axle: usize| body.wheels[2 * axle].twin_tyres && body.wheels[2 * axle + 1].twin_tyres;
    let singles =
        |axle: usize| !body.wheels[2 * axle].twin_tyres && !body.wheels[2 * axle + 1].twin_tyres;
    assert!(singles(0), "steer axle");
    assert!(twins(1), "driven axle");
}

/// A rear section's front-most axle is no steer axle (the front's steers): its one driven axle
/// runs twins, on a light section (3.45 t) as on a heavy one.
#[test]
fn a_rear_sections_axle_runs_twins() {
    let mut rear = bus();
    rear.axles.remove(0);
    for mass in [7.2f32, 3.45] {
        rear.mass = mass;
        let mut body = RigidBody::from_definition(&rear, &[]);
        body.shoe_for_train(&rear);
        assert!(body.wheels.iter().all(|wheel| wheel.twin_tyres), "{mass} t");
    }
}
