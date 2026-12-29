use super::*;
use std::sync::Arc;

fn bus() -> Player {
    let mut vehicle = crate::schedule::tests::script_test_vehicle("", "", "");
    let def = &mut Arc::make_mut(&mut vehicle.ty).def;
    let cam = omsi_vehicle::Camera {
        pos: [0.7, -3.0, 1.8],
        fov: 55.0,
        pitch: -12.0,
        ..Default::default()
    };
    def.cameras_driver = vec![cam.clone(), cam.clone()];
    def.cameras_pax = vec![cam];
    vehicle.attach_trailer(vehicle.ty.clone());
    crate::spawn::test_player(vehicle, vec![])
}

fn view(p: &Player, kind: &str, look: f32, offset: Vec3) -> Camera {
    let fallback = Camera {
        position: glam::DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    p.tracked_camera_look(kind, &fallback, (look, 0.0), 10.0, offset)
}

fn check(p: &Player, local: Vec3, expected: Vec3) {
    for look in [0.0, 65.0, -30.0] {
        let home = view(p, "pax", look, Vec3::ZERO);
        let moved = view(p, "pax", look, local);
        let shift = (moved.position - home.position).as_vec3();
        assert!(
            (shift - expected).length() < 0.001,
            "{shift:?} vs {expected:?}"
        );
        assert_eq!(
            (home.yaw, home.pitch, home.roll),
            (moved.yaw, moved.pitch, moved.roll)
        );
        assert_eq!(view(p, "pax", look, Vec3::ZERO).position, home.position);
    }
}

#[test]
fn passenger_movement_uses_the_seat_not_the_look_or_the_drivers_seat() {
    let mut p = bus();
    let home = view(&p, "pax", 0.0, Vec3::ZERO);
    p.seat = Vec3::new(0.3, 0.2, -0.1);
    assert_eq!(home.position, view(&p, "pax", 0.0, Vec3::ZERO).position);
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        check(&p, axis * 0.2, axis * 0.2);
    }
    p.vehicle.heading = 90.0;
    check(&p, Vec3::Y * 0.1, Vec3::X * 0.1);
    let mut cam = p.pax_camera().unwrap().1;
    cam.yaw = 180.0;
    Arc::make_mut(&mut p.own_views).add(0, cam);
    p.cam_choice.1 = p.bus_pax_cameras();
    check(&p, Vec3::Y * 0.1, -Vec3::X * 0.1);
    for kind in ["driver", "outside"] {
        assert_eq!(
            view(&p, kind, 0.0, Vec3::ZERO).position,
            view(&p, kind, 0.0, Vec3::X).position
        );
    }
}

#[test]
fn passenger_movement_follows_the_selected_body() {
    let mut p = bus();
    p.vehicle.heading = 90.0;
    p.vehicle.pitch = 12.0;
    p.vehicle.bank = -8.0;
    let offset = Vec3::new(0.1, 0.15, -0.05);
    check(
        &p,
        offset,
        p.vehicle.body_rotation().transform_vector3(offset),
    );
    p.cam_choice.1 = 1;
    for angle in [-30.0_f64, -15.0, 0.0, 15.0, 30.0] {
        p.vehicle.trailers[0].heading = 90.0 + angle;
        let (s, c) = (90.0 + angle as f32).to_radians().sin_cos();
        check(
            &p,
            offset,
            Vec3::new(0.1 * c + 0.15 * s, 0.15 * c - 0.1 * s, -0.05),
        );
    }
    p.cam_choice.1 = 0;
    check(
        &p,
        offset,
        p.vehicle.body_rotation().transform_vector3(offset),
    );
}

#[test]
fn sideways_and_diagonal_views_keep_their_own_forward_axis() {
    let mut p = bus();
    let mut cam = p.pax_camera().unwrap().1;
    let d = 0.2 * std::f32::consts::FRAC_1_SQRT_2;
    for (yaw, x, y) in [(-90.0, -0.2, 0.0), (90.0, 0.2, 0.0), (45.0, d, d)] {
        cam.yaw = yaw;
        p.cam_choice.1 = p.pax_camera_count();
        Arc::make_mut(&mut p.own_views).add(0, cam.clone());
        check(&p, Vec3::Y * 0.2, Vec3::new(x, y, 0.0));
    }
}

#[test]
fn the_drivers_seat_moves_only_the_standard_driver_view() {
    let mut p = bus();
    let eye = |p: &Player, kind| view(p, kind, 0.0, Vec3::ZERO).position;
    let driver = eye(&p, "driver");
    let passenger = eye(&p, "pax");
    p.seat = Vec3::new(0.1, 0.12, 0.08);
    assert!((eye(&p, "driver") - driver - p.seat.as_dvec3()).length() < 0.001);
    assert_eq!(eye(&p, "pax"), passenger);
    p.cam_choice.0 = 1;
    assert_eq!(eye(&p, "driver"), driver);
}
