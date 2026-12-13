//! The two road models apart: what one of them does must not leak into the other, and
//! each must hold the bus where it held it before (the "Realistic road physics" setting
//! off: OMSI 2's model; on: the slip-angle tyres). See docs/PHYSICS_MODES.md.

use super::*;

/// The road's grip in the stock weathers, as `road_grip` gives it.
fn grips() -> [(&'static str, f32); 4] {
    [
        ("dry", crate::vehicle::road_grip(0.0, 15.0)),
        ("wet", crate::vehicle::road_grip(1.0, 15.0)),
        ("snow", crate::vehicle::road_grip(2.0, -5.0)),
        ("ice", crate::vehicle::road_grip(0.4, -6.0)),
    ]
}

/// A body of `bus()` rolling straight at `kmh` on the flat in the road model asked for.
fn rolling(realistic: bool, mu: f32, kmh: f32) -> RigidBody {
    let flat = road(1e9, 0.0);
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.realistic = realistic;
    rb.friction = mu;
    rb.place(DVec3::ZERO, 0.0);
    run(&mut rb, 1.0, 0.0, 0.0, &flat);
    let v = kmh / 3.6;
    rb.velocity = rb.orientation.mul_vec3(Vec3::Y) * v;
    for w in rb.wheels.iter_mut() {
        w.spin = v / w.radius;
    }
    rb
}

/// Into a bend of `steer` at 40 km/h for 2 s, then `brake` newtons on every wheel (pulsed
/// on and off ten times a second, as an ABS does it, when `abs`) until the bus stands: the
/// highest yaw rate against the one the steering asks for at the speed it then has, and
/// how far it turned while braking (deg, positive the way it was steered).
fn brake_in_a_bend(realistic: bool, mu: f32, brake: f32, abs: bool, fps: f32) -> (f32, f32) {
    let flat = road(1e9, 0.0);
    let dt = 1.0 / fps;
    let steer = 0.3;
    let mut rb = rolling(realistic, mu, 40.0);
    for _ in 0..(2.0 / dt) as usize {
        let m = ((40.0 / 3.6 - rb.forward_speed()) * rb.mass * 2.0 + 1000.0) * 0.47;
        rb.step(dt, m, &[0.0; 4], steer, &flat);
    }
    let (before, _, _) = rb.heading_pitch_bank();
    let (mut t, mut worst) = (0.0f32, 0.0f32);
    while rb.forward_speed() > 1.0 && t < 25.0 {
        let on = !abs || (t * 10.0).fract() < 0.5;
        rb.step(dt, 0.0, &[if on { brake } else { 0.0 }; 4], steer, &flat);
        t += dt;
        let geometry = rb.forward_speed().max(1.0) * steer * rb.inv_min_turn_radius;
        worst = worst.max(rb.omega.z.abs() / geometry);
    }
    let (after, _, _) = rb.heading_pitch_bank();
    (worst, (((after - before + 540.0) % 360.0) - 180.0) as f32)
}

/// Braking into a bend hard enough to lock the wheels, the realistic model's bus slides on
/// and keeps roughly to its bend; it no longer turns round. A locked wheel gave its friction
/// along the tyre alone, nothing across, so nothing held the yaw: on a wet road the bus
/// turned 5 times as fast as its steering asked, on ice 15 times, and ended up facing
/// backwards (-48 deg). Now it stays within 1.6 times in every weather, with or without an
/// ABS (the load moved forward and out lets the tail step out a little), and turns the way
/// it was steered; twice is the guard, far below the spin.
#[test]
fn a_bus_braking_on_locked_wheels_in_a_bend_does_not_spin() {
    for (name, mu) in grips() {
        for abs in [false, true] {
            let (worst, turned) = brake_in_a_bend(true, mu, 22_000.0, abs, 60.0);
            assert!(
                worst < 2.0,
                "{name}, abs {abs}: yawed {worst:.2} times what the steering asks for"
            );
            assert!(
                turned > 0.0 && turned < 70.0,
                "{name}, abs {abs}: turned {turned:.1} deg while braking"
            );
        }
    }
}

/// The same braking in a bend comes out alike at any frame rate (it turned the bus 34 deg
/// at 30 fps and 45 at 144 on a wet road while it spun).
#[test]
fn braking_in_a_bend_is_alike_at_any_frame_rate() {
    for realistic in [false, true] {
        for (name, mu) in grips() {
            let (_, at60) = brake_in_a_bend(realistic, mu, 22_000.0, false, 60.0);
            for fps in [30.0, 144.0] {
                let (_, turned) = brake_in_a_bend(realistic, mu, 22_000.0, false, fps);
                assert!(
                    (turned - at60).abs() < 6.0,
                    "realistic {realistic}, {name}, {fps} fps: turned {turned:.1} deg against {at60:.1}"
                );
            }
        }
    }
}

/// OMSI 2's model braking into a bend with the brakes pulsed on and off (as an ABS script
/// does it) every 0.1 s: how far it turned while braking (deg). The pulse is a whole number of frames at 30, 60 and 120
/// fps; one of 50 ms is one frame or two at 30 fps, another input than at 60, and that,
/// not the physics, was the 3 deg the two frame rates differed by on a wet road.
fn pulsed_brake_in_a_bend(mu: f32, fps: f32) -> f32 {
    let flat = road(1e9, 0.0);
    let dt = 1.0 / fps;
    let steer = 0.3;
    let mut rb = rolling(false, mu, 40.0);
    for _ in 0..(2.0 * fps).round() as usize {
        let m = ((40.0 / 3.6 - rb.forward_speed()) * rb.mass * 2.0 + 1000.0) * 0.47;
        rb.step(dt, m, &[0.0; 4], steer, &flat);
    }
    let (before, _, _) = rb.heading_pitch_bank();
    let mut frame = 0usize;
    let per_pulse = (0.1 * fps).round() as usize;
    while rb.forward_speed() > 1.0 && frame < (25.0 * fps) as usize {
        let on = (frame / per_pulse) % 2 == 0;
        rb.step(dt, 0.0, &[if on { 22_000.0 } else { 0.0 }; 4], steer, &flat);
        frame += 1;
    }
    let (after, _, _) = rb.heading_pitch_bank();
    (((after - before + 540.0) % 360.0) - 180.0) as f32
}

/// The same pulsed braking in OMSI 2's model comes out alike at 30, 60 and 120 fps: the
/// body runs substeps of the same length at every frame rate, so the bus turns as far
/// (within 0.4 deg in every weather). How often the holding state is seen changing at the
/// end of a frame grows with the frame rate on a dry road (23, 27, 33): a change and back
/// within one 33 ms frame is not seen at 30 fps. That counts samples, not the physics.
#[test]
fn omsi_model_with_pulsed_brakes_is_alike_at_any_frame_rate() {
    for (name, mu) in grips() {
        let at60 = pulsed_brake_in_a_bend(mu, 60.0);
        for fps in [30.0, 120.0] {
            let turned = pulsed_brake_in_a_bend(mu, fps);
            assert!(
                (turned - at60).abs() < 1.5,
                "{name}, {fps} fps: turned {turned:.2} deg against {at60:.2}"
            );
        }
    }
}

/// OMSI 2's model (the setting off) holds the bus to its wheels while braking into a bend
/// in every weather: it never yaws faster than its steering asks for. The realistic model's
/// tyres must not leak into it.
#[test]
fn omsi_model_never_yaws_past_its_steering_while_braking() {
    for (name, mu) in grips() {
        for abs in [false, true] {
            let (worst, turned) = brake_in_a_bend(false, mu, 22_000.0, abs, 60.0);
            assert!(worst <= 1.02, "{name}, abs {abs}: {worst:.3}");
            assert!(turned > 0.0, "{name}, abs {abs}: turned {turned:.1}");
        }
    }
}

/// Straight braking from 50 km/h stops both models alike, on locked wheels too: the friction
/// of a sliding wheel goes where it slides, and straight on that is along the tyre, as before.
#[test]
fn both_models_stop_alike_in_a_straight_line() {
    let flat = road(1e9, 0.0);
    let stop = |realistic: bool, mu: f32| {
        let mut rb = rolling(realistic, mu, 50.0);
        let p0 = rb.position;
        for _ in 0..(30.0 * 60.0) as usize {
            if rb.forward_speed() <= 0.1 {
                break;
            }
            rb.step(1.0 / 60.0, 0.0, &[30_000.0; 4], 0.0, &flat);
        }
        let (h, _, _) = rb.heading_pitch_bank();
        ((rb.position - p0).truncate().length() as f32, h)
    };
    for (name, mu) in grips() {
        let (omsi, h0) = stop(false, mu);
        let (real, h1) = stop(true, mu);
        assert!(
            (omsi - real).abs() < 0.02 * omsi,
            "{name}: {omsi:.2} m in OMSI 2's model, {real:.2} m realistic"
        );
        // and straight: no yaw out of nowhere
        for h in [h0, h1] {
            let off = ((h + 180.0).rem_euclid(360.0) - 180.0).abs();
            assert!(off < 1.0, "{name}: ended {off:.2} deg off its heading");
        }
    }
}

/// The realistic setting switched on the road takes the bus over without a jolt: the same
/// position, heading and speed the next frame, in either direction.
#[test]
fn switching_the_road_model_while_driving_does_not_jolt_the_bus() {
    let flat = road(1e9, 0.0);
    for start in [false, true] {
        let mut rb = rolling(start, 0.85, 50.0);
        for _ in 0..120 {
            let m = ((50.0 / 3.6 - rb.forward_speed()) * rb.mass * 2.0 + 1000.0) * 0.47;
            rb.step(1.0 / 60.0, m, &[0.0; 4], 0.1, &flat);
        }
        let (v0, w0) = (rb.velocity, rb.omega.z);
        rb.realistic = !start;
        for _ in 0..30 {
            let m = ((50.0 / 3.6 - rb.forward_speed()) * rb.mass * 2.0 + 1000.0) * 0.47;
            rb.step(1.0 / 60.0, m, &[0.0; 4], 0.1, &flat);
        }
        assert!(
            (rb.velocity.length() - v0.length()).abs() < 0.3,
            "from {start}"
        );
        assert!(
            (rb.omega.z - w0).abs() < 0.05,
            "from {start}: {} {w0}",
            rb.omega.z
        );
    }
}

/// The log names the model each body runs, and a new body takes the setting's.
#[test]
fn the_log_names_the_road_model_a_body_runs() {
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.realistic = false;
    assert_eq!(rb.road_model(), super::super::ROAD_MODEL_OMSI);
    rb.realistic = true;
    assert_eq!(rb.road_model(), super::super::ROAD_MODEL_REALISTIC);
}

/// A sliding wheel's friction in the realistic model: never more than mu N, the same as
/// before for a slide straight along the tyre or one that has only just begun, and against
/// the slide for a locked wheel.
#[test]
fn a_sliding_wheel_rubs_against_its_slide() {
    use super::super::tyre::sliding;
    let grip = 10_000.0;
    for slide in [-12.0f32, -3.0, -0.2, 0.0, 0.05, 2.0, 9.0] {
        for v_lat in [-4.0f32, -0.5, -0.01, 0.0, 0.3, 2.5] {
            for before in [-grip, grip] {
                let (along, across) = sliding(grip, before, slide, v_lat);
                assert!(
                    along.hypot(across) <= grip * 1.0001,
                    "{slide} {v_lat}: {along} {across}"
                );
            }
        }
    }
    // straight along the tyre: what it was
    assert_eq!(sliding(grip, -grip, -8.0, 0.0), (-grip, 0.0));
    assert_eq!(sliding(grip, grip, 3.0, 0.0), (grip, 0.0));
    // only just slipping, sliding across: still all along, nothing across
    assert_eq!(sliding(grip, -grip, 0.0, 0.7), (-grip, 0.0));
    // locked at 10 m/s, sliding 1 m/s to the right: rubbing mostly back, a tenth to the left
    let (along, across) = sliding(grip, -grip, -10.0, 1.0);
    assert!(along < -0.9 * grip && across < -0.08 * grip && across > -0.11 * grip);
}

/// What only the realistic model reads - the surface under each tyre (`Axle_SurfaceID`),
/// the wind, the air's density and the road's wetness beside its grip - changes nothing in
/// OMSI 2's model: a bus braking in a bend on wet cobbles, in a gale, in dense air ends
/// exactly where it ends on asphalt in still air, to the bit. The realistic model, given
/// the same, does not (the guard that the test sees the inputs at all). (The grip held: with
/// the weather handed to it, `RigidBody::ground`, the OMSI 2 model takes OMSI's grip for the
/// surface, as `each_tyre_grips_as_omsi_s_friction_has_it_for_its_surface` tests.)
#[test]
fn the_omsi_model_ignores_what_only_the_realistic_model_reads() {
    let run_with = |realistic: bool, extras: bool| {
        let flat = road(1e9, 0.0);
        let mut rb = rolling(realistic, crate::vehicle::road_grip(1.0, 15.0), 40.0);
        if extras {
            rb.wind = Vec3::new(18.0, -6.0, 0.0);
            rb.air_density = 1.4;
            rb.wetness = 1.0;
            for w in rb.wheels.iter_mut() {
                (w.surface, w.surface_now, w.surface_was) = (2, 2, 2);
            }
        }
        for frame in 0..240 {
            let brake = if frame >= 60 { 15_000.0 } else { 0.0 };
            rb.step(1.0 / 60.0, 0.0, &[brake; 4], 0.3, &flat);
        }
        (rb.position, rb.orientation, rb.velocity)
    };
    assert_eq!(run_with(false, false), run_with(false, true));
    assert_ne!(run_with(true, false), run_with(true, true));
}

/// #4014: with the people aboard as its load, a bus pulls away more slowly on the same drive.
#[test]
fn a_loaded_body_pulls_away_more_slowly() {
    let speed_after = |loaded: bool| {
        let mut rb = RigidBody::from_definition(&bus(), &[]);
        rb.place(DVec3::ZERO, 0.0);
        let g = road(1e9, 0.0);
        run(&mut rb, 1.0, 0.0, 0.0, &g);
        if loaded {
            // 60 riders of 75 kg along the saloon
            let loads: Vec<(f32, Vec3)> = (0..60)
                .map(|k| (75.0, Vec3::new(0.0, -4.5 + k as f32 * 0.15, 1.2)))
                .collect();
            rb.set_load(&loads);
            run(&mut rb, 1.0, 0.0, 0.0, &g);
        }
        run(&mut rb, 5.0, 3000.0, 0.0, &g);
        rb.velocity.length()
    };
    let (empty, full) = (speed_after(false), speed_after(true));
    assert!(empty > 1.0, "{empty}");
    assert!(full < empty * 0.9, "empty {empty} m/s, full {full} m/s");
}
