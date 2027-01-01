use super::*;
use crate::physics::Controls;

#[test]
fn steering_inv_turnradius_rot_pnt_long_altitude_and_mass_factor_sync() {
    let script = "\
{frame}
(L.L.Steering) 0.5 + (S.L.Steering)
-0.25 (S.L.inv_turnradius)
-2.5 (S.L.rot_pnt_long)
1.5 (S.L.mass_factor)
0.4 (S.L.FF_Force)
0.3 (S.L.FF_Resistance)
0 (M.V.GetMass) (S.L.seen_mass)
{end}
";
    let vars = "Steering\ninv_turnradius\nrot_pnt_long\nmass_factor\nAltitude\nFF_Force\nFF_Resistance\npath_width\npath_offset\nseen_mass\nAxle_Steering_0_L\nAxle_Steering_0_R\n";
    let base = crate::timetable_run::tests::script_test_vehicle(script, vars, "");
    let mut ty = (*base.ty).clone();
    ty.def.mass = 12.0;
    ty.def.rot_pnt_long = -1.5;
    ty.def.inv_min_turn_radius = 0.1;
    ty.def.axles = vec![
        omsi_vehicle::Axle {
            long: 3.0,
            ..Default::default()
        },
        omsi_vehicle::Axle {
            long: -2.0,
            driven: true,
            ..Default::default()
        },
    ];
    let mut v = VehicleInstance::new(Arc::new(ty), VehicleHost::new(Default::default()));
    assert_eq!(v.var("rot_pnt_long"), Some(-1.5));
    assert_eq!(v.var("mass_factor"), Some(1.0));
    assert_eq!(v.var("path_width"), Some(-1.0));
    assert_eq!(v.var("path_offset"), Some(-999.0));
    assert_eq!(v.var("FF_Resistance"), Some(1.0));

    v.enable_rigid_body();
    v.position.z = 42.0;
    if let Some(rb) = v.rigid.as_mut() {
        rb.place(v.position, v.heading);
    }
    v.set_controls(Controls {
        steering: 0.1,
        ..Default::default()
    });
    v.apply_path_info(Some((3.5, -0.4)));
    assert_eq!(v.var("path_width"), Some(3.5));
    assert_eq!(v.var("path_offset"), Some(-0.4));

    v.update(0.02);
    assert!((v.var("Steering").unwrap() - 0.6).abs() < 1e-4);
    assert!((v.var("inv_turnradius").unwrap() - (-0.25)).abs() < 1e-4);
    assert!((v.var("Altitude").unwrap() - v.position.z as f32).abs() < 1e-2);
    assert!((v.var("FF_Resistance").unwrap() - 0.3).abs() < 1e-4);
    assert_eq!(v.script_ff(), (Some(0.4), Some(0.3)));
    assert!((v.var("seen_mass").unwrap() - 12.0).abs() < 1e-3);
    let rb = v.rigid.as_ref().unwrap();
    assert!((rb.rot_pnt_long - (-2.5)).abs() < 1e-4);
    assert!((rb.pivot_long - (-2.5)).abs() < 1e-4);
    assert!((rb.mass_factor - 1.5).abs() < 1e-4);
    assert!(v.var("Axle_Steering_0_L").unwrap() < 0.0);
    assert_eq!(v.var("Axle_Steering_0_L"), v.var("Axle_Steering_0_R"));
}

#[test]
fn a_value_written_every_frame_holds_every_frame() {
    let script = "{frame}\n0.5 (S.L.inv_turnradius)\n0.4 (S.L.FF_Force)\n{end}\n";
    let base =
        crate::timetable_run::tests::script_test_vehicle(script, "inv_turnradius\nFF_Force\n", "");
    let mut v = VehicleInstance::new(base.ty.clone(), VehicleHost::new(Default::default()));
    for frame in 1..=5 {
        v.set_controls(Controls {
            steering: 0.1,
            ..Default::default()
        });
        v.set_ff_feedback(0.05);
        v.update(0.02);
        assert_eq!(v.extended.inv_turnradius, Some(0.5), "frame {frame}");
        assert_eq!(v.script_ff().0, Some(0.4), "frame {frame}");
    }
}

#[test]
fn what_a_trigger_writes_is_kept_until_the_next_frame() {
    let script = "\
{trigger:load}
0 15 (M.V.SetMass)
{end}
{frame}
0 (M.V.GetMass) (S.L.seen_mass)
{end}
";
    let base = crate::timetable_run::tests::script_test_vehicle(script, "seen_mass\n", "");
    let mut ty = (*base.ty).clone();
    ty.def.mass = 12.0;
    let mut v = VehicleInstance::new(Arc::new(ty), VehicleHost::new(Default::default()));
    v.update(0.02);
    assert!(v.trigger("load"));
    v.update(0.02);
    assert!((v.var("seen_mass").unwrap() - 15.0).abs() < 1e-3);
    assert!((v.physics.mass_kg - 15_000.0).abs() < 1.0);

    let camera = omsi_vehicle::Camera {
        fov: 50.0,
        ..Default::default()
    };
    let mut ty = (*v.ty).clone();
    ty.def.cameras_reflexion = vec![camera];
    let mut v = VehicleInstance::new(Arc::new(ty), VehicleHost::new(Default::default()));
    v.sync_reflection_base(&[], &[], &[]);
    v.host.extended.reflections[0][3] = 7.0;
    v.host.extended.reflection_writes.push(0);
    v.sync_reflection_base(&[], &[], &[]);
    let writes = v.take_reflection_writes();
    assert_eq!(writes[0].2, [7.0, 0.0]);
}
