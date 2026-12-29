use super::walls::climb_in;
use super::*;
use crate::rigid::ground_omsi::face_normal;

fn plane(slope_x: f64, slope_y: f64) -> impl Fn(f64, f64, f64) -> GroundProbe {
    move |world_x, world_y, probe_ceiling| {
        let ground_height = slope_x * world_x + slope_y * world_y;
        if ground_height <= probe_ceiling {
            GroundProbe {
                below: Some(ground_height),
                above: None,
            }
        } else {
            GroundProbe {
                below: None,
                above: Some(ground_height),
            }
        }
    }
}

/// The face's normal is the plane's, and a step's corner beside the point is not a slope:
/// the normal is read on the side that lies at the face's own height.
#[test]
fn the_face_normal_is_the_faces_own() {
    let ground = plane(0.1, -0.2);
    let normal = face_normal(&ground, 3.0, 4.0, 0.1 * 3.0 - 0.2 * 4.0, 10.0);
    let expected_normal = Vec3::new(-0.1, 0.2, 1.0).normalize();
    assert!(
        (normal - expected_normal).length() < 1e-5,
        "{normal:?} against {expected_normal:?}"
    );
    // a 15 cm step 1 cm ahead of the point, and 1 cm behind it
    for (step_position, face_height) in [(0.01, 0.0), (-0.01, 0.15)] {
        let step = road(step_position, 0.15);
        let normal = face_normal(&step, 0.0, 0.0, face_height, 10.0);
        assert!(
            (normal - Vec3::Z).length() < 1e-6,
            "step at {step_position}: {normal:?}"
        );
    }
}

/// OMSI 2's model splits the spring's force by the face's normal as Omsi.exe does: on a face
/// sloping along the bus the wheel's push along it is the force times the slope against the
/// body, `n · fwd / n · up`; on a flat face, however high, there is none.
#[test]
fn the_spring_is_split_by_the_faces_normal() {
    // the front axle on a 30 % face rising ahead, the rear on the flat
    let ground = |_world_x: f64, world_y: f64, probe_ceiling: f64| {
        let ground_height = if world_y > 2.0 {
            0.3 * (world_y - 2.0)
        } else {
            0.0
        };
        if ground_height <= probe_ceiling {
            GroundProbe {
                below: Some(ground_height),
                above: None,
            }
        } else {
            GroundProbe {
                below: None,
                above: Some(ground_height),
            }
        }
    };
    let mut body = RigidBody::from_definition(&bus(), &[]);
    body.place(DVec3::new(0.0, 0.0, 0.3), 0.0);
    run(&mut body, 2.0, 0.0, 30_000.0, &ground);
    body.step(1.0 / 60.0, 0.0, &[30_000.0; 4], 0.0, &ground);
    let (body_up, forward_axis) = (
        body.orientation.mul_vec3(Vec3::Z),
        body.orientation.mul_vec3(Vec3::Y),
    );
    let face = Vec3::new(0.0, -0.3, 1.0).normalize();
    for wheel in &body.wheels {
        let horizontal_forward = Vec3::new(forward_axis.x, forward_axis.y, 0.0).normalize();
        let normal = if wheel.attach.y > body.cog.y {
            face
        } else {
            Vec3::Z
        };
        let expected_force = wheel.load
            * (normal - body_up * normal.dot(body_up)).dot(horizontal_forward)
            / normal.dot(body_up);
        assert!(
            (wheel.step_force - expected_force).abs() < 0.02 * wheel.load,
            "wheel at {:?}: pushed {} N along, want {expected_force}",
            wheel.attach,
            wheel.step_force
        );
    }
}

/// In OMSI 2's model whatever lies under the wheel up to 3 m is ground the spring stands on,
/// as in Omsi.exe: a 15 cm kerb the idle creep takes, and a 60 cm face across the road a
/// firm push drives onto, the spring at `achse_maxforce` and the body sinking into the rest
/// (realistic: `climbs_a_kerb_but_not_a_wall`). Only the side ray (`side_rays`) and the body's
/// collisions with solid objects stop a wheel.
#[test]
fn omsi_model_stands_on_what_lies_under_the_wheel() {
    let (body, front_axle_position) = climb_in(false, &road(6.0, 0.15), 1400.0, 15.0);
    assert!(
        front_axle_position > 7.0,
        "idle creep stopped at the kerb: front axle at {front_axle_position}"
    );
    assert!(
        body.wheels
            .iter()
            .any(|wheel| (wheel.ground_z - 0.15).abs() < 1e-3),
        "no wheel on the kerb"
    );
    // the 60 cm face: the front springs at their cap while the front axle alone is up on it
    let face = road(6.0, 0.6);
    let mut body = RigidBody::from_definition(&bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    run(&mut body, 1.0, 0.0, 5000.0, &face);
    let mut capped = false;
    for _ in 0..12 * 60 {
        body.step(1.0 / 60.0, 6000.0, &[0.0; 4], 0.0, &face);
        let front_wheels: Vec<_> = body
            .wheels
            .iter()
            .filter(|wheel| wheel.attach.y > body.cog.y)
            .collect();
        let rear_down = body
            .wheels
            .iter()
            .any(|wheel| wheel.attach.y < body.cog.y && wheel.ground_z < 0.3);
        if rear_down
            && front_wheels
                .iter()
                .all(|wheel| (wheel.ground_z - 0.6).abs() < 1e-3)
        {
            capped |= front_wheels
                .iter()
                .all(|wheel| wheel.load >= wheel.max_force * 0.999);
        }
    }
    let front_axle_position = body.origin().y + 3.238;
    assert!(
        front_axle_position > 6.5,
        "front axle at {front_axle_position}: stopped at a 60 cm face"
    );
    assert!(capped, "the front springs never at their cap on the face");
}

/// A vertical face along y at `face_x` (world), facing the ray's start.
fn face_at(face_x: f64) -> impl Fn(DVec3, DVec3) -> Option<(f64, Vec3)> {
    move |segment_start: DVec3, segment_end: DVec3| {
        let hit_fraction = (face_x - segment_start.x) / (segment_end.x - segment_start.x);
        (0.0..=1.0).contains(&hit_fraction).then(|| {
            (
                hit_fraction,
                Vec3::new(-(segment_end.x - segment_start.x).signum() as f32, 0.0, 0.0),
            )
        })
    }
}

/// A bus standing at a face along it, pushed sideways into it at 0.3 m/s: Omsi.exe's side ray
/// (`side_rays`) bounces it off a face on its right, turning its speed there round, and not
/// off one on its left (the face's normal, turned towards the wheel, passes the angle test
/// only towards the turning centre's side: driving straight, a face to the right of a wheel),
/// nor off one met at more than 0.26 rad.
#[test]
fn the_side_ray_bounces_a_bus_off_a_face_on_its_right() {
    let flat = road(1e9, 0.0);
    for (side_sign, should_bounce) in [(1.0f64, true), (-1.0, false)] {
        let mut body = RigidBody::from_definition(&bus(), &[]);
        body.place(DVec3::ZERO, 0.0);
        run(&mut body, 2.0, 0.0, 0.0, &flat);
        // the face across the right (left) tyres' tread
        let wheel = body
            .wheels
            .iter()
            .find(|wheel| wheel.attach.x as f64 * side_sign > 0.0)
            .unwrap();
        let face_x = side_sign * (wheel.attach.x.abs() as f64 + 0.25 * wheel.lever.abs() as f64);
        let sideways_speed = 0.3 * side_sign as f32;
        body.velocity.x = sideways_speed;
        body.holding = true;
        body.side_rays(&face_at(face_x));
        // (the tyres' grip takes a sideways push away within a frame anyway: the ray alone)
        if should_bounce {
            // (the impulse turns the speed round at the tyre's side, the bus as a whole
            // moving away from the face)
            assert!(
                body.velocity.x < -0.05,
                "not bounced off the right: {}",
                body.velocity.x
            );
            // (a bounce leaves the tyres sliding, 0x7e29e7)
            assert!(!body.holding, "still holding after a bounce");
        } else {
            assert_eq!(body.velocity.x, sideways_speed, "bounced off the left");
            assert!(body.holding, "the holding state changed without a bounce");
        }
    }
    // faces 12° and 20° off the bus's length, on the right: 0.26 rad × e^(−0.3 / 5) is 14°
    let mut body = RigidBody::from_definition(&bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    run(&mut body, 2.0, 0.0, 0.0, &flat);
    body.velocity.x = 0.3;
    for (angle_degrees, should_bounce) in [(12.0f32, true), (20.0, false)] {
        let mut body = body.clone();
        let face_normal = Vec3::new(
            -angle_degrees.to_radians().cos(),
            angle_degrees.to_radians().sin(),
            0.0,
        );
        let skew = |segment_start: DVec3, segment_end: DVec3| {
            (segment_end.x > segment_start.x).then_some((0.5, face_normal))
        };
        body.side_rays(&skew);
        assert_eq!(
            body.velocity.x != 0.3,
            should_bounce,
            "a face {angle_degrees}° off: {}",
            body.velocity.x
        );
    }
}

/// While OMSI 2's model holds the body standing as a whole (`stand`, Omsi.exe's state 2 of
/// `+0x1d8`), the side ray bounces nothing (0x7e29b9); once it no longer stands, it does.
#[test]
fn the_side_ray_bounces_nothing_while_the_body_stands() {
    let flat = road(1e9, 0.0);
    let mut body = RigidBody::from_definition(&bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    run(&mut body, 2.0, 0.0, 0.0, &flat);
    let wheel = body
        .wheels
        .iter()
        .find(|wheel| wheel.attach.x > 0.0)
        .unwrap();
    let face_x = wheel.attach.x.abs() as f64 + 0.25 * wheel.lever.abs() as f64;
    for (stood, should_bounce) in [(true, false), (false, true)] {
        let mut body = body.clone();
        body.velocity.x = 0.3;
        body.stood = stood;
        body.side_rays(&face_at(face_x));
        assert_eq!(
            body.velocity.x != 0.3,
            should_bounce,
            "standing {stood}: {}",
            body.velocity.x
        );
    }
}

/// Omsi.exe's bounce acts at `achse_maxwidth` / 2 on the right whichever wheel's ray met the
/// face (0x7e2722 - 0x7e275b, used unchanged by the impulse at 0x7e29d8): a left wheel's
/// bounce (turning left, where a face on its left passes the angle test) turns the bus as one
/// at the right-hand side would.
#[test]
fn a_bounce_acts_at_the_right_hand_side() {
    let flat = road(1e9, 0.0);
    let mut body = RigidBody::from_definition(&bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    run(&mut body, 2.0, 0.0, 0.0, &flat);
    body.steer_axles(-0.2);
    assert!(body.kappa < 0.0);
    body.velocity.x = -0.3;
    let left_wheel = body
        .wheels
        .iter()
        .find(|wheel| wheel.attach.x < 0.0 && wheel.attach.y > body.cog.y)
        .unwrap()
        .clone();
    let face_x = -(left_wheel.attach.x.abs() as f64 + 0.25 * left_wheel.lever.abs() as f64);
    // only the front left tyre's ray meets the face
    let front_axle_y = left_wheel.attach.y;
    let body_rotation = body.orientation;
    let (body_position, body_center_of_gravity) = (body.position, body.cog);
    let faces = move |segment_start: DVec3, segment_end: DVec3| {
        let ray_start_body = body_rotation
            .inverse()
            .mul_vec3((segment_start - body_position).as_vec3())
            + body_center_of_gravity;
        if (ray_start_body.y - front_axle_y).abs() > 0.01 || segment_end.x >= segment_start.x {
            return None;
        }
        let hit_fraction = (face_x - segment_start.x) / (segment_end.x - segment_start.x);
        (0.0..=1.0)
            .contains(&hit_fraction)
            .then_some((hit_fraction, Vec3::X))
    };
    let mut expected_body = body.clone();
    body.side_rays(&faces);
    assert!(body.velocity.x > -0.3, "no bounce");
    // the same impulse at the right-hand point
    let impulse_point_x = left_wheel.attach.x.abs() + left_wheel.lever.abs();
    let impulse_offset_world = body_rotation
        .mul_vec3(Vec3::new(impulse_point_x, left_wheel.attach.y, 0.0) - body_center_of_gravity);
    let contact_velocity = expected_body.velocity
        + body_rotation
            .mul_vec3(expected_body.omega)
            .cross(impulse_offset_world);
    let impulse_magnitude = 2.0 * -contact_velocity.dot(Vec3::X)
        / expected_body.inv_mass_at(impulse_offset_world, Vec3::X);
    expected_body.apply_impulse(impulse_offset_world, Vec3::X * impulse_magnitude);
    assert!(
        (body.omega - expected_body.omega).length() < 1e-6,
        "{:?} against {:?}",
        body.omega,
        expected_body.omega
    );
}

/// A steered wheel pressed on a kerb is noted for the force feedback on either side, also at
/// an angle the side ray does not bounce off, and forgotten once a frame meets no face.
#[test]
fn a_steered_wheel_notes_the_kerb_it_presses_on() {
    let flat = road(1e9, 0.0);
    let mut body = RigidBody::from_definition(&bus(), &[]);
    body.place(DVec3::ZERO, 0.0);
    run(&mut body, 2.0, 0.0, 0.0, &flat);
    let wheel = body.wheels.iter().find(|wheel| wheel.steered).unwrap();
    let face_x = wheel.attach.x.abs() as f64 + 0.25 * wheel.lever.abs() as f64;
    for side_sign in [1.0f32, -1.0] {
        let mut body = body.clone();
        body.velocity.x = 0.3 * side_sign;
        body.side_rays(&face_at(face_x * side_sign as f64));
        let [touch] = body.kerb_touches[..] else {
            panic!(
                "side {side_sign}: {} touches, want one",
                body.kerb_touches.len()
            );
        };
        let wheel = &body.wheels[touch.obstacle];
        assert!(wheel.steered && wheel.attach.x * side_sign > 0.0);
        assert!((touch.speed - 0.3).abs() < 0.02, "{}", touch.speed);
        assert!(touch.push.x * side_sign > 0.99, "{:?}", touch.push);
        body.step(1.0 / 60.0, 0.0, &[0.0; 4], 0.0, &flat);
        assert!(body.kerb_touches.is_empty(), "kept after the kerb");
    }

    // 20 degrees off: no bounce, but the kerb is felt
    let mut skewed = body.clone();
    skewed.velocity.x = 0.3;
    let (sin, cos) = 20f32.to_radians().sin_cos();
    skewed.side_rays(&|start: DVec3, end: DVec3| {
        (end.x > start.x).then_some((0.5, Vec3::new(-cos, sin, 0.0)))
    });
    assert_eq!(skewed.velocity.x, 0.3);
    assert_eq!(skewed.kerb_touches.len(), 1);

    // the left wheel moving right meets the kerb with its inner side, where the ray starts
    // inside the kerb; the same picture moving left is a wheel that has just come down from it
    let inner = |start: DVec3, end: DVec3| (end.x < start.x).then_some((0.25, Vec3::X));
    for (speed, touches) in [(0.3f32, 1), (-0.3, 0)] {
        let mut body = body.clone();
        body.velocity.x = speed;
        body.side_rays(&inner);
        assert_eq!(body.kerb_touches.len(), touches, "at {speed} m/s");
        assert!(body.kerb_touches.iter().all(|touch| touch.push.x > 0.99));
    }

    // moving away from it: nothing presses
    body.velocity.x = -0.3;
    body.side_rays(&|start: DVec3, end: DVec3| (end.x > start.x).then_some((0.5, -Vec3::X)));
    assert!(body.kerb_touches.is_empty());
}
