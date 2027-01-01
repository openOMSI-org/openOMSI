use super::rear_section_body::program_of;
use super::*;

fn solo_bus_type(
    tag: &str,
    coupling_front: Option<[f32; 3]>,
    coupling_back: Option<[f32; 3]>,
) -> VehicleType {
    let mut ty = (*coupling_test_type(None)).clone();
    ty.def.mass = 11.0;
    ty.def.moment_of_inertia = [600.0, 90.0, 400.0];
    ty.def.cog = Some([0.0, 0.0, 1.2]);
    ty.def.cog_height = 1.2;
    ty.def.rot_pnt_long = -2.8;
    ty.def.inv_min_turn_radius = 0.09;
    ty.def.rolling_resistance = 1200.0;
    ty.def.bounding_box = Some([2.5, 12.0, 3.0, 0.0, 0.0, 1.5]);
    ty.def.coupling_front = coupling_front.map(|pos| omsi_vehicle::vehicle::Coupling { pos });
    ty.def.coupling_back = coupling_back.map(|pos| omsi_vehicle::vehicle::Coupling { pos });
    ty.def.coupling_front_character = None;
    ty.def.axles = [2.8, -2.8]
        .map(|long| omsi_vehicle::Axle {
            long,
            max_width: 2.4,
            min_width: 1.76,
            wheel_diameter: 0.94,
            spring: 260.0,
            max_force: 100.0,
            damper: 20.0,
            driven: long < 0.0,
            ..Default::default()
        })
        .to_vec();
    ty.program = program_of(
        tag,
        "{frame}\n{end}\n",
        "M_Wheel\nBrakeforce\nWheel_Rotation_0_L\nWheel_Rotation_0_R\nWheel_Rotation_1_L\nWheel_Rotation_1_R\nWheel_RotationSpeed_0_L\nWheel_RotationSpeed_0_R\nWheel_RotationSpeed_1_L\nWheel_RotationSpeed_1_R\nAxle_Steering_0_L\nAxle_Steering_0_R\nAxle_Suspension_0_L\nAxle_Suspension_0_R\nAxle_Brakeforce_2_L\nAxle_Brakeforce_2_R\n",
    );
    ty
}

fn flat_bus(ty: Arc<VehicleType>) -> VehicleInstance {
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    v.enable_rigid_body();
    if let Some(body) = v.rigid.as_mut() {
        body.friction = 0.85;
    }
    v
}

#[test]
fn virtual_coupler_points_clear_bumpers_and_preserve_declared_ends() {
    let bare = solo_bus_type("bare", None, None);
    let (back, front) = virtual_coupling_points(&bare, false, &bare, false);
    assert!((back.y - (-6.0 - VIRTUAL_COUPLER_REACH)).abs() < 1e-4);
    assert!((front.y - (6.0 + VIRTUAL_COUPLER_REACH)).abs() < 1e-4);
    assert!((back.z - VIRTUAL_COUPLER_Z).abs() < 1e-4);
    assert_eq!(back.z, front.z);

    let hitched = solo_bus_type("hitched", Some([0.0, 5.2, 0.35]), Some([0.0, -5.4, 0.32]));
    let (mixed_back, mixed_front) = virtual_coupling_points(&hitched, false, &bare, false);
    assert_eq!(mixed_back, Vec3::new(0.0, -5.4, 0.32));
    assert!((mixed_front.y - (6.0 + VIRTUAL_COUPLER_REACH)).abs() < 1e-4);
    assert!((mixed_front.z - 0.32).abs() < 1e-4);

    let (mixed_back2, mixed_front2) = virtual_coupling_points(&bare, false, &hitched, false);
    assert!((mixed_back2.y - (-6.0 - VIRTUAL_COUPLER_REACH)).abs() < 1e-4);
    assert!((mixed_back2.z - 0.35).abs() < 1e-4);
    assert_eq!(mixed_front2, Vec3::new(0.0, 5.2, 0.35));

    let mut no_bb = solo_bus_type("nobb", None, None);
    no_bb.def.bounding_box = None;
    no_bb.mesh_boxes = vec![(Vec3::new(-1.2, -5.0, 0.0), Vec3::new(1.2, 5.5, 2.9))];
    let p_front = virtual_coupler_point(&no_bb, true, VIRTUAL_COUPLER_Z);
    let p_back = virtual_coupler_point(&no_bb, false, VIRTUAL_COUPLER_Z);
    assert!((p_front.y - (5.5 + VIRTUAL_COUPLER_REACH)).abs() < 1e-4);
    assert!((p_back.y - (-5.0 - VIRTUAL_COUPLER_REACH)).abs() < 1e-4);
}

#[test]
fn virtual_tow_leaves_towed_bus_undriven_and_free_jointed() {
    let lead_ty = Arc::new(solo_bus_type("lead", None, None));
    let mut towed_raw = solo_bus_type("towed", None, None);
    towed_raw.def.coupling_front_character = Some([40.0, -15.0, 15.0, 1.0]);
    let towed_ty = Arc::new(towed_raw);

    let mut solo = flat_bus(lead_ty.clone());
    let mut towing = flat_bus(lead_ty.clone());
    towing.attach_virtual_trailer(towed_ty.clone());
    let gap = f64::from(12.0 + 2.0 * VIRTUAL_COUPLER_REACH);
    towing.trailers[0].set_pose(DVec3::new(0.0, -gap, 0.0), 0.0);

    let part = &towing.trailers[0];
    assert!(part.virtual_coupled);
    assert_eq!(part.joint_load, 0.0);
    assert_eq!(part.joint_lever, 0.0);
    assert!(!part.passes_jolt);
    assert!(part.v_brakes.is_empty());

    for _ in 0..180 {
        solo.rigid.as_mut().unwrap().friction = 0.85;
        solo.set_var("M_Wheel", 8000.0);
        solo.update(1.0 / 60.0);

        towing.rigid.as_mut().unwrap().friction = 0.85;
        towing.set_var("M_Wheel", 8000.0);
        towing.set_var("Axle_Brakeforce_2_L", 20_000.0);
        towing.set_var("Axle_Brakeforce_2_R", 20_000.0);
        towing.update(1.0 / 60.0);
    }

    let joint = towing.rear_joint();
    assert!(joint.character.is_none());
    assert_eq!(joint.yaw_damping, 0.0);

    let (rear_body, _) = towing
        .rear_section_body_mut()
        .expect("towed bus becomes a rigid body");
    assert!(rear_body.wheels.iter().all(|w| !w.driven));

    let solo_y = solo.position.y;
    let tow_y = towing.position.y;
    assert!(
        tow_y > 2.0 && tow_y < solo_y * 0.85,
        "towing moved {tow_y} m vs solo {solo_y} m"
    );

    let towed_pos = towing.trailers[0].position;
    let sep = (towing.position - towed_pos).truncate().length();
    assert!((sep - gap).abs() < 0.25, "separation {sep} m vs {gap} m");

    for _ in 0..240 {
        towing.rigid.as_mut().unwrap().friction = 0.85;
        towing.set_var("M_Wheel", 8000.0);
        towing.set_controls(crate::Controls {
            steering: 0.5,
            ..Default::default()
        });
        towing.update(1.0 / 60.0);
    }

    let part = &towing.trailers[0];
    let run = part.run.as_deref().expect("towed bus runs its own scripts");
    let steer_id = *run.names.get("axle_steering_0_l").unwrap();
    let rot_id = *run.names.get("wheel_rotation_0_l").unwrap();
    assert!(
        run.state.vars[steer_id as usize].abs() > 0.02,
        "front wheel steer {}",
        run.state.vars[steer_id as usize]
    );
    assert!(
        run.state.vars[rot_id as usize].abs() > 1.0,
        "wheel rotation {}",
        run.state.vars[rot_id as usize]
    );

    assert!(towing.detach_last_trailer().is_some());
    assert!(towing.trailers.is_empty());
}

#[test]
fn virtual_tow_in_multi_part_chain_passes_no_drive_or_brake() {
    let lead_ty = Arc::new(solo_bus_type("chain_lead", None, None));
    let towed_ty = Arc::new(solo_bus_type("chain_towed", None, None));
    let mut bus = flat_bus(lead_ty);
    bus.attach_virtual_trailer(towed_ty.clone());
    bus.attach_virtual_trailer(towed_ty.clone());
    let coupled = bus.coupled_parts();
    assert_eq!(coupled.len(), 2);
    for c in coupled {
        assert_eq!(c.driven_wheels, 0);
        assert_eq!(c.driven_load, 0.0);
        assert_eq!(c.joint_load, 0.0);
        assert_eq!(c.lever, 0.0);
        assert!((c.brake - towed_ty.def.rolling_resistance).abs() < 1e-3);
    }
}

#[test]
fn a_towed_bus_without_scripts_of_its_own_turns_its_own_wheels() {
    let lead_ty = Arc::new(solo_bus_type("scripted_lead", None, None));
    let mut unscripted = solo_bus_type("unscripted", None, None);
    unscripted.program = program_of("unscripted", "", "M_Wheel\n");
    let mut sharing = solo_bus_type("sharing", None, None);
    sharing.def.script_share = true;
    for towed in [unscripted, sharing] {
        assert!(!crate::vehicle::car_run::uses_place_in_train(&towed));
        let mut towing = flat_bus(lead_ty.clone());
        towing.attach_virtual_trailer(Arc::new(towed));
        let gap = f64::from(12.0 + 2.0 * VIRTUAL_COUPLER_REACH);
        towing.trailers[0].set_pose(DVec3::new(0.0, -gap, 0.0), 0.0);
        towing.set_var("Wheel_Rotation_0_L", 1000.0);
        for _ in 0..240 {
            towing.rigid.as_mut().unwrap().friction = 0.85;
            towing.set_var("M_Wheel", 8000.0);
            towing.set_controls(crate::Controls {
                steering: 0.5,
                ..Default::default()
            });
            towing.update(1.0 / 60.0);
        }
        let part = &towing.trailers[0];
        let turned = part.run_var("Wheel_Rotation_0_L").unwrap();
        assert!((1.0..500.0).contains(&turned.abs()), "turned {turned}");
        assert!(part.run_var("Wheel_RotationSpeed_1_R").unwrap().abs() > 1.0);
        let lead_steer = towing.var("Axle_Steering_0_L").unwrap();
        let steer = part.run_var("Axle_Steering_0_L").unwrap();
        assert!(steer.abs() > 0.001 && (steer - lead_steer).abs() > 0.001);
    }
}

#[test]
fn a_towed_bus_is_no_part_of_the_cabin_and_offers_no_cab() {
    let dir = std::env::temp_dir().join(format!("openomsi-towed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("cabin.cfg"),
        "[drivpos]\n-0.7\n5\n1.0\n0.45\n0\n[passpos]\n-0.5\n-2\n1.0\n0.45\n0\n",
    )
    .unwrap();
    let mut ty = solo_bus_type("with_cabin", None, None);
    ty.def.path = dir.join("bus.bus");
    ty.def.passenger_cabin = Some("cabin.cfg".into());
    ty.def.cameras_driver = vec![omsi_vehicle::vehicle::Camera {
        pos: [-0.7, 5.0, 1.8],
        ..Default::default()
    }];
    let ty = Arc::new(ty);
    let mut bus = flat_bus(ty.clone());
    bus.attach_trailer_ex(ty.clone(), false);
    assert_eq!(crate::people::cabin::train_parts(&bus).len(), 2);
    assert!(crate::vehicle::part_cab_seat(&bus, 0).is_some());

    let mut bus = flat_bus(ty.clone());
    bus.attach_virtual_trailer(ty);
    assert_eq!(crate::people::cabin::train_parts(&bus).len(), 1);
    assert!(crate::vehicle::part_cab_seat(&bus, 0).is_none());
    std::fs::remove_dir_all(&dir).ok();
}
