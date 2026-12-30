//! The articulated bus's rear section as a body of its own: its wheels, springs and steering
//! as the scripts see them and set them (split from `rear_section_body`, which keeps the
//! joint and the stand; the fixtures are its own).

use super::rear_section_body::{
    ARTICULATED_VARIABLES, articulated_bus, frame, front_section, program_of, rear_section,
};
use super::*;

/// A pusher's front section has no driven wheels: the scripts' `n_Wheel` (the driven wheels'
/// turning, which the gearbox shifts on) comes from the rear section's driven axle, as
/// Omsi.exe counts a `[scriptshare]` rear section's driven axles with the front's, and the
/// front's acceleration holds the rear section's push through the joint.
#[test]
fn the_scripts_see_a_pushers_driven_wheels_turn_and_feel_its_push() {
    let mut bus = VehicleInstance::new(
        Arc::new(front_section(true)),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    let mut rear = rear_section(true);
    rear.def.script_share = true;
    bus.attach_trailer(Arc::new(rear));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = true;
    for _ in 0..120 {
        frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
    }
    let mut accel = Vec::new();
    for _ in 0..(4 * 60) {
        let before = bus.rigid.as_ref().unwrap().velocity.length();
        frame(&mut bus, 0.85, 0.0, 6000.0, 0.0);
        let after = bus.rigid.as_ref().unwrap().velocity.length();
        accel.push(((after - before) * 60.0, bus.physics.accel.y));
    }
    let speed = bus.rigid.as_ref().unwrap().velocity.length();
    let rpm = speed / (0.94 / 2.0) * 60.0 / std::f32::consts::TAU;
    let n_wheel = bus.var("n_Wheel").unwrap();
    assert!(speed > 2.0, "the pusher did not get going: {speed} m/s");
    assert!(
        (n_wheel / rpm - 1.0).abs() < 0.03,
        "n_Wheel {n_wheel} rpm, the rear wheels rolling at {speed} m/s turn at {rpm}"
    );
    let samples = (2 * 60) as f32;
    let (actual, felt) =
        accel[2 * 60..]
            .iter()
            .fold((0.0, 0.0), |(actual, felt), (sped_up, reported)| {
                (actual + sped_up / samples, felt + reported / samples)
            });
    assert!(
        (felt / actual - 1.0).abs() < 0.1,
        "the front felt {felt} m/s² ahead, it sped up at {actual} m/s²"
    );
}

/// The scripts' contract with a coupled axle holds for a rear section that is a body of its
/// own, as it did for the follower: it rides on the springs the front program's
/// `Axle_Springfactor_<n>_L` sets (an air suspension's level control), and its
/// `Axle_Suspension_<n>_L/R` follow its struts, the roll in a bend included. In both models.
#[test]
fn the_rear_sections_springs_answer_the_scripts_and_report_their_travel() {
    for realistic in [true, false] {
        let mut bus = VehicleInstance::new(
            Arc::new(front_section(true)),
            VehicleHost::new(Default::default()),
        );
        bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }));
        bus.attach_trailer(Arc::new(rear_section(true)));
        bus.enable_rigid_body();
        bus.rigid.as_mut().unwrap().realistic = realistic;
        let stand = |bus: &mut VehicleInstance, factor: f32| {
            for _ in 0..(3 * 60) {
                // (both sides, as an axle's air springs are set)
                bus.set_var("Axle_Springfactor_2_L", factor);
                bus.set_var("Axle_Springfactor_2_R", factor);
                frame(bus, 0.85, 0.0, 0.0, 0.0);
            }
            let height = bus.trailers[0].body.as_ref().unwrap().origin().z;
            let travel = bus.var("Axle_Suspension_2_L").unwrap();
            (height, travel)
        };
        let (soft_height, soft_travel) = stand(&mut bus, 1.0);
        let lift = f64::from(bus.trailers[0].ground_lift());
        assert!(
            (lift - soft_height).abs() < 0.005,
            "realistic {realistic}: the rear section's origin stands {soft_height} m over the flat road, its ground lift says {lift} m"
        );
        let (stiff_height, stiff_travel) = stand(&mut bus, 2.0);
        assert!(
            soft_travel < -0.01,
            "realistic {realistic}: the loaded rear axle shows no travel ({soft_travel} m)"
        );
        assert!(
            (stiff_travel / soft_travel - 0.5).abs() < 0.1,
            "realistic {realistic}: twice the spring rate, the travel went from {soft_travel} to {stiff_travel} m"
        );
        assert!(
            stiff_height - soft_height > 0.5 * f64::from(stiff_travel - soft_travel),
            "realistic {realistic}: the stiffer springs lifted the rear section from {soft_height} to {stiff_height} m"
        );
        let mut roll = 0.0f32;
        for _ in 0..(8 * 60) {
            bus.set_var("Axle_Springfactor_2_L", 1.0);
            frame(&mut bus, 0.85, 0.5, 6000.0, 0.0);
            let (left, right) = (
                bus.var("Axle_Suspension_2_L").unwrap(),
                bus.var("Axle_Suspension_2_R").unwrap(),
            );
            roll = roll.max((left - right).abs());
        }
        assert!(
            roll > 0.005,
            "realistic {realistic}: the rear axle's travel shows no roll in the bend ({roll} m)"
        );
    }
}

/// The rear section stands on its springs as the front does and as Omsi.exe stands every
/// section: each spring's point lies on the model's origin plane under its wheel, its
/// compression the height of the road (and its roughness) over that point. At rest, in both
/// models, the origin plane under each axle lies that compression under the road. (The
/// follower stood a rear section on its hub height less the tyre radius instead: the stock
/// GN92 trail 15 mm higher, the difference between its `achse_raddurchmesser` / 2 and its
/// wheel's drawn hub.)
#[test]
fn the_rear_section_stands_on_its_springs_as_the_front_does() {
    for realistic in [true, false] {
        let mut bus = VehicleInstance::new(
            Arc::new(front_section(true)),
            VehicleHost::new(Default::default()),
        );
        bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }));
        bus.attach_trailer(Arc::new(rear_section(true)));
        bus.enable_rigid_body();
        bus.rigid.as_mut().unwrap().realistic = realistic;
        for _ in 0..(5 * 60) {
            frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
        }
        let bodies = [
            ("front", bus.rigid.as_ref().unwrap()),
            ("rear", bus.trailers[0].body.as_ref().unwrap()),
        ];
        for (part, body) in bodies {
            for wheel in &body.wheels {
                let spring_point = body.origin()
                    + body
                        .orientation
                        .mul_vec3(Vec3::new(wheel.attach.x, wheel.attach.y, 0.0))
                        .as_dvec3();
                assert!(
                    wheel.compression > 0.01,
                    "realistic {realistic}: the {part} section's spring carries nothing"
                );
                assert!(
                    (spring_point.z + f64::from(wheel.compression - wheel.rough)).abs() < 0.002,
                    "realistic {realistic}: the {part} section's spring point stands at {} m, {} m compressed ({} m of it the road's roughness) under a road at 0",
                    spring_point.z,
                    wheel.compression,
                    wheel.rough
                );
            }
        }
    }
}

/// OMSI 2's model: each tyre of the rear section takes the grip of what it rolls on, as the
/// front's do, each section's wheels on their own surface: the rear axle on
/// grass grips as grass does while the front stands on asphalt, and on a wet or an icy road
/// both sections' tyres grip as that road does. The rear section's tyres rolled on the front's
/// body grip (a wet-able concrete's), whatever lay under them.
#[test]
fn the_rear_sections_tyres_take_the_grip_of_what_they_roll_on() {
    let mut bus = VehicleInstance::new(
        Arc::new(front_section(true)),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear_section(true)));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = false;
    // what each axle rolls on, as the scene tells the scripts: the front's on asphalt (0),
    // the rear section's on grass (4)
    let roll_on = |bus: &mut VehicleInstance, front: f32, rear: f32| {
        for side in ["L", "R"] {
            bus.set_var(&format!("Axle_SurfaceID_0_{side}"), front);
            bus.set_var(&format!("Axle_SurfaceID_1_{side}"), front);
            bus.set_var(&format!("Axle_SurfaceID_2_{side}"), rear);
        }
    };
    let grips = |bus: &mut VehicleInstance| -> (Vec<f32>, Vec<f32>) {
        let front = bus.rigid.as_ref().unwrap();
        let front_grips = front
            .wheels
            .iter()
            .map(|w| w.mu_scale * front.friction)
            .collect();
        let (rear, _) = bus.rear_section_body_mut().expect("a rear section body");
        let rear_grips = rear
            .wheels
            .iter()
            .map(|w| w.mu_scale * rear.friction)
            .collect();
        (front_grips, rear_grips)
    };
    // (the body's grip from the weather alone, as in the game: `frame` would set it)
    bus.host.street_cond = 0.0;
    bus.host.temperature = 15.0;
    roll_on(&mut bus, 0.0, 4.0);
    for _ in 0..30 {
        bus.update(1.0 / 60.0);
    }
    let (front, rear) = grips(&mut bus);
    assert!(
        front.iter().all(|mu| (mu - 0.78).abs() < 0.01),
        "on dry asphalt the front's tyres grip {front:?}"
    );
    assert!(
        rear.iter().all(|mu| (mu - 0.5).abs() < 0.01),
        "on grass the rear section's tyres grip {rear:?}"
    );
    // a wet and an icy road under both sections (the scene's water flags on every tyre)
    roll_on(&mut bus, 0.0, 0.0);
    for wheel in bus.rigid.as_mut().unwrap().wheels.iter_mut() {
        wheel.surface_flags = crate::vehicle::weather::SURFACE_MOISTURE;
    }
    for wheel in bus.rear_section_body_mut().unwrap().0.wheels.iter_mut() {
        wheel.surface_flags = crate::vehicle::weather::SURFACE_MOISTURE;
    }
    for (temperature, road, expected) in [(15.0, "wet", 0.73), (-8.0, "icy", 0.19)] {
        bus.host.street_cond = 1.0;
        bus.host.temperature = temperature;
        for _ in 0..30 {
            bus.update(1.0 / 60.0);
        }
        let (front, rear) = grips(&mut bus);
        assert!(
            front
                .iter()
                .chain(&rear)
                .all(|mu| (mu - expected).abs() < 0.01),
            "on a {road} road the front's tyres grip {front:?}, the rear section's {rear:?}"
        );
    }
}

/// The rear section's axle is the front-most of its own `.bus`, but the steering wheel turns
/// the front's alone: as a body of its own, none of its wheels counts as steered (their kerb
/// hits would kick the steering wheel).
#[test]
fn the_rear_section_bodys_axle_is_not_the_steer_axle() {
    let bus = articulated_bus(0.85);
    let body = bus.trailers[0]
        .body
        .as_ref()
        .expect("the rear section runs as a body");
    assert!(!body.wheels.is_empty());
    assert!(body.wheels.iter().all(|wheel| !wheel.steered));
    // (the front's own steer axle stays one)
    assert!(
        bus.rigid
            .as_ref()
            .unwrap()
            .wheels
            .iter()
            .any(|wheel| wheel.steered)
    );
}

/// A rear section runs the tyres the train gives it, not those of its own file read alone: its
/// front-most axle is not the steer axle, so it runs twins, a light section as a heavy one.
#[test]
fn a_rear_section_body_runs_the_trains_tyres() {
    for mass in [7.2f32, 3.45] {
        let mut rear = rear_section(false);
        rear.def.mass = mass;
        let bus = articulated_bus_with(rear, true);
        let body = bus.trailers[0]
            .body
            .as_ref()
            .expect("the rear section runs as a body");
        assert!(!body.wheels.is_empty());
        assert!(
            body.wheels.iter().all(|wheel| wheel.twin_tyres),
            "a rear section of {mass} t"
        );
        let front = bus.rigid.as_ref().unwrap();
        assert!(
            (front.wheels.iter()).all(|wheel| wheel.twin_tyres != wheel.steered),
            "the front's steer axle runs singles, its other axle twins"
        );
    }
}

/// [`articulated_bus`] with the rear section `rear` (driven by the front's rear axle), its
/// rear section a body of its own, in OMSI 2's model or the realistic one.
fn articulated_bus_with(rear: VehicleType, realistic: bool) -> VehicleInstance {
    let mut bus = VehicleInstance::new(
        Arc::new(front_section(false)),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear));
    bus.enable_rigid_body();
    if let Some(body) = bus.rigid.as_mut() {
        body.realistic = realistic;
    }
    for _ in 0..120 {
        frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
    }
    bus
}

/// A rear section on two axles 1.4 m apart, its turning line between them (a tandem's, as
/// on the double-axled rear sections of some player buses): an axle off that line points at
/// the centre of its bend.
fn two_axle_rear() -> VehicleType {
    let mut rear = rear_section(false);
    rear.def.axles = [1.1, -0.3]
        .map(|long| omsi_vehicle::Axle {
            long,
            ..rear.def.axles[0].clone()
        })
        .to_vec();
    rear.def.mass = 9.0;
    rear
}

/// A rear section body on two axles points them at the centre of the bend its turning line
/// runs on, from the front's steering and the joint's angle (as Omsi.exe points a coupled
/// part's, and as the follower did): the axle ahead of its turning line against the
/// bend's centre one way, the one behind the other, in both models, and its scripts read the
/// angles (`Axle_Steering_<n>`). They stood straight, `steer_axles(0.0)` every step.
#[test]
fn a_rear_section_bodys_axles_point_at_its_bend() {
    for realistic in [false, true] {
        let mut bus = articulated_bus_with(two_axle_rear(), realistic);
        for _ in 0..(6 * 60) {
            frame(&mut bus, 0.85, 0.5, 4000.0, 0.0);
        }
        let part = &bus.trailers[0];
        let body = part.body.as_ref().expect("the rear section runs as a body");
        let steer = |axle: usize| body.wheels[axle * 2].steer;
        let (ahead, behind) = (steer(0), steer(1));
        // (each axle 0.7 m off the turning line: atan(0.7 x the part's curvature))
        let expected = (0.7 * part.kappa).atan();
        assert!(
            part.kappa.abs() > 1e-3
                && (ahead - expected).abs() < 0.1 * expected.abs()
                && (behind + expected).abs() < 0.1 * expected.abs(),
            "realistic {realistic}: the rear axles steer {ahead} and {behind} rad, the curvature {} 1/m",
            part.kappa
        );
        let script = bus.var("Axle_Steering_2_L").unwrap();
        assert!(
            (script - ahead).abs() < 0.02,
            "realistic {realistic}: Axle_Steering_2_L {script}, the wheel {ahead}"
        );
    }
}

/// Each side of a rear section body's axle springs as the scripts' factor for that side says:
/// `Axle_Springfactor_<n>_R` for the right wheels (it took `_L` for both).
#[test]
fn a_rear_section_bodys_right_wheels_take_the_right_spring_factor() {
    let mut bus = articulated_bus(0.85);
    bus.set_var("Axle_Springfactor_2_L", 1.0);
    bus.set_var("Axle_Springfactor_2_R", 0.5);
    frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
    let body = bus.trailers[0].body.as_ref().unwrap();
    for wheel in &body.wheels {
        let expected = if wheel.attach.x >= 0.0 { 0.5 } else { 1.0 };
        assert_eq!(
            wheel.spring_factor, expected,
            "the wheel at {}",
            wheel.attach.x
        );
    }
}

/// A rear section body takes its model's wheels by the train's axle numbers, as the follower
/// does (`VehicleType::hub_heights(first_axle)`): its first axle is the train's third here.
#[test]
fn a_rear_section_body_stands_on_its_own_axles_hub_heights() {
    let mut rear = rear_section(true);
    // (the rear axle shows its own suspension mesh, by the train's number: 2)
    rear.suspension_axles = vec![2];
    let bus = articulated_bus_with(rear, true);
    let part = &bus.trailers[0];
    assert_eq!(part.first_axle, 2);
    let expected = crate::rigid::RigidBody::from_definition(
        &part.ty.def,
        &part.ty.hub_heights(part.first_axle),
    );
    let wrong = crate::rigid::RigidBody::from_definition(&part.ty.def, &part.ty.hub_heights(0));
    let body = part.body.as_ref().unwrap();
    let z = |b: &crate::rigid::RigidBody| b.wheels.iter().map(|w| w.attach.z).collect::<Vec<_>>();
    assert_eq!(z(body), z(&expected));
    assert_ne!(z(&expected), z(&wrong), "the fixture tells the two apart");
}

/// Read, a rear section body's brake forces (`Axle_Brakeforce_<n>_L/R` of its axles) go back
/// to 0, as the front's do: a script sets them each frame it brakes. Kept, a script that
/// brakes the rear axle only inside an `{if}` left it braked for good.
#[test]
fn a_rear_section_bodys_brake_force_is_read_once() {
    let speed = |bus: &VehicleInstance| {
        bus.rigid
            .as_ref()
            .map_or(0.0, |body| body.velocity.length())
    };
    let mut runs = Vec::new();
    for braked_once in [false, true] {
        let mut bus = articulated_bus(0.85);
        for _ in 0..(10 * 60) {
            if speed(&bus) > 5.0 {
                break;
            }
            frame(&mut bus, 0.85, 0.0, 9000.0, 0.0);
        }
        if braked_once {
            frame(&mut bus, 0.85, 0.0, 0.0, 20_000.0);
            for side in ["L", "R"] {
                assert_eq!(
                    bus.var(&format!("Axle_Brakeforce_2_{side}")),
                    Some(0.0),
                    "{side}"
                );
            }
        } else {
            frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
        }
        let after_one = speed(&bus);
        // a second without the script writing the brake force
        for _ in 0..60 {
            bus.set_var("M_Wheel", 0.0);
            bus.set_controls(crate::Controls::default());
            bus.update(1.0 / 60.0);
        }
        runs.push(after_one - speed(&bus));
    }
    // over the second after, the bus braked once slows as the one never braked does
    assert!(
        (runs[1] - runs[0]).abs() < 0.05,
        "the speed lost over the second after: {} m/s braked once, {} m/s never",
        runs[1],
        runs[0]
    );
}

/// The rear section's wheels turn on screen as they turn on the road (`Wheel_Rotation_<n>`),
/// each side its own: a pusher's driven wheel spinning on ice turns as fast as it spins, a
/// locked one stands while the bus slides on. (Both turned at the road's speed.)
#[test]
fn the_rear_sections_wheels_turn_on_screen_as_they_spin_and_lock() {
    let shown = |bus: &VehicleInstance| {
        ["Wheel_Rotation_2_L", "Wheel_Rotation_2_R"].map(|name| bus.var(name).unwrap())
    };
    let ice_frame = |bus: &mut VehicleInstance, drive_torque: f32, brakes: [f32; 2]| {
        bus.rigid.as_mut().unwrap().friction = 0.1;
        bus.set_var("M_Wheel", drive_torque);
        bus.set_var("Axle_Brakeforce_2_L", brakes[0]);
        bus.set_var("Axle_Brakeforce_2_R", brakes[1]);
        bus.update(1.0 / 60.0);
    };
    let radius = 0.94 / 2.0;
    for realistic in [true, false] {
        let mut bus = articulated_bus_with(rear_section(true), realistic);
        for _ in 0..60 {
            ice_frame(&mut bus, 0.0, [0.0; 2]);
        }
        let mut turned = 0.0;
        for _ in 0..120 {
            let before = shown(&bus);
            // (more than the tyres hold on any road: OMSI 2's model takes its grip from the
            // surface, not from `friction`)
            ice_frame(&mut bus, 80_000.0, [0.0; 2]);
            let after = shown(&bus);
            turned = after[1] - before[1];
        }
        let wheel_spin = bus.trailers[0].body.as_ref().unwrap().wheels[1].spin;
        let speed = bus.rigid.as_ref().unwrap().velocity.length();
        assert!(
            wheel_spin * radius > 1.3 * speed.max(1.0),
            "realistic {realistic}: the wheel does not spin: {wheel_spin} rad/s at {speed} m/s"
        );
        assert!(
            (turned * 60.0 / wheel_spin - 1.0).abs() < 0.05,
            "realistic {realistic}: shown turning {} rad/s, spinning at {wheel_spin}",
            turned * 60.0
        );
        // rolling onto the ice with the left wheel's brake locking it, the right one's off
        let mut bus = articulated_bus_with(rear_section(true), realistic);
        for _ in 0..(5 * 60) {
            frame(&mut bus, 0.85, 0.0, 6000.0, 0.0);
        }
        let brake_until_locked = 60;
        let (mut before, mut way) = (shown(&bus), 0.0);
        for frame_index in 0..(brake_until_locked + 30) {
            if frame_index == brake_until_locked {
                (before, way) = (shown(&bus), 0.0);
            }
            ice_frame(&mut bus, 0.0, [60_000.0, 0.0]);
            way += bus.rigid.as_ref().unwrap().velocity.length() / 60.0;
        }
        let after = shown(&bus);
        assert!(way > 0.3, "realistic {realistic}: slid {way} m only");
        assert!(
            (after[0] - before[0]).abs() < 0.01,
            "realistic {realistic}: the locked wheel turned {} rad on screen",
            after[0] - before[0]
        );
        assert!(
            ((after[1] - before[1]) * radius / way - 1.0).abs() < 0.1,
            "realistic {realistic}: the free wheel turned {} rad over {way} m",
            after[1] - before[1]
        );
    }
}

/// The rear section's own scripts (and its meshes, posed after them) see its wheels' speed and
/// its springs' travel of this frame, not of the one before.
#[test]
fn the_rear_sections_own_scripts_see_its_wheels_of_the_same_frame() {
    let mut rear = rear_section(true);
    rear.def.script_share = false;
    let names = format!("{ARTICULATED_VARIABLES}seen_speed\nseen_travel\n");
    rear.program = program_of(
        "same_frame",
        "{frame}\n(L.L.Wheel_RotationSpeed_2_L) (S.L.seen_speed)\n(L.L.Axle_Suspension_2_L) (S.L.seen_travel)\n{end}\n",
        &names,
    );
    let mut bus = articulated_bus_with(rear, true);
    for _ in 0..120 {
        frame(&mut bus, 0.85, 0.0, 6000.0, 0.0);
    }
    let run = bus.trailers[0].run.as_deref().unwrap();
    for (seen, name) in [
        ("seen_speed", "Wheel_RotationSpeed_2_L"),
        ("seen_travel", "Axle_Suspension_2_L"),
    ] {
        let now = bus.var(name).unwrap();
        assert!(now != 0.0, "{name} shows nothing");
        assert_eq!(run.own(seen), Some(now), "{name}");
    }
}
