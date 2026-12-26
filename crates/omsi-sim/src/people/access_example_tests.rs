//! The example scripts of `docs/examples/accessible-bus` do what `docs/MODDING.md` says.

use super::access_signals::{LiftAt, lift_at};
use crate::VehicleInstance;
use crate::timetable_run::tests::script_test_vehicle;

macro_rules! example {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/examples/accessible-bus/",
            $name
        ))
    };
}

fn bus(script: &str, frame: &str, varlist: &str) -> VehicleInstance {
    let osc = format!("{script}\n{{frame}}\n(M.L.{frame})\n{{end}}\n");
    script_test_vehicle(&osc, &format!("{varlist}door_1\nVelocity\n"), "")
}

fn run(v: &mut VehicleInstance, secs: f32) {
    for _ in 0..(secs / 0.05).round() as usize {
        v.host.clock.timegap = 0.05;
        let program = v.ty.program.clone();
        v.vm.run_frame(&program, &mut v.state, &mut v.host);
    }
}

fn var(v: &VehicleInstance, name: &str) -> f32 {
    v.var(name)
        .unwrap_or_else(|| panic!("{name} is not declared"))
}

#[test]
fn the_ramp_goes_out_when_asked_for_and_back_in() {
    let mut v = bus(
        example!("ramp.osc"),
        "wheelchair_ramp_frame",
        example!("ramp_varlist.txt"),
    );
    let ready = |v: &VehicleInstance| var(v, "PAX_Ramp_Ready") > 0.5;
    v.set_var("PAX_Ramp_Req", 1.0);
    run(&mut v, 5.0);
    assert_eq!(var(&v, "wheelchair_ramp"), 0.0, "the door is shut");
    v.set_var("door_1", 1.0);
    run(&mut v, 2.0);
    assert!(var(&v, "wheelchair_ramp") > 0.3 && !ready(&v), "on its way");
    run(&mut v, 2.0);
    assert!(ready(&v));
    v.set_var("PAX_Ramp_Req", 0.0);
    run(&mut v, 0.2);
    assert!(!ready(&v), "no longer safe once it moves");
    run(&mut v, 4.0);
    assert_eq!(var(&v, "wheelchair_ramp"), 0.0);
}

#[test]
fn the_lift_goes_through_every_stage_the_game_knows() {
    let mut v = bus(
        example!("lift.osc"),
        "wheelchair_lift_frame",
        example!("lift_varlist.txt"),
    );
    v.host.ground_probe = Some(std::sync::Arc::new(|_, _, z| z - 0.1));
    let at = |v: &VehicleInstance| lift_at(|n| v.var(n));
    v.set_var("PAX_Ramp_Req", 1.0);
    run(&mut v, 1.0);
    assert_eq!(var(&v, "wheelchair_call"), 1.0);
    assert_eq!(at(&v), Some(LiftAt::Moving), "in the bus");
    v.trigger("wheelchair_lift_down");
    run(&mut v, 2.0);
    assert_eq!(var(&v, "lift_pos_z"), 0.0, "never down before it is out");
    v.trigger("wheelchair_lift_down");
    v.trigger("wheelchair_lift_out");
    run(&mut v, 6.0);
    assert_eq!(at(&v), Some(LiftAt::Up));
    v.trigger("wheelchair_lift_down");
    run(&mut v, 1.0);
    assert_eq!(at(&v), Some(LiftAt::Moving));
    run(&mut v, 3.0);
    assert_eq!(at(&v), Some(LiftAt::Down));
    assert!((var(&v, "lift_pos_z") - 0.25).abs() < 1e-3, "on the ground");
    // in is asked for first: it stays out until it is up again
    v.trigger("wheelchair_lift_out");
    run(&mut v, 1.0);
    assert_eq!(var(&v, "lift_pos_x"), 1.0);
    v.trigger("wheelchair_lift_down");
    run(&mut v, 9.0);
    assert_eq!((var(&v, "lift_pos_x"), var(&v, "lift_pos_z")), (0.0, 0.0));
}

/// The guide's `[newanim]` of the platform: `origin_rot_y -90` and `anim_trans` go down.
#[test]
fn the_guides_platform_animation_goes_down() {
    let turn =
        crate::anim::origin_matrix(&[omsi_model::AnimOrigin::RotY(-90.0)], glam::Mat4::IDENTITY);
    let down = turn.transform_vector3(glam::Vec3::X);
    assert!((down - glam::Vec3::NEG_Z).length() < 1e-5, "{down}");
}
