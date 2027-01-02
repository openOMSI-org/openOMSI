use crate::ai_traffic::laws::TrafficLaws;

use super::*;

const LAWS: TrafficLaws = TrafficLaws {
    let_bus_out: false,
    turn_on_red: false,
    all_way_stop: false,
    default_speed_limit_kmh: 50.0,
    speeding_tolerance_kmh: 0.0,
    speeding_tolerance_percentage: 0.0,
    uncapped: true,
};

fn straight(x: f64, y0: f64, y1: f64, id: i64, tile: (i32, i32)) -> Lane {
    let mut l = LaneBuilder::polyline(
        vec![DVec3::new(x, y0, 0.0), DVec3::new(x, y1, 0.0)],
        LaneKind::Street,
        3.0,
    );
    l.key = Some(LaneKey { tile, id, path: 0 });
    l.source = 1;
    l
}

#[test]
fn extend_links_like_link() {
    let all = vec![
        straight(0.0, 0.0, 100.0, 1, (0, 0)),
        straight(0.0, 100.0, 200.0, 2, (0, 0)),
        straight(0.0, 200.0, 300.0, 3, (0, 1)),
        straight(0.0, 300.0, 400.0, 4, (0, 1)),
    ];
    let mut whole = Network {
        lanes: all.clone(),
        ..Default::default()
    };
    whole.link(1.5);
    let mut grown = Network {
        lanes: all[..2].to_vec(),
        ..Default::default()
    };
    grown.link(1.5);
    let r = grown.extend(all[2..].to_vec(), 1.5);
    assert_eq!(r, 2..4);
    for i in 0..4 {
        assert_eq!(grown.lanes[i].next, whole.lanes[i].next, "lane {i}");
        assert_eq!(grown.prev[i], whole.prev[i], "lane {i}");
    }
    assert_eq!(grown.reach, whole.reach);
    assert_eq!(grown.crossings.len(), 4);
    assert_eq!(
        grown.find(
            LaneKey {
                tile: (0, 1),
                id: 3,
                path: 0
            },
            None
        ),
        Some(2)
    );
    assert_eq!(
        grown
            .nearest_lane(DVec3::new(0.5, 350.0, 0.0), LaneKind::Street)
            .map(|n| n.0),
        Some(3)
    );
}

#[test]
fn copies_of_a_short_lane_do_not_lead_into_each_other() {
    for light in [None, Some((0, 0))] {
        let mut short = straight(0.0, 10.0, 11.0, 2, (0, 0));
        short.traffic_light = light;
        let mut net = Network {
            lanes: vec![
                straight(0.0, 0.0, 10.0, 1, (0, 0)),
                short.clone(),
                short,
                straight(0.0, 11.0, 21.0, 3, (0, 0)),
            ],
            ..Default::default()
        };
        net.link(1.5);

        assert!(net.lanes[0].next.contains(&1) && net.lanes[0].next.contains(&2));
        assert_eq!(net.lanes[1].next, vec![3]);
        assert_eq!(net.lanes[2].next, vec![3]);
    }
}

#[test]
fn links_do_not_skip_signalized_segments() {
    let mut signal = straight(0.0, 10.0, 11.0, 2, (0, 0));
    signal.traffic_light = Some((0, 0));
    let mut net = Network {
        lanes: vec![
            straight(0.0, 0.0, 10.0, 1, (0, 0)),
            signal,
            straight(0.0, 11.0, 21.0, 3, (0, 0)),
        ],
        ..Default::default()
    };
    net.link(1.5);

    assert_eq!(net.lanes[0].next, vec![1]);
    assert_eq!(net.lanes[1].next, vec![2]);
    assert_eq!(net.prev[2], vec![1]);
}

#[test]
fn cars_keep_direct_link_around_bus_only_signalized_lane() {
    let mut bus_only_signal = straight(0.0, 10.0, 11.0, 2, (0, 0));
    bus_only_signal.traffic_light = Some((0, 0));
    bus_only_signal.no_cars = true;
    bus_only_signal.rule_bus = true;
    let mut net = Network {
        lanes: vec![
            straight(0.0, 0.0, 10.0, 1, (0, 0)),
            bus_only_signal,
            straight(0.0, 11.0, 21.0, 3, (0, 0)),
        ],
        ..Default::default()
    };
    net.link(1.5);

    assert!(!net.lanes[1].allows(0), "the signalized lane excludes cars");
    assert!(net.lanes[1].allows(2), "the signalized lane allows buses");
    assert!(
        net.lanes[0].next.contains(&2),
        "cars retain the direct route"
    );
    assert!(
        net.lanes[0].next.contains(&1),
        "the bus route remains available"
    );
}

#[test]
fn extending_with_a_signalized_segment_removes_the_existing_bypass_link() {
    let before = vec![
        straight(0.0, 0.0, 10.0, 1, (0, 0)),
        straight(0.0, 11.0, 21.0, 3, (0, 0)),
    ];
    let mut grown = Network {
        lanes: before.clone(),
        ..Default::default()
    };
    grown.link(1.5);
    assert_eq!(grown.lanes[0].next, vec![1]);

    let mut signal = straight(0.0, 10.0, 11.0, 2, (0, 1));
    signal.traffic_light = Some((0, 0));
    grown.extend(vec![signal.clone()], 1.5);

    let mut whole = Network {
        lanes: vec![before[0].clone(), signal, before[1].clone()],
        ..Default::default()
    };
    whole.link(1.5);
    let keys = |net: &Network, lanes: &[usize]| {
        let mut keys: Vec<_> = lanes
            .iter()
            .map(|&i| {
                let key = net.lanes[i].key.unwrap();
                (key.tile, key.id, key.path)
            })
            .collect();
        keys.sort_unstable();
        keys
    };
    for (grown_i, lane) in grown.lanes.iter().enumerate() {
        let whole_i = whole
            .find(lane.key.unwrap(), None)
            .expect("same lane in whole network");
        assert_eq!(
            keys(&grown, &grown.lanes[grown_i].next),
            keys(&whole, &whole.lanes[whole_i].next),
            "next links for {:?}",
            lane.key
        );
        assert_eq!(
            keys(&grown, &grown.prev[grown_i]),
            keys(&whole, &whole.prev[whole_i]),
            "previous links for {:?}",
            lane.key
        );
        assert_eq!(
            grown.reach[grown_i], whole.reach[whole_i],
            "reach for {:?}",
            lane.key
        );
    }
    assert_eq!(grown.lanes[0].next, vec![2]);
    assert_eq!(grown.lanes[2].next, vec![1]);
}

#[test]
fn short_road_choices_progress_without_changing_linking_or_reach() {
    for heading in [0.0, 129.0, 309.0] {
        let mut p = DVec3::new(-1200.0, -600.0, 20.0);
        let mut all = Vec::new();
        for length in [30.0, 0.47, 1.0, 25.0] {
            let lane = LaneBuilder::arc(
                p,
                heading,
                length,
                0.0,
                length * 0.05,
                LaneKind::Street,
                3.0,
            );
            p = lane.end();
            all.push(lane);
        }
        let mut whole = Network {
            lanes: all.clone(),
            ..Default::default()
        };
        whole.link(1.5);
        for i in 0..3 {
            assert!(
                whole.lanes[i].next.contains(&(i + 1)),
                "missing forward joint {i}"
            );
            let mut driver = AiState::new(i, 0.0, 7, &LAWS);
            assert!(
                driver.choose_after(&whole, i, &[]).is_some_and(|j| j > i),
                "backward choice {i}"
            );
        }
        assert!(whole.lanes[3].next.is_empty());
        assert!(
            whole.lanes[2].next.contains(&1),
            "original graph must be preserved"
        );
        assert_eq!(whole.reach[0], REACH_MAX);
        // Both new->old and old->new joins must use the same test as link().
        for split in 1..all.len() {
            let mut grown = Network {
                lanes: all[..split].to_vec(),
                ..Default::default()
            };
            grown.link(1.5);
            grown.extend(all[split..].to_vec(), 1.5);
            for i in 0..all.len() {
                let mut got = grown.lanes[i].next.clone();
                let mut want = whole.lanes[i].next.clone();
                got.sort_unstable();
                want.sort_unstable();
                assert_eq!(got, want, "heading {heading}, split {split}, lane {i}");
            }
            assert_eq!(grown.reach, whole.reach);
            let mut driver = AiState::new(2, 0.0, 7, &LAWS);
            assert_eq!(driver.choose_after(&grown, 2, &[]), Some(3));
        }
    }
}

#[test]
fn short_forward_paths_keep_gaps_and_overlapping_starts() {
    for heading in [0.0, 129.0, 309.0] {
        let a = LaneBuilder::arc(DVec3::ZERO, heading, 30.0, 0.0, 0.0, LaneKind::Street, 3.0);
        for gap in [-0.4, 0.0, 0.4] {
            let start = a.end() + heading_dir(heading).extend(0.0) * gap;
            let b = LaneBuilder::arc(start, heading, 1.0, 0.0, 0.0, LaneKind::Street, 3.0);
            let mut net = Network {
                lanes: vec![a.clone(), b],
                ..Default::default()
            };
            net.link(1.5);
            assert_eq!(net.lanes[0].next, vec![1], "heading {heading}, gap {gap}");
            let mut driver = AiState::new(0, 0.0, 7, &LAWS);
            assert_eq!(driver.choose_after(&net, 0, &[]), Some(1));
        }
        // A sharp, short turn can end behind its entry tangent. When its start
        // is the joint itself, it has not been passed and remains a valid path.
        let turn = LaneBuilder::arc(a.end(), heading, 1.0, 0.3, 0.0, LaneKind::Street, 3.0);
        let mut net = Network {
            lanes: vec![a, turn],
            ..Default::default()
        };
        net.link(1.5);
        assert_eq!(
            net.lanes[0].next,
            vec![1],
            "short turn at heading {heading}"
        );
        let mut driver = AiState::new(0, 0.0, 7, &LAWS);
        assert_eq!(driver.choose_after(&net, 0, &[]), Some(1));
    }
}

#[test]
fn short_merge_paths_and_nonroad_connections_keep_their_existing_links() {
    // Two approaches end together. The short approach starts behind the long
    // one's endpoint, but there is no return link and no two-path routing cycle.
    let a = straight(0.0, 0.0, 30.0, 1, (0, 0));
    let b = straight(0.0, 29.0, 29.999, 2, (0, 0));
    let mut net = Network {
        lanes: vec![a, b],
        ..Default::default()
    };
    net.link(1.5);
    assert_eq!(net.lanes[0].next, vec![1]);
    assert!(net.lanes[1].next.is_empty());
    let mut driver = AiState::new(0, 0.0, 7, &LAWS);
    assert_eq!(driver.choose_after(&net, 0, &[]), Some(1));

    // Short paths whose ends are near each other but do not have the inverse
    // join also retain their connection.
    let mut net = Network {
        lanes: vec![
            straight(0.0, 0.0, 1.4, 1, (0, 0)),
            straight(1.4, 0.9, 1.2, 2, (0, 0)),
        ],
        ..Default::default()
    };
    net.link(1.5);
    assert_eq!(net.lanes[0].next, vec![1]);
    assert!(net.lanes[1].next.is_empty());
    let mut driver = AiState::new(0, 0.0, 7, &LAWS);
    assert_eq!(driver.choose_after(&net, 0, &[]), Some(1));

    for kind in [LaneKind::Sidewalk, LaneKind::Rail, LaneKind::Air] {
        let mut all = vec![
            straight(0.0, 0.0, 0.47, 1, (0, 0)),
            straight(0.0, 0.47, 1.47, 2, (0, 1)),
        ];
        for l in &mut all {
            l.kind = kind;
        }
        let mut net = Network {
            lanes: all.clone(),
            ..Default::default()
        };
        net.link(1.5);
        assert_eq!(net.lanes[0].next, vec![1]);
        assert_eq!(net.lanes[1].next, vec![0]);
        let mut driver = AiState::new(1, 0.0, 7, &LAWS);
        assert_eq!(driver.choose_after(&net, 1, &[]), Some(0));
        let mut grown = Network::default();
        grown.extend(all[..1].to_vec(), 1.5);
        grown.extend(all[1..].to_vec(), 1.5);
        assert_eq!(grown.lanes[0].next, net.lanes[0].next);
        assert_eq!(grown.lanes[1].next, net.lanes[1].next);
    }
}

#[test]
fn start_grid_tracks_added_lanes_in_map_order() {
    let first = vec![
        straight(0.0, 0.0, 100.0, 1, (0, 0)),
        straight(300.0, 0.0, 100.0, 2, (1, 0)),
    ];
    let mut net = Network {
        lanes: first,
        ..Default::default()
    };
    net.link(1.5);
    let near = |net: &Network| {
        net.lanes_starting_near(DVec3::ZERO, 60.0)
            .into_iter()
            .filter(|&i| net.lanes[i].start().truncate().length() < 60.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(near(&net), vec![0]);
    net.extend(vec![straight(25.0, 0.0, 100.0, 3, (0, 1))], 1.5);
    assert_eq!(near(&net), vec![0, 2]);
}

#[test]
fn added_lanes_only_change_reach_of_their_predecessors() {
    let old = vec![
        straight(0.0, 0.0, 100.0, 1, (0, 0)),
        straight(0.0, 100.0, 200.0, 2, (0, 0)),
        straight(500.0, 0.0, 100.0, 3, (2, 0)),
    ];
    let extra = vec![straight(0.0, 200.0, 300.0, 4, (0, 1))];
    let mut grown = Network {
        lanes: old.clone(),
        ..Default::default()
    };
    grown.link(1.5);
    let distant_reach = grown.reach[2];
    grown.extend(extra.clone(), 1.5);
    let mut whole = Network {
        lanes: old.into_iter().chain(extra).collect(),
        ..Default::default()
    };
    whole.link(1.5);
    assert_eq!(grown.reach, whole.reach);
    assert_eq!(grown.reach[2], distant_reach);
}

#[test]
fn lane_cells_once_each_in_the_order_reached() {
    // (there and back: the cells of the way back are already listed)
    let back = LaneBuilder::polyline(
        vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(0.0, 120.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
        ],
        LaneKind::Street,
        3.0,
    );
    assert_eq!(Network::lane_cells(&back), vec![(0, 0), (0, 1), (0, 2)]);
    // a path drawn 1000 km long (GPM's TCSP8.sco has one): every cell once
    let cells = Network::lane_cells(&straight(10.0, 0.0, -1_000_000.0, 1, (0, 0)));
    assert_eq!(cells.len(), 20_001);
    assert_eq!((cells[0], cells[20_000]), ((0, 0), (0, -20_000)));
}

/// The traffic is put on the pieces of lane within its radius, wherever their lanes start
/// (#3518): a long road whose lane begins far behind the player is in range where it runs
/// past, a lane running out of range is in range only up to where it leaves, a lane that
/// comes back gives two pieces, and a lane elsewhere none.
#[test]
fn lane_spans_within_are_where_the_lanes_run() {
    let p = |x: f64, y: f64| DVec3::new(x, y, 0.0);
    let lanes = vec![
        straight(0.0, -500.0, 500.0, 1, (0, 0)),
        straight(20.0, 0.0, 1000.0, 2, (0, 0)),
        straight(1000.0, 0.0, 100.0, 3, (0, 0)),
        LaneBuilder::polyline(
            vec![
                p(-1000.0, 0.0),
                p(1000.0, 0.0),
                p(1000.0, 100.0),
                p(-1000.0, 100.0),
            ],
            LaneKind::Street,
            3.0,
        ),
        // (far off, and long enough that the grid is looked in rather than every lane)
        straight(5000.0, 0.0, 10_000.0, 5, (0, 0)),
        straight(-20.0, 0.0, 300.0, 6, (0, 0)),
    ];
    let check = |net: &Network| {
        let spans = net.lane_spans_within(DVec3::ZERO, 400.0);
        let of = |i: usize| -> Vec<(f32, f32)> {
            spans
                .iter()
                .filter(|s| s.0 == i)
                .map(|s| (s.1, s.2))
                .collect()
        };
        let near = |got: Vec<(f32, f32)>, want: &[(f32, f32)]| {
            got.len() == want.len()
                && got
                    .iter()
                    .zip(want)
                    .all(|(g, w)| (g.0 - w.0).abs() < 0.1 && (g.1 - w.1).abs() < 0.1)
        };
        assert!(near(of(0), &[(100.0, 900.0)]), "{:?}", of(0));
        let edge = (400.0f32 * 400.0 - 20.0 * 20.0).sqrt();
        assert!(near(of(1), &[(0.0, edge)]), "{:?}", of(1));
        assert!(of(2).is_empty(), "{:?}", of(2));
        let x = (400.0f32 * 400.0 - 100.0 * 100.0).sqrt();
        assert!(
            near(of(3), &[(600.0, 1400.0), (3100.0 - x, 3100.0 + x)]),
            "{:?}",
            of(3)
        );
        assert!(of(4).is_empty(), "{:?}", of(4));
        assert!(near(of(5), &[(0.0, 300.0)]), "{:?}", of(5));
    };
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    // (the same with and without the grid)
    check(&net);
    net.link(1.5);
    assert!(net.grid.len() * 2 > 17 * 17, "{} cells", net.grid.len());
    check(&net);
}

/// Points as a map lays them over a junction (#5038): 1 m of track with a light for each
/// way, both on the same metre, and the fork after them in the junction itself.
#[test]
fn signalized_points_laid_on_one_another_lead_on_to_the_fork() {
    let rail = |id: i64, path: u16, to: DVec3, from: DVec3, light: bool| {
        let mut l = LaneBuilder::polyline(vec![from, to], LaneKind::Rail, 1.435);
        l.key = Some(LaneKey {
            tile: (0, 0),
            id,
            path,
        });
        l.source = 2;
        l.traffic_light = light.then_some((0, path as usize));
        l
    };
    let at = |x: f64, y: f64| DVec3::new(x, y, 0.0);
    let all = vec![
        rail(1, 0, at(0.0, 10.0), at(0.0, 0.0), false),
        rail(1, 1, at(0.0, 30.0), at(0.0, 11.0), false),
        rail(1, 2, at(3.0, 30.0), at(0.0, 11.0), false),
        rail(2, 0, at(0.0, 11.0), at(0.0, 10.0), true),
        rail(2, 1, at(0.0, 11.0), at(0.0, 10.0), true),
    ];
    let mut whole = Network {
        lanes: all.clone(),
        ..Default::default()
    };
    whole.link(1.5);
    // the same with the points streamed in after the junction
    let mut grown = Network {
        lanes: all[..3].to_vec(),
        ..Default::default()
    };
    grown.link(1.5);
    grown.extend(all[3..].to_vec(), 1.5);

    for (how, net) in [("whole", &whole), ("grown", &grown)] {
        let next = |i: usize| {
            let mut n = net.lanes[i].next.clone();
            n.sort_unstable();
            n
        };
        assert_eq!(next(0), [3, 4], "{how}: onto the points");
        assert_eq!(next(3), [1, 2], "{how}: from the first way to the fork");
        assert_eq!(next(4), [1, 2], "{how}: from the second way to the fork");
    }
}

/// A motorway whose fast and slip lanes are closed, with open splines laid on them (#5544):
/// the road's own lanes, side by side, take the traffic back, also where the pieces differ in
/// length. A closed lane with nothing on it stays closed, and so does one only covered in part.
#[test]
fn a_closed_lane_with_an_open_spline_laid_on_it_takes_the_traffic_back() {
    let lane = |x: f64, (y0, y1): (f64, f64), id: i64, path: u16, density: f32| {
        let mut l = straight(x, y0, y1, id, (0, 0));
        l.key.as_mut().unwrap().path = path;
        l.offset = x as f32;
        l.density = density;
        l.speed_limit_kmh = if density > 0.0 {
            Some(90.0)
        } else {
            Some(50.0)
        };
        l
    };
    let mut road = Vec::new();
    for (id, along) in [(1, (0.0, 40.0)), (2, (40.0, 80.0)), (3, (80.0, 180.0))] {
        road.push(lane(4.25, along, id, 0, 0.0));
        road.push(lane(7.75, along, id, 1, 3.0));
        road.push(lane(11.375, along, id, 2, 0.0));
        road.push(lane(14.9, along, id, 3, 0.0));
    }
    let laid = vec![
        lane(4.25, (0.0, 100.0), 10, 0, 3.0),
        lane(4.25, (100.0, 140.0), 11, 0, 3.0),
        lane(4.25, (140.0, 180.0), 12, 0, 3.0),
        lane(11.375, (0.0, 80.0), 13, 0, 2.0),
        lane(11.375, (80.0, 150.0), 14, 0, 2.0),
    ];
    let all = road.iter().chain(&laid).cloned();
    let (near, far): (Vec<Lane>, Vec<Lane>) = all.partition(|l| l.start().y < 80.0);
    for (a, b) in [
        (road.clone(), laid.clone()),
        (laid, road),
        (near.clone(), far.clone()),
        (far, near),
    ] {
        let older = a.len();
        let mut net = Network {
            lanes: a,
            ..Default::default()
        };
        net.link(1.5);
        net.extend(b, 1.5);
        assert!(!net.reopened.is_empty() && net.reopened.iter().all(|&l| l < older));
        let density = |id: i64, path: u16| {
            let is = |l: &&Lane| l.key.is_some_and(|k| (k.id, k.path) == (id, path));
            let l = net.lanes.iter().find(is).unwrap();
            assert_eq!(
                l.speed_limit_kmh.map_or_default(|v| v > 60.0),
                l.density > 0.0 || id > 9
            );
            l.density
        };
        assert_eq!(
            [1, 2, 3].map(|id| density(id, 0)),
            [3.0; 3],
            "the fast lane"
        );
        assert_eq!([10, 11, 12].map(|id| density(id, 0)), [0.0; 3]);
        assert_eq!(
            [1, 2, 3].map(|id| density(id, 2)),
            [2.0, 2.0, 0.0],
            "the slip lane"
        );
        assert_eq!([13, 14].map(|id| density(id, 0)), [0.0, 2.0]);
        assert_eq!(
            [1, 2, 3].map(|id| density(id, 3)),
            [0.0; 3],
            "nothing on it"
        );
    }
}

/// Two lone lanes on one another, one of them closed: nothing to gain, nothing changes.
#[test]
fn a_closed_lane_without_a_neighbour_stays_closed() {
    for closed_first in [true, false] {
        let mut lanes = vec![
            straight(0.0, 0.0, 100.0, 1, (0, 0)),
            straight(0.0, 0.0, 100.0, 2, (0, 0)),
        ];
        lanes[usize::from(!closed_first)].density = 0.0;
        let before: Vec<f32> = lanes.iter().map(|l| l.density).collect();
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.link(1.5);
        let after: Vec<f32> = net.lanes.iter().map(|l| l.density).collect();
        assert_eq!(after, before);
    }
}

#[test]
fn a_lane_beside_one_that_turns_off_is_dropped_only_where_the_map_ahead_is_loaded() {
    let ends_at = |y: f64| {
        let turns = [(3.5, y - 90.0), (3.5, y + 12.0), (90.0, y + 14.0)];
        let mut beside = LaneBuilder::polyline(
            turns.map(|(x, y)| DVec3::new(x, y, 0.0)).to_vec(),
            LaneKind::Street,
            3.0,
        );
        beside.key = Some(LaneKey {
            tile: (0, 0),
            id: 2,
            path: 0,
        });
        let mut net = Network {
            lanes: vec![straight(0.0, y - 90.0, y, 1, (0, 0)), beside],
            ..Default::default()
        };
        net.link(1.5);
        net
    };
    assert!(ends_at(200.0).is_dropped(0));
    let mut edge = ends_at(300.0);
    assert!(!edge.is_dropped(0));
    edge.extend(vec![straight(200.0, 310.0, 500.0, 3, (0, 1))], 1.5);
    assert!(edge.is_dropped(0));
}

#[test]
fn a_lane_that_ends_is_dropped_once_the_next_tile_brings_one_beside_it() {
    let mut old = vec![
        straight(0.0, 0.0, 100.0, 1, (0, 0)),
        straight(3.5, 0.0, 100.0, 2, (0, 0)),
    ];
    // (so many that only what leads into the new tile is worked out again)
    old.extend((0..10).map(|k| straight(500.0 + 50.0 * k as f64, 0.0, 100.0, 10 + k, (2, 0))));
    let mut net = Network {
        lanes: old,
        ..Default::default()
    };
    net.link(1.5);
    assert!(!net.is_dropped(0));
    net.extend(vec![straight(3.5, 100.0, 300.0, 3, (0, 1))], 1.5);
    assert!(net.is_dropped(0));
}
