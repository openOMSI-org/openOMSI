//! Who asks a light for green, and from how far: a car standing at the line, a train
//! coming to a level crossing, a bus waiting beside one.

use super::scenario_tests::{Fixture, street, traffic};
use super::*;
use crate::traffic::LaneBuilder;

/// A road of `before` m to a light path of 10 m (light 0 of program 0), and a road on.
fn road_to_light(before: f64) -> Network {
    let mut lanes = vec![street(DVec3::new(0.0, -before, 0.0), 0.0, before)];
    let mut lit = street(DVec3::ZERO, 0.0, 10.0);
    lit.traffic_light = Some((0, 0));
    lanes.push(lit);
    lanes.push(street(DVec3::new(0.0, 10.0, 0.0), 0.0, 200.0));
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}

/// A track of `before` m to a crossing path of 8 m with light 0, and a track on.
fn track_to_crossing(before: f64) -> Network {
    let rail = |start: DVec3, length: f64| {
        LaneBuilder::arc(start, 0.0, length, 0.0, 0.0, LaneKind::Rail, 1.435)
    };
    let mut lit = rail(DVec3::ZERO, 8.0);
    lit.traffic_light = Some((0, 0));
    let lanes = vec![
        rail(DVec3::new(0.0, -before, 0.0), before),
        lit,
        rail(DVec3::new(0.0, 8.0, 0.0), 300.0),
    ];
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}

/// A track of `pieces` pieces of 25 m each to the crossing path of 8 m with light 0, and a
/// track on: the lanes in order, the crossing at `pieces`.
fn pieced_track(pieces: usize) -> Network {
    let rail = |start: DVec3, length: f64| {
        LaneBuilder::arc(start, 0.0, length, 0.0, 0.0, LaneKind::Rail, 1.435)
    };
    let before = 25.0 * pieces as f64;
    let mut lanes: Vec<crate::traffic::Lane> = (0..pieces)
        .map(|k| rail(DVec3::new(0.0, 25.0 * k as f64 - before, 0.0), 25.0))
        .collect();
    let mut lit = rail(DVec3::ZERO, 8.0);
    lit.traffic_light = Some((0, 0));
    lanes.push(lit);
    lanes.push(rail(DVec3::new(0.0, 8.0, 0.0), 300.0));
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}

/// One light, red for a long while, asking `approach` m before its line.
fn program(approach: Option<f32>) -> TrafficLightController {
    let mut c = TrafficLightController::new(vec![vec![(0, 400.0), (6, 20.0)]], 0.0);
    c.approach = vec![approach];
    c
}

/// A vehicle of its own type file: `head` is what the file says before its model.
fn vehicle_type(f: &Fixture, name: &str, head: &str) -> Arc<VehicleType> {
    let path = f.dir.join(name);
    std::fs::write(&path, format!("{head}[model]\nmodel.cfg\n")).unwrap();
    Arc::new(VehicleType::load_ai(&f.dir, &path).unwrap())
}

/// Put a vehicle of `ty` on `lane` with its front `gap` m before the end of that lane,
/// at `speed`.
fn place_front(
    t: &mut TrafficSim,
    ty: &Arc<VehicleType>,
    kind: LaneKind,
    lane: usize,
    gap: f32,
    speed: f32,
    seed: u64,
) -> u64 {
    let vehicle = VehicleInstance::new(
        ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let id = t.place_car(
        vehicle,
        kind,
        lane,
        0.0,
        ty.clone(),
        seed,
        None,
        None,
        Some(speed),
        None,
    );
    let len = t.net.lanes[lane].length();
    let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
    c.state.s = len - gap - c.state.front;
    // (its way ahead from there, as it would have planned it driving up)
    c.state.plan_next(&t.net);
    id
}

/// Whether light 0 is asked after one step with the cars as they are.
fn asked(t: &mut TrafficSim) -> bool {
    t.tick(0.02, None);
    t.lights[0].request[0]
}

/// `[approachdist_for]` and `[approach_min_delay]` (#5180): a car standing at the line does
/// not ask a light for buses, a bus does, and one for late buses only a late one.
#[test]
fn a_light_for_buses_hears_no_cars_and_one_for_late_buses_only_those() {
    use omsi_scenery::{AskerKind, LightAskers};
    let f = Fixture::new();
    let bus = vehicle_type(&f, "bus.bus", "[ai_veh_type]\n2\n");
    let rule = |who, min_delay| LightAskers { who, min_delay };
    let asks = |ty: &Arc<VehicleType>, late: Option<f32>, rule: LightAskers| {
        let mut net = road_to_light(120.0);
        // (a vehicle of the bus kind only drives where buses are let through)
        net.lanes.iter_mut().for_each(|l| l.rule_bus = true);
        let mut t = traffic(&f, net);
        let mut c = program(Some(50.0));
        c.set_askers(vec![rule]);
        t.lights = vec![c];
        let id = place_front(&mut t, ty, LaneKind::Street, 0, 0.6, 0.0, 0x31);
        let car = t.cars.iter_mut().find(|c| c.id == id).unwrap();
        if let Some(late) = late {
            car.vehicle.host.schedule_active = 1.0;
            car.vehicle.host.tt_delay = late;
        }
        asked(&mut t)
    };
    assert!(asks(&f.ty, None, rule(AskerKind::Any, None)));
    assert!(!asks(&f.ty, None, rule(AskerKind::Bus, None)));
    assert!(asks(&bus, None, rule(AskerKind::Bus, None)));
    assert!(!asks(&bus, None, rule(AskerKind::Player, None)));
    assert!(!asks(&bus, None, rule(AskerKind::Scheduled, None)));
    assert!(asks(&bus, Some(0.0), rule(AskerKind::Scheduled, None)));
    assert!(!asks(&bus, None, rule(AskerKind::Bus, Some(60.0))));
    assert!(!asks(&bus, Some(30.0), rule(AskerKind::Bus, Some(60.0))));
    assert!(asks(&bus, Some(90.0), rule(AskerKind::Bus, Some(60.0))));
}

#[test]
fn a_car_standing_at_the_line_asks_a_light_of_no_distance() {
    let f = Fixture::new();
    // the program says 0: only who is at the line asks
    let mut t = traffic(&f, road_to_light(120.0));
    t.lights = vec![program(Some(0.0))];
    let ty = f.ty.clone();
    place_front(&mut t, &ty, LaneKind::Street, 0, 0.6, 0.0, 0x31);
    assert!(
        asked(&mut t),
        "the car waiting just short of the line never asked"
    );
    // driving up 30 m away it does not ask yet
    let mut t = traffic(&f, road_to_light(120.0));
    t.lights = vec![program(Some(0.0))];
    place_front(&mut t, &ty, LaneKind::Street, 0, 30.0, 8.0, 0x32);
    assert!(!asked(&mut t));
    // nor standing 30 m away in a queue
    let mut t = traffic(&f, road_to_light(120.0));
    t.lights = vec![program(Some(0.0))];
    place_front(&mut t, &ty, LaneKind::Street, 0, 30.0, 0.0, 0x33);
    assert!(!asked(&mut t));
}

/// A light without `[approachdist]` is asked from 10 m before its line, as Omsi.exe's
/// `[traffic_light]` default (0x7b4214): not by a car still 30 m off.
#[test]
fn a_light_without_a_distance_is_asked_from_ten_metres() {
    let f = Fixture::new();
    let ty = f.ty.clone();
    for (gap, expect) in [(30.0, false), (15.0, false), (8.0, true)] {
        let mut t = traffic(&f, road_to_light(120.0));
        t.lights = vec![program(None)];
        place_front(&mut t, &ty, LaneKind::Street, 0, gap, 8.0, 0x35);
        assert_eq!(asked(&mut t), expect, "driving up {gap} m before the line");
    }
}

/// A light on the rails is asked as far ahead as the vehicle's path search runs, whatever
/// its `[approachdist]` (Omsi.exe 0x716970 marks a type-2 path asked unconditionally): 1500 m
/// for a train, 500 m for a vehicle of `[type]` 0 (0x7d9128). A crossing set to 120 m was
/// asked only 120 m before the train, and the barriers came down just in front of it (#4028).
#[test]
fn a_rail_light_is_asked_as_far_as_the_path_search_runs() {
    let f = Fixture::new();
    let train = vehicle_type(&f, "railcar.ovh", "[type]\n2\n\n");
    let tram = vehicle_type(&f, "tram.ovh", "");
    for approach in [None, Some(0.0), Some(120.0)] {
        for (ty, gap, expect) in [
            (&train, 450.0, true),
            (&train, 1400.0, true),
            (&train, 1600.0, false),
            (&tram, 450.0, true),
            (&tram, 700.0, false),
        ] {
            let mut t = traffic(&f, track_to_crossing(1800.0));
            t.lights = vec![program(approach)];
            place_front(&mut t, ty, LaneKind::Rail, 0, gap, 20.0, 0x77);
            assert_eq!(
                asked(&mut t),
                expect,
                "approach {approach:?}, gap {gap}, train {}",
                Arc::ptr_eq(ty, &train)
            );
        }
    }
}

/// How far each `[type]` searches its way (Omsi.exe 0x7d9128).
#[test]
fn the_search_range_follows_the_vehicle_type() {
    let f = Fixture::new();
    let range = |head: &str| {
        let ty = vehicle_type(&f, "v.ovh", head);
        model::ai_search_range(&ty.def)
    };
    assert_eq!(range(""), 500.0);
    assert_eq!(range("[type]\n1\n\n"), 20.0);
    assert_eq!(range("[type]\n2\n\n"), 1500.0);
    assert_eq!(range("[type]\n3\n\n"), 5000.0);
    assert_eq!(range("[type]\n4\n\n"), 1000.0);
}

#[test]
fn a_bus_beside_a_level_crossing_does_not_ring_it() {
    let f = Fixture::new();
    let mut t = traffic(&f, track_to_crossing(200.0));
    t.lights = vec![program(None)];
    // standing off the roads (a yard, a bay) just before the crossing, facing along the
    // track 3 m beside it
    let bus: PlayerBox = (DVec3::new(3.0, -8.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    t.tick(0.02, Some(bus));
    assert!(
        !t.lights[0].request[0],
        "the bus beside the track rang the crossing shut"
    );
    // a depot gate on a road path ahead of it still opens for it
    let mut t = traffic(&f, road_to_light(200.0));
    t.net.lanes[0].kind = LaneKind::Sidewalk;
    t.lights = vec![program(None)];
    t.tick(
        0.02,
        Some((DVec3::new(3.0, -8.0, 0.0), 0.0, 6.0, 1.25, 0.0)),
    );
    assert!(t.lights[0].request[0]);
}

#[test]
fn a_timetable_train_asks_past_its_planned_lanes() {
    // the route runs over many short pieces: the plan covers ten of them, the crossing is
    // some 480 m on
    let f = Fixture::new();
    let train = vehicle_type(&f, "railcar.ovh", "[type]\n2\n\n");
    let mut t = traffic(&f, pieced_track(24));
    t.lights = vec![program(None)];
    let vehicle = VehicleInstance::new(
        train.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let id = t.place_car(
        vehicle,
        LaneKind::Rail,
        4,
        0.0,
        train.clone(),
        0x91,
        None,
        None,
        Some(20.0),
        None,
    );
    let i = t.cars.iter().position(|c| c.id == id).unwrap();
    let mut st = t.cars[i].state.clone();
    st.set_route(&t.net, (4..26).collect(), 5.0);
    t.cars[i].state = st;
    assert!(
        asked(&mut t),
        "the train never asked the crossing beyond its plan"
    );
}

/// A track of 700 m forking into two crossing paths, light 0 straight on and light 1 on
/// the branch to the right.
fn forked_track() -> Network {
    let rail = |start: DVec3, length: f64, radius: f64| {
        LaneBuilder::arc(start, 0.0, length, radius, 0.0, LaneKind::Rail, 1.435)
    };
    let mut straight = rail(DVec3::ZERO, 10.0, 0.0);
    straight.traffic_light = Some((0, 0));
    let mut branch = rail(DVec3::ZERO, 10.0, 60.0);
    branch.traffic_light = Some((0, 1));
    let mut net = Network {
        lanes: vec![
            rail(DVec3::new(0.0, -700.0, 0.0), 700.0, 0.0),
            straight,
            branch,
        ],
        ..Default::default()
    };
    net.link(1.5);
    net
}

#[test]
fn the_players_train_asks_the_lights_on_every_branch_ahead() {
    let f = Fixture::new();
    let run = |s: f32, along: bool, train: bool, speed: f32| {
        let mut t = traffic(&f, forked_track());
        let mut ctl = TrafficLightController::new(vec![vec![(0, 400.0), (6, 20.0)]; 2], 0.0);
        ctl.approach = vec![None, None];
        t.lights = vec![ctl];
        t.player_rail = Some(PlayerRail {
            lane: 0,
            s,
            front: 0.0,
            along,
            train,
        });
        let p = t.net.lanes[0].at(s).0;
        t.tick(0.02, Some((p, 0.0, 10.0, 1.4, speed)));
        (t.lights[0].request[0], t.lights[0].request[1])
    };
    // a train or a tram 450 m off asks both branches' lights (rail lights, within the
    // player's 500 m search, 0x7e2574), 600 m off neither
    assert_eq!(run(250.0, true, true, 15.0), (true, true));
    assert_eq!(run(250.0, true, false, 8.0), (true, true));
    assert_eq!(run(100.0, true, true, 15.0), (false, false));
    assert_eq!(run(685.0, true, false, 8.0), (true, true));
    // backing away from the fork it asks nothing
    assert_eq!(run(660.0, true, false, -2.0), (false, false));
}

fn junction_with_a_second_light(cross_traffic_joins: bool) -> Network {
    let path = |start: DVec3, n: u16, light: (usize, usize)| {
        let mut lane = street(start, 0.0, 10.0);
        lane.source = 2;
        lane.key = Some(crate::traffic::LaneKey {
            tile: (0, 0),
            id: 10,
            path: n,
        });
        lane.traffic_light = Some(light);
        lane
    };
    let mut lanes = vec![
        street(DVec3::new(0.0, -100.0, 0.0), 0.0, 100.0),
        path(DVec3::ZERO, 0, (0, 0)),
        path(DVec3::new(0.0, 10.0, 0.0), 1, (0, 1)),
        street(DVec3::new(0.0, 20.0, 0.0), 0.0, 200.0),
    ];
    if cross_traffic_joins {
        lanes.push(street(DVec3::new(0.0, -30.0, 0.0), 0.0, 40.0));
    }
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}

#[test]
fn a_car_turning_onto_the_cross_traffics_path_does_not_ask_its_light() {
    let f = Fixture::new();
    let ty = f.ty.clone();
    for (cross_traffic_joins, second_asked) in [(true, false), (false, true)] {
        let mut t = traffic(&f, junction_with_a_second_light(cross_traffic_joins));
        assert_eq!(t.net.prev[2].len(), if cross_traffic_joins { 2 } else { 1 });
        let mut ctl = TrafficLightController::new(vec![vec![(0, 400.0), (6, 20.0)]; 2], 0.0);
        ctl.approach = vec![Some(100.0), Some(100.0)];
        t.lights = vec![ctl];
        place_front(&mut t, &ty, LaneKind::Street, 0, 5.0, 8.0, 0x51);
        t.tick(0.02, None);
        assert!(t.lights[0].request[0], "the car's own light was not asked");
        assert_eq!(
            t.lights[0].request[1], second_asked,
            "cross traffic joins: {cross_traffic_joins}"
        );
    }
}

/// A light stays asked while the rear sections of the player's vehicle still stand on its
/// path, after the front has left it (#3248): an articulated bus, a train's last car - the
/// barrier no longer comes down on them.
#[test]
fn the_players_rear_sections_keep_the_light_asked() {
    let f = Fixture::new();
    let run = |net: Network, tail: Vec<lights::TailPart>, rail: bool| {
        let mut t = traffic(&f, net);
        t.lights = vec![program(Some(0.0))];
        if rail {
            t.player_rail = Some(PlayerRail {
                lane: 2,
                s: 30.0,
                front: 0.0,
                along: true,
                train: true,
            });
        }
        t.player_tail = tail;
        let p = t.net.lanes[2].at(30.0).0;
        t.tick(0.02, Some((p, 0.0, 6.0, 1.25, 5.0)));
        t.lights[0].request[0]
    };
    let front = DVec3::new(0.0, 40.0, 0.0);
    // the bus's front 30 m past the light's path: only its rear section on the path asks
    let rear_on = vec![(front, 0.0, 6.0), (DVec3::new(0.0, 8.0, 0.0), 0.0, 6.0)];
    let rear_off = vec![(front, 0.0, 6.0), (DVec3::new(0.0, 25.0, 0.0), 0.0, 6.0)];
    assert!(run(road_to_light(120.0), rear_on, false));
    assert!(!run(road_to_light(120.0), rear_off, false));
    // a train's last car on the crossing, standing either way along the track
    let car = |heading: f64| {
        vec![
            (front, 0.0, 10.0),
            (DVec3::new(0.0, 4.0, 0.0), heading, 10.0),
        ]
    };
    assert!(run(track_to_crossing(200.0), car(0.0), true));
    assert!(run(track_to_crossing(200.0), car(180.0), true));
}

/// A crossing's track 10 m long under train cars 27 m long: asked wherever the train stands
/// over it, also between a car's middle and its rear or between two cars. It was not asked
/// there for a moment, and the barriers opened under the train (#5462).
#[test]
fn a_crossing_shorter_than_a_train_car_stays_asked_under_it() {
    let f = Fixture::new();
    let mut t = traffic(&f, track_to_crossing(200.0));
    let on = (0..t.net.lanes.len())
        .find(|&l| t.net.lanes[l].traffic_light.is_some())
        .expect("the crossing's track");
    let (lo, hi) = (t.net.lanes[on].at(0.0).0.y, t.net.lanes[on].at(1e6).0.y);
    assert!(hi - lo < 13.0, "a short track: {lo} .. {hi}");
    t.lights = vec![program(Some(0.0))];
    for step in 0..=220 {
        // (the middle of the first of three cars, 28 m from each other)
        let front = lo + 0.5 * step as f64;
        let parts: Vec<lights::TailPart> = (0..3)
            .map(|k| (DVec3::new(0.0, front - 28.0 * k as f64, 0.0), 0.0, 13.5))
            .collect();
        let rear = front - 56.0 - 13.5;
        let asked = !t.tail_lights(&parts, LaneKind::Rail).is_empty();
        if front > lo + 0.1 && rear < hi - 0.1 {
            assert!(asked, "the train from {front} back to {rear} stands on it");
        } else if rear > hi + 3.0 {
            assert!(!asked, "the train has left, its rear at {rear}");
        }
    }
}

/// An AI car whose front has just driven off the light's path asks it until its rear has.
#[test]
fn an_ai_cars_rear_on_the_path_keeps_the_light_asked() {
    let f = Fixture::new();
    let run = |s: f32| {
        let mut t = traffic(&f, road_to_light(120.0));
        t.lights = vec![program(Some(0.0))];
        let ty = f.ty.clone();
        let id = place_front(&mut t, &ty, LaneKind::Street, 2, 150.0, 0.0, 0x33);
        let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
        c.state.s = s;
        c.vehicle.position = t.net.lanes[2].at(s).0;
        c.vehicle.heading = 0.0;
        let rear = c.state.rear;
        (asked(&mut t), rear)
    };
    let (on, rear) = run(0.5);
    assert!(rear > 1.0, "the fixture car is {rear} m behind its origin");
    assert!(on, "the car's rear was still on the light's path");
    assert!(!run(rear + 3.0).0, "the whole car has left the path");
}

/// Multiplayer: a client waits for its host at a stop point, but a light the host tells
/// nothing of (a crossing the server has no program for) runs here and hears the player: it
/// stood red for good.
#[test]
fn a_light_the_host_does_not_tell_of_turns_for_the_player() {
    let f = Fixture::new();
    // red until somebody asks at 2 s, then green
    let demand = || {
        TrafficLightController::from_program(
            vec![(vec![(0, 4.0), (6, 20.0)], Some(20.0))],
            Some(24.0),
            &[[0.0, 2.0, 1.0]],
            &[],
        )
    };
    let at_the_line = (DVec3::new(0.0, -6.0, 0.0), 0.0, 5.0, 1.25, 0.0);
    let run = |told: bool| {
        let mut t = traffic(&f, road_to_light(120.0));
        t.lights = vec![demand()];
        t.controller_of_object.insert(7, 0);
        t.mirror = true;
        let mut green = false;
        for k in 0..400 {
            if told && k % 20 == 0 {
                t.set_light_state(7, 2.0, true, 0.0);
            }
            t.tick(0.05, Some(at_the_line));
            green |= t.lights[0].state(0) == 6;
        }
        green
    };
    assert!(
        run(false),
        "the light the host is silent about never turned"
    );
    assert!(!run(true), "the host's clock was overruled");
}
