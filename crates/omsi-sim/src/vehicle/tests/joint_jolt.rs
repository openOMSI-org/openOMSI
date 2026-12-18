//! Tests of the rear section's jolts through the joint of an articulated bus (#3745).

use super::articulation::swinging_rear;
use super::*;

/// A bump under the rear section's axle reaches the front through the joint (#3745): the
/// rear section swings on its springs over it and the coupling carries the part of that
/// its inertia does not, so the front's body (and the scripts' `A_Trans_*`, which rattle
/// the bus and shake the steering wheel) feels the rear's bumps as Omsi.exe's ball joint
/// passes them on. On level road the joint carries its weight alone.
#[test]
fn a_bump_under_the_rear_axle_jolts_the_joint() {
    let mut v = VehicleInstance::new(
        coupling_test_type(None),
        VehicleHost::new(Default::default()),
    );
    v.attach_trailer(Arc::new(swinging_rear()));
    // a speed cushion 5 cm high and half a metre long across the road at y = 30 m
    let ground = |_x: f64, y: f64, _top: f64| crate::rigid::GroundProbe {
        below: Some(if (30.0..30.5).contains(&y) { 0.05 } else { 0.0 }),
        above: None,
    };
    v.contact = Some(Arc::new(ground));
    let dt = 1.0 / 60.0;
    let (mut before, mut over, mut after) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..(8.0 / dt) as usize {
        let t = i as f64 * dt as f64;
        v.position = DVec3::new(0.0, 8.0 * t, 0.0);
        v.heading = 0.0;
        v.update_trailers(dt);
        let jolt = v.trailers[0].joint_jolt.abs();
        let axle_y = v.position.y - 5.0;
        match axle_y {
            y if y < 25.0 => before = before.max(jolt),
            y if y < 36.0 => over = over.max(jolt),
            _ if t > 7.0 => after = after.max(jolt),
            _ => {}
        }
    }
    assert!(before < 1.0, "level road jolted the joint by {before} N");
    assert!(
        over > 2000.0,
        "the bump reached the joint with only {over} N"
    );
    assert!(
        after < 200.0,
        "the joint still shook by {after} N after the bump"
    );
}

/// The joint's share of the rear section's swing: a section whose centre of gravity lies
/// near its axle and whose inertia about it is small lifts the joint as its axle rises,
/// a long heavy one pushes it down instead (it turns about a point between them).
#[test]
fn the_joints_share_of_the_swing_follows_the_rear_sections_inertia() {
    let rear = swinging_rear();
    // 7.2 t, 300 t·m² about its centre of gravity 4.2 m behind the joint, its axle 4.6 m
    // behind it: an axle rising at 1 m/s² lifts the front by 13.6 kN
    let up = crate::vehicle::trailer::joint_jolt(&rear.def, 5.0, 1.0);
    assert!((up + 13_606.0).abs() < 50.0, "{up}");
    let mut light = rear.clone();
    light.def.moment_of_inertia = [1.0, 1.0, 1.0];
    let down = crate::vehicle::trailer::joint_jolt(&light.def, 5.0, 1.0);
    assert!(down > 0.0, "{down}");
    // a part on two axles stands on them and passes nothing on
    let mut two = rear.clone();
    two.def.axles.push(omsi_vehicle::Axle {
        long: -2.0,
        ..Default::default()
    });
    assert_eq!(crate::vehicle::trailer::joint_jolt(&two.def, 5.0, 1.0), 0.0);
}

/// A bus moved somewhere else while its rear section still swings from a bump starts at the
/// new place with that section at rest: its springs' old swing does not jolt the joint on
/// level road there.
#[test]
fn a_moved_bus_does_not_carry_the_rear_sections_swing_along() {
    let mut v = VehicleInstance::new(
        coupling_test_type(None),
        VehicleHost::new(Default::default()),
    );
    v.attach_trailer(Arc::new(swinging_rear()));
    let ground = |_x: f64, y: f64, _top: f64| crate::rigid::GroundProbe {
        below: Some(if (30.0..30.5).contains(&y) { 0.05 } else { 0.0 }),
        above: None,
    };
    v.contact = Some(Arc::new(ground));
    let dt = 1.0 / 60.0;
    let mut swinging = false;
    for i in 0..(8.0 / dt) as usize {
        v.position = DVec3::new(0.0, 8.0 * i as f64 * dt as f64, 0.0);
        v.heading = 0.0;
        v.update_trailers(dt);
        if v.trailers[0].axle_vz.abs() > 0.05 {
            swinging = true;
            break;
        }
    }
    assert!(swinging, "the bump did not swing the rear section");
    v.position = DVec3::new(500.0, 0.0, 0.0);
    for t in &mut v.trailers {
        t.realign();
    }
    v.update_trailers(dt);
    v.update_trailers(dt);
    let jolt = v.trailers[0].joint_jolt.abs();
    assert!(
        jolt < 1.0,
        "the moved bus's joint jolted by {jolt} N on level road"
    );
}
