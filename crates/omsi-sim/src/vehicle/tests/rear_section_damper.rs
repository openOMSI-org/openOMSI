//! The realistic model's hydraulic damper in an articulated bus's joint
//! (`rigid::joint::hydraulic_damping`): when it is there, and that it only takes.

use super::rear_section_body::{
    ARTICULATED_VARIABLES, frame, front_section, program_of, rear_section,
};
use super::*;
use crate::rigid::RigidBody;
use crate::rigid::joint::{Joint, hydraulic_damping};

/// An articulated bus standing on a flat road, its rear section `rear` a body of its own, driven
/// by that section's axle or else by the front's. Its scripts declare `articulation_0_damping`
/// or do not.
fn bus_with(rear: VehicleType, realistic: bool, declares_damping: bool) -> VehicleInstance {
    let mut front = front_section(rear.def.axles.iter().any(|axle| axle.driven));
    if declares_damping {
        let names = format!("{ARTICULATED_VARIABLES}articulation_0_damping\n");
        front.program = program_of("declared_damping", "{frame}\n{end}\n", &names);
    }
    let mut bus = VehicleInstance::new(Arc::new(front), VehicleHost::new(Default::default()));
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = realistic;
    for _ in 0..120 {
        frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
    }
    bus
}

/// The joint's angle (degrees) in each frame of nine seconds after a jerk at the wheel at 80
/// km/h, half a second of 0.03 of the lock.
fn sway_after_a_jerk(bus: &mut VehicleInstance) -> Vec<f64> {
    sway_after(bus, 0.03)
}

/// The same after half a second of `steering`; 0 is the control, the wheel held straight.
fn sway_after(bus: &mut VehicleInstance, steering: f32) -> Vec<f64> {
    let speed = 80.0 / 3.6;
    let set_rolling = |body: &mut RigidBody| {
        body.velocity = body.orientation.mul_vec3(Vec3::Y) * speed;
        for wheel in &mut body.wheels {
            wheel.spin = speed / wheel.radius;
        }
    };
    set_rolling(bus.rigid.as_mut().unwrap());
    set_rolling(bus.trailers[0].body.as_mut().unwrap());
    for _ in 0..30 {
        frame(bus, 0.85, steering, 0.0, 0.0);
    }
    (0..9 * 60)
        .map(|_| {
            frame(bus, 0.85, 0.0, 0.0, 0.0);
            (bus.heading - bus.trailers[0].heading + 540.0).rem_euclid(360.0) - 180.0
        })
        .collect()
}

/// The widest the joint swings (degrees) in the frames `frames`.
fn widest(sway: &[f64], frames: std::ops::Range<usize>) -> f64 {
    sway[frames]
        .iter()
        .fold(0.0, |most, angle| most.max(angle.abs()))
}

/// The sway of a bus whose scripts declare no damping, against the same bus with a declared
/// damping of 0: they differ where the joint has its hydraulic damper by itself.
fn has_a_damper_of_its_own(rear: &VehicleType, realistic: bool) -> bool {
    let sway = |declares| sway_after_a_jerk(&mut bus_with(rear.clone(), realistic, declares));
    sway(false) != sway(true)
}

/// In the realistic model the joint of a bus pushed by its rear section is damped where no script
/// declares its damping. A declared one holds, 0 included. OMSI 2's joint has no damper, nor has
/// a lorry's coupling (type 0) or the joint of a bus pulled by its front section.
#[test]
fn a_realistic_bus_joint_is_damped_unless_a_script_declares_its_damping() {
    let bus_joint = rear_section(true);
    let mut lorry_coupling = rear_section(true);
    lorry_coupling.def.coupling_front_character = Some([52.5, -20.0, 20.0, 0.0]);
    assert!(has_a_damper_of_its_own(&bus_joint, true), "realistic");
    assert!(
        !has_a_damper_of_its_own(&bus_joint, false),
        "OMSI 2's model"
    );
    assert!(
        !has_a_damper_of_its_own(&lorry_coupling, true),
        "a lorry's coupling"
    );
    assert!(
        !has_a_damper_of_its_own(&rear_section(false), true),
        "a bus pulled by its front section"
    );
}

/// The damper's law, 25 kN·m·s/rad at a standstill and 75 from 100 km/h on, either way.
#[test]
fn the_damping_rises_with_the_speed_up_to_100_kmh() {
    for (kmh, damping) in [
        (0.0f32, 25_000.0f32),
        (50.0, 50_000.0),
        (-50.0, 50_000.0),
        (100.0, 75_000.0),
        (130.0, 75_000.0),
    ] {
        let given = hydraulic_damping(kmh / 3.6);
        assert!((given - damping).abs() < 1.0, "{kmh} km/h: {given}");
    }
}

/// How fast the sections' turning against each other dies away (1/s) in a bus whose scripts
/// declare no damping, rolling at `kmh` on ground that holds no tyre sideways, in frames of 1 /
/// `frames_a_second`: the rear section set turning at `turning` rad/s against the front,
/// measured over the 0.4 s after the first 0.1.
fn turning_decay(turning: f32, kmh: f32, frames_a_second: u32) -> f64 {
    let mut bus = bus_with(rear_section(true), true, false);
    let body = bus.trailers[0].body.as_mut().unwrap();
    body.omega.z += turning;
    for body in [
        bus.rigid.as_mut().unwrap(),
        bus.trailers[0].body.as_mut().unwrap(),
    ] {
        body.velocity = body.orientation.mul_vec3(Vec3::Y) * (kmh / 3.6);
    }
    let against = |bus: &VehicleInstance| {
        f64::from(
            bus.trailers[0].body.as_ref().unwrap().omega.z - bus.rigid.as_ref().unwrap().omega.z,
        )
    };
    let roll = |bus: &mut VehicleInstance, frames: u32| {
        for _ in 0..frames {
            // (each update takes the grip from the weather for the next)
            bus.rigid.as_mut().unwrap().friction = 0.0;
            bus.set_controls(crate::Controls::default());
            bus.update(1.0 / frames_a_second as f32);
        }
    };
    roll(&mut bus, frames_a_second / 10);
    let from = against(&bus);
    roll(&mut bus, frames_a_second * 2 / 5);
    (from / against(&bus)).ln() / 0.4
}

/// The turning of the sections against each other dies away as the law's damping and the two
/// pinned bodies ask for (the give of
/// `the_joint_damping_a_script_sets_slows_the_sections_turning_as_a_damper_does`): at any speed,
/// to the left as to the right and at 50, 60 and 120 frames a second.
#[test]
fn the_sections_turning_dies_away_as_the_damping_asks() {
    let (m1, i1, a1) = (11.0e3, 90.0e3, 5.2f64);
    let (m2, i2, a2) = (7.2e3, 40.0e3, 5.0f64 - 0.8);
    let give = 1.0 / i1 + 1.0 / i2
        - (a1 / i1 - a2 / i2).powi(2) / (1.0 / m1 + a1 * a1 / i1 + 1.0 / m2 + a2 * a2 / i2);
    for (kmh, damping) in [(0.0, 25.0e3), (50.0, 50.0e3), (100.0, 75.0e3)] {
        let expected = damping * give;
        for turning in [0.2, -0.2] {
            for frames_a_second in [50, 60, 120] {
                let decay = turning_decay(turning, kmh, frames_a_second);
                assert!(
                    (decay / expected - 1.0).abs() < 0.05,
                    "{kmh} km/h, {turning} rad/s, {frames_a_second} frames a second: it died away at {decay:.3}/s, the damping asks for {expected:.3}/s"
                );
            }
        }
    }
}

/// A rear section whose centre of gravity lies behind its axle, as with the engine and riders at
/// its end, is a great disadvantage for an articulated bus's stability (De Felice et al. 2021, J.
/// Appl. Comput. Mech. 7(3), p. 1657). The joint's damper leaves less of its sway six seconds
/// after a jerk than there is without it, and with either less is left than at first. The same
/// bus with the wheel held straight is the control: what it shows is no sway.
#[test]
fn the_damper_calms_a_rear_heavy_articulated_bus() {
    let mut rear = rear_section(true);
    rear.def.cog = Some([0.0, rear.def.axles[0].long - 0.3, 1.2]);
    let widest_swings = |declares_damping: bool, steering: f32| {
        // (declared and never set: 0, so no damper)
        let sway = sway_after(
            &mut bus_with(rear.clone(), true, declares_damping),
            steering,
        );
        (widest(&sway, 0..120), widest(&sway, 360..540))
    };
    let swings_of_a_jerk = |declares_damping: bool| {
        let (at_first, later) = widest_swings(declares_damping, 0.03);
        let (straight, straight_later) = widest_swings(declares_damping, 0.0);
        assert!(
            straight < at_first,
            "{at_first}° after the jerk, {straight}° with the wheel straight"
        );
        assert!(later < at_first, "{at_first}° at first, {later}° later");
        (at_first, later, straight_later)
    };
    let (at_first, undamped, straight) = swings_of_a_jerk(true);
    assert!(
        straight < undamped,
        "without the damper {undamped}° are left, {straight}° with the wheel straight: no sway"
    );
    let (damped_at_first, damped, _) = swings_of_a_jerk(false);
    assert!(
        damped < undamped,
        "left of the sway: {damped}° with the damper, {undamped}° without"
    );
    assert!(
        damped / damped_at_first < undamped / at_first,
        "left of the first swing: {damped}° of {damped_at_first}°, without {undamped}° of {at_first}°"
    );
}

/// The damper takes energy from the two sections and never gives any, whatever the damping, the
/// substep and the way they turn: with a damping far beyond any real one it stops their turning
/// against each other, no more.
#[test]
fn the_damper_only_takes_energy() {
    let (front_type, rear_type) = (front_section(true), rear_section(true));
    for damping in [1.0e3, 1.0e5, 1.0e9] {
        for substep in [1.0 / 480.0, 1.0 / 240.0] {
            for (front_rate, rear_rate) in [(0.0, 0.3), (0.2, -0.4), (0.5, 0.5), (-0.3, 0.1)] {
                let mut front = RigidBody::from_definition(&front_type.def, &[]);
                let mut rear = RigidBody::from_definition(&rear_type.def, &[]);
                front.place(DVec3::ZERO, 0.0);
                rear.place(DVec3::new(0.0, -10.2, 0.0), 0.0);
                (front.omega.z, rear.omega.z) = (front_rate, rear_rate);
                let joint = Joint {
                    front_point: Vec3::new(0.0, -5.2, 0.5),
                    rear_point: Vec3::new(0.0, 5.0, 0.5),
                    character: Some([52.5, -20.0, 20.0, 1.0]),
                    yaw_damping: damping,
                };
                let energy = |front: &RigidBody, rear: &RigidBody| {
                    front.kinetic_energy() + rear.kinetic_energy()
                };
                let before = energy(&front, &rear);
                joint.damp(&mut front, &mut rear, substep);
                let after = energy(&front, &rear);
                let (against_before, against_after) =
                    (rear_rate - front_rate, rear.omega.z - front.omega.z);
                assert!(
                    after <= before * (1.0 + 1e-6),
                    "{damping} N·m·s/rad gave energy: {before} J, then {after} J"
                );
                assert!(
                    against_after * against_before >= -1e-6
                        && against_after.abs() <= against_before.abs() + 1e-6,
                    "{damping} N·m·s/rad: the turning went from {against_before} to {against_after} rad/s"
                );
            }
        }
    }
}
