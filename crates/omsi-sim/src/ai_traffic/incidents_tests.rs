use super::lateral_tests::{Fixture, add_car, car, net_of, set_route, street, traffic};
use super::*;
use crate::incidents::Frequency;
use crate::traffic::LaneKey;

fn key(id: i64) -> LaneKey {
    LaneKey {
        tile: (0, 0),
        id,
        path: 0,
    }
}

fn wait_for_incident(t: &mut TrafficSim) {
    for _ in 0..20_000 {
        if !t.incidents.is_empty() {
            return;
        }
        t.time += 1.0;
        t.step_incidents();
    }
    panic!("no incident appeared at High frequency within 20000 simulated seconds");
}

#[test]
fn off_frequency_places_nothing_and_leaves_lanes_open() {
    let f = Fixture::new();
    let mut lane = street(0.0, 0.0, 0.0, 200.0);
    lane.key = Some(key(1));
    let mut t = traffic(&f, net_of(vec![lane], &[]));
    for _ in 0..1000 {
        t.time += 1.0;
        t.step_incidents();
    }
    assert_eq!(t.incidents.frequency(), Frequency::Off);
    assert!(t.incidents.is_empty());
    assert!(t.incidents.barriers().is_empty());
    assert!(!t.lane_closed(0));
}

#[test]
fn high_frequency_filters_candidates_places_barrier_and_clears_when_turned_off() {
    let f = Fixture::new();
    let mut valid = street(0.0, 0.0, 0.0, 200.0);
    valid.key = Some(key(1));
    let mut junction = street(20.0, 0.0, 0.0, 200.0);
    junction.key = Some(key(2));
    junction.source = 2;
    let mut short = street(40.0, 0.0, 0.0, 25.0);
    short.key = Some(key(3));
    let mut hidden = street(60.0, 0.0, 0.0, 200.0);
    hidden.key = Some(key(4));
    hidden.invisible = true;
    let mut closed = street(80.0, 0.0, 0.0, 200.0);
    closed.key = Some(key(5));
    closed.closed = true;
    let mut t = traffic(
        &f,
        net_of(vec![valid, junction, short, hidden, closed], &[]),
    );
    t.set_incidents_frequency(Frequency::High);
    wait_for_incident(&mut t);

    let active = t.incidents.active();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].lane_key, key(1));
    assert!(t.lane_closed(0));
    assert!(!t.lane_closed(1) && !t.lane_closed(2) && !t.lane_closed(3) && !t.lane_closed(4));
    let barriers = t.incidents.barriers();
    assert_eq!(barriers.len(), 1);
    assert!((barriers[0].at.y - 100.0).abs() < 1e-3);
    let before_gen = t.incidents.generation();

    t.set_incidents_frequency(Frequency::Off);
    assert!(t.incidents.is_empty());
    assert!(t.incidents.barriers().is_empty());
    assert!(!t.lane_closed(0));
    assert!(t.incidents.generation() > before_gen);
}

#[test]
fn incident_stops_single_lane_traffic_and_resumes_after_expiry() {
    let f = Fixture::new();
    let mut lane = street(0.0, 0.0, 0.0, 200.0);
    lane.key = Some(key(1));
    let mut t = traffic(&f, net_of(vec![lane], &[]));
    let id = add_car(&mut t, &f, 0, 10.0, 0x101, Some(8.0));
    t.set_incidents_frequency(Frequency::High);
    wait_for_incident(&mut t);

    let dt = fixed_step::SIM_DT;
    for _ in 0..(25.0 / dt) as usize {
        t.tick(dt, None);
    }
    let stopped = car(&t, id).expect("car remains on the lane");
    assert!(
        stopped.state.s < 100.0,
        "car crossed barrier: {}",
        stopped.state.s
    );
    assert!(
        stopped.state.speed < 0.5,
        "car did not stop: {}",
        stopped.state.speed
    );
    assert_eq!(stopped.why.0, "incident");
    let stopped_s = stopped.state.s;

    t.time += 2000.0;
    t.step_incidents();
    assert!(t.incidents.is_empty());
    assert!(!t.lane_closed(0));

    for _ in 0..(5.0 / dt) as usize {
        t.tick(dt, None);
    }
    let resumed = car(&t, id).expect("car remains after incident clears");
    assert!(resumed.state.s > stopped_s + 2.0);
}

#[test]
fn incident_on_multi_lane_road_triggers_lane_change() {
    let f = Fixture::new();
    let mut a = street(0.0, 0.0, 0.0, 200.0);
    a.key = Some(key(1));
    let mut b = street(3.6, 0.0, 0.0, 200.0);
    b.key = Some(key(2));
    let mut t = traffic(&f, net_of(vec![a, b], &[(0, 1)]));
    t.set_incidents_frequency(Frequency::High);
    wait_for_incident(&mut t);

    let closed_lane = if t.lane_closed(0) { 0 } else { 1 };
    let open_lane = 1 - closed_lane;
    let id = add_car(&mut t, &f, closed_lane, 10.0, 0x202, Some(8.0));
    let dt = fixed_step::SIM_DT;
    // (looked at while it drives: past the end of the road it is taken away)
    let mut changed = false;
    for _ in 0..(30.0 / dt) as usize {
        t.tick(dt, None);
        let Some(c) = car(&t, id) else { break };
        changed = c.state.lane == open_lane;
        assert!(
            changed || c.state.s < 100.0,
            "car drove through the incident"
        );
    }
    assert!(changed, "car stayed behind the incident");
}

#[test]
fn incident_skips_player_vicinity_and_plugin_closures() {
    let f = Fixture::new();
    let mut near = street(0.0, 0.0, 0.0, 200.0);
    near.key = Some(key(1));
    let mut plugin = street(20.0, 0.0, 0.0, 200.0);
    plugin.key = Some(key(2));
    let mut free = street(40.0, 0.0, 0.0, 200.0);
    free.key = Some(key(3));
    let mut t = traffic(&f, net_of(vec![near, plugin, free], &[]));
    t.player = Some((DVec3::new(0.0, 100.0, 0.0), 0.0, 5.0, 1.2, 0.0));
    t.set_lane_closures(42, [key(2)]);
    t.set_incidents_frequency(Frequency::High);
    wait_for_incident(&mut t);

    assert_eq!(t.incidents.active()[0].lane_key, key(3));
    t.set_incidents_frequency(Frequency::Off);
    assert!(t.lane_closed(1), "plugin closure must stay active");
    assert!(!t.lane_closed(2));
}

#[test]
fn cars_get_past_an_incident_however_late_they_move_over() {
    let starts = [
        (20.0, 14.0),
        (50.0, 10.0),
        (70.0, 8.0),
        (80.0, 5.0),
        (88.0, 0.0),
    ];
    for (s, speed) in starts {
        let f = Fixture::new();
        let mut a = street(0.0, 0.0, 0.0, 200.0);
        a.key = Some(key(1));
        let mut b = street(3.6, 0.0, 0.0, 200.0);
        b.key = Some(key(2));
        let mut t = traffic(&f, net_of(vec![a, b], &[(0, 1)]));
        t.set_incidents_frequency(Frequency::High);
        wait_for_incident(&mut t);
        let closed_lane = if t.lane_closed(0) { 0 } else { 1 };
        let id = add_car(&mut t, &f, closed_lane, s, 0x303, Some(speed));
        let dt = fixed_step::SIM_DT;
        let mut at = (closed_lane, s);
        for _ in 0..(40.0 / dt) as usize {
            t.tick(dt, None);
            let Some(c) = car(&t, id) else { break };
            at = (c.state.lane, c.state.s);
        }
        assert!(
            at.0 != closed_lane && at.1 > 120.0,
            "started at {s} m with {speed} m/s, ended in lane {} at {} m",
            at.0,
            at.1
        );
    }
}

#[test]
fn a_bus_on_its_route_goes_round_an_incident_and_back() {
    for blocked in [1, 2] {
        for (s, speed) in [(5.0, 10.0), (30.0, 5.0)] {
            let f = Fixture::new();
            let mut lanes = Vec::new();
            for k in 0..8 {
                lanes.push(street(0.0, k as f64 * 40.0, 0.0, 40.0));
            }
            for k in 0..8 {
                lanes.push(street(3.6, k as f64 * 40.0, 0.0, 40.0));
            }
            lanes[8 + blocked].key = Some(key(1));
            let sides: Vec<_> = (0..8).map(|k| (k, k + 8)).collect();
            let mut t = traffic(&f, net_of(lanes, &sides));
            t.set_incidents_frequency(Frequency::High);
            wait_for_incident(&mut t);
            let id = add_car(&mut t, &f, 8, s, 0x404, Some(speed));
            set_route(&mut t, id, (8..16).collect(), s);
            let dt = fixed_step::SIM_DT;
            let mut at = (0, 0.0);
            for _ in 0..(60.0 / dt) as usize {
                t.tick(dt, None);
                let Some(c) = car(&t, id) else { break };
                at = (c.state.lane, c.state.s);
                assert!(
                    c.state.lane != 8 + blocked || (c.state.s - 20.0).abs() > 0.5,
                    "it drove through the incident"
                );
            }
            assert_eq!(
                at.0, 15,
                "incident on piece {blocked}, from {s} m at {speed} m/s: it ended at {at:?}"
            );
        }
    }
}
