//! `A_Trans_*`, the acceleration the scripts read: the change of the body's velocity over the
//! frame (`frame_acceleration`), as the vehicle takes it from its rigid body each frame.

use crate::rigid::{GroundProbe, RigidBody};
use glam::{DVec3, Vec3};
use omsi_vehicle::Vehicle;

/// A 10 t two-axle bus (SD202-like numbers).
fn two_axle_bus() -> Vehicle {
    let axle = |long: f32, spring: f32, max_force: f32, driven: bool| omsi_vehicle::Axle {
        long,
        max_width: 2.4,
        min_width: 1.76,
        wheel_diameter: 0.94,
        spring,
        max_force,
        damper: 20.0,
        driven,
        inertia_inv: 0.0,
    };
    Vehicle {
        mass: 10.2,
        moment_of_inertia: [600.0, 90.0, 400.0],
        cog_height: 1.2,
        rolling_resistance: 1000.0,
        rot_pnt_long: -2.7,
        inv_min_turn_radius: 0.13,
        axles: vec![
            axle(3.238, 240.0, 90.0, false),
            axle(-2.637, 280.0, 116.0, true),
        ],
        ..Default::default()
    }
}

/// A road rising `grade` (a fraction) towards +y.
fn road_rising(grade: f64) -> impl Fn(f64, f64, f64) -> GroundProbe {
    move |_x, y, _top| GroundProbe {
        below: Some(y * grade),
        above: None,
    }
}

/// The body run for `seconds` at 60 frames a second with the drive `torque` (from the body,
/// each frame), `brake` on every wheel and `steer`: the scripts' acceleration of each frame,
/// as the vehicle takes it, and the body.
fn frames(
    body: &mut RigidBody,
    seconds: f32,
    torque: &dyn Fn(&RigidBody) -> f32,
    brake: f32,
    steer: f32,
    ground: &dyn Fn(f64, f64, f64) -> GroundProbe,
) -> Vec<Vec3> {
    let frame = 1.0 / 60.0;
    let brakes = vec![brake; body.wheels.len()];
    let mut readings = Vec::new();
    for _ in 0..(seconds / frame) as usize {
        body.step(frame, torque(body), &brakes, steer, ground);
        let velocity_change = body
            .last_frame_velocity
            .map_or(Vec3::ZERO, |last_velocity| body.velocity - last_velocity);
        body.last_frame_velocity = Some(body.velocity);
        readings.push(super::frame_acceleration(
            velocity_change,
            frame,
            body.orientation,
        ));
    }
    readings
}

fn mean(readings: &[Vec3]) -> Vec3 {
    readings.iter().copied().sum::<Vec3>() / readings.len().max(1) as f32
}

/// A bus standing braked on a 6 % grade reads no acceleration, as in Omsi.exe: its velocity
/// does not change. The forces' sum over the mass read the grade's pull, -0.59 m/s², since the
/// hold that keeps a braked body standing acts after the forces.
#[test]
fn a_bus_standing_braked_on_a_6_percent_grade_reads_no_acceleration() {
    let ground = road_rising(0.06);
    let mut body = RigidBody::from_definition(&two_axle_bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    stands_still_reading_nothing(&mut body, &ground);
}

/// The same in the realistic model, whose braked tyres hold the standing body on the spring of
/// their tread: no acceleration either.
#[test]
fn a_bus_standing_braked_on_a_6_percent_grade_reads_no_acceleration_in_the_realistic_model() {
    let ground = road_rising(0.06);
    let mut body = RigidBody::from_definition(&two_axle_bus(), &[]);
    body.realistic = true;
    body.place(DVec3::ZERO, 0.0);
    frames(&mut body, 5.0, &|_| 0.0, 30_000.0, 0.0, &ground);
    let reading = mean(&frames(&mut body, 2.0, &|_| 0.0, 30_000.0, 0.0, &ground));
    assert!(reading.length() < 0.01, "{reading}");
    assert!(
        body.velocity.length() < 0.01,
        "the bus stands: {}",
        body.velocity
    );
}

/// Braked standing on `ground`, a 6 % grade, for 7 s: the scripts' acceleration of the last
/// 2 s is 0, while the forces' sum read the grade's pull.
fn stands_still_reading_nothing(
    body: &mut RigidBody,
    ground: &dyn Fn(f64, f64, f64) -> GroundProbe,
) {
    frames(body, 5.0, &|_| 0.0, 30_000.0, 0.0, ground);
    let readings = frames(body, 2.0, &|_| 0.0, 30_000.0, 0.0, ground);
    let reading = mean(&readings);
    assert!(reading.length() < 0.01, "{reading}");
    assert!(
        body.velocity.length() < 0.01,
        "the bus stands: {}",
        body.velocity
    );
    // what the forces' sum read (the specific force less gravity's share in the body)
    let from_forces = body.accel_body
        - body
            .orientation
            .inverse()
            .mul_vec3(Vec3::new(0.0, 0.0, 9.81));
    assert!(
        (from_forces.y.abs() - 9.81 * 0.06f32.atan().sin()).abs() < 0.05,
        "{from_forces}"
    );
}

/// A bus driving up a 6 % grade at a steady 30 km/h reads no acceleration along its length.
#[test]
fn a_bus_cruising_up_a_6_percent_grade_reads_no_longitudinal_acceleration() {
    let ground = road_rising(0.06);
    let mut body = RigidBody::from_definition(&two_axle_bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    let speed = 30.0 / 3.6;
    body.velocity = body.orientation.mul_vec3(Vec3::Y) * speed;
    for wheel in body.wheels.iter_mut() {
        wheel.spin = speed / wheel.radius;
    }
    let hold = |body: &RigidBody| {
        ((speed - body.forward_speed()) * body.mass * 4.0 + body.mass * 9.81 * 0.06 + 1000.0) * 0.47
    };
    frames(&mut body, 6.0, &hold, 0.0, 0.0, &ground);
    let reading = mean(&frames(&mut body, 2.0, &hold, 0.0, 0.0, &ground));
    assert!(
        (body.forward_speed() - speed).abs() < 0.1,
        "{}",
        body.forward_speed()
    );
    assert!(reading.y.abs() < 0.05, "{reading}");
}

/// A bus on a steady circle reads its centripetal acceleration across, v times the yaw
/// rate, towards the centre: to the left (-x) turning left. The world's change of velocity is
/// turned with the body's rotation at the frame's end.
#[test]
fn a_bus_on_a_steady_circle_reads_its_speed_times_its_yaw_rate_towards_the_centre() {
    let flat = road_rising(0.0);
    let mut body = RigidBody::from_definition(&two_axle_bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    let speed = 20.0 / 3.6;
    body.velocity = body.orientation.mul_vec3(Vec3::Y) * speed;
    for wheel in body.wheels.iter_mut() {
        wheel.spin = speed / wheel.radius;
    }
    let hold =
        |body: &RigidBody| ((speed - body.forward_speed()) * body.mass * 4.0 + 1000.0) * 0.47;
    frames(&mut body, 6.0, &hold, 0.0, -0.3, &flat);
    let readings = frames(&mut body, 2.0, &hold, 0.0, -0.3, &flat);
    let reading = mean(&readings);
    let centripetal = body.forward_speed() * body.omega.z;
    assert!(body.omega.z > 0.05, "turning left: {}", body.omega.z);
    assert!(
        (reading.x + centripetal).abs() < 0.05 * centripetal.abs(),
        "across {} against -v w {}",
        reading.x,
        -centripetal
    );
}

/// Placing the body forgets the velocity of the frame before: a bus put down standing reads no
/// jump, however fast it went before.
#[test]
fn placing_the_body_forgets_the_last_frame_velocity() {
    let mut body = RigidBody::from_definition(&two_axle_bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    body.last_frame_velocity = Some(Vec3::new(0.0, 15.0, 0.0));
    body.place(DVec3::new(100.0, 0.0, 0.0), 90.0);
    assert_eq!(body.last_frame_velocity, None);
    let readings = frames(&mut body, 0.1, &|_| 0.0, 30_000.0, 0.0, &road_rising(0.0));
    assert!(readings[0].length() < 0.5, "{}", readings[0]);
}

/// A bus held at a speed by `set_speed` every frame (the input script's `cruise`, the
/// offscreen drive's start speed) reads its acceleration across in a bend, v times the yaw
/// rate: the change is taken between the ends of two steps, so the forced speed and the
/// body's turning it back cancel out.
#[test]
fn a_bus_held_at_a_speed_by_the_cruise_reads_its_lateral_acceleration_in_a_bend() {
    let mut vehicle_type = super::coupling_test_type(None);
    std::sync::Arc::get_mut(&mut vehicle_type).unwrap().def = two_axle_bus();
    let mut bus =
        super::VehicleInstance::new(vehicle_type, super::VehicleHost::new(Default::default()));
    bus.ground = Some(std::sync::Arc::new(|_x: f64, _y: f64| Some(0.0)));
    bus.enable_rigid_body();
    let speed = 20.0 / 3.6;
    let mut readings = Vec::new();
    for frame in 0..360 {
        bus.set_controls(crate::Controls {
            steering: -0.3,
            ..Default::default()
        });
        bus.set_speed(speed);
        bus.step_physics(1.0 / 60.0);
        if frame >= 240 {
            let body = bus.rigid.as_ref().unwrap();
            readings.push((bus.physics.a_trans.x, body.forward_speed() * body.omega.z));
        }
    }
    let across = readings.iter().map(|reading| reading.0).sum::<f32>() / readings.len() as f32;
    let centripetal = readings.iter().map(|reading| reading.1).sum::<f32>() / readings.len() as f32;
    assert!(centripetal > 0.15, "turning left at {centripetal} m/s²");
    assert!(
        (across + centripetal).abs() < 0.1 * centripetal,
        "across {across} against -v w {}",
        -centripetal
    );
}

/// A bus braking from 50 km/h on the level reads its deceleration along its length: the same as
/// its own change of speed over the time and as the forces' sum over the mass, within 3 %.
#[test]
fn a_bus_braking_from_50_kmh_reads_its_deceleration() {
    let flat = road_rising(0.0);
    let mut body = RigidBody::from_definition(&two_axle_bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    let speed = 50.0 / 3.6;
    body.velocity = body.orientation.mul_vec3(Vec3::Y) * speed;
    for wheel in body.wheels.iter_mut() {
        wheel.spin = speed / wheel.radius;
    }
    frames(&mut body, 0.5, &|_| 0.0, 0.0, 0.0, &flat);
    let speed_before = body.forward_speed();
    let readings = frames(&mut body, 1.0, &|_| 0.0, 8_000.0, 0.0, &flat);
    let speed_after = body.forward_speed();
    let own_deceleration = speed_after - speed_before;
    let reading = mean(&readings);
    let from_forces = body.accel_body
        - body
            .orientation
            .inverse()
            .mul_vec3(Vec3::new(0.0, 0.0, 9.81));
    assert!(
        own_deceleration < -1.0,
        "it brakes: {own_deceleration} m/s²"
    );
    assert!(
        (reading.y - own_deceleration).abs() < 0.03 * own_deceleration.abs(),
        "read {} against its change of speed {own_deceleration}",
        reading.y
    );
    assert!(
        (reading.y - from_forces.y).abs() < 0.03 * own_deceleration.abs(),
        "read {} against the forces' {}",
        reading.y,
        from_forces.y
    );
}
