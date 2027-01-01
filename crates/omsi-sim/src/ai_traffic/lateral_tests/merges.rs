use super::*;

#[test]
fn a_lane_ending_beyond_the_reach_cap_still_requires_a_merge() {
    let f = Fixture::new();
    for (extra, expected) in [(0., None), (100., Some(80.))] {
        let lanes = vec![street(0., 0., 0., 700.), street(3.5, 0., 0., 700. + extra)];
        let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
        add_car(&mut t, &f, 0, 620., 0x102, Some(8.));
        assert_eq!(t.closing_ahead(0), expected);
    }
}

#[test]
fn a_car_does_not_move_into_a_turning_lane_where_the_loaded_road_ends() {
    let f = Fixture::new();
    // Lane 1 beside the car turns off to the right, lane 2 is its own way on. Beside the end of
    // that: an oncoming lane, one that ends soon and one that turns off there.
    let turn = |x: f64, y: f64, radius: f64| {
        let start = DVec3::new(x, y, 0.);
        LaneBuilder::arc(start, 0., 39.27, radius, 0., LaneKind::Street, 3.)
    };
    let lanes = vec![
        street(0., 0., 0., 60.),
        street(3.5, 0., 0., 60.),
        street(0., 60., 0., 80.),
        turn(3.5, 60., 25.),
        street(28.5, 85., 90., 400.),
        street(-3.5, 400., 180., 400.),
        street(3.5, 130., 0., 25.),
        turn(-3.5, 140., -25.),
        street(-28.5, 165., 270., 400.),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    assert_eq!(
        (&t.net.lanes[3].next, &t.net.lanes[7].next),
        (&vec![4], &vec![8])
    );
    let id = add_car(&mut t, &f, 0, 10., 0x102, Some(14.));
    assert_eq!(t.closing_ahead(0), None);
    while car(&t, id).unwrap().state.lane == 0 {
        t.tick(DT, None);
        let st = &car(&t, id).unwrap().state;
        assert!(st.change.is_none() && !st.emergency, "at {:.0} m", st.s);
    }
}

#[test]
fn a_lane_change_leaves_braking_room_on_both_sides() {
    let f = Fixture::new();
    let mut t = traffic(&f, closing_outer_lanes());
    let us = add_car(&mut t, &f, 0, 70.0, 0x111, Some(14.0));
    let other = add_car(&mut t, &f, 1, 100.0, 0x222, Some(0.0));
    let at = |s| super::super::tick::ByLane::from([(1, vec![(1, s, 0.0, false)])]);
    assert!(!t.traffic_lets_in(0, 1, 70.0, &at(100.0)));
    car_mut(&mut t, other).state.speed = 14.0;
    assert!(t.traffic_lets_in(0, 1, 70.0, &at(100.0)));
    car_mut(&mut t, us).state.speed = 5.0;
    assert!(!t.traffic_lets_in(0, 1, 70.0, &at(35.0)));
    assert!(t.traffic_lets_in(0, 1, 70.0, &at(5.0)));
}

#[test]
fn stopped_drivers_agree_who_goes_first_at_a_shallow_merge() {
    let f = Fixture::new();
    let lanes = vec![
        street(0.0, 0.0, 0.0, 16.0),
        LaneBuilder::polyline(
            vec![DVec3::new(3.2, 0.0, 0.0), DVec3::new(0.0, 16.0, 0.0)],
            LaneKind::Street,
            3.0,
        ),
        street(0.0, 16.0, 0.0, 1000.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[]));
    let a = add_car(&mut t, &f, 0, 2.6, 0x111, Some(0.0));
    let b = add_car(&mut t, &f, 1, 2.6, 0x222, Some(0.0));
    for (lane, id) in [a, b].into_iter().enumerate() {
        set_route(&mut t, id, vec![lane, 2], 2.6);
        car_mut(&mut t, id).state.speed = 0.0;
    }
    let lanes = super::super::tick::ByLane::from([
        (0, vec![(0, 2.6, 0.0, false)]),
        (1, vec![(1, 2.6, 0.0, false)]),
    ]);
    let waiting = |t: &TrafficSim, i| {
        t.obstacle_ahead(i, 50.0, &lanes, &Default::default())
            .is_some()
    };
    let order = (waiting(&t, 0), waiting(&t, 1));
    assert_ne!(order.0, order.1, "one driver must lead and one must wait");
    for c in &mut t.cars {
        c.light_hold = true;
        c.light_at = Some(40.);
    }
    assert_eq!(
        (waiting(&t, 0), waiting(&t, 1)),
        order,
        "red beyond the merge"
    );
    for c in &mut t.cars {
        c.light_at = Some(1.0);
    }
    assert!(!waiting(&t, 0) && !waiting(&t, 1), "red before the taper");
    for c in &mut t.cars {
        c.light_hold = false;
        c.light_at = None;
        c.yielding = true;
        c.wait_at = Some(40.);
    }
    assert_eq!(
        (waiting(&t, 0), waiting(&t, 1)),
        order,
        "yield beyond the merge"
    );
    for c in &mut t.cars {
        c.yielding = false;
        c.wait_at = None;
    }
    for _ in 0..(18.0 / DT) as usize {
        t.tick(DT, None);
        assert_eq!(any_overlap(&t, 0.1), None, "overlap at {:.2}", t.time);
    }
    for id in [a, b] {
        assert_eq!(car(&t, id).unwrap().state.lane, 2);
    }
}

#[test]
fn the_longer_wait_behind_a_car_already_in_the_taper_does_not_reverse_merge_order() {
    let f = Fixture::new();
    let lanes = vec![
        street(0., 0., 0., 16.),
        LaneBuilder::polyline(
            vec![DVec3::new(3.2, 0., 0.), DVec3::new(0., 16., 0.)],
            LaneKind::Street,
            3.,
        ),
        street(0., 16., 0., 1000.),
    ];
    let mut t = traffic(&f, net_of(lanes, &[]));
    let back = add_car(&mut t, &f, 0, 2.6, 1, Some(0.));
    let front = add_car(&mut t, &f, 1, 11., 2, Some(0.));
    set_route(&mut t, back, vec![0, 2], 2.6);
    set_route(&mut t, front, vec![1, 2], 11.);
    car_mut(&mut t, back).stand(12.);
    car_mut(&mut t, front).stand(8.);
    let lanes = super::super::tick::ByLane::from([
        (0, vec![(0, 2.6, 0., false)]),
        (1, vec![(1, 11., 0., false)]),
    ]);
    assert!(
        t.obstacle_ahead(1, 50., &lanes, &Default::default())
            .is_none()
    );
    assert!(
        t.obstacle_ahead(0, 50., &lanes, &Default::default())
            .is_some()
    );
}

#[test]
fn a_shallow_taper_keeps_cars_apart_across_short_splines() {
    let f = Fixture::new();
    let mut lanes = Vec::new();
    for step in 0..4 {
        let y = step as f64 * 12.0;
        lanes.push(street(0.0, y, 0.0, 12.0));
        let point = |s: f64| DVec3::new(3.6 * (1.0 - s / 48.0), s, 0.0);
        lanes.push(LaneBuilder::polyline(
            vec![point(y), point(y + 12.0)],
            LaneKind::Street,
            3.0,
        ));
    }
    lanes.push(street(0.0, 48.0, 0.0, 1000.0));
    let mut t = traffic(&f, net_of(lanes, &[]));
    let a = add_car(&mut t, &f, 0, 1.0, 0x111, Some(5.0));
    let b = add_car(&mut t, &f, 1, 1.0, 0x222, Some(5.0));
    for (i, id) in [a, b].into_iter().enumerate() {
        set_route(&mut t, id, vec![i, i + 2, i + 4, i + 6, 8], 1.0);
    }
    for _ in 0..(20.0 / DT) as usize {
        t.tick(DT, None);
        assert_eq!(any_overlap(&t, 0.1), None, "overlap at {:.2}", t.time);
    }
    for id in [a, b] {
        assert_eq!(car(&t, id).unwrap().state.lane, 8);
    }
}

#[test]
fn a_parallel_approach_gives_the_follower_room_to_yield_at_the_taper() {
    let f = Fixture::new();
    let lanes = vec![
        street(0.0, 0.0, 0.0, 60.0),
        street(3.5, 0.0, 0.0, 60.0),
        street(0.0, 60.0, 0.0, 12.0),
        LaneBuilder::polyline(
            vec![DVec3::new(3.5, 60.0, 0.0), DVec3::new(0.0, 72.0, 0.0)],
            LaneKind::Street,
            3.0,
        ),
        street(0.0, 72.0, 0.0, 1000.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[]));
    let a = add_car(&mut t, &f, 1, 26.0, 0x111, Some(10.0));
    let b = add_car(&mut t, &f, 0, 14.0, 0x222, Some(13.0));
    set_route(&mut t, a, vec![1, 3, 4], 26.0);
    set_route(&mut t, b, vec![0, 2, 4], 14.0);
    for c in &mut t.cars {
        c.fresh = 0.0;
    }
    t.tick(DT, None);
    let follower = car(&t, b).unwrap();
    assert_eq!(follower.merge_after, Some(a));
    assert!(follower.why.1 > 35.0, "gap {:?}", follower.why);
    for _ in 0..(15.0 / DT) as usize {
        t.tick(DT, None);
        assert_eq!(any_overlap(&t, 0.1), None);
        assert!(!car(&t, b).unwrap().state.emergency);
        assert_eq!(car(&t, b).unwrap().horn.honks, 0);
    }
    assert_eq!(car(&t, b).unwrap().state.lane, 4);
}

#[test]
fn a_follower_cannot_take_the_lead_before_a_fork_that_rejoins() {
    let f = Fixture::new();
    let mut t = traffic(
        &f,
        net_of(
            vec![
                street(0., 0., 0., 40.),
                street(0., 40., 0., 10.),
                street(0., 50., 0., 12.),
                LaneBuilder::polyline(
                    vec![
                        DVec3::new(0., 50., 0.),
                        DVec3::new(0.6, 56., 0.),
                        DVec3::new(0., 62., 0.),
                    ],
                    LaneKind::Street,
                    3.,
                ),
                street(0., 62., 0., 100.),
            ],
            &[],
        ),
    );
    let back = add_car(&mut t, &f, 0, 24., 101, Some(12.));
    let front = add_car(&mut t, &f, 1, 7., 202, Some(0.));
    set_route(&mut t, back, vec![0, 1, 2, 4], 24.);
    set_route(&mut t, front, vec![1, 3, 4], 7.);
    t.tick(DT, None);
    assert_eq!(car(&t, front).unwrap().lead_car, None);
    assert_eq!(car(&t, back).unwrap().lead_car, Some(front));
}

#[test]
fn mutual_leads_across_short_lane_pieces_release_the_car_in_front() {
    let f = Fixture::new();
    let mut t = traffic(
        &f,
        net_of(
            vec![
                street(0., 0., 0., 40.),
                street(0., 40., 0., 6.),
                street(0., 46., 0., 100.),
            ],
            &[],
        ),
    );
    let back = add_car(&mut t, &f, 0, 20., 101, Some(10.));
    let front = add_car(&mut t, &f, 2, 7., 202, Some(0.));
    set_route(&mut t, back, vec![0, 1, 2], 20.);
    t.cars[0].state.plan_next(&t.net);
    t.cars[0].lead_car = Some(front);
    t.cars[1].lead_car = Some(back);
    t.break_lead_pairs();
    assert_eq!(car(&t, back).unwrap().ignore_lead, None);
    assert_eq!(car(&t, front).unwrap().ignore_lead.map(|v| v.0), Some(back));
}

#[test]
fn uneven_arcs_leading_to_a_short_exit_keep_their_merge_order() {
    let f = Fixture::new();
    let mut lanes = vec![street(0., 0., 0., 80.), street(3.3, 0., 0., 80.)];
    for k in 0..3 {
        lanes.push(street(0., 80. + k as f64 * 6.5, 0., 6.5));
    }
    for (k, x) in [3.3, 3., 2.1, 1.1, 0.32, 0.].windows(2).enumerate() {
        let y = 80. + k as f64 * 3.9;
        lanes.push(LaneBuilder::polyline(
            vec![DVec3::new(x[0], y, 0.), DVec3::new(x[1], y + 3.9, 0.)],
            LaneKind::Street,
            3.,
        ));
    }
    for (n, lane) in lanes.iter_mut().enumerate().skip(2) {
        lane.source = 2;
        lane.key = Some(crate::traffic::LaneKey {
            tile: (0, 0),
            id: 1,
            path: n as u16,
        });
    }
    // One path takes the short link. The other can reach the same exit
    // directly and skips it. Both cars need to see the whole taper.
    lanes.push(street(0., 99.5, 0., 1.45));
    lanes.push(street(0., 100.95, 0., 300.));
    for (va, vb) in [(12., 9.), (9., 12.), (9., 9.)] {
        let mut t = traffic(&f, net_of(lanes.clone(), &[]));
        assert!(t.net.lanes[9].next.contains(&10) && t.net.lanes[9].next.contains(&11));
        let a = add_car(&mut t, &f, 0, 48., 0x111, Some(va));
        let b = add_car(&mut t, &f, 1, 48., 0x222, Some(vb));
        set_route(&mut t, a, vec![0, 2, 3, 4, 10, 11], 48.);
        set_route(&mut t, b, vec![1, 5, 6, 7, 8, 9, 11], 48.);
        for c in &mut t.cars {
            c.fresh = 0.;
        }
        t.tick(DT, None);
        let order = (
            car(&t, a).unwrap().merge_after,
            car(&t, b).unwrap().merge_after,
        );
        assert!(
            order == (Some(b), None) || order == (None, Some(a)),
            "drivers still side by side at the junction approach: {order:?}"
        );
        for _ in 0..(15. / DT) as usize {
            t.tick(DT, None);
            assert_eq!(any_overlap(&t, 0.1), None, "{va} and {vb} at {}", t.time);
        }
        for id in [a, b] {
            assert_eq!(car(&t, id).unwrap().state.lane, 11);
        }
    }
}

#[test]
fn drivers_choose_their_merge_order_before_the_last_short_piece() {
    let f = Fixture::new();
    let mut lanes = Vec::new();
    for y in [0.0, 20.0, 40.0] {
        lanes.push(street(0.0, y, 0.0, 20.0));
        lanes.push(street(3.5, y, 0.0, 20.0));
    }
    lanes.push(street(0.0, 60.0, 0.0, 12.0));
    lanes.push(LaneBuilder::polyline(
        vec![DVec3::new(3.5, 60.0, 0.0), DVec3::new(0.0, 72.0, 0.0)],
        LaneKind::Street,
        3.0,
    ));
    lanes.push(street(0.0, 72.0, 0.0, 1000.0));
    let mut t = traffic(&f, net_of(lanes, &[]));
    let a = add_car(&mut t, &f, 0, 16.0, 0x111, Some(9.0));
    let b = add_car(&mut t, &f, 1, 16.0, 0x222, Some(9.0));
    let mut early = false;
    let mut abreast = 0;
    for _ in 0..(20.0 / DT) as usize {
        t.tick(DT, None);
        let (one, two) = (car(&t, a).unwrap(), car(&t, b).unwrap());
        let (x, y) = (one.vehicle.position.y, two.vehicle.position.y);
        if x.max(y) < 32.0 {
            early |= one.merge_after == Some(b) || two.merge_after == Some(a);
        }
        if (32.0..72.0).contains(&x.min(y)) && (x - y).abs() < 3.0 {
            abreast += 1;
        }
        assert_eq!(any_overlap(&t, 0.1), None, "overlap at {:.2}", t.time);
    }
    assert!(early, "neither driver yielded before the last 40 m");
    assert_eq!(
        (
            car(&t, a).unwrap().state.lane,
            car(&t, b).unwrap().state.lane
        ),
        (8, 8)
    );
    eprintln!(
        "seconds abreast in the final 40 m: {:.2}",
        abreast as f32 * DT
    );
    assert!(abreast as f32 * DT < 4.0);
}

#[test]
fn two_cars_whose_lanes_close_move_into_the_middle_one_at_a_time() {
    // both outer lanes close; both cars have to move into the middle one at the same
    // place and the same moment. One goes first, the other after it, and neither drives
    // into a bus lane.
    let f = Fixture::new();
    let mut t = traffic(&f, closing_outer_lanes());
    let a = add_car(&mut t, &f, 0, 30.0, 0x101, Some(8.0));
    let b = add_car(&mut t, &f, 2, 30.0, 0x202, Some(8.0));
    let mut both_moving_over = 0;
    for _ in 0..(40.0 / DT) as usize {
        t.tick(DT, None);
        let into_middle: Vec<f32> = t
            .cars
            .iter()
            .filter_map(|c| {
                c.state
                    .change
                    .filter(|ch| ch.to == 1 || ch.to == 4)
                    .map(|ch| ch.s_to)
            })
            .collect();
        if into_middle.len() == 2 && (into_middle[0] - into_middle[1]).abs() < 15.0 {
            both_moving_over += 1;
        }
        assert_eq!(
            any_overlap(&t, 0.1),
            None,
            "bodies overlap at t={:.2}",
            t.time
        );
        for c in &t.cars {
            assert!(
                c.state.lane != 3 && c.state.lane != 5,
                "car {} drove into the bus lane",
                c.id
            );
        }
    }
    assert_eq!(
        both_moving_over, 0,
        "two cars moved into the middle lane beside each other"
    );
    for id in [a, b] {
        let c = car(&t, id).expect("still on the road");
        assert_eq!(
            c.state.lane, 4,
            "car {id} is on lane {} at s {:.1}",
            c.state.lane, c.state.s
        );
    }
}

#[test]
fn a_car_whose_lane_closes_with_no_way_on_leaves_instead_of_entering_it() {
    let f = Fixture::new();
    let net = net_of(
        vec![
            street(0.0, 0.0, 0.0, 120.0),
            bus_lane(street(0.0, 120.0, 0.0, 300.0)),
        ],
        &[],
    );
    let mut t = traffic(&f, net);
    let id = add_car(&mut t, &f, 0, 20.0, 0x303, Some(8.0));
    let mut gone = false;
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        match car(&t, id) {
            Some(c) => {
                assert_eq!(c.state.lane, 0, "it drove into the bus lane");
                gone |= c.gone;
            }
            None => break,
        }
    }
    assert!(
        gone || car(&t, id).is_none(),
        "the car stays on the road for good"
    );
}

#[test]
fn a_car_does_not_keep_right_into_a_lane_that_closes() {
    // the right lane is free, but it goes on as a bus lane after 120 m
    let f = Fixture::new();
    let lanes = vec![
        street(0.0, 0.0, 0.0, 120.0),
        street(3.5, 0.0, 0.0, 120.0),
        street(0.0, 120.0, 0.0, 600.0),
        bus_lane(street(3.5, 120.0, 0.0, 600.0)),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    let id = add_car(&mut t, &f, 0, 5.0, 0x404, Some(10.0));
    for _ in 0..(25.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, id).expect("on the road");
        assert!(
            c.state.lane != 1 && c.state.lane != 3 && c.state.change.is_none(),
            "it moved over to lane {} (change {:?})",
            c.state.lane,
            c.state.change.map(|c| c.to)
        );
    }
    // (and with the right lane open all the way it does keep right)
    let lanes = vec![
        street(0.0, 0.0, 0.0, 120.0),
        street(3.5, 0.0, 0.0, 120.0),
        street(0.0, 120.0, 0.0, 600.0),
        street(3.5, 120.0, 0.0, 600.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1), (2, 3)]));
    let id = add_car(&mut t, &f, 0, 5.0, 0x404, Some(10.0));
    let mut kept_right = false;
    for _ in 0..(25.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, id).expect("on the road");
        kept_right |= c.state.lane == 1 || c.state.lane == 3;
    }
    assert!(kept_right, "with the lane open it keeps right");
}

#[test]
fn a_taper_inside_a_junction_gets_an_order_before_entry() {
    let f = Fixture::new();
    let mut lanes = vec![
        street(0., 0., 0., 60.),
        street(3.6, 0., 0., 60.),
        street(0., 60., 0., 28.),
        LaneBuilder::polyline(
            vec![DVec3::new(3.6, 60., 0.), DVec3::new(0., 88., 0.)],
            LaneKind::Street,
            3.6,
        ),
        street(0., 88., 0., 300.),
    ];
    for i in [2, 3] {
        lanes[i].source = 2;
        lanes[i].key = Some(crate::traffic::LaneKey {
            tile: (0, 0),
            id: 1,
            path: i as u16,
        });
    }
    let mut t = traffic(&f, net_of(lanes, &[]));
    t.net.compute_conflicts();
    assert!(t.net.crossings[2].iter().any(|c| c.other == 3 && c.merge));
    for (lane, approach) in [(0, 2), (1, 3)] {
        let id = add_car(&mut t, &f, lane, 40., 42, Some(8.));
        set_route(&mut t, id, vec![lane, approach, 4], 40.);
    }
    let coming = HashMap::from([(2, vec![(0, 20.)]), (3, vec![(1, 20.)])]);
    let leads = [0, 1].map(|i| t.obstacle_ahead(i, 70., &HashMap::new(), &coming));
    assert_eq!(leads.iter().flatten().count(), 1);
    assert!(leads.into_iter().flatten().next().unwrap().0.gap < 40.);
}

#[test]
fn the_inside_bus_waits_for_a_turning_trailer_but_not_a_parallel_one() {
    let mut f = Fixture::new();
    let path = f.dir.join("bus.bus");
    std::fs::write(&path, "[model]\nmodel.cfg\n[mass]\n7\n[boundingbox]\n2.5\n9.5\n3\n0\n0.9\n1.5\n[coupling_back]\n0\n-3.7\n0.3\n[coupling_front]\n0\n4.6\n0.3\n").unwrap();
    f.ty = Arc::new(VehicleType::load_ai(&f.dir, &path).unwrap());
    for radius in [0., -10.] {
        let lanes = vec![
            street(0., 0., 0., 100.),
            street(3.6, 0., 0., 40.),
            LaneBuilder::arc(
                DVec3::new(3.6, 40., 0.),
                0.,
                16.,
                radius,
                0.,
                LaneKind::Street,
                3.6,
            ),
        ];
        let mut t = traffic(&f, net_of(lanes, &[]));
        let a = add_car(&mut t, &f, 0, 30., 1, Some(4.));
        let b = add_car(&mut t, &f, 1, 39., 2, Some(4.));
        set_route(&mut t, a, vec![0], 30.);
        set_route(&mut t, b, vec![1, 2], 39.);
        for c in &mut t.cars {
            c.bus = Some(Box::new(BusService::new(Vec::new())));
        }
        let lead = car_mut(&mut t, b);
        lead.vehicle.attach_trailer(f.ty.clone());
        lead.vehicle.step_ai_trailers(DT);
        lead.tail = body_tail(lead);
        let feet = foot_grid::Feet::new(t.footprints());
        assert_eq!(any_overlap(&t, 0.), None);
        let block = t.body_in_way(0, &feet, &HashMap::new());
        assert_eq!(block.map(|(_, j)| j), (radius != 0.).then_some(1));
    }
}

#[test]
fn a_car_and_a_released_bus_take_the_through_road_across_zero_density_turns() {
    let f = Fixture::new();
    let mut lanes = vec![
        street(0., 0., 0., 60.),
        street(0., 60., 15., 240.),
        street(0., 60., -15., 20.),
    ];
    let end = lanes[2].end();
    lanes.push(street(end.x, end.y, -15., 900.));
    // Neither turn spawns cars. Both are legal ways out of the junction.
    lanes[1].density = 0.;
    lanes[2].density = 0.;
    for seed in 1..=8 {
        let mut t = traffic(&f, net_of(lanes.clone(), &[]));
        t.viewer = Some(Viewer::lan_player(DVec3::ZERO, 0.));
        // The first route choice can precede the first camera update.
        if seed % 2 == 0 {
            t.net.mark_visible_ends(|p| p.x > 0.);
            assert!(t.net.leads_to_visible_end(1));
        }
        let car_id = add_car(&mut t, &f, 0, 40., seed, Some(6.));
        let bus_id = add_car(&mut t, &f, 0, 10., seed, Some(5.));
        t.cars[1].bus = Some(Box::new(BusService::new(Vec::new())));
        t.cars[1].state.veh_type = -1;
        set_route(&mut t, bus_id, vec![0, 1], 10.);
        assert_eq!(t.cars[1].state.planned_next, Some(1));
        t.release(1);
        for _ in 0..(220. / DT) as usize {
            t.tick(DT, None);
            if t.cars.iter().all(|c| c.state.lane == 3) {
                break;
            }
        }
        let position = |id| {
            let c = car(&t, id).expect("vehicle disappeared in view");
            (c.state.lane, c.why.0, c.stopped)
        };
        let (a, b) = (position(car_id), position(bus_id));
        assert_eq!((a.0, b.0), (3, 3), "seed {seed}, car {a:?}, bus {b:?}");
    }
}

#[test]
fn a_turning_driver_sees_the_other_cars_approaching_corner() {
    let f = Fixture::new();
    // Relative poses before three contacts. At the same locations a car
    // that has time to cross before the other arrives can keep going.
    for (x, y, heading, speed, front, width, other_speed, other_front, other_width) in [
        (3.84, 16.99, 204.9, 3.0, 2.30, 0.93, 6.77, 2.23, 0.90),
        (3.37, 9.39, 217.9, 4.37, 2.94, 1.01, 0.63, 3.67, 1.20),
        (-21.83, 6.29, 85.6, 3.83, 2.79, 1.03, 16.0, 2.79, 1.03),
    ] {
        let mut turn = street(0., 0., 0., 40.);
        turn.turn = 2;
        let mut t = traffic(&f, net_of(vec![turn, street(x, y, heading, 50.)], &[]));
        add_car(&mut t, &f, 0, 0., 1, Some(speed));
        add_car(&mut t, &f, 1, 0., 2, Some(other_speed));
        // Spawn limits speed to the lane. Replay both measured speeds exactly.
        t.cars[0].state.speed = speed;
        t.cars[1].state.speed = other_speed;
        for (car, len, w) in [(0, front, width), (1, other_front, other_width)] {
            t.cars[car].state.front = len;
            t.cars[car].state.rear = len;
            t.cars[car].half_width = w;
        }
        let gap = |t: &TrafficSim| {
            let feet = foot_grid::Feet::new(t.footprints());
            t.body_in_way(0, &feet, &HashMap::new()).map(|(l, _)| l.gap)
        };
        assert!(
            gap(&t).is_some_and(|d| d > 0. && d < speed * 1.6),
            "{x} {:?}",
            gap(&t)
        );
        if x < 0. {
            t.cars[1].state.speed = 1.;
            assert!(gap(&t).is_none(), "the other car will arrive later");
            t.cars[1].state.speed = other_speed;
            t.cars[1].vehicle.position.z += 6.;
            assert!(gap(&t).is_none(), "separate road levels");
        }
    }
}

fn bend_fixture() -> Fixture {
    let mut f = Fixture::new();
    let path = f.dir.join("bus.bus");
    let definition = concat!(
        "[model]\nmodel.cfg\n[mass]\n12\n[boundingbox]\n2.48\n9.56\n3\n0\n0.90\n1.5\n",
        "[coupling_back]\n0\n-3.7\n0.3\n[coupling_front]\n0\n4.6\n0.3\n",
        "[rot_pnt_long]\n-1.7\n[newachse]\nachse_long\n3.9\n[newachse]\nachse_long\n-1.7\n",
    );
    std::fs::write(&path, definition).unwrap();
    f.ty = Arc::new(VehicleType::load_ai(&f.dir, &path).unwrap());
    f
}

fn bend_pair(f: &Fixture, a: Lane, b: Lane, speed: f32, trailer: bool) -> TrafficSim {
    let mut t = traffic(f, net_of(vec![a, b], &[]));
    add_car(&mut t, f, 0, 0., 1, Some(4.45));
    add_car(&mut t, f, 1, 0., 2, Some(speed));
    for c in &mut t.cars {
        c.bus = Some(Box::new(BusService::new(Vec::new())));
    }
    let b = &mut t.cars[1];
    if trailer {
        b.vehicle.attach_trailer(f.ty.clone());
        b.vehicle.step_ai_trailers(DT);
        b.tail = body_tail(b);
    }
    assert_eq!(any_overlap(&t, 0.), None);
    t
}

#[test]
fn a_turning_bus_brakes_before_its_outside_corner_hits_a_stopped_bus() {
    let f = bend_fixture();
    // The right turn passes an oncoming bus at a light. On the left turn
    // the obstacle is the rear section of a bus queued beyond the bend.
    for (radius, x, y, heading, trailer) in [
        (14.2, 2.87, 16.60, 206., false),
        (-15.2, -6.88, 22.21, -29.7, true),
    ] {
        let lane = LaneBuilder::arc(DVec3::ZERO, 0., 30., radius, 0., LaneKind::Street, 3.5);
        let mut t = bend_pair(&f, lane, street(x, y, heading, 80.), 0., trailer);
        // The bus already waiting at the light arrived first.
        if !trailer {
            let [turning, stopped] = &mut t.cars[..] else {
                unreachable!()
            };
            std::mem::swap(&mut turning.id, &mut stopped.id);
        }
        let feet = foot_grid::Feet::new(t.footprints());
        let (lead, j) = t
            .body_in_way(0, &feet, &HashMap::new())
            .expect("the outside corner swings into the stopped bus");
        assert_eq!(j, 1);
        assert!(lead.gap > 0. && lead.gap <= 5.5, "{}", lead.gap);
        let stopped = t.cars[1].bus.as_mut().unwrap();
        stopped.phase = Phase::Waiting;
        stopped.leave_at = t.day_time + 60.;
        for _ in 0..(4. / DT) as usize {
            t.tick(DT, None);
            assert_eq!(any_overlap(&t, 0.), None, "radius {radius}");
        }
        assert!(
            t.cars[0].state.speed < 0.1,
            "radius {radius}, speed {} other {}",
            t.cars[0].state.speed,
            t.cars[1].state.speed
        );
    }
}

#[test]
fn a_bus_keeps_braking_as_the_oncoming_car_stops() {
    let f = bend_fixture();
    // Relative poses on the left turn past a yielding car and the right
    // turn past a car at a red light. Neither car clears the bend.
    for (radius, x, y, heading, speed, acc, len, width) in [
        (-39., 0.75, 14.18, 194.8, 1.56, -1.16, 1.83, 0.82),
        (15., 4.61, 12.39, 225.19, 0., 0., 2.34, 0.87),
    ] {
        let mut lane = LaneBuilder::arc(DVec3::ZERO, 0., 30., radius, 0., LaneKind::Street, 3.5);
        lane.turn = if radius < 0. { 1 } else { 2 };
        let mut t = bend_pair(&f, lane, street(x, y, heading, 80.), speed, false);
        let car = &mut t.cars[1];
        car.bus = None;
        car.state.front = len;
        car.state.rear = len;
        car.half_width = width;
        car.state.acc = acc;
        let gap = |t: &TrafficSim| {
            let feet = foot_grid::Feet::new(t.footprints());
            t.body_in_way(0, &feet, &HashMap::new())
                .map(|(lead, _)| lead.gap)
        };
        assert!(
            gap(&t).is_some_and(|d| d > 0. && d <= 6.5),
            "{radius} {:?}",
            gap(&t)
        );
        t.cars[1].vehicle.position.z += 8.;
        assert!(gap(&t).is_none());
    }
}

#[test]
fn a_bus_passes_a_standing_bus_on_a_narrow_straight() {
    let f = bend_fixture();
    let mut t = bend_pair(
        &f,
        street(0., 0., 0., 80.),
        street(2.5, 18., 180., 80.),
        0.,
        false,
    );
    for car in &mut t.cars {
        car.half_width = 1.275;
    }
    let feet = foot_grid::Feet::new(t.footprints());
    assert!(t.body_in_way(0, &feet, &HashMap::new()).is_none());
    t.cars[1].vehicle.position.x -= 0.2;
    let feet = foot_grid::Feet::new(t.footprints());
    assert!(t.body_in_way(0, &feet, &HashMap::new()).is_some());
}

#[test]
fn a_turning_driver_can_pass_a_car_stopping_at_its_line() {
    let f = Fixture::new();
    let mut turn = street(0., 0., 0., 40.);
    turn.turn = 2;
    let cross = street(-11.83, 6.29, 85.6, 50.);
    let mut t = traffic(&f, net_of(vec![turn, cross], &[]));
    for (i, speed) in [(0, 3.83), (1, 8.)] {
        add_car(&mut t, &f, i, 0., i as u64 + 1, Some(speed));
        let car = &mut t.cars[i];
        car.state.speed = speed;
        car.state.front = 2.79;
        car.state.rear = 2.79;
        car.half_width = 1.03;
    }
    let blocked = |t: &TrafficSim| {
        let feet = foot_grid::Feet::new(t.footprints());
        t.body_in_way(0, &feet, &HashMap::new()).is_some()
    };
    assert!(blocked(&t));
    t.cars[1].yielding = true;
    t.cars[1].wait_at = Some(10.);
    assert!(!blocked(&t));
    t.cars[1].yielding = false;
    t.cars[1].wait_at = None;
    t.cars[1].light_hold = true;
    t.cars[1].light_at = Some(10.);
    assert!(!blocked(&t));
    t.cars[1].light_at = Some(35.);
    assert!(
        blocked(&t),
        "a light beyond the crossing does not protect it"
    );
    t.cars[1].light_hold = false;
    t.cars[1].light_at = None;
    t.cars[1].state.acc = -5.;
    assert!(
        !blocked(&t),
        "the other driver stops short even without a signal"
    );
}
