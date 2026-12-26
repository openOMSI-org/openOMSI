use glam::Mat4;

use super::tests::bus;
use crate::{Controls, VehicleHost, VehicleInstance};

const DT: f32 = 1.0 / 60.0;

fn gaz_geometry(marked: bool) -> VehicleInstance {
    let mut ty = (*bus(marked).ty).clone();
    ty.def.inv_min_turn_radius = 0.23;
    ty.def.rot_pnt_long = -1.72576;
    ty.def.axles = [2.473, -1.823]
        .map(|long| omsi_vehicle::Axle {
            long,
            ..Default::default()
        })
        .to_vec();
    let rotation = &mut ty.model.meshes[0].animations[0];
    rotation.factor = 1680.0;
    rotation.delay = 10.0;
    rotation.max_speed = 90.0;
    let mut v = VehicleInstance::new(
        std::sync::Arc::new(ty),
        VehicleHost::new(Default::default()),
    );
    v.enable_rigid_body();
    v.set_cab_wheel_rotation(1080);
    v
}

fn step(v: &mut VehicleInstance, steering: f32, wheel: Option<(u64, f32)>) {
    v.set_controls(Controls {
        steering,
        ..Default::default()
    });
    v.update_with_physical_wheel(DT, wheel);
}

fn step_to_settle(v: &mut VehicleInstance, steering: f32, wheel: Option<(u64, f32)>) {
    for _ in 0..10 {
        step(v, steering, wheel);
    }
}

fn wheel_pose(physical: f32) -> Mat4 {
    Mat4::from_rotation_x((-540.0 * physical).to_radians())
}

#[test]
fn the_marked_cab_tracks_the_full_physical_range_in_the_animation_tick() {
    let mut tracked = gaz_geometry(true);
    let mut legacy = gaz_geometry(false);
    step_to_settle(&mut tracked, 0.0, Some((1, 0.0)));
    step_to_settle(&mut legacy, 0.0, None);

    for i in (-100..=100).chain((-100..100).rev()) {
        let physical = i as f32 / 100.0;
        // The driver can choose a shaped steering curve without changing the displayed wheel.
        let steering = physical * physical.abs();
        step(&mut tracked, steering, Some((1, physical)));
        step(&mut legacy, steering, Some((1, physical)));

        let axle = (steering * 0.23 * (2.473 + 1.72576)).atan();
        let exported = tracked.var("Axle_Steering_0_L").unwrap();
        assert!(
            (exported - axle).abs() < 1e-5,
            "axis {physical}: {exported}"
        );
        assert_eq!(
            tracked.var("Axle_Steering_0_L"),
            legacy.var("Axle_Steering_0_L")
        );
        assert_eq!(
            tracked.rigid.as_ref().unwrap().wheels[0].steer,
            legacy.rigid.as_ref().unwrap().wheels[0].steer
        );
        assert!(
            tracked.mesh_transforms[0].abs_diff_eq(wheel_pose(physical), 1e-5),
            "axis {physical}"
        );
        assert_eq!(tracked.mesh_transforms[1..], legacy.mesh_transforms[1..]);
        assert_eq!(
            tracked.animators[0].anims[0].2.value,
            legacy.animators[0].anims[0].2.value
        );
        assert!(legacy.mesh_transforms[0].abs_diff_eq(
            Mat4::from_rotation_x(-legacy.animators[0].anims[0].2.value.to_radians()),
            1e-5,
        ));
    }
}

#[test]
fn a_new_wheel_and_an_unmarked_input_take_over_smoothly() {
    let mut tracked = gaz_geometry(true);
    let mut legacy = gaz_geometry(false);
    step_to_settle(&mut tracked, 0.25, Some((1, 0.5)));
    step_to_settle(&mut legacy, 0.25, None);
    assert!(tracked.mesh_transforms[0].abs_diff_eq(wheel_pose(0.5), 1e-5));

    step(&mut tracked, -0.25, Some((2, -0.5)));
    step(&mut legacy, -0.25, None);
    assert!(tracked.mesh_transforms[0].abs_diff_eq(wheel_pose(0.5), 1e-5));
    step_to_settle(&mut tracked, -0.25, Some((2, -0.5)));
    step_to_settle(&mut legacy, -0.25, None);
    assert!(tracked.mesh_transforms[0].abs_diff_eq(wheel_pose(-0.5), 1e-5));

    // An unplugged wheel or any input without the marked source takes the same fallback.
    tracked.set_controls(Controls {
        steering: 0.1,
        ..Default::default()
    });
    tracked.update(DT);
    step(&mut legacy, 0.1, None);
    assert!(tracked.mesh_transforms[0].abs_diff_eq(wheel_pose(-0.5), 1e-5));
    step_to_settle(&mut tracked, 0.1, None);
    step_to_settle(&mut legacy, 0.1, None);
    assert_eq!(tracked.mesh_transforms, legacy.mesh_transforms);
}
