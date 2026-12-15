//! The articulated bus's rear section as a body of its own: what it does that the follower it
//! was (`vehicle::trailer`, the swing) cannot. Omsi.exe runs the rear section as a vehicle of
//! its own, with its own pass over its own axles, and couples it to the front at the joint.

use super::*;

/// A program whose variables a test sets by hand: the drive torque at the wheels, the front
/// section's brake force, the rear section's axle (index 2) brake force and the rear wheels'
/// turning speed.
fn articulated_program(dir_tag: &str) -> Arc<omsi_script::Program> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "omsi_rear_section_{dir_tag}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("frame.osc");
    std::fs::write(&script, "{frame}\n{end}\n").unwrap();
    let vars = dir.join("vars.txt");
    std::fs::write(
        &vars,
        "M_Wheel\nBrakeforce\nAxle_Brakeforce_2_L\nAxle_Brakeforce_2_R\nWheel_RotationSpeed_2_L\nWheel_RotationSpeed_2_R\n",
    )
    .unwrap();
    let program = omsi_script::compile(&omsi_script::CompileInput {
        scripts: vec![script],
        varlists: vec![vars],
        ..Default::default()
    });
    assert!(program.errors.is_empty(), "{:?}", program.errors);
    Arc::new(program)
}

/// The front section: 11 t, two undriven axles 5.8 m apart (a pusher's front), its joint
/// 5.2 m behind the centre.
fn front_section(pusher: bool) -> VehicleType {
    let mut front = (*coupling_test_type(None)).clone();
    front.def.mass = 11.0;
    front.def.moment_of_inertia = [600.0, 90.0, 400.0];
    front.def.cog_height = 1.2;
    front.def.rot_pnt_long = -2.7;
    front.def.coupling_back = Some(omsi_vehicle::vehicle::Coupling {
        pos: [0.0, -5.2, 0.5],
    });
    front.def.axles = [3.2, -2.6]
        .map(|long| omsi_vehicle::Axle {
            long,
            max_width: 2.4,
            min_width: 1.76,
            wheel_diameter: 0.94,
            spring: 260.0,
            max_force: 100.0,
            damper: 20.0,
            driven: !pusher && long < 0.0,
            ..Default::default()
        })
        .to_vec();
    front.program = articulated_program("front");
    front
}

/// The rear section of a pusher: 7.2 t, its one axle driven, twin tyres, 4.6 m behind the joint
/// (the stock GN92 trail's figures), the joint's limits the GN92's.
fn rear_section(pusher: bool) -> VehicleType {
    let mut rear = (*coupling_test_type(None)).clone();
    rear.def.mass = 7.2;
    rear.def.moment_of_inertia = [150.0, 40.0, 150.0];
    rear.def.cog = Some([0.0, 0.8, 1.2]);
    rear.def.rot_pnt_long = 0.4;
    rear.def.coupling_front = Some(omsi_vehicle::vehicle::Coupling {
        pos: [0.0, 5.0, 0.5],
    });
    rear.def.coupling_front_character = Some([52.5, -20.0, 20.0, 1.0]);
    rear.def.axles = vec![omsi_vehicle::Axle {
        long: 0.4,
        max_width: 2.4,
        min_width: 1.2,
        wheel_diameter: 0.94,
        spring: 280.0,
        max_force: 116.0,
        damper: 20.0,
        driven: pusher,
        ..Default::default()
    }];
    rear
}

/// The articulated bus on its rigid body in the realistic model on a flat road of friction
/// `friction`, standing.
fn articulated_bus(friction: f32) -> VehicleInstance {
    articulated_bus_driven(friction, true)
}

/// [`articulated_bus`], driven at the rear section's axle (a pusher) or at the front section's
/// rear axle (a puller).
fn articulated_bus_driven(friction: f32, pusher: bool) -> VehicleInstance {
    let mut bus = VehicleInstance::new(
        Arc::new(front_section(pusher)),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear_section(pusher)));
    bus.enable_rigid_body();
    if let Some(body) = bus.rigid.as_mut() {
        body.realistic = true;
    }
    for _ in 0..120 {
        frame(&mut bus, friction, 0.0, 0.0, 0.0);
    }
    bus
}

/// One frame of 1/60 s: the road's friction, the steering and the drive torque at the rear
/// wheels, the rear axle's brake force per wheel.
fn frame(
    bus: &mut VehicleInstance,
    friction: f32,
    steering: f32,
    drive_torque: f32,
    rear_brake: f32,
) {
    if let Some(body) = bus.rigid.as_mut() {
        body.friction = friction;
    }
    bus.set_var("M_Wheel", drive_torque);
    bus.set_var("Axle_Brakeforce_2_L", rear_brake);
    bus.set_var("Axle_Brakeforce_2_R", rear_brake);
    bus.set_controls(crate::Controls {
        steering,
        ..Default::default()
    });
    bus.update(1.0 / 60.0);
}

/// How sharply the front section turns (degrees per metre) driving into a bend at half lock
/// with 6000 N m at the driven wheels, over seconds 4 to 8, pushed from the rear section or
/// pulled by the front section's own rear axle.
fn front_turning(pusher: bool) -> f64 {
    let mut bus = articulated_bus_driven(0.85, pusher);
    let (mut heading, mut way) = (0.0f64, 0.0f64);
    for i in 0..(8 * 60) {
        let before = (bus.heading, bus.position);
        frame(&mut bus, 0.85, 0.5, 6000.0, 0.0);
        if i >= 4 * 60 {
            heading += ((bus.heading - before.0 + 540.0) % 360.0) - 180.0;
            way += (bus.position - before.1).truncate().length();
        }
    }
    heading / way.max(1e-3)
}

/// A pusher's drive acts on the front at the joint along the rear section's own axis: in a
/// bend its side part shoves the front's tail out and turns the front sharper round than the
/// same drive pulling from the front's own axle does (the pusher's jack-knife tendency, which
/// the real joint's damping holds, and which Omsi.exe has: its rear section drives in its own
/// pass and the joint hands the push on). The follower handed a pusher's drive on along the
/// front's axis, so pushed and pulled turned alike.
#[test]
fn a_pushers_drive_turns_the_front_sharper_in_a_bend_than_a_pull() {
    let pulled = front_turning(false);
    let pushed = front_turning(true);
    // (the follower turned the two alike within 0.1 %: the push has to make ten times that)
    assert!(
        pushed.abs() > pulled.abs() * 1.01,
        "the front turned {pushed} degrees a metre pushed and {pulled} pulled"
    );
}

/// People in the rear section weigh on its own axle: it sinks on its springs with them. The
/// follower stood the rear section on its empty bus's loads, whatever it carried.
#[test]
fn riders_in_the_rear_section_sink_it_on_its_springs() {
    let height = |riders_kg: f32| {
        let mut bus = articulated_bus(0.85);
        bus.set_passenger_load(&[Vec::new(), vec![(riders_kg, Vec3::new(0.0, 0.8, 1.2))]]);
        for _ in 0..240 {
            frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
        }
        bus.trailers[0].position.z
    };
    let (empty, full) = (height(0.0), height(3000.0));
    assert!(
        empty - full > 0.01,
        "the rear section stood at {empty} m empty and at {full} m with 3 t aboard"
    );
}

/// Braked hard on ice, the rear section's wheels slip: they turn slower than they roll, so a
/// script's anti-lock control on that axle sees it (the stock GN92 runs one on axle 2). The
/// follower's wheels always turned at the rolling speed, under any brake.
#[test]
fn the_rear_sections_wheels_slip_when_braked_hard_on_ice() {
    let mut bus = articulated_bus(0.85);
    // pushed up to about 8 m/s on a dry road, straight on
    for _ in 0..(10 * 60) {
        if bus
            .rigid
            .as_ref()
            .map_or(0.0, |body| body.velocity.length())
            > 8.0
        {
            break;
        }
        frame(&mut bus, 0.85, 0.0, 9000.0, 0.0);
    }
    let mut slowest = f32::MAX;
    for _ in 0..60 {
        frame(&mut bus, 0.1, 0.0, 0.0, 40_000.0);
        let speed = bus
            .rigid
            .as_ref()
            .map_or(0.0, |body| body.velocity.length());
        if speed > 2.0 {
            // (the variable is in turns a minute)
            let rolling = speed / 0.47 * 60.0 / std::f32::consts::TAU;
            let turning = bus.var("Wheel_RotationSpeed_2_L").unwrap_or(0.0).abs();
            slowest = slowest.min(turning / rolling);
        }
    }
    assert!(
        slowest < 0.8,
        "the rear wheels turned at {slowest} of their rolling speed at least"
    );
}
