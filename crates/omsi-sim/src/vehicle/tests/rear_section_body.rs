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
        "M_Wheel\nBrakeforce\nAxle_Brakeforce_2_L\nAxle_Brakeforce_2_R\nWheel_RotationSpeed_2_L\nWheel_RotationSpeed_2_R\narticulation_0_damping\nn_Wheel\nAxle_Springfactor_2_L\nAxle_Springfactor_2_R\nAxle_Steering_2_L\nAxle_Steering_2_R\nAxle_Steering_3_L\nAxle_Steering_3_R\nAxle_Suspension_2_L\nAxle_Suspension_2_R\nAxle_SurfaceID_0_L\nAxle_SurfaceID_0_R\nAxle_SurfaceID_1_L\nAxle_SurfaceID_1_R\nAxle_SurfaceID_2_L\nAxle_SurfaceID_2_R\n",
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
    front.def.bounding_box = Some([2.5, 11.8, 2.9, 0.0, 0.5, 1.45]);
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
    rear.def.bounding_box = Some([2.5, 7.0, 2.9, 0.0, 1.6, 1.45]);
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
    for frame_index in 0..(8 * 60) {
        let before = (bus.heading, bus.position);
        frame(&mut bus, 0.85, 0.5, 6000.0, 0.0);
        if frame_index >= 4 * 60 {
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

/// What one run of the articulated bus of `articulation`'s steadiness test gives at `fps`
/// frames a second: the mean push across and the mean joint angle in a steady bend at full
/// lock (seconds 9 to 12), the largest push in a slalom from lock to lock (after second 2.5),
/// the largest push once the slalom is over (after second 10), and the frames on which the
/// coupling's force reached OMSI 2's cap.
struct Steadiness {
    bend_push: f32,
    bend_angle: f32,
    slalom_peak: f32,
    settled: f32,
    capped: usize,
}

fn steadiness(fps: f32, body: bool) -> Steadiness {
    let mut front = (*coupling_test_type(None)).clone();
    front.def.mass = 11.0;
    front.def.moment_of_inertia = [600.0, 90.0, 400.0];
    front.def.cog_height = 1.2;
    front.def.rot_pnt_long = -2.7;
    front.def.coupling_back = Some(omsi_vehicle::vehicle::Coupling {
        pos: [0.0, -5.2, 0.5],
    });
    front.def.axles = [(3.2, false), (-2.6, true)]
        .map(|(long, driven)| omsi_vehicle::Axle {
            long,
            max_width: 2.4,
            min_width: 1.76,
            wheel_diameter: 0.94,
            spring: 260.0,
            max_force: 100.0,
            damper: 20.0,
            driven,
            ..Default::default()
        })
        .to_vec();
    let mut rear = (*coupling_test_type(None)).clone();
    rear.def.mass = 7.2;
    rear.def.moment_of_inertia = [300.0, 60.0, 280.0];
    rear.def.cog = Some([0.0, 0.8, 1.2]);
    rear.def.coupling_front = Some(omsi_vehicle::vehicle::Coupling {
        pos: [0.0, 5.0, 0.3],
    });
    // (a bus joint, as the stock GN92 trail declares it: without the keyword the coupling is
    // a lorry's, type 0, free about every axis)
    rear.def.coupling_front_character = Some([52.5, -20.0, 20.0, 1.0]);
    rear.def.axles = vec![omsi_vehicle::Axle {
        long: 0.4,
        ..Default::default()
    }];
    let (front, rear) = (Arc::new(front), Arc::new(rear));
    let run = |steer: &dyn Fn(f32) -> f32, each: &mut dyn FnMut(f32, &VehicleInstance)| {
        let mut bus = VehicleInstance::new(front.clone(), VehicleHost::new(Default::default()));
        bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }));
        bus.rear_section_body = body;
        bus.attach_trailer(rear.clone());
        bus.enable_rigid_body();
        let dt = 1.0 / fps;
        for frame_index in 0..(12.0 * fps) as usize {
            let time = frame_index as f32 * dt;
            if let Some(front) = bus.rigid.as_mut() {
                front.friction = 0.85;
                // rolling at 8 m/s, straight on: set on the front alone every frame, which
                // yanks a rear section with a body of its own after it, so nothing is
                // measured before 2.5 s
                if time < 2.0 {
                    front.velocity = front.velocity.normalize_or(Vec3::Y) * 8.0;
                }
            }
            bus.set_controls(crate::Controls {
                steering: steer(time),
                ..Default::default()
            });
            bus.update(dt);
            each(time, &bus);
        }
    };
    let (mut pushes, mut angles) = (Vec::new(), Vec::new());
    let mut capped = 0;
    run(
        &|time| if time > 3.0 { 1.0 } else { 0.0 },
        &mut |time, bus| {
            let part = &bus.trailers[0];
            if part.joint_side.x.abs().max(part.joint_side.y.abs()) >= 99_900.0 {
                capped += 1;
            }
            if time > 9.0 {
                pushes.push(part.joint_side.length());
                angles.push((((bus.heading - part.heading + 540.0) % 360.0) - 180.0) as f32);
            }
        },
    );
    let (mut slalom_peak, mut settled) = (0.0f32, 0.0f32);
    let slalom = |time: f32| -> f32 {
        if (2.0..8.0).contains(&time) {
            if ((time - 2.0) / 1.5) as i32 % 2 == 0 {
                1.0
            } else {
                -1.0
            }
        } else {
            0.0
        }
    };
    run(&slalom, &mut |time, bus| {
        let push = bus.trailers[0].joint_side;
        if push.x.abs().max(push.y.abs()) >= 99_900.0 {
            capped += 1;
        }
        if time > 2.5 {
            slalom_peak = slalom_peak.max(push.length());
        }
        if time > 10.0 {
            settled = settled.max(push.length());
        }
    });
    let mean = |values: &[f32]| values.iter().sum::<f32>() / values.len().max(1) as f32;
    Steadiness {
        bend_push: mean(&pushes),
        bend_angle: mean(&angles),
        slalom_peak,
        settled,
        capped,
    }
}

/// The rear section as a body of its own runs steady at any frame rate, held to what the
/// follower (`articulation::an_articulated_bus_on_its_body_runs_steady_at_any_frame_rate`)
/// gives at the same rates. The coupling acts once a step, as in OMSI 2; the game steps its
/// physics 60 times a second, and 30 and 120 are there to show it does not depend on that.
/// - In a steady bend the push and the joint angle agree across 30, 60 and 120 frames a
///   second: the push within 1 %, the angle within 0.2° (the follower's own spread).
/// - Once the slalom is over the push settles at least as far as the follower's.
/// - The coupling's force never reaches OMSI 2's cap of 1e5 N, so the cap does not carry it.
/// - The slalom's largest push is no larger at 30 frames a second than at 120 (as the
///   follower's: the same impulse a step reads as a larger force over a shorter step).
#[test]
fn the_rear_section_body_runs_steady_at_any_frame_rate() {
    let rates = [30.0f32, 60.0, 120.0];
    let body: Vec<Steadiness> = rates.iter().map(|&fps| steadiness(fps, true)).collect();
    let follower: Vec<Steadiness> = rates.iter().map(|&fps| steadiness(fps, false)).collect();
    let spread = |measure: &dyn Fn(&Steadiness) -> f32| {
        let values: Vec<f32> = body.iter().map(measure).collect();
        values.iter().cloned().fold(f32::MIN, f32::max)
            - values.iter().cloned().fold(f32::MAX, f32::min)
    };
    let push = body[1].bend_push;
    assert!(
        spread(&|run| run.bend_push) <= 0.01 * push,
        "the steady push spreads by {} N of {push}",
        spread(&|run| run.bend_push)
    );
    assert!(
        spread(&|run| run.bend_angle) <= 0.2,
        "the joint angle spreads by {}°",
        spread(&|run| run.bend_angle)
    );
    for ((fps, body), follower) in rates.iter().zip(&body).zip(&follower) {
        assert!(
            body.settled <= follower.settled,
            "{fps} fps: still pushing {} N after the slalom, the follower {} N",
            body.settled,
            follower.settled
        );
        assert_eq!(
            body.capped, 0,
            "{fps} fps: the coupling's force hit its cap"
        );
    }
    assert!(
        body[0].slalom_peak <= body[2].slalom_peak,
        "the slalom's largest push: {} N at 30 frames a second, {} N at 120",
        body[0].slalom_peak,
        body[2].slalom_peak
    );
}

/// The front section stands as it did on the follower, the joint's share of the rear
/// section's weight counted once: as the joint's force on the front body, no longer as the
/// follower's load at the coupling as well. Its height and pitch standing within 2 mm and
/// 0.05°; and on a level road the rear section, now on springs of its own, stands at the
/// front's height (its model origin within 1 cm of the front's), where the follower stood it
/// on its axle's height alone.
#[test]
fn the_front_section_stands_as_before_and_the_rear_level_with_it() {
    let standing = |body: bool| {
        let mut bus = VehicleInstance::new(
            Arc::new(front_section(true)),
            VehicleHost::new(Default::default()),
        );
        bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }));
        bus.rear_section_body = body;
        bus.attach_trailer(Arc::new(rear_section(true)));
        bus.enable_rigid_body();
        for _ in 0..600 {
            frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
        }
        let front = bus.rigid.as_ref().unwrap();
        let (_, pitch, _) = front.heading_pitch_bank();
        (front.origin().z, pitch, bus.trailers[0].position.z)
    };
    let (follower_height, follower_pitch, _) = standing(false);
    let (height, pitch, rear_height) = standing(true);
    assert!(
        (height - follower_height).abs() < 0.002 && (pitch - follower_pitch).abs() < 0.05,
        "the front stands at {height} m, pitched {pitch}°; on the follower {follower_height} m, {follower_pitch}°"
    );
    assert!(
        (rear_height - height).abs() < 0.01,
        "the rear section's origin at {rear_height} m, the front's at {height} m"
    );
}

/// How far (m) a point lies inside a box of half width `half_x` and half length `half_y`
/// whose centre sits `centre_ahead` m ahead of `origin` on `heading` (degrees, clockwise from
/// north); 0 outside.
fn depth_inside(
    point: DVec3,
    origin: DVec3,
    heading: f64,
    half_x: f64,
    half_y: f64,
    centre_ahead: f64,
) -> f64 {
    let heading = heading.to_radians();
    let offset = point - origin;
    let along = offset.x * heading.sin() + offset.y * heading.cos() - centre_ahead;
    let across = offset.x * heading.cos() - offset.y * heading.sin();
    (half_x - across.abs()).min(half_y - along.abs()).max(0.0)
}

/// The front section turning as tightly as an articulated bus does, on an 11 m radius at full
/// lock (the 18 m bus's turning circle is about 23 m across its outer front corner).
fn tight_front() -> VehicleType {
    let mut front = front_section(true);
    front.def.inv_min_turn_radius = 1.0 / 11.0;
    front
}

/// Where the follower's inner rear wheel runs 10 s into a full-lock bend: a post there stands
/// where only the rear section passes.
fn post_where_the_follower_cuts_in(rear: VehicleType) -> DVec3 {
    let mut bus = VehicleInstance::new(
        Arc::new(tight_front()),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.rear_section_body = false;
    bus.attach_trailer(Arc::new(rear));
    bus.enable_rigid_body();
    for frame_index in 0..(10 * 60) {
        let steering = if frame_index > 60 { 1.0 } else { 0.0 };
        frame(
            &mut bus,
            0.85,
            steering,
            if frame_index > 60 { 3000.0 } else { 0.0 },
            0.0,
        );
    }
    let part = &bus.trailers[0];
    let heading = part.heading.to_radians();
    part.position
        + DVec3::new(heading.cos(), -heading.sin(), 0.0) * 1.0
        + DVec3::new(heading.sin(), heading.cos(), 0.0) * 0.4
}

/// The rear section, a body of its own, runs into what stands in its way: a post inside a
/// tight bend that the front section clears and the rear section's inner side cuts across
/// stops it. The follower ran through it (openOMSI #3160), while OMSI 2's rear section is a
/// vehicle with a collision box of its own.
#[test]
fn the_rear_section_runs_into_a_post_it_cuts_across_in_a_bend() {
    let drive = |body: bool, post: Option<DVec3>, placed: bool| -> (f64, f64) {
        let mut bus = VehicleInstance::new(
            Arc::new(tight_front()),
            VehicleHost::new(Default::default()),
        );
        bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }));
        bus.rear_section_body = body;
        bus.attach_trailer(Arc::new(rear_section(true)));
        bus.enable_rigid_body();
        let front_bb = bus.ty.def.bounding_box;
        let (mut rear_depth, mut front_depth) = (0.0f64, 0.0f64);
        for frame_index in 0..(14 * 60) {
            if let Some(at) = post.filter(|_| placed) {
                bus.dynamic_boxes = vec![crate::collision::Obb {
                    center: at.truncate(),
                    half: glam::DVec2::splat(0.1),
                    heading: 0.0,
                    z0: 0.0,
                    z1: 3.0,
                    velocity: glam::DVec2::ZERO,
                    mass: 0.0,
                    pole: None,
                    id: -1,
                }];
            }
            let steering = if frame_index > 60 { 1.0 } else { 0.0 };
            frame(
                &mut bus,
                0.85,
                steering,
                if frame_index > 60 { 3000.0 } else { 0.0 },
                0.0,
            );
            if let Some(at) = post {
                let part = &bus.trailers[0];
                rear_depth = rear_depth.max(depth_inside(
                    at,
                    part.position,
                    part.heading,
                    1.25,
                    3.5,
                    1.6,
                ));
                if let Some(bb) = front_bb {
                    let origin = bus.rigid.as_ref().unwrap().origin();
                    front_depth = front_depth.max(depth_inside(
                        at,
                        origin,
                        bus.heading,
                        bb[0] as f64 / 2.0,
                        bb[1] as f64 / 2.0,
                        bb[4] as f64,
                    ));
                }
            }
        }
        (rear_depth, front_depth)
    };
    let post = post_where_the_follower_cuts_in(rear_section(true));
    let (follower_rear, follower_front) = drive(false, Some(post), true);
    assert!(
        follower_front < 1e-6 && follower_rear > 0.2,
        "the post must lie where only the rear section passes: the follower's rear {follower_rear} m into it, its front {follower_front} m"
    );
    let (unhindered, _) = drive(true, Some(post), false);
    let (rear, _) = drive(true, Some(post), true);
    assert!(
        unhindered > 0.15,
        "the rear section must take the same line: without the post it cuts {unhindered} m across it"
    );
    assert!(rear < 0.05, "the rear section ran {rear} m into the post");
}

/// How fast the sections' turning against each other dies away (1/s) under a joint damping
/// of `damping` (N·m·s/rad) set by the script, on ground that holds no tyre sideways: the
/// rear section set turning at 0.2 rad/s against the standing front, measured from the
/// 6th frame on (OMSI 2's coupling hands the front its share a frame late) over 0.4 s.
fn joint_turning_decay(realistic: bool, damping: f32) -> f64 {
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
    for _ in 0..120 {
        frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
    }
    bus.trailers[0].body.as_mut().unwrap().omega.z += 0.2;
    let against = |bus: &VehicleInstance| {
        f64::from(
            bus.trailers[0].body.as_ref().unwrap().omega.z - bus.rigid.as_ref().unwrap().omega.z,
        )
    };
    let mut from = 0.0;
    for frame_index in 0..=30 {
        bus.set_var("articulation_0_damping", damping);
        frame(&mut bus, 0.0, 0.0, 0.0, 0.0);
        if frame_index == 6 {
            from = against(&bus);
        }
    }
    (from / against(&bus)).ln() / (24.0 / 60.0)
}

/// The joint's damping a script sets (`articulation_0_damping`) slows the sections' turning
/// against each other as a damper between two bodies pinned together does, in both models:
/// its rate dies away at the damping × how easily a moment between them turns them against
/// each other, the joint holding (1/I₁ + 1/I₂ − (a₁/I₁ − a₂/I₂)² / (1/m₁ + a₁²/I₁ + 1/m₂ +
/// a₂²/I₂), a the joint's distance from each centre of gravity). At 0, OMSI 2's joint, the
/// turning goes on. The damper acts per substep, which damps a little more than the
/// continuous law, the more the stronger it is.
#[test]
fn the_joint_damping_a_script_sets_slows_the_sections_turning_as_a_damper_does() {
    let (m1, i1, a1) = (11.0e3, 90.0e3, 5.2f64);
    let (m2, i2, a2) = (7.2e3, 40.0e3, 5.0f64 - 0.8);
    let give = 1.0 / i1 + 1.0 / i2
        - (a1 / i1 - a2 / i2).powi(2) / (1.0 / m1 + a1 * a1 / i1 + 1.0 / m2 + a2 * a2 / i2);
    for realistic in [true, false] {
        let undamped = joint_turning_decay(realistic, 0.0);
        assert!(
            undamped.abs() < 0.05,
            "realistic {realistic}: without damping the turning died away at {undamped}/s"
        );
        for (damping, within) in [(5.0e4, 0.03), (2.0e5, 0.06)] {
            let expected = damping * give;
            let decay = joint_turning_decay(realistic, damping as f32);
            assert!(
                (decay / expected - 1.0).abs() < within,
                "realistic {realistic}, damping {damping}: the turning died away at {decay}/s, a damper between the pinned bodies at {expected}/s"
            );
        }
    }
}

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
/// models, the origin plane under each axle lies that compression under the road. (The follower stood a rear
/// section on its hub height less the tyre radius instead: the stock GN92 trail 15 mm higher,
/// the difference between its `achse_raddurchmesser` / 2 and its wheel's drawn hub.)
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

/// What the rear section costs a frame of 1/60 s, in both models: the front section alone,
/// with the follower and with the body of its own, driving a slalom on a flat road:
/// `cargo test -p omsi-sim --release rear_section_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn rear_section_cost() {
    for realistic in [false, true] {
        for (name, rear, body) in [
            ("front alone      ", false, false),
            ("with the follower", true, false),
            ("with the body    ", true, true),
        ] {
            let mut bus = VehicleInstance::new(
                Arc::new(front_section(true)),
                VehicleHost::new(Default::default()),
            );
            bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
                below: Some(0.0),
                above: None,
            }));
            bus.rear_section_body = body;
            if rear {
                bus.attach_trailer(Arc::new(rear_section(true)));
            }
            bus.enable_rigid_body();
            bus.rigid.as_mut().unwrap().realistic = realistic;
            for _ in 0..(3 * 60) {
                frame(&mut bus, 0.85, 0.0, 4000.0, 0.0);
            }
            let frames = 6000;
            let started = std::time::Instant::now();
            for frame_index in 0..frames {
                frame(
                    &mut bus,
                    0.85,
                    (frame_index as f32 * 0.02).sin() * 0.3,
                    2000.0,
                    0.0,
                );
            }
            let micros_per_frame = started.elapsed().as_secs_f64() * 1e6 / f64::from(frames);
            eprintln!(
                "{} {name}: {micros_per_frame:.1} µs per frame of 1/60 s",
                if realistic { "realistic" } else { "OMSI 2   " }
            );
        }
    }
}

/// OMSI 2's model: where the angle across meets the joint's stop, both sections slide for the
/// frame, as Omsi.exe drops the contact state of both: they turn on their moments rather than
/// following their wheels. Short of the stop the front holds to its wheels.
#[test]
fn at_the_joints_stop_both_sections_slide() {
    let alpha_max = 8.0f64;
    let mut rear = rear_section(true);
    rear.def.coupling_front_character = Some([alpha_max as f32, -20.0, 20.0, 1.0]);
    let mut bus = VehicleInstance::new(
        Arc::new(tight_front()),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = false;
    let (mut at_stop, mut short_of_it_holding) = (0, 0);
    for frame_index in 0..(12 * 60) {
        let steering = if frame_index > 60 { 1.0 } else { 0.0 };
        frame(
            &mut bus,
            0.85,
            steering,
            if frame_index > 60 { 3000.0 } else { 0.0 },
            0.0,
        );
        let part = &bus.trailers[0];
        let Some(rear_body) = part.body.as_ref() else {
            continue;
        };
        let across = (((bus.heading - part.heading + 540.0) % 360.0) - 180.0).abs();
        let (front_holds, rear_holds) = (bus.rigid.as_ref().unwrap().holding, rear_body.holding);
        if across >= alpha_max - 0.01 {
            at_stop += 1;
            assert!(
                !front_holds && !rear_holds,
                "at the stop ({across:.2}°) the front holds {front_holds}, the rear {rear_holds}"
            );
        } else if across < alpha_max - 1.0 && front_holds {
            short_of_it_holding += 1;
        }
    }
    assert!(
        at_stop > 30,
        "the bend reached the joint's stop in {at_stop} frames only"
    );
    assert!(
        short_of_it_holding > 30,
        "short of the stop the front held to its wheels in {short_of_it_holding} frames only"
    );
}

/// OMSI 2's model: the rear section's roll is the front's, so what would roll it rolls the
/// front, as Omsi.exe hands the rear section's roll moment to the front as the coupling's
/// torsion. A rear section heavier on its right side leans the standing front to the right:
/// the front's right springs carry more than its left. (Dropped, the front stood upright
/// whatever the rear section carried.)
#[test]
fn a_rear_section_heavier_on_one_side_leans_the_front_to_that_side() {
    let lean = |centre_of_gravity_right: f32| -> f32 {
        let mut rear = rear_section(true);
        rear.def.cog = Some([centre_of_gravity_right, 0.8, 1.2]);
        let mut bus = VehicleInstance::new(
            Arc::new(front_section(true)),
            VehicleHost::new(Default::default()),
        );
        bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }));
        bus.attach_trailer(Arc::new(rear));
        bus.enable_rigid_body();
        bus.rigid.as_mut().unwrap().realistic = false;
        for _ in 0..(6 * 60) {
            frame(&mut bus, 0.85, 0.0, 0.0, 0.0);
        }
        // the front's right springs' compression less its left springs'
        let front = bus.rigid.as_ref().unwrap();
        front
            .wheels
            .iter()
            .map(|wheel| wheel.compression * wheel.attach.x.signum())
            .sum::<f32>()
    };
    let balanced = lean(0.0);
    let heavy_right = lean(0.4);
    assert!(
        balanced.abs() < 0.002,
        "a balanced rear section leans the front by {balanced} m"
    );
    assert!(
        heavy_right - balanced > 0.01,
        "a rear section heavier on its right leans the front's right side down by {} m only",
        heavy_right - balanced
    );
}

/// OMSI 2's model: a braked articulated bus that stands and is rocked about its length settles
/// again, also with a rear section light to roll (`[momentofintertia]`'s third value,
/// 10 t·m²). The rear section's roll is the front's and the moment that would roll it goes to
/// the front; the coupling never sets its roll rate. One the coupling's impulse set (the
/// larger, the lighter it is to roll) was read by its dampers, and their moment pushed the
/// front on in its own sense: the bus rocked up until a wheel lifted.
#[test]
fn a_standing_articulated_bus_rocked_about_its_length_settles_again() {
    let mut rear = rear_section(true);
    rear.def.moment_of_inertia[2] = 10.0;
    let mut bus = VehicleInstance::new(
        Arc::new(front_section(true)),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = false;
    let braked = |bus: &mut VehicleInstance| {
        bus.set_var("Brakeforce", 20000.0);
        frame(bus, 0.85, 0.0, 0.0, 20000.0);
    };
    for _ in 0..(3 * 60) {
        braked(&mut bus);
    }
    bus.rigid.as_mut().unwrap().omega.y = 0.3;
    let mut late_bank = 0.0f32;
    for frame_index in 0..(20 * 60) {
        braked(&mut bus);
        if frame_index >= 15 * 60 {
            let (_, _, bank) = bus.rigid.as_ref().unwrap().heading_pitch_bank();
            late_bank = late_bank.max(bank.abs());
        }
    }
    assert!(
        late_bank < 0.1,
        "15–20 s after the push the front still banks up to {late_bank}°"
    );
}

/// How far apart (m) the front's joint point and the rear section's are now (0 before the
/// rear section is a body).
fn joint_gap(bus: &VehicleInstance) -> f64 {
    let front = bus.rigid.as_ref().unwrap();
    let part = &bus.trailers[0];
    let Some(rear) = part.body.as_ref() else {
        return 0.0;
    };
    let at = |body: &crate::rigid::RigidBody, point: glam::Vec3| {
        body.position + body.orientation.mul_vec3(point - body.cog).as_dvec3()
    };
    (at(front, part.coupling_back) - at(rear, part.coupling_front)).length()
}

/// Pressed against a post it cuts across in a bend, the rear section stays on the joint as it
/// is drawn, every frame, in both models: pushed out of the post it turns about the joint, and
/// OMSI 2's model sets it at the coupling after both sections met what stands in their way, as
/// Omsi.exe sets its coupled part there after its contacts. Set there before them, the push
/// left it up to 0.53 m off the joint (the realistic model's ball joint up to 0.06 m).
#[test]
fn the_rear_section_stays_on_the_joint_against_a_post() {
    for run in pressed_against_a_post(rear_section(true)) {
        assert!(
            run.widest_gap <= 0.001,
            "realistic {}: the rear section stood up to {} m off the joint",
            run.realistic,
            run.widest_gap
        );
    }
}

/// At the stop of its angle across (8° here, the bend asks for some 12°) and pressed against a post there, the rear
/// section stays on the joint and within the stop, in both models: the push turns it about
/// the joint no further than the stop lets it.
#[test]
fn the_rear_section_stays_on_the_joint_and_within_its_stop_against_a_post() {
    let mut rear = rear_section(true);
    rear.def.coupling_front_character = Some([8.0, -20.0, 20.0, 1.0]);
    for run in pressed_against_a_post(rear) {
        assert!(
            run.widest_gap <= 0.001,
            "realistic {}: the rear section stood up to {} m off the joint",
            run.realistic,
            run.widest_gap
        );
        assert!(
            run.steepest_angle > 7.5 && run.steepest_angle < 8.5,
            "realistic {}: the angle across reached {}°, its stop is 8°",
            run.realistic,
            run.steepest_angle
        );
    }
}

/// One run of [`pressed_against_a_post`]: the model, the widest gap at the joint (m) and the
/// largest angle across (degrees) of any frame.
struct AgainstAPost {
    realistic: bool,
    widest_gap: f64,
    steepest_angle: f64,
}

/// The bus in a full-lock bend past a post where the follower `rear` cuts in, 14 s, in OMSI 2's
/// model and in the realistic one.
fn pressed_against_a_post(rear: VehicleType) -> [AgainstAPost; 2] {
    let post = post_where_the_follower_cuts_in(rear.clone());
    let run = |realistic: bool| {
        let mut bus = VehicleInstance::new(
            Arc::new(tight_front()),
            VehicleHost::new(Default::default()),
        );
        bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }));
        bus.attach_trailer(Arc::new(rear.clone()));
        bus.enable_rigid_body();
        bus.rigid.as_mut().unwrap().realistic = realistic;
        let (mut widest, mut steepest) = (0.0f64, 0.0f64);
        for frame_index in 0..(14 * 60) {
            bus.dynamic_boxes = vec![crate::collision::Obb {
                center: post.truncate(),
                half: glam::DVec2::splat(0.1),
                heading: 0.0,
                z0: 0.0,
                z1: 3.0,
                velocity: glam::DVec2::ZERO,
                mass: 0.0,
                pole: None,
                id: -1,
            }];
            let steering = if frame_index > 60 { 1.0 } else { 0.0 };
            frame(
                &mut bus,
                0.85,
                steering,
                if frame_index > 60 { 3000.0 } else { 0.0 },
                0.0,
            );
            widest = widest.max(joint_gap(&bus));
            let across = (bus.trailers[0].heading - bus.heading + 540.0).rem_euclid(360.0) - 180.0;
            steepest = steepest.max(across.abs());
        }
        (widest, steepest)
    };
    [false, true].map(|realistic| {
        let (widest_gap, steepest_angle) = run(realistic);
        AgainstAPost {
            realistic,
            widest_gap,
            steepest_angle,
        }
    })
}

/// OMSI 2's model: a pusher whose brakes release slowly against its drive, standing on a 3 %
/// cross slope, drives off as the follower did, once the train's brakes no longer bear the
/// push, and its rear section does not turn while it stands. The front took the rear
/// section's push only after its own step, so its stand held it until its brakes were all but
/// gone; and the rear section, standing on its own test, pushed against a front held still
/// and turned about the joint.
#[test]
fn a_pusher_whose_brakes_release_against_its_drive_drives_off_without_turning() {
    let run = |body: bool| -> (Option<usize>, f64) {
        let mut bus = VehicleInstance::new(
            Arc::new(front_section(true)),
            VehicleHost::new(Default::default()),
        );
        // across the bus (x) the road falls 3 %
        bus.contact = Some(Arc::new(|x, _y, _top| crate::rigid::GroundProbe {
            below: Some(-0.03 * x),
            above: None,
        }));
        bus.rear_section_body = body;
        bus.attach_trailer(Arc::new(rear_section(true)));
        bus.enable_rigid_body();
        bus.rigid.as_mut().unwrap().realistic = false;
        let held = |bus: &mut VehicleInstance, brake: f32, drive: f32| {
            bus.set_var("Brakeforce", brake);
            frame(bus, 0.85, 0.0, drive, brake);
        };
        for _ in 0..(3 * 60) {
            held(&mut bus, 20_000.0, 0.0);
        }
        let start = bus.trailers[0].heading - bus.heading;
        let (mut moved, mut turned) = (None, 0.0f64);
        // the brakes release over 4 s against 6000 N·m at the rear section's axle
        for frame_index in 0..(6 * 60) {
            let brake = (20_000.0 * (1.0 - frame_index as f32 / 240.0)).max(0.0);
            held(&mut bus, brake, 6000.0);
            let speed = bus.rigid.as_ref().unwrap().velocity.length();
            if moved.is_none() && speed > 0.1 {
                moved = Some(frame_index);
            }
            if moved.is_none() {
                let across = (bus.trailers[0].heading - bus.heading - start + 540.0)
                    .rem_euclid(360.0)
                    - 180.0;
                turned = turned.max(across.abs());
            }
        }
        (moved, turned)
    };
    let (follower_off, follower_turned) = run(false);
    let (off, turned) = run(true);
    let follower_off = follower_off.expect("the follower must drive off");
    let off = off.expect("the rear section body must drive off");
    assert!(
        off <= follower_off + 6,
        "the rear section body drove off in frame {off}, the follower in frame {follower_off}"
    );
    // (on the slope the joint settles a little as the brakes release, the follower too)
    assert!(
        turned <= follower_turned + 0.02,
        "the rear section turned {turned}° about the joint while the bus stood, the follower {follower_turned}°"
    );
}

/// A pusher in OMSI 2's model whose spring brakes release as a stock bus's do (time constant
/// 0.9 s from 25 kN) while its drive at the rear section's axle builds up from 0.5 s to
/// 16 000 N·m over 0.6 s, on a road of `friction`: the frame it breaks away in, and how far its
/// rear section turned about the joint while it stood (°). It must drive on once it rolls: the
/// train may not stand again.
fn pusher_breaking_away(body: bool, friction: f32) -> (usize, f64) {
    let mut bus = VehicleInstance::new(
        Arc::new(front_section(true)),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.rear_section_body = body;
    bus.attach_trailer(Arc::new(rear_section(true)));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = false;
    let step = |bus: &mut VehicleInstance, t: f32| {
        let brake = 25_000.0 * (-t / 0.9).exp();
        let drive = 16_000.0 * ((t - 0.5) / 0.6).clamp(0.0, 1.0);
        bus.set_var("Brakeforce", brake);
        frame(bus, friction, 0.0, drive, brake);
    };
    for _ in 0..(3 * 60) {
        step(&mut bus, 0.0);
    }
    let start = bus.trailers[0].heading - bus.heading;
    let mut turned = 0.0f64;
    for frame_index in 0..(6 * 60) {
        step(&mut bus, frame_index as f32 / 60.0);
        if bus.rigid.as_ref().unwrap().velocity.length() > 0.05 {
            for after in 1..=120 {
                step(&mut bus, (frame_index + after) as f32 / 60.0);
                let speed = bus.rigid.as_ref().unwrap().velocity.length();
                assert!(
                    speed > 0.05,
                    "the bus (body: {body}, friction {friction}) stood again {after} frames after it broke away"
                );
            }
            return (frame_index, turned);
        }
        let across =
            (bus.trailers[0].heading - bus.heading - start + 540.0).rem_euclid(360.0) - 180.0;
        turned = turned.max(across.abs());
    }
    panic!("the bus did not break away (body: {body}, friction {friction})");
}

/// OMSI 2's model: a pusher whose spring brakes release as a stock bus's do, while its drive
/// builds up, breaks away when the follower does, which stands and starts as one body, and its
/// rear section does not turn while it stands. The front tested its stand on its own in the
/// first substep of each frame, and in any after the rear section had not stood with it,
/// against the coupling's force of the frame before; and the train's push counted that force,
/// the train's own, on top of the rear section's: the front held a pusher until its own brakes
/// gave, here 4 frames after the follower broke away (a stock pusher in the game 0.55 s, and at
/// walking pace 0.25 s late).
#[test]
fn a_pusher_breaks_away_when_its_releasing_brakes_no_longer_bear_its_rising_drive() {
    let (follower, follower_turned) = pusher_breaking_away(false, 0.85);
    let (body, turned) = pusher_breaking_away(true, 0.85);
    assert!(
        body.abs_diff(follower) <= 2,
        "the rear section body broke away in frame {body}, the follower in frame {follower}"
    );
    assert!(
        turned <= follower_turned + 0.02,
        "the rear section turned {turned}° about the joint while the bus stood, the follower {follower_turned}°"
    );
}

/// OMSI 2's model: a pusher creeping off against brakes that still hold drives on: its train
/// does not stand again while its rear section rolls. Once the rear section's wheels rolled
/// faster than the stand's threshold, ahead of the front's, its push had its brakes already in
/// it, the front's stand test counted those brakes once more and held the rolling train still
/// (a stock pusher in the game was stopped again at 0.37 km/h, and on snow its last speed was
/// snapped away at 8 m/s²).
#[test]
fn a_pusher_creeping_off_is_not_stood_still_again() {
    let mut bus = VehicleInstance::new(
        Arc::new(front_section(true)),
        VehicleHost::new(Default::default()),
    );
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.rear_section_body = true;
    bus.attach_trailer(Arc::new(rear_section(true)));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = false;
    let step = |bus: &mut VehicleInstance, drive: f32| {
        bus.set_var("Brakeforce", 8_000.0);
        frame(bus, 0.85, 0.0, drive, 8_000.0);
    };
    for _ in 0..(3 * 60) {
        step(&mut bus, 0.0);
    }
    // the drive at the rear section's axle builds up slowly against brakes that hold on
    let mut rolled = false;
    for frame_index in 0..(20 * 60) {
        step(&mut bus, 1_500.0 * frame_index as f32 / 60.0);
        let speed = bus.rigid.as_ref().unwrap().velocity.length();
        if speed > 0.05 {
            rolled = true;
        } else {
            assert!(
                !rolled,
                "the train stood again in frame {frame_index} after it rolled"
            );
        }
        if speed > 1.0 {
            return;
        }
    }
    panic!("the bus did not drive off");
}

/// OMSI 2's model: a bus braked harder at its front than at its rear section comes to rest on
/// snow without a kick forward, as the follower does. The front stood a frame before the rear
/// section, the coupling's speed match against the standing front handed it a push of some
/// 40 kN, and the front's acceleration took that push though its stand held it: the scripts
/// felt the standing bus jump forward at 2-3 m/s² (a stock pusher at 3 m/s²). Nor do the
/// scripts feel its last speed snapped away (`A_Trans_Y`): a stand that caught the train still
/// rolling did that at 8 m/s² on a stock pusher.
#[test]
fn a_bus_braked_harder_at_its_front_stops_without_a_kick_forward() {
    let kick = |body: bool| -> (f32, f32) {
        let mut bus = VehicleInstance::new(
            Arc::new(front_section(true)),
            VehicleHost::new(Default::default()),
        );
        bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }));
        bus.rear_section_body = body;
        bus.attach_trailer(Arc::new(rear_section(true)));
        bus.enable_rigid_body();
        bus.rigid.as_mut().unwrap().realistic = false;
        for _ in 0..(8 * 60) {
            frame(&mut bus, 0.3, 0.0, 6000.0, 0.0);
        }
        // the front's axles braked hard, the rear section's lightly, on snow: the front
        // comes to rest first
        let mut stopped_at = None;
        let (mut forward, mut snapped) = (0.0f32, 0.0f32);
        for frame_index in 0..(15 * 60) {
            bus.set_var("Brakeforce", 40_000.0);
            frame(&mut bus, 0.3, 0.0, 0.0, 2_000.0);
            snapped = snapped.min(bus.physics.a_trans.y);
            let front = bus.rigid.as_ref().unwrap();
            if stopped_at.is_none() && front.velocity.length() < 0.05 {
                stopped_at = Some(frame_index);
            }
            if stopped_at.is_some_and(|at| frame_index <= at + 30) {
                forward = forward.max(front.accel_body.y);
            }
        }
        assert!(stopped_at.is_some(), "the bus must come to rest");
        (forward, snapped)
    };
    let (follower, follower_snapped) = kick(false);
    let (body, snapped) = kick(true);
    assert!(
        body <= follower + 0.5,
        "at rest the bus was kicked forward at {body} m/s², the follower at {follower} m/s²"
    );
    assert!(
        snapped >= follower_snapped - 1.0,
        "coming to rest the scripts felt {snapped} m/s² (A_Trans_Y), with the follower {follower_snapped} m/s²"
    );
}

/// OMSI 2's model: each tyre of the rear section takes the grip of what it rolls on, as the
/// front's do and as Omsi.exe gives each section's wheels their own surface: the rear axle on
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
/// part's, 0x7e303d, and as the follower did): the axle ahead of its turning line against the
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

/// A coupling of type 0, and one without `[coupling_front_character]` (Omsi.exe's objects
/// start zeroed: the type reads 0), is a lorry's, free about every axis: OMSI 2's coupling
/// leaves the part its own roll. A bus joint (type 1) holds it to the front's.
#[test]
fn a_lorrys_coupling_leaves_the_part_its_own_roll() {
    use crate::rigid::joint::Joint;
    let rear_type = rear_section(false);
    let front_type = front_section(false);
    let roll_after = |character: Option<[f32; 4]>| {
        let mut front = crate::rigid::RigidBody::from_definition(&front_type.def, &[]);
        let mut rear = crate::rigid::RigidBody::from_definition(&rear_type.def, &[]);
        front.place(DVec3::ZERO, 0.0);
        rear.place(DVec3::new(0.0, -10.0, 0.0), 0.0);
        rear.orientation = (rear.orientation * glam::Quat::from_rotation_y(0.08)).normalize();
        let joint = Joint {
            front_point: Vec3::new(0.0, -5.2, 0.5),
            rear_point: Vec3::new(0.0, 5.0, 0.5),
            character,
            yaw_damping: 0.0,
        };
        joint.couple_as_omsi(&front, &mut rear, 1.0 / 60.0, Vec3::ZERO);
        let right = rear.orientation.mul_vec3(Vec3::X);
        -right.dot(front.orientation.mul_vec3(Vec3::Z)).asin()
    };
    assert!(
        !Joint {
            front_point: Vec3::ZERO,
            rear_point: Vec3::ZERO,
            character: None,
            yaw_damping: 0.0
        }
        .bus_joint()
    );
    assert!(
        (roll_after(None) - 0.08).abs() < 1e-3,
        "no keyword: {}",
        roll_after(None)
    );
    assert!((roll_after(Some([52.5, -20.0, 20.0, 0.0])) - 0.08).abs() < 1e-3);
    assert!(roll_after(Some([52.5, -20.0, 20.0, 1.0])).abs() < 1e-3);
}
