use super::*;

#[test]
fn obb_ray_hit_measures_distance_and_skips_origin_inside_when_requested() {
    let b = Obb::from_box(
        [4.0, 2.0, 3.0, 0.0, 0.0, 1.5],
        DVec3::new(0.0, 10.0, 0.0),
        0.0,
    );
    assert!(
        (obb_ray_hit(&b, DVec3::new(0.0, 0.0, 1.0), DVec3::Y, 50.0, true).unwrap() - 9.0).abs()
            < 1e-6
    );
    assert!(obb_ray_hit(&b, DVec3::new(0.0, 0.0, 5.0), DVec3::Y, 50.0, true).is_none());
    assert!(obb_ray_hit(&b, DVec3::new(0.0, 10.0, 1.0), DVec3::Y, 50.0, true).is_none());
    assert_eq!(
        obb_ray_hit(&b, DVec3::new(0.0, 10.0, 1.0), DVec3::Y, 50.0, false),
        Some(0.0)
    );
}

#[test]
fn collision_world_ray_distance_returns_nearest_obstacle() {
    let mut cw = CollisionWorld::default();
    cw.add(Obb::from_box(
        [4.0, 2.0, 3.0, 0.0, 0.0, 1.5],
        DVec3::new(0.0, 20.0, 0.0),
        0.0,
    ));
    cw.add(Obb::from_box(
        [4.0, 2.0, 3.0, 0.0, 0.0, 1.5],
        DVec3::new(0.0, 10.0, 0.0),
        0.0,
    ));
    let d = cw
        .ray_distance(DVec3::new(0.0, 0.0, 1.0), DVec3::Y, 40.0)
        .unwrap();
    assert!((d - 9.0).abs() < 1e-6);
    assert!(
        cw.ray_distance(DVec3::new(0.0, 0.0, 1.0), -DVec3::Y, 40.0)
            .is_none()
    );
    assert!(
        cw.ray_distance(DVec3::new(0.0, 0.0, 1.0), DVec3::ZERO, 40.0)
            .is_none()
    );
}
