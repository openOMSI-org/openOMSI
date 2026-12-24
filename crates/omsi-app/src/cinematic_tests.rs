use super::*;

#[test]
fn a_shot_is_cut_only_when_the_view_stays_blocked() {
    let mut blocked = 0.0;
    blocked = blocked_after(blocked, false, RECHECK);
    assert!(blocked < BLOCKED_CUT, "one blocked look is a lamp post");
    blocked = blocked_after(blocked, true, RECHECK);
    assert_eq!(blocked, 0.0);
    for _ in 0..3 {
        blocked = blocked_after(blocked, false, RECHECK);
    }
    assert!(blocked >= BLOCKED_CUT);
}

#[test]
fn stopped_bus_is_orbited_and_moving_shots_alternate() {
    assert_eq!(pick_kind(None, 0.0), Kind::Trackside);
    assert_eq!(pick_kind(Some(Kind::Trackside), 0.0), Kind::Chase);
    assert_eq!(pick_kind(Some(Kind::Chase), 0.5), Kind::Trackside);
    assert_eq!(pick_kind(Some(Kind::Chase), 3.0), Kind::Orbit);
    assert_eq!(pick_kind(Some(Kind::Orbit), 0.0), Kind::Trackside);
}

#[test]
fn trackside_spots_are_ahead_and_beside_the_road() {
    // heading 90: due east, so ahead is +x and right is -y
    let spots = trackside_candidates(DVec3::ZERO, 90.0, 10.0, 1.0);
    assert!((spots[0].x - 60.0).abs() < 1e-6 && (spots[0].y + 7.0).abs() < 1e-6);
    assert!(spots[1].x < spots[0].x && (spots[1].y - spots[0].y).abs() < 1e-6);
    assert!((spots[2].y - 7.0).abs() < 1e-6);
    let slow = trackside_candidates(DVec3::ZERO, 90.0, 0.0, 1.0);
    assert!((slow[0].x - 30.0).abs() < 1e-6);
}

#[test]
fn look_at_points_the_camera_at_the_target() {
    let (yaw, pitch) = look_at(DVec3::ZERO, DVec3::new(0.0, 10.0, 0.0));
    assert!(yaw.abs() < 1e-4 && pitch.abs() < 1e-4);
    let (yaw, pitch) = look_at(DVec3::ZERO, DVec3::new(10.0, 0.0, 10.0));
    assert!((yaw - 90.0).abs() < 1e-4 && (pitch - 45.0).abs() < 1e-4);
}

#[test]
fn angles_ease_the_short_way_round() {
    let a = ease_angle(350.0, 10.0, 5.0, 0.1);
    assert!(a > 350.0 || a < 10.0, "{a}");
    assert!((ease_angle(10.0, 10.0, 5.0, 0.1) - 10.0).abs() < 1e-4);
    assert!(ease_angle(0.0, 90.0, 5.0, 100.0) > 89.9);
}

#[test]
fn lens_zooms_in_gently_within_a_shot() {
    for k in [Kind::Trackside, Kind::Chase, Kind::Orbit] {
        assert!(fov_for(k, 1.0) < fov_for(k, 0.0));
        assert_eq!(fov_for(k, 5.0), fov_for(k, 1.0));
    }
}
