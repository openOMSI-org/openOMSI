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

/// The front section of `an_articulated_bus_on_its_body_runs_steady_at_any_frame_rate`
/// (11 t, its joint 5.2 m behind its middle), for a whole articulated bus on its body.
fn articulated_front() -> Arc<VehicleType> {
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
    Arc::new(front)
}

/// What the front body's vertical acceleration does while the rear section's axle crosses a
/// 5 cm cushion at 8 m/s, `fps` frames a second, `load_kg` aboard the rear section: its
/// largest rise and fall from the mean of a quiet stretch before (m/s²), how far it strays
/// on that quiet stretch, and (`move_mid_swing`) the joint's largest jolt after the bus
/// is moved elsewhere mid-swing. The cushion
/// comes up only once the front's own wheels are past it, so the front feels it only
/// through the joint. The rear section follows on the front's coupling (`joint_jolt`'s
/// path); with `body` it is a body of its own on the joint (`rigid::joint`), and the last
/// value is the largest `joint_jolt` seen instead.
fn front_over_rear_bump(
    fps: f32,
    load_kg: f32,
    move_mid_swing: bool,
    body: bool,
) -> (f32, f32, f32, f32) {
    use std::sync::Arc as A;
    use std::sync::atomic::{AtomicBool, Ordering};
    let raised = A::new(AtomicBool::new(false));
    let up = raised.clone();
    let mut v = VehicleInstance::new(articulated_front(), VehicleHost::new(Default::default()));
    v.contact = Some(Arc::new(move |_x, y: f64, _top| {
        crate::rigid::GroundProbe {
            below: Some(if up.load(Ordering::Relaxed) && (40.0..40.5).contains(&y) {
                0.05
            } else {
                0.0
            }),
            above: None,
        }
    }));
    v.attach_trailer(Arc::new(swinging_rear()));
    v.trailers[0].load_kg = load_kg;
    v.rear_section_body = body;
    v.enable_rigid_body();
    let dt = 1.0 / fps;
    let accel = |v: &VehicleInstance| v.rigid.as_ref().unwrap().accel_body.z;
    let (mut quiet, mut rise, mut fall, mut moved) = (Vec::new(), 0.0f32, 0.0f32, 0.0f32);
    let mut mean = 9.81f32;
    for i in 0..(14.0 * fps) as usize {
        let t = i as f32 * dt;
        if let Some(rb) = v.rigid.as_mut() {
            rb.friction = 0.85;
            rb.velocity = rb.velocity.normalize_or(Vec3::Y) * 8.0;
        }
        v.set_controls(crate::Controls::default());
        v.update(dt);
        // the front's last wheels 2.6 m behind its middle, the rear axle 9.8 m behind it
        let y = v.position.y;
        if y - 2.6 > 41.5 && y - 9.8 < 39.0 {
            raised.store(true, Ordering::Relaxed);
        }
        let a = accel(&v);
        if (2.0..4.0).contains(&t) {
            quiet.push(a);
            mean = quiet.iter().sum::<f32>() / quiet.len() as f32;
        }
        if moved == 0.0 && (38.0..43.0).contains(&(y - 9.8)) {
            rise = rise.max(a - mean);
            fall = fall.max(mean - a);
        }
        // past the cushion and swinging: the bus moved to level road elsewhere
        if move_mid_swing && (y - 9.8) > 40.6 && moved == 0.0 && v.trailers[0].axle_vz.abs() > 0.02
        {
            raised.store(false, Ordering::Relaxed);
            let at = v.position + DVec3::new(500.0, 0.0, 0.0);
            let heading = v.heading;
            v.position = at;
            if let Some(rb) = v.rigid.as_mut() {
                rb.place(at, heading);
            }
            for t in &mut v.trailers {
                t.realign();
            }
            moved = f32::MIN_POSITIVE;
        } else if moved > 0.0 && t < 13.0 {
            moved = moved.max(v.trailers[0].joint_jolt.abs());
        }
        if body {
            moved = moved.max(v.trailers[0].joint_jolt.abs());
        }
    }
    let stray = quiet
        .iter()
        .map(|a| (a - mean).abs())
        .fold(0.0f32, f32::max);
    (rise, fall, stray, moved)
}

/// The front body feels the rear section's bump through the joint, lifted as well as
/// pressed down, more so with people aboard, alike at 30, 60 and 144 frames a second, and
/// a bus moved elsewhere mid-swing starts quiet (#3745).
#[test]
fn the_front_body_feels_the_rear_bump_both_ways_at_any_frame_rate() {
    let mut empties = Vec::new();
    for fps in [30.0, 60.0, 144.0] {
        let (rise, fall, stray, _) = front_over_rear_bump(fps, 0.0, false, false);
        let (_, _, _, moved) = front_over_rear_bump(fps, 0.0, true, false);
        let floor = (3.0 * stray).max(0.05);
        assert!(
            rise > floor && fall > floor,
            "{fps} fps: rise {rise}, fall {fall}, quiet {stray}"
        );
        assert!(
            moved < 1.0,
            "{fps} fps: the moved bus's joint jolted by {moved} N"
        );
        let (lrise, lfall, _, _) = front_over_rear_bump(fps, 3000.0, false, false);
        assert!(
            lrise.max(lfall) > rise.max(fall),
            "{fps} fps: loaded {lrise}/{lfall} against empty {rise}/{fall}"
        );
        empties.push(rise.max(fall));
    }
    let (lo, hi) = empties
        .iter()
        .fold((f32::MAX, 0.0f32), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
    assert!(
        hi < 2.0 * lo,
        "the jolt depends on the frame rate: {empties:?}"
    );
}

/// A rear section whose centre of gravity stands over its axle lays no weight on the joint,
/// but its swing still reaches the front through it.
#[test]
fn a_rear_section_balanced_on_its_axle_still_jolts_the_joint() {
    let mut rear = swinging_rear();
    rear.def.cog = Some([0.0, 0.4, 1.2]);
    let mut v = VehicleInstance::new(
        coupling_test_type(None),
        VehicleHost::new(Default::default()),
    );
    v.attach_trailer(Arc::new(rear));
    assert_eq!(v.trailers[0].joint_load, 0.0);
    v.contact = Some(Arc::new(|_x, y: f64, _top| crate::rigid::GroundProbe {
        below: Some(if (30.0..30.5).contains(&y) { 0.05 } else { 0.0 }),
        above: None,
    }));
    let dt = 1.0 / 60.0;
    let mut most = 0.0f32;
    for i in 0..(8.0 / dt) as usize {
        v.position = DVec3::new(0.0, 8.0 * i as f64 * dt as f64, 0.0);
        v.heading = 0.0;
        v.update_trailers(dt);
        most = most.max(v.trailers[0].joint_jolt.abs());
    }
    assert!(
        most > 1000.0,
        "the balanced rear section passed on only {most} N"
    );
}

/// A rear section that is a body of its own (#3160) passes its bump to the front through the
/// joint itself (`rigid::joint`, the joint's impulses count in the front's `accel_body`):
/// `joint_jolt`, the follower's stand-in for that, stays out of it - no second jolt on top -
/// and the front still feels the bump.
#[test]
fn a_rear_section_body_passes_its_bump_through_the_joint_alone() {
    for fps in [30.0, 60.0, 144.0] {
        let (rise, fall, stray, jolt) = front_over_rear_bump(fps, 0.0, false, true);
        assert_eq!(
            jolt, 0.0,
            "{fps} fps: the follower's jolt on top of the body's joint"
        );
        assert!(
            rise.max(fall) > 3.0 * stray,
            "{fps} fps: rise {rise}, fall {fall}, quiet {stray}"
        );
    }
}
