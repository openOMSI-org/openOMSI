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
        t.set_lane_closures("test", keys);
        assert!(t.lane_closed(2));
        let mut signalled = false;
        let mut intermediate = false;
        for _ in 0..(30. / DT) as usize {
            t.set_lane_closures("test", keys);
            t.tick(DT, None);
            signalled |= car(&t, b).unwrap().state.blinker == 1;
            assert_eq!(any_overlap(&t, 0.1), None);
            intermediate |= car(&t, b).unwrap().state.lane == 1;
        }
        assert!(intermediate && signalled);
        for id in [a, b, c] {
            assert_eq!(car(&t, id).unwrap().state.lane, 0);
        }
        t.set_lane_closures("second", [keys[0]]);
        t.set_lane_closures("test", []);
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
    t.set_lane_closures("test", keys);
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
