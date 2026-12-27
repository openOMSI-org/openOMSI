//! The rail drive backing into points (see `rail_drive`).

use super::*;

/// A train backing into points (its rear end leads: the NF6D driven from its rear cab)
/// takes the branch it is steered to there, and the track its cars follow behind it is
/// that branch - the cars took the straightest way whatever the points said, and the
/// leading car, choosing again by itself, came apart from them. Backing on, the vehicle
/// itself keeps to the trail its train lies on.
#[test]
fn a_train_backing_into_points_keeps_to_the_branch_its_rear_end_takes() {
    use omsi_sim::traffic::LaneBuilder;
    // lane 0 runs north from the points at (0, 0); lanes 1 and 2 come into them from the
    // south-west and the south-east
    let rail = |pts: Vec<DVec3>| LaneBuilder::polyline(pts, LaneKind::Rail, 1.435);
    let mut lanes = vec![
        rail(vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 100.0, 0.0)]),
        rail(vec![
            DVec3::new(-30.0, -60.0, 0.0),
            DVec3::new(-5.0, -20.0, 0.0),
            DVec3::new(0.0, 0.0, 0.0),
        ]),
        rail(vec![
            DVec3::new(30.0, -60.0, 0.0),
            DVec3::new(5.0, -20.0, 0.0),
            DVec3::new(0.0, 0.0, 0.0),
        ]),
    ];
    lanes[1].next = vec![0];
    lanes[2].next = vec![0];
    let net = Network {
        lanes,
        prev: vec![vec![1, 2], vec![], vec![]],
        ..Default::default()
    };
    let mut branches = Vec::new();
    for blinker in [1u8, 2] {
        // the vehicle faces north 20 m up lane 0; its train reaches 25 m behind it
        let mut r = RailDrive {
            lane: 0,
            s: 20.0,
            along: true,
            trail: Trail::laid([], 25.0),
            u: 0.0,
            body: Default::default(),
            last_heading: None,
        };
        let here = net.lanes[0].at(20.0).0;
        r.trail.record(0.0, here, r.spot(), TRAIL);
        for _ in 0..60 {
            assert!(r.reverse(&net, None, -0.5, blinker));
        }
        // 30 m back: the vehicle stands on the branch, 10 m into it
        assert_ne!(r.lane, 0, "blinker {blinker}: backed into a branch");
        let behind: std::collections::HashSet<usize> = r
            .trail
            .spots()
            .filter(|e| e.1.0 != 0)
            .map(|e| e.1.0)
            .collect();
        assert_eq!(
            behind.len(),
            1,
            "blinker {blinker}: the train lies on one branch: {behind:?}"
        );
        assert!(
            behind.contains(&r.lane),
            "blinker {blinker}: the vehicle on the branch its train lies on"
        );
        branches.push(r.lane);
    }
    assert_ne!(
        branches[0], branches[1],
        "the indicator chooses the branch backing too: {branches:?}"
    );
}

/// A vehicle moved (the admin's move) is off its track until it is attached to one again:
/// on rails the vehicle step leaves its height to the track (#4559), and one moved where no
/// track is would otherwise stay at the height it was put at.
#[test]
fn a_vehicle_moved_is_off_its_track_until_it_finds_one() {
    let mut p = crate::spawn::test_player(
        crate::schedule::tests::script_test_vehicle("", "", ""),
        vec![],
    );
    p.vehicle.set_rail_env(Some(omsi_sim::vehicle::RailEnv {
        grade: 0.0,
        radius: f32::INFINITY,
        in_tunnel: false,
        wire: None,
        third_rail: None,
    }));
    placed(&mut p, 12.0);
    assert!(p.vehicle.rail_env().is_none());
    assert_eq!(p.rail_place.z, 12.0);
}

/// A vehicle its track does not drive this frame (no rail network, or none of its lanes
/// within reach) is off its rails, so the vehicle step sets it down on the ground rather
/// than leaving it at the height of its last frame on the track.
#[test]
fn a_vehicle_its_track_does_not_drive_is_off_its_rails() {
    let mut p = crate::spawn::test_player(
        crate::schedule::tests::script_test_vehicle("", "", ""),
        vec![],
    );
    p.rail_bound = true;
    let on_rails = |p: &mut Player| {
        p.vehicle.set_rail_env(Some(omsi_sim::vehicle::RailEnv {
            grade: 0.0,
            radius: f32::INFINITY,
            in_tunnel: false,
            wire: None,
            third_rail: None,
        }))
    };
    let net = Network::default();

    on_rails(&mut p);
    assert!(driven_on(&mut p, Some(&net)).is_some());
    assert!(
        p.vehicle.rail_env().is_some(),
        "a network keeps it on its rails"
    );

    assert!(driven_on(&mut p, None).is_none());
    assert!(p.vehicle.rail_env().is_none(), "no rail network");

    on_rails(&mut p);
    p.rail_bound = false;
    assert!(driven_on(&mut p, Some(&net)).is_none());
    assert!(p.vehicle.rail_env().is_none(), "not rail-bound");

    on_rails(&mut p);
    p.rail_bound = true;
    assert!(attach_or_off(&mut p, &net).is_none());
    assert!(p.vehicle.rail_env().is_none(), "no track within reach");
}

/// A tram moved across the map waits for the tracks there, instead of going onto the ones of
/// the place it left, the only ones read so far (#5038).
#[test]
fn a_tram_moved_far_away_waits_for_the_tracks_there() {
    let mut p = crate::spawn::test_player(
        crate::schedule::tests::script_test_vehicle("", "", ""),
        vec![],
    );
    p.rail_bound = true;
    let track = |x: f64| {
        let pts = vec![DVec3::new(x, 0.0, 0.0), DVec3::new(x, 200.0, 0.0)];
        omsi_sim::traffic::LaneBuilder::polyline(pts, LaneKind::Rail, 1.435)
    };
    let mut net = Network {
        lanes: vec![track(0.0)],
        prev: vec![vec![]],
        ..Default::default()
    };
    p.vehicle.position = DVec3::new(2000.0, 100.0, 0.0);
    placed(&mut p, 0.0);
    let there = omsi_sim::world_data::tile_key(2000.0, 100.0);
    assert!(waits_for_track(&p, &net, |t| t == there));
    net.lanes.push(track(2003.0));
    net.prev.push(vec![]);
    let beside = (there.0 + 1, there.1);
    assert!(!waits_for_track(&p, &net, |t| t == beside));
    assert_eq!(attach_or_off(&mut p, &net).map(|r| r.lane), Some(1));
}
