/// A controller with no devices: a curb kick needs none of them.
fn curb_test_controller() -> super::super::Controllers {
    let devices = super::super::Devices {
        gilrs: None,
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        calibration_wheel: None,
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        ff_wheels: Default::default(),
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        button_devices: crate::evdev_buttons::ButtonDevices::new(),
        #[cfg(windows)]
        di: None,
        #[cfg(windows)]
        ff: false,
        #[cfg(windows)]
        focused: true,
        #[cfg(windows)]
        background: false,
        #[cfg(windows)]
        xinput: Default::default(),
        #[cfg(windows)]
        silent_twins: Default::default(),
        #[cfg(target_os = "macos")]
        system: crate::mac_game_controller::GcPads::new(),
        #[cfg(target_os = "macos")]
        hid: None,
        #[cfg(target_os = "macos")]
        hid_axes: Vec::new(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        hats: Vec::new(),
        pad_buttons: Vec::new(),
    };
    super::super::Controllers::with_devices(devices, Vec::new())
}

/// Two axles: wheels 0 and 1 steer, wheels 2 and 3 do not.
fn curb_test_body() -> omsi_sim::rigid::RigidBody {
    let def = omsi_vehicle::Vehicle {
        axles: vec![
            omsi_vehicle::Axle {
                long: 2.0,
                ..Default::default()
            },
            omsi_vehicle::Axle {
                long: -2.0,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    omsi_sim::rigid::RigidBody::from_definition(&def, &[])
}

fn curb_impact(obstacle: usize, speed: f32, push: glam::Vec3) -> omsi_sim::rigid::Impact {
    omsi_sim::rigid::Impact {
        point: glam::Vec3::ZERO,
        speed,
        energy: 0.0,
        obstacle,
        broke: false,
        push,
    }
}

#[test]
fn no_curb_kick_without_impacts_or_a_body() {
    let ctl = curb_test_controller();
    assert_eq!(ctl.curb_kick(None), 0.0);

    let body = curb_test_body();
    assert!(body.wheel_impacts.is_empty());
    assert_eq!(ctl.curb_kick(Some(&body)), 0.0);

    // An empty impact list never reaches the steered-wheel lookup: no per-impact
    // work, and no wheel list built for a frame with nothing to feel.
    assert_eq!(
        super::curb_kick_for(glam::Quat::IDENTITY, &[], |_| panic!(
            "an empty impact list must not look up a wheel"
        )),
        0.0
    );
}

#[test]
fn curb_kick_sign_follows_the_side_of_the_steered_wheel() {
    let ctl = curb_test_controller();
    let mut body = curb_test_body();

    // Left front wheel against a kerb on its left: the obstacle pushes left, so the
    // tyre is pushed right out of it and the wheel is kicked right.
    body.wheel_impacts = vec![curb_impact(0, 0.85, -glam::Vec3::X)];
    let left = ctl.curb_kick(Some(&body));
    assert!(left > 0.9, "left kerb: {left}");

    // Right front wheel against a kerb on its right: kicked left.
    body.wheel_impacts = vec![curb_impact(1, 0.85, glam::Vec3::X)];
    let right = ctl.curb_kick(Some(&body));
    assert!(right < -0.9, "right kerb: {right}");
    assert_eq!(right, -left);

    // Turning the bus round swaps which way is right in the body frame: the very
    // same world-side push now kicks the other way.
    body.orientation = glam::Quat::from_rotation_z(std::f32::consts::PI);
    body.wheel_impacts = vec![curb_impact(0, 0.85, -glam::Vec3::X)];
    assert!(
        ctl.curb_kick(Some(&body)) < -0.9,
        "the kick did not follow the bus round"
    );
}

#[test]
fn curb_kick_ignores_wheels_that_do_not_steer() {
    let ctl = curb_test_controller();
    let mut body = curb_test_body();

    // The rear wheels hit just as hard, but the steering linkage never feels them.
    body.wheel_impacts = vec![
        curb_impact(2, 0.85, -glam::Vec3::X),
        curb_impact(3, 0.85, -glam::Vec3::X),
    ];
    assert_eq!(ctl.curb_kick(Some(&body)), 0.0);

    // In a mixed frame only the steered wheel's hit reaches the wheel.
    body.wheel_impacts.push(curb_impact(1, 0.2, -glam::Vec3::X));
    let expected = ((0.2f32 - 0.04) / 0.8).sqrt();
    let kick = ctl.curb_kick(Some(&body));
    assert!((kick - expected).abs() < 1e-6, "{kick} against {expected}");
}

#[test]
fn curb_kick_adds_the_steered_impacts_and_clamps_the_sum() {
    let ctl = curb_test_controller();
    let mut body = curb_test_body();
    let one = ((0.2f32 - 0.04) / 0.8).sqrt();

    body.wheel_impacts = vec![curb_impact(0, 0.2, -glam::Vec3::X)];
    let first = ctl.curb_kick(Some(&body));
    assert!((first - one).abs() < 1e-6, "{first}");

    body.wheel_impacts.push(curb_impact(1, 0.2, -glam::Vec3::X));
    let both = ctl.curb_kick(Some(&body));
    assert!((both - 2.0 * one).abs() < 1e-6, "{both}");
    assert!(both < 1.0, "{both}");

    // Once both wheels hit hard, the sum is capped at the wheel's full range.
    body.wheel_impacts.push(curb_impact(0, 1.0, -glam::Vec3::X));
    assert_eq!(ctl.curb_kick(Some(&body)), 1.0);

    // Hits on opposite sides cancel instead of adding up.
    body.wheel_impacts = vec![
        curb_impact(0, 0.84, -glam::Vec3::X),
        curb_impact(1, 0.84, glam::Vec3::X),
    ];
    assert_eq!(ctl.curb_kick(Some(&body)), 0.0);
}

#[test]
fn curb_kick_is_gated_by_impact_speed() {
    let ctl = curb_test_controller();
    let mut body = curb_test_body();
    let mut kick_at = |speed: f32| {
        body.wheel_impacts = vec![curb_impact(0, speed, -glam::Vec3::X)];
        ctl.curb_kick(Some(&body))
    };

    assert_eq!(kick_at(0.0), 0.0);
    assert_eq!(kick_at(0.04), 0.0);
    let slow = kick_at(0.05);
    let crawling = kick_at(0.3);
    assert!(slow > 0.0 && crawling > slow, "{slow} {crawling}");
    assert_eq!(kick_at(1.0), 1.0);
    assert_eq!(kick_at(1.2), 1.0);
}

#[test]
fn the_curb_kick_reaches_the_wheel_in_its_own_direction() {
    let mut t = 0.0;
    let mut f = super::FfInput {
        on: true,
        kmh: 3.0,
        dt: 0.016,
        ..Default::default()
    };
    let straight = super::wheel_force(&f, 0.0, 0.0, &mut t, 1.0, 0.0);
    assert_eq!(straight, 0.0);

    f.curb_kick = 0.5;
    let right = super::wheel_force(&f, 0.0, 0.0, &mut t, 1.0, 0.0);
    f.curb_kick = -0.5;
    let left = super::wheel_force(&f, 0.0, 0.0, &mut t, 1.0, 0.0);
    assert!(right > 0.2 && left < -0.2, "{right} {left}");
    assert_eq!(right, -left);
}

#[test]
fn a_zero_curb_kick_keeps_the_signed_zero_of_the_steering_force() {
    let f = super::FfInput {
        on: true,
        kmh: 0.0,
        curb_kick: 0.0,
        // All three vibrations are negative zero too, so the final sum cannot
        // turn the steering's -0 into +0 behind the unchanged curb term.
        vib_amp: -0.0,
        vib_period: 100.0,
        wheel_bump: -0.0,
        micro: -0.0,
        dt: 0.016,
        ..Default::default()
    };
    let force = super::tuned_wheel_force(
        &f,
        0.0,
        0.0,
        &mut 0.0,
        &mut 0.0,
        1.0,
        0.0,
        &super::FfTune::default(),
    );
    assert_eq!(force.to_bits(), (-0.0f32).to_bits(), "{force}");
}

/// A two-axle body whose rear axle lies 6 cm off `[rot_pnt_long]`, as the NL202's does.
fn body_with_its_rear_axle_off_the_turning_line() -> omsi_sim::rigid::RigidBody {
    let definition = omsi_vehicle::Vehicle {
        axles: vec![
            omsi_vehicle::Axle {
                long: 2.0,
                ..Default::default()
            },
            omsi_vehicle::Axle {
                long: -2.0,
                ..Default::default()
            },
        ],
        rot_pnt_long: -1.94,
        inv_min_turn_radius: 0.13,
        ..Default::default()
    };
    let mut body = omsi_sim::rigid::RigidBody::from_definition(&definition, &[]);
    body.place(glam::DVec3::ZERO, 0.0);
    body
}

/// Step `body` for half a second on flat ground with `steering` held.
fn steer_for_half_a_second(body: &mut omsi_sim::rigid::RigidBody, steering: f32) {
    let flat = |_x: f64, _y: f64, _top: f64| omsi_sim::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    };
    let no_brakes = vec![0.0; body.wheels.len()];
    for _ in 0..30 {
        body.step(1.0 / 60.0, 0.0, &no_brakes, steering, &flat);
    }
}

/// A rear axle a few centimetres off `[rot_pnt_long]` aims at the turning centre too, but it
/// is no steer axle: its kerb hits do not kick the steering wheel, however the bus is steered,
/// and the front wheels' hits do, with the steering centred as well. The flag followed each
/// step's angle: on the NL202 (rear axle 6 cm off the line) a rear kerb hit kicked the wheel,
/// and a front one with the steering centred did not.
#[test]
fn a_rear_axle_aimed_at_the_turning_centre_does_not_kick_the_steering_wheel() {
    let controller = curb_test_controller();
    let mut body = body_with_its_rear_axle_off_the_turning_line();
    for steering in [0.5, 0.0] {
        steer_for_half_a_second(&mut body, steering);
        assert!(
            steering == 0.0 || body.wheels[2].steer != 0.0,
            "the rear axle aims at the turning centre"
        );
        body.wheel_impacts = vec![
            curb_impact(2, 0.85, -glam::Vec3::X),
            curb_impact(3, 0.85, -glam::Vec3::X),
        ];
        assert_eq!(
            controller.curb_kick(Some(&body)),
            0.0,
            "steering {steering}"
        );
        body.wheel_impacts = vec![curb_impact(0, 0.85, -glam::Vec3::X)];
        assert!(
            controller.curb_kick(Some(&body)) > 0.9,
            "steering {steering}"
        );
    }
}

/// The jolt one wheel's suspension gives the steering wheel when only that wheel drops 12 cm
/// in a frame at 30 km/h (a full-strength ripple): its weight.
fn bump_of_one_wheel(body: &omsi_sim::rigid::RigidBody, wheel: usize) -> f32 {
    let frame = 1.0 / 60.0;
    let mut settled = Vec::new();
    let level = vec![0.0; body.wheels.len()];
    super::bump_from_travel(&mut settled, Some(body), level.clone(), 30.0, frame);
    let mut travel = level;
    travel[wheel] = 0.12;
    super::bump_from_travel(&mut settled, Some(body), travel, 30.0, frame)
}

/// A rear axle a few centimetres off `[rot_pnt_long]` is no steer axle for the bumps either:
/// its wheels' bumps reach the steering wheel at the 0.55 of a wheel the steering does not
/// turn, however the bus is steered, and the front wheels' at full strength, with the steering
/// centred as well. The flag followed each step's angle: on the NL202 a rear bump came
/// through at full strength while the bus was steered, and a front one at 0.55 with the
/// steering centred.
#[test]
fn a_rear_axle_aimed_at_the_turning_centre_reaches_the_steering_wheel_softer_than_the_front_axle() {
    let mut body = body_with_its_rear_axle_off_the_turning_line();
    for steering in [0.5, 0.0] {
        steer_for_half_a_second(&mut body, steering);
        let (front, rear) = (bump_of_one_wheel(&body, 0), bump_of_one_wheel(&body, 2));
        assert!(
            (front - 1.0).abs() < 1e-6,
            "steering {steering}: front {front}"
        );
        assert!(
            (rear - 0.55).abs() < 1e-6,
            "steering {steering}: rear {rear}"
        );
    }
}

/// OMSI 2's road model records no wheel impact, only the kerbs the steered wheels press on.
#[test]
fn a_kerb_touch_of_omsis_road_model_kicks_the_wheel() {
    let ctl = curb_test_controller();
    let mut body = curb_test_body();
    body.kerb_touches = vec![curb_impact(1, 0.3, glam::Vec3::X)];
    let right = ctl.curb_kick(Some(&body));
    assert!(right < -0.4, "right kerb: {right}");
    body.kerb_touches = vec![curb_impact(0, 0.3, -glam::Vec3::X)];
    assert_eq!(ctl.curb_kick(Some(&body)), -right);
}
