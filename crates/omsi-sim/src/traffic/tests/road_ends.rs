use super::*;
use std::sync::Arc;

#[test]
fn a_driver_with_a_choice_keeps_out_of_a_dead_end() {
    // a lane that forks: one way ends after 50 m, the other runs round a long loop
    let a = LaneBuilder::arc(DVec3::ZERO, 0.0, 30.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let dead = LaneBuilder::arc(
        DVec3::new(0.0, 30.0, 0.0),
        10.0,
        50.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let on = LaneBuilder::arc(
        DVec3::new(0.0, 30.0, 0.0),
        350.0,
        700.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let mut net = Network {
        lanes: vec![a, dead, on],
        ..Default::default()
    };
    net.link(1.5);
    assert_eq!(net.lanes[0].next.len(), 2);
    assert!(net.reach[1] < DEAD_END && net.reach[0] >= DEAD_END && net.reach[2] >= DEAD_END);
    for seed in 1..40 {
        let mut car = AiState::new(0, 0.0, seed, &LAWS);
        car.plan_next(&net);
        assert_eq!(car.planned_next, Some(2), "seed {seed}");
    }
}

#[test]
fn a_road_that_leaves_the_map_out_of_sight_gets_its_share() {
    let street =
        |a, heading, length| LaneBuilder::arc(a, heading, length, 0., 0., LaneKind::Street, 3.);
    let fork = street(DVec3::ZERO, 0., 30.);
    let edge = street(fork.end(), 345., 490.);
    let on = street(fork.end(), 15., 700.);
    let mut net = Network {
        lanes: vec![fork, edge, on],
        ..Default::default()
    };
    net.link(1.5);
    let to_edge = |net: &Network| {
        let way = |seed: u64| AiState::new(0, 0., seed * 7919, &LAWS).choose_after(net, 0, &[]);
        (1..101).filter(|&seed| way(seed) == Some(1)).count()
    };
    // (the tile the road ends on is not loaded yet, then it is not on the map)
    net.map_tiles = Some(Arc::new([(0, 0), (-1, 1)].into_iter().collect()));
    net.compute_reach();
    assert_eq!(to_edge(&net), 0);
    // (loaded with a street on it, then with none)
    net.lanes[1].key = Some(LaneKey {
        tile: (-1, 1),
        id: 1,
        path: 0,
    });
    net.tiles_loaded(&[(-1, 1)]);
    assert_eq!(to_edge(&net), 0);
    net.lanes[1].key = None;
    net.tiles_loaded(&[(-1, 1)]);
    assert!((25..75).contains(&to_edge(&net)), "{}", to_edge(&net));
    net.map_tiles = Some(Arc::new([(0, 0), (-1, 0)].into_iter().collect()));
    net.compute_reach();
    assert!((25..75).contains(&to_edge(&net)), "{}", to_edge(&net));
    assert!(net.can_pull_out(1, 400.) && !net.can_pull_out(1, 440.));
    net.mark_visible_ends(|p| p.x < 0.);
    assert_eq!(to_edge(&net), 0);
    // a tile comes in before the next look
    net.extend(vec![street(DVec3::new(200., 0., 0.), 0., 100.)], 1.5);
    net.compute_reach();
    assert_eq!(to_edge(&net), 0);
}

#[test]
fn road_end_keeps_parked_cars_off_short_or_visible_exits() {
    let side = LaneBuilder::arc(DVec3::ZERO, 0., 50., 0., 0., LaneKind::Street, 3.);
    let end = LaneBuilder::arc(side.end(), 0., 470., 0., 0., LaneKind::Street, 3.);
    let mut net = Network {
        lanes: vec![side, end],
        ..Default::default()
    };
    net.link(1.5);
    assert!(net.can_pull_out(0, 5.));
    assert!(!net.can_pull_out(0, 40.));
    assert!(!net.can_pull_out(1, 10.));
    net.mark_visible_ends(|_| true);
    assert!(!net.can_pull_out(0, 5.));
    net.mark_visible_ends(|_| false);
    net.lanes[0].density = 0.0;
    assert!(!net.can_pull_out(0, 5.));
}

#[test]
fn a_parked_car_needs_room_from_its_position_on_a_long_lane() {
    let side = LaneBuilder::arc(DVec3::ZERO, 0., 700., 0., 0., LaneKind::Street, 3.);
    let end = LaneBuilder::arc(side.end(), 0., 400., 0., 0., LaneKind::Street, 3.);
    let mut net = Network {
        lanes: vec![side, end],
        ..Default::default()
    };
    net.link(1.5);
    assert!(net.can_pull_out(0, 590.));
    assert!(!net.can_pull_out(0, 620.));
    net.lanes[1].no_cars = true;
    net.compute_reach();
    assert!(!net.can_pull_out(0, 590.));
}

#[test]
fn two_short_exits_keep_an_unseen_way_out_and_reopen_when_the_camera_moves() {
    let street =
        |a, heading, length| LaneBuilder::arc(a, heading, length, 0., 0., LaneKind::Street, 3.);
    let fork = street(DVec3::ZERO, 0., 30.);
    let side = street(fork.end(), 15., 20.);
    let end = street(side.end(), 15., 60.);
    let other = street(fork.end(), 345., 140.);
    let mut net = Network {
        lanes: vec![fork, side, end, other],
        ..Default::default()
    };
    net.link(1.5);
    let reach = net.reach.clone();
    assert!(reach.iter().all(|&r| r < DEAD_END));
    net.mark_visible_ends(|p| p.x > 0.);
    assert_eq!(net.visible_end, [false, true, true, false]);
    for seed in 1..20 {
        assert_eq!(
            AiState::new(0, 0., seed, &LAWS).choose_after(&net, 0, &[]),
            Some(3)
        );
    }
    // A car already beyond the fork may still proceed and a bus may
    // still take its scheduled turn.
    assert_eq!(
        AiState::new(1, 0., 5, &LAWS).choose_after(&net, 1, &[]),
        Some(2)
    );
    assert_eq!(net.lanes[0].next.len(), 2);
    net.mark_visible_ends(|_| true);
    assert!(net.leads_to_visible_end(0));
    net.mark_visible_ends(|p| p.x < 0.);
    assert_eq!(net.visible_end, [false, false, false, true]);
    assert_eq!(
        AiState::new(0, 0., 5, &LAWS).choose_after(&net, 0, &[]),
        Some(1)
    );
    assert_eq!(net.reach, reach);
}
