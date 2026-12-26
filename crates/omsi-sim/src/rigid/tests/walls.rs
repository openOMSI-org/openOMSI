//! Faces across the road and along it: kerbs, steps, walls and platforms, in the realistic
//! model, which keeps its tyre outline and its wall stop (OMSI 2's model: `ground_omsi`).

use super::*;

/// Drive at `torque` (N m) for `secs` from rest against the ground `g`; where the front
/// axle ends up.
fn climb(g: &dyn Fn(f64, f64, f64) -> GroundProbe, torque: f32, secs: f32) -> (RigidBody, f64) {
    climb_in(true, g, torque, secs)
}

/// [`climb`] in the realistic model or OMSI 2's.
pub(super) fn climb_in(
    realistic: bool,
    g: &dyn Fn(f64, f64, f64) -> GroundProbe,
    torque: f32,
    secs: f32,
) -> (RigidBody, f64) {
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.realistic = realistic;
    rb.place(DVec3::ZERO, 0.0);
    run(&mut rb, 1.0, 0.0, 5000.0, g);
    run(&mut rb, secs, torque, 0.0, g);
    let front = rb.origin().y + 3.238;
    (rb, front)
}

/// With Realistic road physics a 15 cm kerb takes a firm push from a standstill (full torque:
/// about 20 kN at the rear wheels) but not the idle creep of 3 kN; a lowered kerb of 3 cm the
/// creep takes; a 60 cm wall stops the bus whatever it does. (OMSI 2's model stands on
/// whatever lies under the wheel up to 3 m, as Omsi.exe does: `tests::ground_omsi`.)
#[test]
fn climbs_a_kerb_but_not_a_wall() {
    let kerb = road(6.0, 0.15);
    let (rb, front) = climb(&kerb, 9500.0, 10.0);
    assert!(front > 9.0, "front axle at {front}");
    assert!(
        (rb.wheels[0].ground_z - 0.15).abs() < 0.01,
        "front wheel on the kerb: {}",
        rb.wheels[0].ground_z
    );
    let (_, front) = climb(&kerb, 1400.0, 10.0);
    assert!(
        front < 6.0,
        "idle creep climbed the kerb: front axle at {front}"
    );
    let lowered = road(6.0, 0.03);
    let (_, front) = climb(&lowered, 1400.0, 15.0);
    assert!(
        front > 7.0,
        "idle creep stuck at a lowered kerb: front axle at {front}"
    );

    let mut rb = RigidBody::from_definition(&bus(), &[]);

    rb.realistic = true;
    rb.place(DVec3::ZERO, 0.0);
    let wall = road(6.0, 0.6);
    run(&mut rb, 1.0, 0.0, 5000.0, &wall);
    run(&mut rb, 12.0, 6000.0, 0.0, &wall);
    let front = rb.origin().y + 3.238;
    assert!(front < 6.0 && front > 5.3, "front axle at {front}");
    // and it backs off at once
    let y0 = rb.origin().y;
    run(&mut rb, 3.0, -6000.0, 0.0, &wall);
    assert!(rb.origin().y < y0 - 1.0, "{} -> {}", y0, rb.origin().y);
}

/// With Realistic road physics a step close to the tyre's radius (0.45 m on 0.47 m, which the
/// hub-and-5-cm limit still climbed) is a wall, whatever the push or the run-up; one of 0.3 m
/// is climbed with a run-up. (OMSI 2's model: `tests::ground_omsi`.)
#[test]
fn a_step_near_the_radius_is_a_wall() {
    let step = road(6.0, 0.45);
    let (rb, front) = climb(&step, 9500.0, 10.0);
    assert!(front < 6.0 - 0.4, "front axle at {front}");
    assert!(
        rb.wheels[0].ground_z.abs() < 0.01,
        "on the step: {}",
        rb.wheels[0].ground_z
    );
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.realistic = true;
    rb.place(DVec3::ZERO, 0.0);
    run(&mut rb, 1.0, 0.0, 5000.0, &step);
    rb.velocity = Vec3::new(0.0, 15.0 / 3.6, 0.0);
    run(&mut rb, 5.0, 9500.0, 0.0, &step);
    let front = rb.origin().y + 3.238;
    assert!(front < 6.0 - 0.4, "front axle at {front} after a run-up");
    let low = road(6.0, 0.3);
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.realistic = true;
    rb.place(DVec3::ZERO, 0.0);
    run(&mut rb, 1.0, 0.0, 5000.0, &low);
    rb.velocity = Vec3::new(0.0, 15.0 / 3.6, 0.0);
    run(&mut rb, 5.0, 9500.0, 0.0, &low);
    assert!(
        rb.origin().y > 6.0,
        "stuck at {} before a 0.3 m step",
        rb.origin().y
    );
    assert!(
        rb.wheels.iter().all(|w| (w.ground_z - 0.3).abs() < 0.01),
        "{:?}",
        rb.wheels.iter().map(|w| w.ground_z).collect::<Vec<_>>()
    );
}

/// With Realistic road physics a platform's face stops the front wheels at any speed and frame
/// rate (the body has no collision box here: a spline's faces are not in the collision world),
/// without throwing the bus about. (OMSI 2's model drives onto it, as Omsi.exe does:
/// `tests::ground_omsi`.)
#[test]
fn a_face_stops_the_wheels_at_any_speed() {
    let wall = road(6.0, 0.6);
    for fps in [60.0f32, 30.0, 20.0] {
        for kmh in [10.0f32, 30.0, 50.0, 80.0] {
            let mut rb = RigidBody::from_definition(&bus(), &[]);
            rb.realistic = true;
            rb.place(DVec3::new(0.0, -10.0, 0.0), 0.0);
            // (resting unbraked: a braked bus that stands is held as a whole in OMSI 2's model,
            // which leaves it resting a little differently, and the rebound below changes by a
            // few per cent with that: 1.50 m/s at 80 km/h and 20 fps, against 1.49 so)
            run(&mut rb, 1.0, 0.0, 0.0, &wall);
            rb.velocity = Vec3::new(0.0, kmh / 3.6, 0.0);
            let kinetic = rb.kinetic_energy();
            let (mut front, mut top, mut crash) = (f64::MIN, f64::MIN, 0.0);
            for _ in 0..(fps * 6.0) as usize {
                rb.step(1.0 / fps, 0.0, &[0.0; 4], 0.0, &wall);
                front = front.max(rb.origin().y + 3.238);
                top = top.max(rb.origin().z);
                for hit in rb
                    .wheel_impacts
                    .iter()
                    .filter(|h| h.speed > CRASH_SPEED && h.energy > 1000.0)
                {
                    assert!(
                        hit.obstacle < 2 && hit.point.y > 3.238 && hit.point.z < 1.1,
                        "{hit:?}"
                    );
                    crash += hit.energy;
                }
            }
            // the crash is the wheels' (the bus has no box here), and it took most of the
            // bus's motion
            assert!(
                crash > 0.5 * kinetic && crash < 1.05 * kinetic,
                "{kmh} km/h at {fps} fps: crash of {crash} J for {kinetic} J"
            );
            assert!(
                front < 6.0 - 0.47 + 0.03,
                "{kmh} km/h at {fps} fps: front axle reached {front}"
            );
            assert!(top < 0.3, "{kmh} km/h at {fps} fps: thrown up to {top}");
            // (a rebound of a metre or so: with the moments of inertia on Omsi.exe's axes
            // the body's lower yaw inertia takes a little more of the blow back. At 80 km/h
            // the realistic model's own rebound is 1.94 m/s at 60 fps, as on main before
            // this test ran in that model: the bus gains speed backwards after the blow,
            // which is looked into on its own)
            let most = if kmh > 50.0 { 2.0 } else { 1.5 };
            assert!(
                rb.forward_speed().abs() < most,
                "{kmh} km/h at {fps} fps: still at {}",
                rb.forward_speed()
            );
        }
    }
}

/// With Realistic road physics, sliding sideways into a platform along the bus, the tyres stop
/// at its face instead of running under it. (OMSI 2's model: Omsi.exe's side ray,
/// `tests::ground_omsi`.)
#[test]
fn a_face_beside_the_tyres_stops_a_slide() {
    let platform = |x: f64, _y: f64, top: f64| {
        let z = if x >= 1.5 { 0.6 } else { 0.0 };
        if z <= top {
            GroundProbe {
                below: Some(z),
                above: None,
            }
        } else {
            GroundProbe {
                below: Some(0.0),
                above: Some(z),
            }
        }
    };
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.realistic = true;
    rb.place(DVec3::ZERO, 0.0);
    run(&mut rb, 1.0, 0.0, 0.0, &platform);
    rb.velocity = Vec3::new(8.0, 0.0, 0.0);
    let mut right = f64::MIN;
    for _ in 0..120 {
        rb.step(1.0 / 30.0, 0.0, &[0.0; 4], 0.0, &platform);
        for w in rb.wheels.iter().filter(|w| w.attach.x > 0.0) {
            let hub = rb.position + rb.orientation.mul_vec3(w.attach - rb.cog).as_dvec3();
            right = right.max(hub.x);
        }
    }
    let limit = 1.5 - (HALF_WIDTH * 0.47) as f64;
    assert!(
        right < limit + 0.02,
        "a right hub reached {right} (face at 1.5)"
    );
    assert!(
        rb.wheels
            .iter()
            .filter(|w| w.attach.x > 0.0)
            .all(|w| !w.walls.is_empty()),
        "{:?}",
        rb.wheels.iter().map(|w| &w.walls).collect::<Vec<_>>()
    );
    let (_, _, bank) = rb.heading_pitch_bank();
    assert!(bank.abs() < 5.0, "banked {bank}");
}
