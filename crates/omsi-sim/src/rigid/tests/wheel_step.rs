use super::*;

struct Case {
    what: &'static str,
    speed: f32,
    turning: Option<f32>,
    push: f32,
    // Drive, brake and load in shares; then the turning (rad/s) and the pull, a share.
    steps: &'static [(f32, f32, f32, f32, Option<f32>)],
}

const FRICTION: f32 = 0.78;
const LOAD: f32 = 30_000.0;
const RADIUS: f32 = 0.47;

// Worked out from Omsi.exe's law by itself, not taken from the engine.
#[test]
fn a_wheel_lets_go_slides_and_grips_as_in_omsi_2() {
    let cases = [
        Case {
            what: "let go while the bus slows",
            speed: 11.0,
            turning: None,
            push: 0.0,
            steps: &[
                (0.00, 0.95, 1.0, 23.4043, None),
                (0.00, 0.95, 1.0, 23.1465, None),
                (0.00, 0.95, 1.0, 22.8887, None),
                (0.00, 1.05, 1.0, 21.2897, Some(1.0)),
                (0.00, 1.05, 1.0, 21.2507, Some(-1.0)),
                (0.00, 1.05, 1.0, 21.2117, Some(-1.0)),
                (0.00, 1.05, 1.0, 21.1727, Some(-1.0)),
                (0.00, 1.05, 1.0, 21.1337, Some(-1.0)),
                (0.00, 1.05, 1.0, 21.0947, Some(-1.0)),
                (0.00, 1.05, 1.0, 21.0557, Some(-1.0)),
                (0.00, 1.05, 1.0, 21.0167, Some(-1.0)),
                (0.00, 1.05, 1.0, 19.4177, Some(1.0)),
                (0.00, 1.05, 1.0, 19.3787, Some(-1.0)),
                (0.00, 1.05, 1.0, 19.3397, Some(-1.0)),
            ],
        },
        Case {
            what: "driven past the grip",
            speed: 5.0,
            turning: None,
            push: 0.0,
            steps: &[
                (0.90, 0.00, 1.0, 10.6383, None),
                (0.90, 0.00, 1.0, 10.8825, None),
                (1.10, 0.00, 1.0, 12.5205, Some(-1.0)),
                (1.10, 0.00, 1.0, 12.5985, Some(1.0)),
                (1.10, 0.00, 1.0, 12.6765, Some(1.0)),
                (1.10, 0.00, 1.0, 12.7545, Some(1.0)),
                (1.10, 0.00, 1.0, 12.8325, Some(1.0)),
                (1.10, 0.00, 1.0, 12.9105, Some(1.0)),
                (1.10, 0.00, 1.0, 12.9885, Some(1.0)),
                (1.10, 0.00, 1.0, 13.0665, Some(1.0)),
                (1.10, 0.00, 1.0, 13.1445, Some(1.0)),
            ],
        },
        Case {
            what: "braked to a lock and let go",
            speed: 3.0,
            turning: None,
            push: 0.0,
            steps: &[
                (0.00, 2.50, 1.0, 4.4330, Some(0.0)),
                (0.00, 2.50, 1.0, 3.2630, Some(-1.0)),
                (0.00, 2.50, 1.0, 2.0930, Some(-1.0)),
                (0.00, 2.50, 1.0, 0.9230, Some(-1.0)),
                (0.00, 2.50, 1.0, 0.0000, Some(-1.0)),
                (0.00, 2.50, 1.0, 0.0000, Some(-1.0)),
                (0.00, 0.40, 1.0, 0.7800, Some(-1.0)),
                (0.00, 0.40, 1.0, 1.2480, Some(-1.0)),
                (0.00, 0.40, 1.0, 1.7160, Some(-1.0)),
                (0.00, 0.40, 1.0, 2.1840, Some(-1.0)),
                (0.00, 0.40, 1.0, 2.6520, Some(-1.0)),
            ],
        },
        Case {
            what: "the load of the step before",
            speed: 11.0,
            turning: None,
            push: 0.0,
            steps: &[
                (0.00, 0.80, 1.0, 23.4043, None),
                (0.00, 0.80, 1.0, 23.1872, None),
                (0.00, 0.80, 0.5, 22.9701, None),
                (0.00, 0.80, 0.5, 21.9561, Some(0.5)),
                (0.00, 0.80, 1.0, 21.7221, Some(-0.5)),
                (0.00, 0.80, 1.0, 21.8781, Some(-1.0)),
                (0.00, 0.80, 1.0, 22.0341, Some(-1.0)),
                (0.00, 0.80, 1.0, 22.1901, Some(-1.0)),
            ],
        },
        Case {
            what: "braked while rolling backwards",
            speed: -3.0,
            turning: None,
            push: 0.0,
            steps: &[
                (0.00, 1.20, 1.0, -5.4470, Some(0.0)),
                (0.00, 1.20, 1.0, -5.2910, Some(1.0)),
                (0.00, 1.20, 1.0, -5.1350, Some(1.0)),
                (0.00, 1.20, 1.0, -4.9790, Some(1.0)),
                (0.00, 1.20, 1.0, -4.8230, Some(1.0)),
                (0.00, 1.20, 1.0, -4.6670, Some(1.0)),
                (0.00, 1.20, 1.0, -4.5110, Some(1.0)),
                (0.00, 1.20, 1.0, -4.3550, Some(1.0)),
            ],
        },
        Case {
            what: "driven while slower than the road",
            speed: 6.0,
            turning: Some(2.0),
            push: 0.0,
            steps: &[
                (1.50, 0.10, 1.0, 3.8720, Some(-1.0)),
                (1.50, 0.10, 1.0, 5.7440, Some(-1.0)),
                (1.50, 0.10, 1.0, 7.6160, Some(-1.0)),
                (1.50, 0.10, 1.0, 9.4880, Some(-1.0)),
                (1.50, 0.10, 1.0, 11.3600, Some(-1.0)),
            ],
        },
        Case {
            what: "turning against the road",
            speed: 2.0,
            turning: Some(-1.0),
            push: 0.0,
            steps: &[
                (0.00, 1.50, 1.0, 4.2553, None),
                (0.00, 1.50, 1.0, 2.3053, Some(1.0)),
                (-1.20, 0.00, 1.0, 2.1493, Some(-1.0)),
                (-1.20, 0.00, 1.0, 1.9933, Some(-1.0)),
                (-1.20, 0.00, 1.0, 1.8373, Some(-1.0)),
            ],
        },
        Case {
            what: "turning against the road on a slope",
            speed: 2.0,
            turning: Some(-1.0),
            push: 1.5,
            steps: &[
                (0.00, 1.50, 1.0, 0.0000, Some(-1.0)),
                (0.00, 1.50, 1.0, 0.0000, Some(-1.0)),
                (0.00, 1.50, 1.0, 0.0000, Some(-1.0)),
            ],
        },
        Case {
            what: "standing under a bus pushed off on the level",
            speed: 0.5,
            turning: Some(0.0),
            push: 0.0,
            steps: &[(0.00, 2.50, 1.0, 1.0638, None)],
        },
        Case {
            what: "standing under a bus pushed with less than the road holds",
            speed: 0.5,
            turning: Some(0.0),
            push: 0.9,
            steps: &[(0.00, 2.50, 1.0, 1.0638, None)],
        },
        Case {
            what: "standing under a bus pushed off on a slope",
            speed: 0.5,
            turning: Some(0.0),
            push: 1.5,
            steps: &[
                (0.00, 2.50, 1.0, 0.0000, Some(-1.0)),
                (0.00, 2.50, 1.0, 0.0000, Some(-1.0)),
            ],
        },
    ];
    let holds = FRICTION * LOAD;
    let step = 1.0 / 60.0;
    for case in cases {
        let mut wheel = RigidBody::from_definition(&bus(), &[]).wheels[1].clone();
        (wheel.radius, wheel.inertia_inv) = (RADIUS, DEFAULT_INERTIA_INV);
        let mut speed = case.speed;
        wheel.spin = case.turning.unwrap_or(speed / RADIUS);
        for (count, &(drive, brake, load, turning, passed_on)) in case.steps.iter().enumerate() {
            let contact = Contact {
                r: Vec3::ZERO,
                fwd: Vec3::Y,
                right: Vec3::X,
                base: Vec3::ZERO,
                drive: drive * holds,
                brake: brake * holds,
                braked: brake > 0.0,
                grip: load * LOAD,
                mu: FRICTION,
                v_long: speed,
                slide_across: None,
                lateral: true,
                wheel: Some(1),
                lift: 0.0,
            };
            wheel.step_as_omsi(&contact, case.push * holds, false, step);
            let pull = wheel.passes_on_sliding(&contact);
            let at = format!("{}, step {count}", case.what);
            assert!(
                (wheel.spin - turning).abs() < 0.001,
                "{at}: it turns with {} rad/s, not {turning}",
                wheel.spin
            );
            assert_eq!(pull.is_some(), passed_on.is_some(), "{at}: {pull:?}");
            let share = pull.unwrap_or(0.0) / holds;
            assert!(
                (share - passed_on.unwrap_or(0.0)).abs() < 0.001,
                "{at}: it passes on {share} of what the road holds, not {passed_on:?}"
            );
            let along = pull.unwrap_or((drive - sign(speed) * brake) * holds);
            speed += step * (along + case.push * holds) * 9.81 / LOAD;
        }
    }
}

#[test]
fn no_wheel_lets_go_under_a_bus_that_stands() {
    let mut wheel = RigidBody::from_definition(&bus(), &[]).wheels[1].clone();
    let contact = Contact {
        r: Vec3::ZERO,
        fwd: Vec3::Y,
        right: Vec3::X,
        base: Vec3::ZERO,
        drive: 2.0 * FRICTION * LOAD,
        brake: 0.0,
        braked: false,
        grip: LOAD,
        mu: FRICTION,
        v_long: 0.0,
        slide_across: None,
        lateral: true,
        wheel: Some(1),
        lift: 0.0,
    };
    wheel.step_as_omsi(&contact, 0.0, true, 1.0 / 60.0);
    assert!(!wheel.slipping && wheel.passes_on_sliding(&contact).is_none());
    wheel.step_as_omsi(&contact, 0.0, false, 1.0 / 60.0);
    assert!(wheel.slipping, "nothing holds it any more");
}

// At 144 the substeps do not divide the wheels' step: up to 4 % sooner, printed only.
#[test]
fn the_wheels_step_as_often_at_any_frame_rate() {
    let flat = road(1e9, 0.0);
    let stop = |frames_per_second: f32| {
        let mut body = RigidBody::from_definition(&bus(), &[]);
        body.realistic = false;
        body.friction = FRICTION;
        body.place(DVec3::ZERO, 0.0);
        body.velocity = Vec3::Y * 40.0 / 3.6;
        for wheel in &mut body.wheels {
            wheel.spin = 40.0 / 3.6 / wheel.radius;
        }
        let brakes = vec![1.05 * FRICTION * body.mass * 9.81 / 4.0; body.wheels.len()];
        let start = body.origin().y;
        let mut frames = 0.0;
        while body.forward_speed() > 0.1 && frames < 10.0 * frames_per_second {
            body.step(1.0 / frames_per_second, 0.0, &brakes, 0.0, &flat);
            frames += 1.0;
        }
        body.origin().y - start
    };
    let stops = [30.0, 60.0, 120.0].map(stop);
    println!(
        "stops at 30, 60 and 120 frames a second (m): {stops:.2?}, at 144: {:.2}",
        stop(144.0)
    );
    let (least, most) = (
        stops.iter().copied().fold(f64::MAX, f64::min),
        stops.iter().copied().fold(0.0, f64::max),
    );
    assert!(most - least < 0.03 * most, "stopped after {stops:?} m");
}

// From more than some 6 mm/s below STANDING the bus would not pass it within the tick.
#[test]
fn a_bus_sliding_off_on_ice_gains_speed_past_the_standing_speed() {
    let slope = 0.12f32;
    let ground = move |_x: f64, y: f64, _top: f64| GroundProbe {
        below: Some(-slope as f64 * y),
        above: None,
    };
    let brakes = [0.0, 0.0, 24_000.0, 24_000.0];
    for (stood, speed, turning) in [
        (false, STANDING - 1e-3, STANDING - 1e-3),
        (true, STANDING + 1e-3, STANDING + 1e-3),
        (true, STANDING + 1e-3, 0.0),
    ] {
        let mut body = RigidBody::from_definition(&bus(), &[]);
        body.realistic = false;
        body.friction = 0.85;
        body.place(DVec3::ZERO, 0.0);
        for _ in 0..180 {
            body.step(1.0 / 60.0, 0.0, &brakes, 0.0, &ground);
        }
        body.friction = 0.15;
        body.stood = stood;
        body.omega = Vec3::ZERO;
        body.velocity = body.orientation.mul_vec3(Vec3::Y) * speed;
        for wheel in &mut body.wheels {
            (wheel.spin, wheel.slipping) = (turning / wheel.radius, false);
        }
        body.step(1.0 / 60.0, 0.0, &brakes, 0.0, &ground);
        let after = body.forward_speed();
        println!(
            "sliding off on ice, stood {stood}, wheels at {turning:.3}: from {speed:.4} to {after:.4} m/s in a tick"
        );
        assert!(
            after > speed,
            "stood {stood}, wheels at {turning}: from {speed} to {after} m/s in a tick"
        );
    }
}

#[test]
fn a_wheel_passes_nothing_on_between_landing_and_its_next_step() {
    let mut wheel = RigidBody::from_definition(&bus(), &[]).wheels[1].clone();
    wheel.spin = 20.0;
    wheel.turn_in_the_air(0.0, 30_000.0, 1.0 / 240.0);
    let contact = Contact {
        r: Vec3::ZERO,
        fwd: Vec3::Y,
        right: Vec3::X,
        base: Vec3::ZERO,
        drive: 0.0,
        brake: 30_000.0,
        braked: true,
        grip: LOAD,
        mu: FRICTION,
        v_long: 10.0,
        slide_across: None,
        lateral: true,
        wheel: Some(1),
        lift: 0.0,
    };
    assert_eq!(wheel.passes_on_sliding(&contact), Some(0.0));
}
