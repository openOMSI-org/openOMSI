//! What an AI tram tells its scripts of the track, and the signals behind a train's last cars.

use super::bus_service::AiTimetable;
use super::scenario_tests::{Fixture, traffic};
use super::*;
use crate::traffic::{LaneBuilder, LaneKey};
use omsi_map::ailists::SignalRoute;

/// Three rail lanes in a row, map ids 1 to 3, the middle one in a curve of `radius` m.
fn track(radius: f64) -> Network {
    let mut net = Network::default();
    let (mut at, mut heading) = (DVec3::ZERO, 0.0);
    for (k, r) in [0.0, radius, 0.0].into_iter().enumerate() {
        let mut lane = LaneBuilder::arc(at, heading, 80.0, r, 0.0, LaneKind::Rail, 1.435);
        lane.key = Some(LaneKey {
            tile: (0, 0),
            id: k as i64 + 1,
            path: 0,
        });
        let end;
        (end, heading) = crate::traffic::arc_point(at, heading, 80.0, r);
        at = end.extend(0.0);
        net.lanes.push(lane);
    }
    net.link(1.5);
    net
}

pub(super) fn rail_vehicle(f: &Fixture) -> Arc<VehicleType> {
    let vars = "boogie_0_rot\nboogie_1_rot\nAxle_Steering_0_L\nboogie_0_invradius\n\
                boogie_1_invradius\nwire\n";
    std::fs::write(f.dir.join("vars.txt"), vars).unwrap();
    let osc = "{frame_ai}\n6 0 5 (M.V.GetHeightAbovePoint) (S.L.wire)\n{end}\n\
               {frame}\n6 0 5 (M.V.GetHeightAbovePoint) (S.L.wire)\n{end}\n";
    std::fs::write(f.dir.join("tram.osc"), osc).unwrap();
    let path = f.dir.join("tram.bus");
    std::fs::write(
        &path,
        "[type]\n2\n[boogies]\n5\n0\n[boundingbox]\n2.4\n14\n3\n0\n0\n1.5\n[model]\nmodel.cfg\n\
         [varnamelist]\n1\nvars.txt\n[script]\n1\ntram.osc\n",
    )
    .unwrap();
    Arc::new(VehicleType::load_ai(&f.dir, &path).unwrap())
}

pub(super) fn put(
    t: &mut TrafficSim,
    ty: &Arc<VehicleType>,
    lane: usize,
    s: f32,
    speed: f32,
) -> usize {
    let vehicle = VehicleInstance::new(
        ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let id = t.place_car(
        vehicle,
        LaneKind::Rail,
        lane,
        s,
        ty.clone(),
        1,
        None,
        None,
        Some(speed),
        None,
    );
    t.cars.iter().position(|c| c.id == id).unwrap()
}

/// A wire 7 m over the road.
struct Wire;

impl crate::rigid::Ground for Wire {
    fn probe(&self, _: f64, _: f64, _: f64) -> crate::rigid::GroundProbe {
        crate::rigid::GroundProbe {
            below: Some(0.0),
            above: Some(7.0),
        }
    }
}

#[test]
fn an_ai_trams_bogies_turn_with_the_curve() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    assert!(ty.def.is_rail());
    let turn = |radius: f64| {
        let mut t = traffic(&f, track(radius));
        let i = put(&mut t, &ty, 1, 40.0, 4.0);
        for _ in 0..10 {
            t.tick(0.05, None);
        }
        let v = &t.cars[i].vehicle;
        let get = |n: &str| v.var(n).unwrap_or_else(|| panic!("no {n}"));
        assert!((get("Axle_Steering_0_L") - get("boogie_0_rot").to_radians()).abs() < 1e-5);
        (
            get("boogie_0_rot"),
            get("boogie_1_rot"),
            get("boogie_0_invradius"),
        )
    };
    // to the right, 10 m between the bogies on a radius of 50 m: 5 / 50 rad each way
    let (front, rear, bend) = turn(50.0);
    assert!((front - 5.7).abs() < 1.0, "{front}");
    assert!((rear + 5.7).abs() < 1.0, "{rear}");
    assert!((bend.abs() - 0.02).abs() < 0.003, "{bend}");
    let (left, _, other) = turn(-50.0);
    assert!((left + 5.7).abs() < 1.0, "{left}");
    assert!(bend * other < 0.0, "{bend} {other}");
    let (straight, _, none) = turn(0.0);
    assert!(
        straight.abs() < 0.01 && none.abs() < 1e-5,
        "{straight} {none}"
    );
}

#[test]
fn an_ai_trams_script_finds_the_wire() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let mut t = traffic(&f, track(0.0));
    let i = put(&mut t, &ty, 1, 40.0, 4.0);
    let read = |t: &mut TrafficSim| {
        for _ in 0..10 {
            t.tick(0.05, None);
        }
        t.cars[i].vehicle.var("wire").unwrap()
    };
    let nothing = read(&mut t);
    t.cars[i].vehicle.contact = Some(Arc::new(Wire));
    let wire = read(&mut t);
    assert!((wire - nothing).abs() > 0.5, "{nothing} {wire}");
    // and it is still on its rails, not standing on that ground
    assert!(t.cars[i].vehicle.position.z.abs() < 0.5);
}

#[test]
fn rail_at_looks_back_over_the_lanes_before_the_first_one() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let mut t = traffic(&f, track(0.0));
    let i = put(&mut t, &ty, 1, 10.0, 0.0);
    let st = &t.cars[i].state;
    let at = |d: f32| st.rail_at(&t.net, d).map(|(l, s)| (l, s.round()));
    let s = st.s.round();
    assert_eq!(at(0.0), Some((1, s)));
    assert_eq!(at(-s - 20.0), Some((0, 60.0)));
    assert_eq!(at(-s - 200.0), None, "past the end of the track");
}

#[test]
fn a_signal_stays_at_stop_until_the_last_car_has_left_its_route() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let mut t = traffic(&f, track(0.0));
    let routes = [SignalRoute {
        kind: 0,
        signal: (900, 0),
        entries: vec![[2, 0, 0, 0]],
        dist_signal: None,
        next_signal: None,
        speed_limit: None,
    }];
    // one train has its first car on the lane after the route, another comes up to the signal
    let ahead = put(&mut t, &ty, 2, 40.0, 0.0);
    let behind = put(&mut t, &ty, 0, 30.0, 0.0);
    for (car, lane) in [(ahead, 2), (behind, 0)] {
        t.cars[car].state.route = vec![0, 1, 2];
        t.cars[car].state.route_index = lane;
    }
    t.cars[ahead].tail = 60.0;
    let aspect = |t: &mut TrafficSim| t.signal_aspects(&routes, None).get(&900).copied();
    assert_eq!(aspect(&mut t), Some(0.0), "its last cars are on the route");
    t.cars[ahead].tail = 20.0;
    assert_eq!(aspect(&mut t), Some(1.0), "the route is clear");
}

/// A single track of four pieces (80 m each), both ways: lanes 0 to 3 go east, 4 to 7 west. The
/// trains going east have the signal 900 before the pieces `east`, the others 901 before `west`.
fn single_track(f: &Fixture, east: &[i64], west: &[i64]) -> (TrafficSim, [SignalRoute; 2]) {
    let mut net = Network::default();
    for (k, back) in (0..4)
        .map(|k| (k, false))
        .chain((0..4).rev().map(|k| (k, true)))
    {
        let at = DVec3::new(0.0, 80.0 * (k + usize::from(back)) as f64, 0.0);
        let heading = if back { 180.0 } else { 0.0 };
        let mut lane = LaneBuilder::arc(at, heading, 80.0, 0.0, 0.0, LaneKind::Rail, 1.435);
        lane.key = Some(LaneKey {
            tile: (0, 0),
            id: k as i64 + 1,
            path: 0,
        });
        net.lanes.push(lane);
    }
    net.link(1.5);
    let route = |signal, pieces: &[i64]| SignalRoute {
        signal: (signal, 0),
        entries: pieces.iter().map(|&p| [p, 0, 0, 0]).collect(),
        ..Default::default()
    };
    let routes = [route(900, east), route(901, west)];
    let mut t = traffic(f, net);
    t.signal_routes = signal_routes::SignalRoutes::new(&routes);
    (t, routes)
}

fn put_on(t: &mut TrafficSim, ty: &Arc<VehicleType>, way: [usize; 4], s: f32) -> usize {
    let i = put(t, ty, way[0], s, 0.0);
    t.cars[i].state.route = way.to_vec();
    t.cars[i].state.route_index = 0;
    i
}

fn move_to(t: &mut TrafficSim, i: usize, lane: usize, s: f32) {
    let st = &mut t.cars[i].state;
    (st.lane, st.route_index, st.s) = (lane, lane, s);
}

const EAST: [usize; 4] = [0, 1, 2, 3];
const WEST: [usize; 4] = [4, 5, 6, 7];

/// Where train `i` has to stop, after a step of the signal routes as they are now.
fn stop_of(t: &mut TrafficSim, i: usize) -> Option<f32> {
    t.index_of = t.cars.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
    t.step_signal_routes();
    t.signal_stop(i)
}

#[test]
fn of_two_trains_that_face_each_other_one_waits_at_its_signal() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, routes) = single_track(&f, &[2, 3], &[3, 2]);
    let east = put_on(&mut t, &ty, EAST, 50.0);
    let west = put_on(&mut t, &ty, WEST, 50.0);
    assert_eq!(
        stop_of(&mut t, east),
        None,
        "the first to ask gets the track"
    );
    assert_eq!(stop_of(&mut t, west), Some(30.0), "before the single track");
    let shown = t.signal_aspects(&routes, None);
    assert_eq!((shown[&900], shown[&901]), (1.0, 0.0));
    // it is on the track, and then gone
    move_to(&mut t, east, 1, 50.0);
    t.time += 60.0;
    assert_eq!(stop_of(&mut t, west), Some(30.0), "a train is on it");
    t.cars[east].gone = true;
    assert_eq!(stop_of(&mut t, west), Some(30.0), "it still stands there");
    t.cars.remove(east);
    assert_eq!(stop_of(&mut t, west - 1), None);
}

#[test]
fn a_train_stops_where_the_signal_stands_for_as_long_as_the_track_is_occupied() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[2, 3], &[3, 2]);
    // (the signal is 20 m before the track it guards, 3 m beside the rails)
    let places = [(901, DVec3::new(3.0, 260.0, 0.0))];
    t.signal_routes.set_places(1, places.into_iter());
    let east = put_on(&mut t, &ty, EAST, 50.0);
    move_to(&mut t, east, 1, 50.0);
    let west = put_on(&mut t, &ty, WEST, 20.0);
    let stop = stop_of(&mut t, west).unwrap();
    assert!((stop - 40.0).abs() < 0.1, "{stop}");
    let id = t.cars[west].id;
    t.time += 1000.0;
    assert_eq!(
        stop_of(&mut t, west),
        Some(stop),
        "the other is still there"
    );
    assert!(!t.signal_routes.jammed(id, t.time), "a rightful wait");
}

#[test]
fn a_train_waits_five_minutes_for_one_that_has_the_track_and_does_not_come() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[2, 3], &[3, 2]);
    let east = put_on(&mut t, &ty, EAST, 50.0);
    let west = put_on(&mut t, &ty, WEST, 50.0);
    for _ in 0..=30 {
        assert_eq!(stop_of(&mut t, east), None);
        assert_eq!(stop_of(&mut t, west), Some(30.0));
        t.time += 10.0;
    }
    assert_eq!(stop_of(&mut t, west), None);
    assert_eq!(stop_of(&mut t, east), Some(30.0), "now it is the other's");
}

#[test]
fn a_train_keeps_its_track_until_its_last_car_has_left_it() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[1, 2, 3], &[3, 2]);
    let places = [(900, DVec3::new(3.0, 75.0, 0.0))];
    t.signal_routes.set_places(1, places.into_iter());
    let east = put_on(&mut t, &ty, EAST, 50.0);
    let west = put_on(&mut t, &ty, WEST, 50.0);
    assert_eq!(stop_of(&mut t, east), None);
    // (past its signal, on the route's first piece: not yet on what the other asks for)
    move_to(&mut t, east, 0, 78.0);
    for _ in 0..4 {
        assert_eq!(stop_of(&mut t, east), None);
        assert_eq!(stop_of(&mut t, west), Some(30.0));
        t.time += 15.0;
    }
    move_to(&mut t, east, 3, 70.0);
    stop_of(&mut t, east);
    assert_eq!(stop_of(&mut t, west), None);
}

#[test]
fn a_train_that_waits_for_its_departure_does_not_ask_for_the_track() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[2, 3], &[3, 2]);
    let early = put_on(&mut t, &ty, EAST, 50.0);
    let vehicle = VehicleInstance::new(
        ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let setup = BusSetup {
        route: EAST.to_vec(),
        stops: Vec::new(),
        number: None,
        hof: None,
        timetable: AiTimetable {
            line: String::new(),
            terminus: String::new(),
            stops: Vec::new(),
        },
    };
    let rail = LaneKind::Rail;
    let id = t.place_car(
        vehicle,
        rail,
        0,
        50.0,
        ty.clone(),
        2,
        None,
        None,
        Some(0.0),
        Some(setup),
    );
    let served = t.cars.iter().position(|c| c.id == id).unwrap();
    t.cars[early].bus = t.cars[served].bus.take();
    t.cars[served].gone = true;
    let phase = |t: &mut TrafficSim, p| t.cars[early].bus.as_mut().unwrap().phase = p;
    phase(&mut t, Phase::Waiting);
    let west = put_on(&mut t, &ty, WEST, 50.0);
    assert_eq!(stop_of(&mut t, early), None);
    assert_eq!(stop_of(&mut t, west), None, "the track is free");
    phase(&mut t, Phase::Running);
    assert_eq!(stop_of(&mut t, early), Some(30.0));
}

#[test]
fn a_train_on_the_second_track_of_a_piece_is_not_in_the_way() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, routes) = single_track(&f, &[2, 3], &[3, 2]);
    t.net.lanes[6].key.as_mut().unwrap().path = 1;
    let east = put_on(&mut t, &ty, EAST, 50.0);
    let beside = put_on(&mut t, &ty, WEST, 50.0);
    let st = &mut t.cars[beside].state;
    (st.lane, st.route_index) = (6, 2);
    assert_eq!(stop_of(&mut t, east), None);
    assert_eq!(
        t.signal_aspects(&routes, None)[&900],
        1.0,
        "and it shows so"
    );
}

#[test]
fn a_halt_on_the_way_does_not_cost_a_train_its_track() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[1, 2, 3], &[3, 2]);
    let places = [(900, DVec3::new(3.0, 40.0, 0.0))];
    t.signal_routes.set_places(1, places.into_iter());
    let east = put_on(&mut t, &ty, EAST, 20.0);
    let west = put_on(&mut t, &ty, WEST, 50.0);
    assert_eq!(stop_of(&mut t, east), None);
    move_to(&mut t, east, 0, 60.0);
    for _ in 0..70 {
        assert_eq!(stop_of(&mut t, west), Some(30.0));
        t.time += 10.0;
    }
}

#[test]
fn a_train_in_the_station_behind_the_single_track_holds_nobody() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[2, 3, 4], &[3, 2]);
    // (the trains going west leave from the other track of the station)
    t.net.lanes[4].key.as_mut().unwrap().path = 1;
    let east = put_on(&mut t, &ty, EAST, 50.0);
    let west = put_on(&mut t, &ty, WEST, 50.0);
    assert_eq!(stop_of(&mut t, east), None);
    move_to(&mut t, east, 2, 70.0);
    assert_eq!(stop_of(&mut t, west), Some(30.0));
    move_to(&mut t, east, 3, 70.0);
    assert_eq!(stop_of(&mut t, west), None);
}

#[test]
fn a_train_put_out_on_a_route_has_its_track() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[1, 2, 3], &[3, 2]);
    let places = [(900, DVec3::new(3.0, 40.0, 0.0))];
    t.signal_routes.set_places(1, places.into_iter());
    let west = put_on(&mut t, &ty, WEST, 50.0);
    assert_eq!(stop_of(&mut t, west), None);
    // (past its signal, on a piece that the other one, still before its own, does not ask for)
    put_on(&mut t, &ty, EAST, 50.0);
    assert_eq!(stop_of(&mut t, west), Some(30.0));
}

#[test]
fn the_players_train_past_its_signal_has_its_track() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, routes) = single_track(&f, &[1, 2, 3], &[3, 2]);
    let places = [(900, DVec3::new(3.0, 40.0, 0.0))];
    t.signal_routes.set_places(1, places.into_iter());
    let west = put_on(&mut t, &ty, WEST, 50.0);
    let player = |t: &mut TrafficSim, lane, s, along| {
        t.player_rail = Some(PlayerRail {
            lane,
            s,
            front: 10.0,
            along,
            train: true,
        });
        stop_of(t, west)
    };
    assert_eq!(player(&mut t, 0, 25.0, true), None, "before its signal");
    // (on a piece that the other one does not ask for)
    assert_eq!(player(&mut t, 0, 35.0, true), Some(30.0));
    assert_eq!(t.signal_aspects(&routes, Some((0, true)))[&901], 0.0);
    assert_eq!(player(&mut t, 0, 35.0, false), None, "it turned round");
    // (against the direction of its lane, which is the other way's)
    assert_eq!(player(&mut t, 7, 45.0, false), Some(30.0));
    assert_eq!(player(&mut t, 3, 20.0, true), None, "it is through");
}

/// Two signals one behind the other for the trains going east, the player's train past the first.
fn player_before_the_second_signal(f: &Fixture) -> (TrafficSim, [SignalRoute; 3]) {
    let (mut t, [first, west]) = single_track(f, &[1, 2], &[3, 2]);
    let mut second = first.clone();
    second.signal.0 = 902;
    second.entries = vec![[2, 0, 0, 0], [3, 0, 0, 0]];
    let routes = [first, west, second];
    t.signal_routes = signal_routes::SignalRoutes::new(&routes);
    let places = [(900, 40.0), (902, 150.0)].map(|(id, y)| (id, DVec3::new(3.0, y, 0.0)));
    t.signal_routes.set_places(1, places.into_iter());
    t.player_rail = Some(PlayerRail {
        lane: 0,
        s: 45.0,
        front: 10.0,
        along: true,
        train: true,
    });
    t.step_signal_routes();
    (t, routes)
}

#[test]
fn the_players_train_does_not_close_its_own_next_signal() {
    let (mut t, routes) = player_before_the_second_signal(&Fixture::new());
    let shown = t.signal_aspects(&routes, Some((0, true)));
    assert_eq!(shown[&902], 1.0);
    assert_eq!(shown[&901], 0.0, "the way towards the player");
}

#[test]
fn a_train_before_the_players_does_not_wait_for_it() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = player_before_the_second_signal(&f);
    let east = put(&mut t, &ty, 1, 30.0, 0.0);
    t.cars[east].state.route = vec![1, 2, 3];
    t.cars[east].state.route_index = 0;
    assert_eq!(stop_of(&mut t, east), None);
    // (the player's train close behind it, on the same piece)
    let rail = t.player_rail.as_mut().unwrap();
    (rail.lane, rail.s) = (1, 5.0);
    assert_eq!(stop_of(&mut t, east), None);
    (t.cars[east].state.s, t.player_rail.as_mut().unwrap().s) = (5.0, 40.0);
    assert_eq!(stop_of(&mut t, east), Some(65.0), "behind the player's");
}

#[test]
fn of_two_trains_that_wait_for_each_other_one_is_taken_off() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[2, 3, 4], &[3, 2, 1]);
    for way in [EAST, WEST] {
        put_on(&mut t, &ty, way, 50.0);
    }
    let run = |t: &mut TrafficSim, secs: usize| {
        (0..secs * 10).for_each(|_| t.tick(0.1, None));
        assert_eq!(t.cars.len(), 2);
        t.cars.iter().filter(|c| c.gone).count()
    };
    assert_eq!(run(&mut t, 50), 0);
    assert!(t.cars.iter().all(|c| c.light_hold && c.state.speed < 0.1));
    assert_eq!(run(&mut t, 400), 1, "the other goes on once it is away");
}

#[test]
fn a_train_on_its_last_way_out_keeps_its_track() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[1, 2, 3], &[3, 2]);
    let places = [(900, DVec3::new(3.0, 40.0, 0.0))];
    t.signal_routes.set_places(1, places.into_iter());
    let east = put_on(&mut t, &ty, EAST, 50.0);
    let west = put_on(&mut t, &ty, WEST, 50.0);
    t.cars[east].gone = true;
    assert_eq!(stop_of(&mut t, west), Some(30.0));
}

#[test]
fn a_long_train_over_points_keeps_the_track_under_its_last_cars() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let (mut t, _) = single_track(&f, &[1, 2, 3], &[2, 1]);
    let places = [(900, DVec3::new(3.0, 75.0, 0.0))];
    t.signal_routes.set_places(1, places.into_iter());
    let east = put_on(&mut t, &ty, EAST, 50.0);
    let west = put_on(&mut t, &ty, WEST, 50.0);
    // (fast enough to ask from the piece before)
    t.cars[west].state.speed = 20.0;
    assert_eq!(stop_of(&mut t, east), None);
    move_to(&mut t, east, 1, 50.0);
    assert_eq!(stop_of(&mut t, west), Some(110.0));
    // (two tracks join before the last piece, and it still stands on the second one)
    t.net.prev[3] = vec![2, 4];
    t.cars[east].tail = 150.0;
    move_to(&mut t, east, 3, 10.0);
    assert_eq!(stop_of(&mut t, west), Some(110.0));
    t.cars[east].tail = 0.0;
    move_to(&mut t, east, 3, 70.0);
    assert_eq!(stop_of(&mut t, west), None);
}
