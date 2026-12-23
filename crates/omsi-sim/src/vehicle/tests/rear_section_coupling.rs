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
