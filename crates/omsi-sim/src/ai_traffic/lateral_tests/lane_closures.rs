//! Temporary street lane closures for free and scheduled traffic.

use super::*;

#[test]
fn lane_closures_merge_both_directions_and_expire_per_owner() {
    for ps in [[0u16, 1, 2], [5, 4, 3]] {
        let f = Fixture::new();
        let mut ls = vec![];
        for (j, path) in ps.into_iter().enumerate() {
            let mut l = street(3.6 * j as f64, 0., 0., 700.);
            l.reversed = path >= 3;
            l.source = 1;
            l.offset = (if l.reversed { -1.0 } else { 1.0 }) * (j as f32 * 3.6 - 11.375);
            l.name = "test-road.sli".into();
            l.key = Some(crate::traffic::LaneKey {
                tile: (-1, 0),
                id: 42,
                path,
            });
            ls.push(l);
        }
        let mut net = net_of(ls, &[]);
        net.left_hand = true;
        let mut t = traffic(&f, net);
        let keys = [1, 2].map(|i| t.net.lanes[i].key.unwrap());
        let a = add_car(&mut t, &f, 1, 65., 0x101, Some(8.));
        let b = add_car(&mut t, &f, 2, 25., 0x202, Some(8.));
        let c = add_car(&mut t, &f, 0, 65., 0x303, Some(8.));
        assert!(!t.lane_closed(1));
        t.set_lane_closures(1, keys);
        assert!(t.lane_closed(2));
        let mut signalled = false;
        let mut intermediate = false;
        for _ in 0..(30. / DT) as usize {
            t.set_lane_closures(1, keys);
            t.tick(DT, None);
            signalled |= car(&t, b).unwrap().state.blinker == 1;
            assert_eq!(any_overlap(&t, 0.1), None);
            intermediate |= car(&t, b).unwrap().state.lane == 1;
        }
        assert!(intermediate && signalled);
        for id in [a, b, c] {
            assert_eq!(car(&t, id).unwrap().state.lane, 0);
        }
        t.set_lane_closures(2, [keys[0]]);
        t.set_lane_closures(1, []);
        assert!(t.lane_closed(1));
        t.time += 5.1;
        t.update_lane_closures();
        assert!(!t.lane_closed(1));
        assert!(!t.lane_closed(2));
    }
}

#[test]
fn lane_closures_advance_a_scheduled_merge_without_skipping_stops() {
    let f = Fixture::new();
    let mut ls = vec![];
    for j in 0..7 {
        let id = j as i64;
        let tile = (0, 0);
        let paths = if j == 0 || j == 6 { [5, 4] } else { [0, 1] };
        for (i, path) in paths.into_iter().enumerate() {
            let mut l = street(3.6 * i as f64, 100. * j as f64, 0., 100.);
            l.name = if j == 0 || j == 6 {
                "test-approach.sli"
            } else {
                "test-road.sli"
            }
            .into();
            l.reversed = path >= 3;
            l.key = Some(crate::traffic::LaneKey { tile, id, path });
            ls.push(l);
        }
    }
    let mut net = net_of(
        ls,
        &[(0, 1), (2, 3), (4, 5), (6, 7), (8, 9), (10, 11), (12, 13)],
    );
    net.left_hand = true;
    let mut t = traffic(&f, net);
    let a = add_car(&mut t, &f, 1, 0., 0x101, Some(8.));
    let normal = vec![1, 3, 5, 7, 9, 11, 13, 12];
    set_route(&mut t, a, normal.clone(), 0.);
    let stop = |ri| bus_service::Stop::from_tuple((ri, 90., 0., 500., 123, 0.));
    car_mut(&mut t, a).bus = Some(Box::new(bus_service::BusService::new(vec![stop(7)])));
    t.update_lane_closures();
    assert_eq!(car(&t, a).unwrap().state.route, normal);
    let keys = [1, 3, 5, 7, 9, 11].map(|i| t.net.lanes[i].key.unwrap());
    t.set_lane_closures(1, keys);
    car_mut(&mut t, a).bus = Some(Box::new(bus_service::BusService::new(vec![stop(3)])));
    t.update_lane_closures();
    assert_eq!(car(&t, a).unwrap().state.route, normal);
    car_mut(&mut t, a).bus = Some(Box::new(bus_service::BusService::new(vec![stop(7)])));
    t.update_lane_closures();
    assert_eq!(
        car(&t, a).unwrap().state.route,
        vec![1, 0, 2, 4, 6, 8, 10, 12]
    );
    let s = &car(&t, a).unwrap().bus.as_ref().unwrap().stops[0];
    assert_eq!((s.ri, s.depart, s.id), (7, 500., 123));
    for _ in 0..(20. / DT) as usize {
        t.tick(DT, None);
    }
    let st = &car(&t, a).unwrap().state;
    assert!(st.lane >= 2 && st.lane % 2 == 0);
}

/// Reproduce the traffic-only comparison with --release --ignored --nocapture.
/// Timing is diagnostic. Correctness checks do not depend on the hardware.
#[test]
#[ignore = "manual dense traffic timing"]
fn dense_lane_closure_timing() {
    let f = Fixture::new();
    for active in [false, true, true, false, false, true] {
        let lanes = (0..3)
            .map(|i| {
                let mut l = street(3.6 * i as f64, 0., 0., 2000.);
                l.key = Some(crate::traffic::LaneKey {
                    tile: (-1, 0),
                    id: 42,
                    path: i,
                });
                l
            })
            .collect();
        let mut net = net_of(lanes, &[(0, 1), (1, 2)]);
        net.left_hand = true;
        let mut t = traffic(&f, net);
        t.set_lan_seed(17);
        let keys = [1, 2].map(|i| t.net.lanes[i].key.unwrap());
        for i in 0..120 {
            add_car(
                &mut t,
                &f,
                i % 3,
                50. + 10. * i as f32,
                1000 + i as u64,
                Some(8.),
            );
        }
        let mut samples = Vec::new();
        let mut renew = 0.;
        for _ in 0..(20. / DT).round() as usize {
            let start = std::time::Instant::now();
            if active && t.time >= renew {
                t.set_lane_closures(1, keys);
                renew += 1.;
            }
            t.tick(DT, None);
            samples.push(start.elapsed().as_secs_f64() * 1000.);
        }
        assert_eq!(t.cars.len(), 120);
        let left = t.cars.iter().filter(|c| c.state.lane == 0).count();
        if active {
            assert!(t.lane_closed(1) && t.lane_closed(2));
            assert!(left > 40);
        }
        samples.sort_by(f64::total_cmp);
        let n = samples.len();
        let mean = samples.iter().sum::<f64>() / n as f64;
        let p99 = samples[(99 * n).div_ceil(100) - 1];
        eprintln!("active={active} steps={n} mean_ms={mean:.4} p99_ms={p99:.4} left={left}");
    }
}
