//! The articulated bus's rear section as a body of its own: OMSI 2's coupling by itself, two
//! bodies and the joint without a bus around them (split from `rear_section_body`, whose
//! fixtures these use).

use super::rear_section_body::{front_section, rear_section};
use super::*;
use crate::rigid::joint::Joint;

/// A coupling of type 0, and one without `[coupling_front_character]` (Omsi.exe's objects
/// start zeroed: the type reads 0), is a lorry's, free about every axis: OMSI 2's coupling
/// leaves the part its own roll. A bus joint (type 1) holds it to the front's.
#[test]
fn a_lorrys_coupling_leaves_the_part_its_own_roll() {
    let rear_type = rear_section(false);
    let front_type = front_section(false);
    let roll_after = |character: Option<[f32; 4]>| {
        let mut front = crate::rigid::RigidBody::from_definition(&front_type.def, &[]);
        let mut rear = crate::rigid::RigidBody::from_definition(&rear_type.def, &[]);
        front.place(DVec3::ZERO, 0.0);
        rear.place(DVec3::new(0.0, -10.0, 0.0), 0.0);
        rear.orientation = (rear.orientation * glam::Quat::from_rotation_y(0.08)).normalize();
        let joint = Joint {
            front_point: Vec3::new(0.0, -5.2, 0.5),
            rear_point: Vec3::new(0.0, 5.0, 0.5),
            character,
            yaw_damping: 0.0,
        };
        joint.couple_as_omsi(&front, &mut rear, 1.0 / 60.0, Vec3::ZERO);
        let right = rear.orientation.mul_vec3(Vec3::X);
        -right.dot(front.orientation.mul_vec3(Vec3::Z)).asin()
    };
    assert!(
        !Joint {
            front_point: Vec3::ZERO,
            rear_point: Vec3::ZERO,
            character: None,
            yaw_damping: 0.0
        }
        .bus_joint()
    );
    assert!(
        (roll_after(None) - 0.08).abs() < 1e-3,
        "no keyword: {}",
        roll_after(None)
    );
    assert!((roll_after(Some([52.5, -20.0, 20.0, 0.0])) - 0.08).abs() < 1e-3);
    assert!(roll_after(Some([52.5, -20.0, 20.0, 1.0])).abs() < 1e-3);
}

/// OMSI 2's coupling makes the rear section's speed at the coupling the front's in all three
/// components at once, as Omsi.exe does: with the impulse through the point's whole response
/// to an impulse there (its mass and its inertia together), worked out here from the GN92's
/// figures as Omsi.exe works it out. Done one axis after another, the vertical correction left
/// about 8 % of itself in the speed along the bus (the rear section's pitch ties the two).
#[test]
fn omsis_coupling_matches_the_speed_at_the_coupling_in_all_three_components_at_once() {
    let front_type = front_section(false);
    let rear_type = super::articulation::swinging_rear();
    let mut front = crate::rigid::RigidBody::from_definition(&front_type.def, &[]);
    let mut rear = crate::rigid::RigidBody::from_definition(&rear_type.def, &[]);
    front.place(DVec3::ZERO, 0.0);
    rear.place(DVec3::new(0.0, -10.0, 0.0), 0.0);
    let joint = Joint {
        front_point: Vec3::new(0.0, -5.2, 0.5),
        rear_point: Vec3::new(0.0, 5.0, 0.3),
        character: Some([52.5, -20.0, 20.0, 1.0]),
        yaw_damping: 0.0,
    };
    // the front rolls on at 8 m/s; the rear section at the coupling 4 cm/s up and 3 cm/s
    // slower (no speed across: nothing that would roll it, whose rate the coupling keeps;
    // and within OMSI 2's cap of 1e5 N on the force it hands over)
    front.velocity = Vec3::new(0.0, 8.0, 0.0);
    rear.velocity = Vec3::new(0.0, 7.97, 0.04);
    // where the coupling put it, before its speed is set
    let mut placed = rear.clone();
    joint.couple_as_omsi(&front, &mut placed, 0.0, Vec3::ZERO);
    (placed.velocity, placed.omega) = (rear.velocity, rear.omega);
    let arm = placed
        .orientation
        .mul_vec3(joint.rear_point - placed.cog)
        .as_dvec3();
    // the reference: the point's response to a unit impulse along each axis (f64), inverted
    let (mass, inertia) = (placed.mass as f64, placed.inertia.as_dvec3());
    let (turn, back) = (
        placed.orientation.as_dquat(),
        placed.orientation.inverse().as_dquat(),
    );
    let column = |axis: DVec3| {
        let spin = turn.mul_vec3(back.mul_vec3(arm).cross(back.mul_vec3(axis)) / inertia);
        axis / mass + spin.cross(arm)
    };
    let response = glam::DMat3::from_cols(column(DVec3::X), column(DVec3::Y), column(DVec3::Z));
    let front_arm = front
        .orientation
        .mul_vec3(joint.front_point - front.cog)
        .as_dvec3();
    let front_speed = front.velocity.as_dvec3()
        + front
            .orientation
            .as_dquat()
            .mul_vec3(front.omega.as_dvec3())
            .cross(front_arm);
    let rear_speed = placed.velocity.as_dvec3() + turn.mul_vec3(placed.omega.as_dvec3()).cross(arm);
    let expected = response.inverse().mul_vec3(front_speed - rear_speed);
    let dt = 1.0 / 60.0;
    let (force, _) = joint.couple_as_omsi(&front, &mut rear, dt, Vec3::ZERO);
    // its speed at the coupling is the front's, every component
    let speed_after = rear.velocity.as_dvec3()
        + rear
            .orientation
            .as_dquat()
            .mul_vec3(rear.omega.as_dvec3())
            .cross(arm);
    assert!(
        (speed_after - front_speed).length() < 1e-4,
        "{speed_after} m/s at the coupling, the front's {front_speed} m/s"
    );
    // the impulse is Omsi.exe's, and the front takes it as a force averaged with the frame
    // before's (none here)
    let impulse = (rear.velocity - placed.velocity).as_dvec3() * mass;
    assert!(
        (impulse - expected).length() < 1e-3 * expected.length(),
        "{impulse} N s, {expected} N s expected"
    );
    let handed = -expected / dt as f64 / 2.0;
    assert!(
        (force.as_dvec3() - handed).length() < 1e-3 * handed.length(),
        "{force} N handed over, {handed} N expected"
    );
}

/// What OMSI 2's coupling takes from the rear section's momentum, the front gets in full, with
/// riders aboard too: a full pusher's drive, which moves the rear section in its own step,
/// reaches the whole train. (OMSI 2 leaves the riders out of the coupling and loses their
/// share: with 3 t in a rear section of 7.2 t nearly a third.)
#[test]
fn omsis_coupling_hands_the_front_all_the_momentum_a_full_rear_section_loses() {
    let front_type = front_section(false);
    let rear_type = super::articulation::swinging_rear();
    let joint = Joint {
        front_point: Vec3::new(0.0, -5.2, 0.5),
        rear_point: Vec3::new(0.0, 5.0, 0.3),
        character: Some([52.5, -20.0, 20.0, 1.0]),
        yaw_damping: 0.0,
    };
    let dt = 1.0 / 60.0;
    for riders_kg in [0.0, 3000.0] {
        let mut front = crate::rigid::RigidBody::from_definition(&front_type.def, &[]);
        let mut rear = crate::rigid::RigidBody::from_definition(&rear_type.def, &[]);
        front.place(DVec3::ZERO, 0.0);
        rear.place(DVec3::new(0.0, -10.0, 0.0), 0.0);
        let empty_mass = rear.mass;
        rear.set_load(&[(riders_kg, Vec3::new(0.0, 0.8, 1.2))]);
        assert_eq!(rear.mass, empty_mass + riders_kg);
        // its drive made the rear section 3 cm/s faster than the front in its own step
        front.velocity = Vec3::new(0.0, 8.0, 0.0);
        rear.velocity = Vec3::new(0.0, 8.03, 0.0);
        let (force, _) = joint.couple_as_omsi(&front, &mut rear, dt, Vec3::ZERO);
        let lost = (8.03 - rear.velocity.y) * rear.mass;
        // (the force is averaged with the frame before's, none here: half of it now, the other
        // half with the next frame's)
        let handed_over = 2.0 * force.y * dt;
        assert!(lost > 50.0, "something to hand over: {lost} N s");
        assert!(
            (handed_over - lost).abs() < 0.01 * lost,
            "{riders_kg} kg aboard: the rear section lost {lost} N s, the front got {handed_over} N s"
        );
    }
}
