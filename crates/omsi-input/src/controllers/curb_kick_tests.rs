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
        #[cfg(target_os = "macos")]
        gc: crate::mac_game_controller::GcPads::new(),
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
    let expected: f32 = ((0.2 - 0.04) / 0.8).sqrt();
    let kick = ctl.curb_kick(Some(&body));
    assert!((kick - expected).abs() < 1e-6, "{kick} against {expected}");
}

#[test]
fn curb_kick_adds_the_steered_impacts_and_clamps_the_sum() {
    let ctl = curb_test_controller();
    let mut body = curb_test_body();
    let one: f32 = ((0.2 - 0.04) / 0.8).sqrt();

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
