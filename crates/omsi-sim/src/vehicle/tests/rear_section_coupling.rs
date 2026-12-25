//! The articulated bus's rear section as a body of its own: the joint by itself, two bodies
//! without a bus around them (split from `rear_section_body`, whose fixtures these use).

use super::rear_section_body::{articulated_bus, frame, front_section, rear_section};
use super::*;
use crate::rigid::RigidBody;
use crate::rigid::joint::Joint;

/// A coupling of type 0, and one without `[coupling_front_character]` (Omsi.exe's objects
/// start zeroed: the type reads 0), is a lorry's, free about every axis: the joint leaves the
/// part its own roll. A bus joint (type 1) holds it to the front's.
#[test]
fn a_lorrys_coupling_leaves_the_part_its_own_roll() {
    let rear_type = rear_section(false);
    let front_type = front_section(false);
    let roll_after = |character: Option<[f32; 4]>| {
        let mut front = RigidBody::from_definition(&front_type.def, &[]);
        let mut rear = RigidBody::from_definition(&rear_type.def, &[]);
        front.place(DVec3::ZERO, 0.0);
        rear.place(DVec3::new(0.0, -10.2, 0.0), 0.0);
        rear.orientation = (rear.orientation * glam::Quat::from_rotation_y(0.08)).normalize();
        let joint = Joint {
            front_point: Vec3::new(0.0, -5.2, 0.5),
            rear_point: Vec3::new(0.0, 5.0, 0.5),
            character,
            yaw_damping: 0.0,
        };
        assert_eq!(joint.bus_joint(), character.is_some_and(|c| c[3] != 0.0));
        joint.solve(&mut front, &mut rear);
        joint.close(&mut front, &mut rear);
        let right = rear.orientation.mul_vec3(Vec3::X);
        -right.dot(front.orientation.mul_vec3(Vec3::Z)).asin()
    };
    let (none, lorry, bus) = (
        roll_after(None),
        roll_after(Some([52.5, -20.0, 20.0, 0.0])),
        roll_after(Some([52.5, -20.0, 20.0, 1.0])),
    );
    // (closing the joint's points turns both a little: it is off the middle of both)
    assert!((none - 0.08).abs() < 5e-3, "no keyword: {none}");
    assert!((lorry - 0.08).abs() < 5e-3, "type 0: {lorry}");
    assert!(bus.abs() < 1e-3, "type 1: {bus}");
}

/// The joint makes the two sections' speeds at the coupling one in the substep they came
/// apart in, and what one gains the other gives: the momentum of both together, straight and
/// turning, stays what it was, with riders aboard too. So a full pusher's drive, which moves
/// the rear section in its own step, reaches the whole train at once. (OMSI 2 changes the rear
/// section's speed alone and hands the front the force a frame later, and leaves the riders'
/// weight out of it.)
#[test]
fn the_joint_hands_the_front_at_once_what_the_rear_section_gives() {
    let front_type = front_section(false);
    let rear_type = super::articulation::swinging_rear();
    let joint = Joint {
        front_point: Vec3::new(0.0, -5.2, 0.5),
        rear_point: Vec3::new(0.0, 5.0, 0.3),
        character: Some([52.5, -20.0, 20.0, 1.0]),
        yaw_damping: 0.0,
    };
    for riders_kg in [0.0, 3000.0] {
        let mut front = RigidBody::from_definition(&front_type.def, &[]);
        let mut rear = RigidBody::from_definition(&rear_type.def, &[]);
        front.place(DVec3::ZERO, 0.0);
        rear.place(DVec3::new(0.0, -10.2, 0.2), 0.0);
        let empty_mass = rear.mass;
        rear.set_load(&[(riders_kg, Vec3::new(0.0, 0.8, 1.2))]);
        assert_eq!(rear.mass, empty_mass + riders_kg);
        // (the two points at one place, as every substep finds them)
        joint.close(&mut front, &mut rear);
        // its drive made the rear section 3 cm/s faster than the front in its own step, its
        // springs 4 cm/s upwards and the bend 5 cm/s to the side
        front.velocity = Vec3::new(0.0, 8.0, 0.0);
        rear.velocity = Vec3::new(0.05, 8.03, 0.04);
        let momentum = |body: &RigidBody| {
            let turning = body
                .orientation
                .mul_vec3(body.inertia * body.omega)
                .as_dvec3();
            let straight = body.velocity.as_dvec3() * f64::from(body.mass);
            (straight, turning + body.position.cross(straight))
        };
        let of_both = |front: &RigidBody, rear: &RigidBody| {
            let ((front_straight, front_turning), (rear_straight, rear_turning)) =
                (momentum(front), momentum(rear));
            (front_straight + rear_straight, front_turning + rear_turning)
        };
        let before = of_both(&front, &rear);
        let front_before = momentum(&front).0;
        let on_front = joint.solve(&mut front, &mut rear).as_dvec3();
        let after = of_both(&front, &rear);
        assert!(
            on_front.y > 50.0,
            "the rear section pushes: {on_front} N s on the front"
        );
        assert!(
            (momentum(&front).0 - front_before - on_front).length() < 0.05,
            "the front took {} N s, {on_front} N s said",
            momentum(&front).0 - front_before
        );
        assert!(
            (after.0 - before.0).length() < 0.05 && (after.1 - before.1).length() < 0.5,
            "{riders_kg} kg aboard: from {before:?} to {after:?}"
        );
        let speed_at = |body: &RigidBody, point: Vec3| {
            let arm = body.orientation.mul_vec3(point - body.cog);
            body.velocity + body.orientation.mul_vec3(body.omega).cross(arm)
        };
        let apart = speed_at(&rear, joint.rear_point) - speed_at(&front, joint.front_point);
        assert!(
            apart.length() < 1e-3,
            "{riders_kg} kg aboard: {apart} m/s apart at the coupling"
        );
    }
}

/// OMSI 2's model: a braked articulated bus on a slope stands, at 60, 120 and 240 steps a
/// second alike. Once it has settled on its springs it neither creeps nor rocks. (A joint that
/// acted along the world's vertical, across what holds the standing sections, walked it down a
/// tenth by 11 mm an hour; one whose force reached the front a step late rocked it up to 4°
/// at 240 steps.)
#[test]
fn a_standing_articulated_bus_neither_creeps_nor_rocks_on_a_slope_at_any_step_rate() {
    for steps_per_second in [60.0f32, 120.0, 240.0] {
        let mut bus = VehicleInstance::new(
            Arc::new(front_section(true)),
            VehicleHost::new(Default::default()),
        );
        bus.contact = Some(Arc::new(|_x, y, _top| crate::rigid::GroundProbe {
            below: Some(0.1 * y),
            above: None,
        }));
        bus.attach_trailer(Arc::new(rear_section(true)));
        bus.enable_rigid_body();
        bus.rigid.as_mut().unwrap().realistic = false;
        let (mut settled_at, mut crept, mut pitch) = (None, 0.0f64, (f32::MAX, f32::MIN));
        for step in 0..(80.0 * steps_per_second) as usize {
            bus.rigid.as_mut().unwrap().friction = 0.85;
            bus.set_var("Brakeforce", 30_000.0);
            bus.set_var("Axle_Brakeforce_2_L", 15_000.0);
            bus.set_var("Axle_Brakeforce_2_R", 15_000.0);
            bus.set_controls(crate::Controls::default());
            bus.update(1.0 / steps_per_second);
            if (step as f32) < 20.0 * steps_per_second {
                continue;
            }
            let front = bus.rigid.as_ref().unwrap();
            let place = *settled_at.get_or_insert(front.position);
            crept = crept.max((front.position - place).length());
            let nose = front.orientation.mul_vec3(Vec3::Y).z.asin().to_degrees();
            pitch = (pitch.0.min(nose), pitch.1.max(nose));
        }
        assert!(
            crept < 2e-5,
            "{steps_per_second} steps a second: it moved {} mm in a minute",
            crept * 1000.0
        );
        assert!(
            pitch.1 - pitch.0 < 0.001,
            "{steps_per_second} steps a second: its nose swung by {}°",
            pitch.1 - pitch.0
        );
    }
}

/// A pusher pulling away lifts its joint, in both models: the drive at the rear section's
/// wheels turns that section's front end up, and the joint hands the lift on to the front's
/// tail. No term of its own does this; it comes from where the forces act on the two bodies.
#[test]
fn a_pusher_pulling_away_lifts_its_joint() {
    for realistic in [true, false] {
        let mut bus = articulated_bus(0.85);
        bus.rigid.as_mut().unwrap().realistic = realistic;
        for _ in 0..(10 * 60) {
            frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
        }
        let mut joint_height = |drive_torque: f32, seconds: usize| {
            for _ in 0..(seconds * 60) {
                frame(&mut bus, 0.85, 0.0, drive_torque, 0.0);
            }
            let front = bus.rigid.as_ref().unwrap();
            let arm = Vec3::new(0.0, -5.2, 0.5) - front.cog;
            front.position.z + f64::from(front.orientation.mul_vec3(arm).z)
        };
        let (before, standing) = (joint_height(0.0, 1), joint_height(0.0, 1));
        assert!(
            (standing - before).abs() < 1e-4,
            "realistic {realistic}: still settling on its springs, {before} m to {standing} m"
        );
        let pulling_away = joint_height(9000.0, 2);
        assert!(
            pulling_away - standing > 0.002,
            "realistic {realistic}: the joint went from {standing} m to {pulling_away} m"
        );
    }
}

/// The test bus in OMSI 2's model on a road that climbs `grade` along the way it stands,
/// settled on its springs with its brakes on.
fn settled_bus(grade: f64) -> VehicleInstance {
    let mut bus = VehicleInstance::new(
        Arc::new(front_section(true)),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(move |_x, y, _top| crate::rigid::GroundProbe {
        below: Some(grade * y),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear_section(true)));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = false;
    for _ in 0..(8 * SUBSTEPS_PER_SECOND) {
        substep(&mut bus, 30_000.0, 15_000.0, 0.0);
    }
    bus
}

/// One substep a step, so that every substep shows by itself.
const SUBSTEPS_PER_SECOND: usize = 240;

/// One substep with `front_brake` newtons on the front section and `rear_brake` on each of
/// the rear section's two wheels.
fn substep(bus: &mut VehicleInstance, front_brake: f32, rear_brake: f32, steering: f32) {
    bus.rigid.as_mut().unwrap().friction = 0.85;
    bus.set_var("Brakeforce", front_brake);
    bus.set_var("Axle_Brakeforce_2_L", rear_brake);
    bus.set_var("Axle_Brakeforce_2_R", rear_brake);
    bus.set_controls(crate::Controls {
        steering,
        ..Default::default()
    });
    bus.update(1.0 / SUBSTEPS_PER_SECOND as f32);
}

/// What the train weighs (kg) and what its wheels' rolling holds (N).
fn weight_and_rolling(bus: &mut VehicleInstance) -> (f32, f32) {
    let rolling = bus.ty.def.rolling_resistance + bus.trailers[0].ty.def.rolling_resistance;
    let rear_mass = bus.rear_section_body_mut().unwrap().0.mass;
    (bus.rigid.as_ref().unwrap().mass + rear_mass, rolling)
}

/// Braked lightly down a slope of 2 %, the articulated bus rolls on until the brakes of both
/// sections can stop both sections within one substep, and only then is held; from there it
/// stays. (Counting the front section's weight alone held it from two thirds more speed.)
#[test]
fn an_articulated_bus_rolls_to_rest_downhill_before_it_is_held() {
    let mut bus = settled_bus(-0.02);
    let (mass, rolling) = weight_and_rolling(&mut bus);
    let speed = |bus: &VehicleInstance| bus.rigid.as_ref().unwrap().forward_speed();
    for _ in 0..(20 * SUBSTEPS_PER_SECOND) {
        if speed(&bus) > 0.25 {
            break;
        }
        substep(&mut bus, 0.0, 0.0, 0.0);
    }
    assert!(speed(&bus) > 0.25, "it does not roll: {} m/s", speed(&bus));
    let (front_brake, rear_brake) = (4_000.0, 1_500.0);
    let left_over = front_brake + 2.0 * rear_brake + rolling - mass * 9.81 * 0.02;
    let one_substep = left_over / mass / SUBSTEPS_PER_SECOND as f32;
    let mut held_from = None;
    for _ in 0..(10 * SUBSTEPS_PER_SECOND) {
        let before = speed(&bus);
        substep(&mut bus, front_brake, rear_brake, 0.0);
        if bus.rigid.as_ref().unwrap().stood {
            held_from = Some(before);
            break;
        }
    }
    let held_from = held_from.expect("it came to rest");
    assert!(
        held_from.abs() < one_substep * 1.3,
        "held from {held_from} m/s, its brakes take off {one_substep} m/s in a substep"
    );
    for _ in 0..(5 * SUBSTEPS_PER_SECOND) {
        substep(&mut bus, front_brake, rear_brake, 0.0);
    }
    let stopped = bus.rigid.as_ref().unwrap().position;
    for _ in 0..(30 * SUBSTEPS_PER_SECOND) {
        substep(&mut bus, front_brake, rear_brake, 0.0);
    }
    let front = bus.rigid.as_ref().unwrap();
    let crept = (front.position - stopped).length();
    assert!(front.stood && crept < 0.001, "crept {crept} m downhill");
}

/// Braked lightly on the level, forwards and backwards, straight and with the joint at an
/// angle, no substep takes more speed off the bus than its brakes give: it comes to rest
/// without a dead stop.
#[test]
fn an_articulated_bus_comes_to_rest_without_a_dead_stop() {
    for (steering, backwards) in [(0.0, false), (0.0, true), (0.7, false), (0.7, true)] {
        let mut bus = settled_bus(0.0);
        let (mass, rolling) = weight_and_rolling(&mut bus);
        // rolling forwards round the bend, until the joint stands at its angle
        for _ in 0..(if steering == 0.0 { 1 } else { 8 } * SUBSTEPS_PER_SECOND) {
            let on = |body: &mut RigidBody| {
                body.velocity = body.orientation.mul_vec3(Vec3::Y) * 1.5;
            };
            on(bus.rigid.as_mut().unwrap());
            on(bus.rear_section_body_mut().unwrap().0);
            substep(&mut bus, 0.0, 0.0, steering);
        }
        let angle = bus.trailers[0].heading - bus.heading;
        let angle = (angle + 540.0).rem_euclid(360.0) - 180.0;
        assert!((angle.abs() > 8.0) == (steering != 0.0), "at {angle} deg");
        let way = if backwards { -0.3 } else { 0.3 };
        let start = |body: &mut RigidBody| {
            body.velocity = body.orientation.mul_vec3(Vec3::Y) * way;
            body.omega *= way / 1.5;
        };
        start(bus.rigid.as_mut().unwrap());
        start(bus.rear_section_body_mut().unwrap().0);
        let (front_brake, rear_brake) = (3_000.0, 1_000.0);
        let one_substep =
            (front_brake + 2.0 * rear_brake + rolling) / mass / SUBSTEPS_PER_SECOND as f32;
        let mut hardest = 0.0f32;
        for count in 0..(6 * SUBSTEPS_PER_SECOND) {
            let before = bus.rigid.as_ref().unwrap().forward_speed();
            substep(&mut bus, front_brake, rear_brake, steering);
            let front = bus.rigid.as_ref().unwrap();
            // (the first tenth of a second: the brakes take hold)
            if count > SUBSTEPS_PER_SECOND / 10 {
                hardest = hardest.max((front.forward_speed() - before).abs());
            }
        }
        let front = bus.rigid.as_ref().unwrap();
        assert!(
            front.stood && front.forward_speed().abs() < 1e-3,
            "steering {steering}, backwards {backwards}: it still rolls at {} m/s",
            front.forward_speed()
        );
        assert!(
            hardest < one_substep * 3.0,
            "steering {steering}, backwards {backwards}: {hardest} m/s off in one substep, \
             its brakes give {one_substep}"
        );
    }
}

/// A speed the game sets (its cruise control, a vehicle taken over on the move) is both
/// sections' speed. (Set on the front alone, the joint gave a standing rear section its share
/// of it: 4 m/s became 2.4.)
#[test]
fn a_speed_set_is_the_speed_of_both_sections() {
    for realistic in [false, true] {
        let mut bus = articulated_bus(0.85);
        bus.rigid.as_mut().unwrap().realistic = realistic;
        bus.set_speed(4.0);
        frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
        let front = bus.rigid.as_ref().unwrap().forward_speed();
        let rear = bus.trailers[0].body.as_ref().unwrap().forward_speed();
        assert!(
            (front - 4.0).abs() < 0.05 && (rear - 4.0).abs() < 0.05,
            "realistic {realistic}: the front goes at {front} m/s, the rear section at {rear} m/s"
        );
    }
}
