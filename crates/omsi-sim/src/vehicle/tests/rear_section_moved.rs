//! The articulated bus put down somewhere else (a teleport, the vehicle placed anew, a crowded
//! LAN spawn) or taken over from its rear section's body: that body never stays behind.

use super::rear_section_body::{
    frame, front_section, post_where_the_rear_section_cuts_in, rear_section, tight_front,
};
use super::*;

const FRICTION: f32 = 0.85;

/// The test bus on a level road, its rear section a body of its own.
fn bus_on_the_road(front: VehicleType, realistic: bool) -> VehicleInstance {
    let mut bus = VehicleInstance::new(Arc::new(front), VehicleHost::new(Default::default()));
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear_section(true)));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = realistic;
    bus
}

/// Driven round a bend for six seconds: the joint stands at an angle, the bus moves.
fn driven_bus(realistic: bool) -> VehicleInstance {
    let mut bus = bus_on_the_road(front_section(true), realistic);
    for _ in 0..(6 * 60) {
        frame(&mut bus, FRICTION, 0.6, 6000.0, 0.0);
    }
    assert!(bus.trailers[0].body.is_some() && bus.physics.speed > 2.0);
    bus
}

/// Put down at `place` as the game does it (`omsi-app` `admin::teleport`, `placing::put_vehicle`).
/// The front's wheels are stopped as well: `RigidBody::place` leaves them turning, and a solo
/// bus rolls on a little from that too, which would hide what the joint does.
fn put_down(bus: &mut VehicleInstance, place: DVec3, heading: f64) {
    bus.position = place;
    bus.heading = heading;
    let front = bus.rigid.as_mut().unwrap();
    front.place(place, heading);
    for wheel in &mut front.wheels {
        (wheel.spin, wheel.slipping, wheel.locked) = (0.0, false, false);
    }
    for part in bus.trailers.iter_mut() {
        part.realign();
    }
}

fn standing_frame(bus: &mut VehicleInstance) {
    bus.set_var("Brakeforce", 30_000.0);
    frame(bus, FRICTION, 0.0, 0.0, 15_000.0);
}

/// Degrees from `from` to `to`, -180 to 180.
fn turned(from: f64, to: f64) -> f64 {
    (to - from + 540.0).rem_euclid(360.0) - 180.0
}

/// How far apart (m) the two sections' coupling points stand as they are drawn.
fn joint_gap(bus: &VehicleInstance) -> f64 {
    let part = &bus.trailers[0];
    let at_front = part.coupling_point(bus.position, bus.body_rotation());
    let (_, own_point) = part.couplings();
    (part
        .world_transform()
        .transform_point3(own_point)
        .as_dvec3()
        - at_front)
        .length()
}

/// The bus stands at `place`: the front where it was put, the rear section on the joint at
/// `rear_heading`, neither moving.
fn assert_stands(bus: &VehicleInstance, place: DVec3, heading: f64, rear_heading: f64, when: &str) {
    let off = (bus.position - place).truncate().length();
    assert!(
        off < 0.01,
        "{when}: the front stands {off} m from its place"
    );
    let front_turned = turned(heading, bus.heading);
    assert!(
        front_turned.abs() < 0.1,
        "{when}: the front turned by {front_turned}°"
    );
    let rear_turned = turned(rear_heading, bus.trailers[0].heading);
    assert!(
        rear_turned.abs() < 0.1,
        "{when}: the rear section stands {rear_turned}° off its heading"
    );
    let gap = joint_gap(bus);
    assert!(gap < 0.001, "{when}: the joint stands {gap} m open");
    let speed = bus.rigid.as_ref().unwrap().velocity.truncate().length();
    assert!(speed < 0.05, "{when}: the front moves at {speed} m/s");
}

/// Teleported 500 m away onto another heading, both sections stand together at the new place
/// from the first step on, in both models. (The rear section's body stayed behind, and the
/// joint pulled the front back to it.)
#[test]
fn a_teleported_articulated_bus_stands_together_at_its_new_place() {
    for realistic in [false, true] {
        let mut bus = driven_bus(realistic);
        let (place, heading) = (bus.position + DVec3::new(400.0, -300.0, 0.0), 137.0);
        let place = DVec3::new(place.x, place.y, 0.0);
        put_down(&mut bus, place, heading);
        for step in 1..=120 {
            standing_frame(&mut bus);
            let when = format!("realistic {realistic}, step {step}");
            assert_stands(&bus, place, heading, heading, &when);
        }
        assert!(bus.trailers[0].body.is_some(), "it is a body again");
    }
}

/// Moved off a crowded LAN spawn (`omsi-lan` `clear_spawn`), the rear section's axle is put on
/// the lane behind the front at once: the section stands in that bend, whatever heading it
/// had before.
#[test]
fn an_articulated_bus_put_down_in_a_bend_keeps_that_bend() {
    for realistic in [false, true] {
        for bend in [-25.0, 25.0] {
            let mut bus = driven_bus(realistic);
            let old_heading = bus.trailers[0].heading;
            let (place, heading) = (DVec3::new(500.0, 200.0, 0.0), old_heading + 170.0);
            put_down(&mut bus, place, heading);
            let rear_heading = heading + bend;
            let (position, rotation) = (bus.position, bus.body_rotation());
            let part = &mut bus.trailers[0];
            let behind = rear_heading.to_radians();
            let back = DVec3::new(behind.sin(), behind.cos(), 0.0) * part.pivot_length() as f64;
            part.place_pivot(part.coupling_point(position, rotation) - back);
            for step in 1..=120 {
                standing_frame(&mut bus);
                let when = format!("realistic {realistic}, bend {bend}°, step {step}");
                assert_stands(&bus, place, heading, rear_heading, &when);
            }
            assert!(bus.trailers[0].body.is_some(), "it is a body again");
        }
    }
}

/// Teleported while its rear section presses against a post, the bus has no crash at the new
/// place, and neither its driver's record nor its scripts are told of one.
#[test]
fn a_teleport_away_from_an_obstacle_brings_no_crash_along() {
    for realistic in [false, true] {
        let post = post_where_the_rear_section_cuts_in(rear_section(true), realistic);
        let mut bus = bus_on_the_road(tight_front(), realistic);
        let put_post = |bus: &mut VehicleInstance| {
            bus.dynamic_boxes = vec![crate::collision::Obb {
                center: post.truncate(),
                half: glam::DVec2::splat(0.1),
                heading: 0.0,
                z0: 0.0,
                z1: 3.0,
                velocity: glam::DVec2::ZERO,
                mass: 0.0,
                pole: None,
                id: -1,
            }];
        };
        for step in 0..(14 * 60) {
            put_post(&mut bus);
            let (steering, torque) = if step > 60 { (1.0, 3000.0) } else { (0.0, 0.0) };
            frame(&mut bus, FRICTION, steering, torque, 0.0);
        }
        let crashes = bus.crashes;
        assert!(crashes > 0, "realistic {realistic}: it never met the post");
        let place = DVec3::new(-300.0, 400.0, 0.0);
        put_down(&mut bus, place, 20.0);
        (bus.collided, bus.host.coll_energy) = (false, 0.0);
        for step in 1..=120 {
            put_post(&mut bus);
            standing_frame(&mut bus);
            let when = format!("realistic {realistic}, step {step}");
            assert_stands(&bus, place, 20.0, 20.0, &when);
            assert_eq!(bus.crashes, crashes, "{when}: a crash at the new place");
            assert!(bus.trailers[0].crash.is_none() && bus.host.coll_energy == 0.0);
        }
    }
}

/// A vehicle coupled on behind the articulated bus by hand: with two joints the rear section
/// follows, from where its body stood, and uncoupled it is a body again.
#[test]
fn a_vehicle_coupled_on_behind_makes_the_rear_section_follow_again() {
    let mut bus = driven_bus(false);
    for _ in 0..(6 * 60) {
        standing_frame(&mut bus);
    }
    let (place, heading) = (bus.trailers[0].position, bus.trailers[0].heading);
    bus.attach_trailer(coupling_test_type(None));
    for step in 1..=60 {
        standing_frame(&mut bus);
        let part = &bus.trailers[0];
        assert!(part.body.is_none(), "step {step}: still a body of its own");
        let off = (part.position - place).truncate().length();
        let part_turned = turned(heading, part.heading);
        assert!(
            off < 0.05 && part_turned.abs() < 0.5,
            "step {step}: it jumped {off} m and {part_turned}°"
        );
    }
    bus.detach_last_trailer();
    standing_frame(&mut bus);
    assert!(bus.trailers[0].body.is_some(), "uncoupled, a body again");
}

/// A rear section another game places (`set_remote_pose`) stands where that game says, though
/// it was a body of its own before.
#[test]
fn a_rear_section_taken_over_by_another_game_stands_where_that_game_says() {
    let mut bus = driven_bus(false);
    let there = DVec3::new(50.0, 60.0, 0.0);
    let coupling = there + DVec3::new(0.0, 5.0, 0.5);
    bus.trailers[0].set_remote_pose(there, 0.0, coupling);
    standing_frame(&mut bus);
    let part = &bus.trailers[0];
    assert!(part.body.is_none());
    assert_eq!((part.position, part.heading), (there, 0.0));
}
