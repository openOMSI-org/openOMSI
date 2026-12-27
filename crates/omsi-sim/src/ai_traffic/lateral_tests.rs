//! Scenes for the sideways moves (`lateral`): lanes changed into one car at a time, no
//! swinging from lane to lane, a route change that waits instead of jumping, lanes that
//! close to cars, and passing on the other half of the road - when it may, and when it may
//! not.

use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{Lane, LaneBuilder};
use std::sync::atomic::{AtomicUsize, Ordering};

const DT: f32 = super::fixed_step::SIM_DT;

#[test]
fn parking_approach_leaves_room_for_comfortable_braking() {
    assert_eq!(lateral::park_approach_distance(0.0, 3.0), 80.0);
    assert_eq!(lateral::park_approach_distance(15.0, 3.0), 80.0);
    assert!((lateral::park_approach_distance(22.0, 3.0) - 100.666_67).abs() < 0.01);
    assert_eq!(lateral::park_approach_distance(22.0, 0.0), 262.0);
}

/// A space chosen far ahead on the next lane (235 m, past the old 200 m look): the car
/// keeps its plan, indicates before it moves over, and stops in the space, not past it.
#[test]
fn a_car_parks_in_a_space_far_ahead_on_the_next_lane() {
    let f = Fixture::new();
    let net = net_of(
        vec![street(0.0, 0.0, 0.0, 250.0), street(0.0, 250.0, 0.0, 300.0)],
        &[],
    );
    let mut t = traffic(&f, net);
    let me = add_car(&mut t, &f, 0, 20.0, 0xb0b, Some(12.0));
    set_route(&mut t, me, vec![0, 1], 20.0);
    car_mut(&mut t, me).park = Some(ParkPlan {
        key: 7,
        lane: 1,
        s: 5.0,
        lat: 2.5,
        ramped: false,
        done: false,
    });
    let mut signalled = false;
    let mut parked = false;
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).expect("the car is still there");
        let plan = c.park.expect("the car dropped its parking plan");
        signalled |= c.state.signal == 2;
        if c.state.lateral > 0.3 {
            assert!(signalled, "it moved over before indicating");
        }
        assert!(
            c.state.lane == 0 || c.state.s < 9.0,
            "it drove past the space: lane {} s {}",
            c.state.lane,
            c.state.s
        );
        if plan.done {
            parked = true;
            break;
        }
    }
    assert!(parked, "it did not park in the space");
}

/// The same space approached faster and with weak brakes: the plan holds, the indicator,
/// once on, stays on until the car is in the space, and it never passes the space.
#[test]
fn a_fast_car_with_weak_brakes_keeps_its_parking_plan_and_signal() {
    for (speed, decel) in [(16.0, 3.0), (19.0, 1.5), (12.0, 1.0)] {
        let f = Fixture::new();
        let net = net_of(
            vec![street(0.0, 0.0, 0.0, 250.0), street(0.0, 250.0, 0.0, 300.0)],
            &[],
        );
        let mut t = traffic(&f, net);
        let me = add_car(&mut t, &f, 0, 20.0, 0xb0c, Some(speed));
        set_route(&mut t, me, vec![0, 1], speed);
        car_mut(&mut t, me).state.decel = decel;
        car_mut(&mut t, me).park = Some(ParkPlan {
            key: 7,
            lane: 1,
            s: 5.0,
            lat: 2.5,
            ramped: false,
            done: false,
        });
        let mut signalled = false;
        let mut parked = false;
        for _ in 0..(90.0 / DT) as usize {
            t.tick(DT, None);
            let c = car(&t, me).expect("the car is still there");
            let plan = c
                .park
                .unwrap_or_else(|| panic!("{speed} m/s, {decel} m/s²: the plan was dropped"));
            if signalled && !plan.done {
                assert_eq!(
                    c.state.signal, 2,
                    "{speed} m/s, {decel} m/s²: the indicator went off"
                );
            }
            signalled |= c.state.signal == 2;
            assert!(
                c.state.lane == 0 || c.state.s < 9.0,
                "{speed} m/s, {decel} m/s²: past the space at s {}",
                c.state.s
            );
            if plan.done {
                parked = true;
                break;
            }
        }
        assert!(parked, "{speed} m/s, {decel} m/s²: it did not park");
    }
}

/// A vehicle type with no model and no scripts, in a folder of its own.
pub(crate) struct Fixture {
    dir: std::path::PathBuf,
    ty: Arc<VehicleType>,
}

impl Fixture {
    pub(crate) fn new() -> Fixture {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omsi-traffic-lateral-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("car.bus"), "[model]\nmodel.cfg\n[mass]\n7\n").unwrap();
        std::fs::write(dir.join("model.cfg"), "").unwrap();
        let ty = Arc::new(VehicleType::load_ai(&dir, &dir.join("car.bus")).unwrap());
        Fixture { dir, ty }
    }

    pub(crate) fn vehicle(&self) -> VehicleInstance {
        let host = crate::VehicleHost::new(crate::SimClock::default());
        VehicleInstance::new(self.ty.clone(), host)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(crate) fn traffic(f: &Fixture, mut net: Network) -> TrafficSim {
    net.build_grid();
    net.compute_reach();
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
        group_curves: false,
        group_uvg: Vec::new(),
        uvg_defaults: Vec::new(),
    };
    TrafficSim::assemble(
        &f.dir,
        net,
        random,
        Vec::new(),
        HashMap::new(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    )
}

pub(crate) fn add_car(
    t: &mut TrafficSim,
    f: &Fixture,
    lane: usize,
    s: f32,
    seed: u64,
    speed: Option<f32>,
) -> u64 {
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    t.place_car(
        vehicle,
        LaneKind::Street,
        lane,
        s,
        f.ty.clone(),
        seed,
        None,
        None,
        speed,
        None,
    )
}

pub(crate) fn street(x: f64, y: f64, heading: f64, length: f64) -> Lane {
    LaneBuilder::arc(
        DVec3::new(x, y, 0.0),
        heading,
        length,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    )
}

/// A lane closed to cars: it goes on as a bus lane.
fn bus_lane(mut l: Lane) -> Lane {
    l.no_cars = true;
    l.rule_bus = true;
    l
}

pub(crate) fn net_of(lanes: Vec<Lane>, beside: &[(usize, usize)]) -> Network {
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    // (`left` lies to the left of `right`, both northbound)
    for &(left, right) in beside {
        net.lanes[left].right = Some(right);
        net.lanes[right].left = Some(left);
    }
    net
}

pub(super) fn car(t: &TrafficSim, id: u64) -> Option<&AiCar> {
    t.cars.iter().find(|c| c.id == id)
}

pub(super) fn car_mut(t: &mut TrafficSim, id: u64) -> &mut AiCar {
    t.cars.iter_mut().find(|c| c.id == id).unwrap()
}

fn set_route(t: &mut TrafficSim, id: u64, route: Vec<usize>, s: f32) {
    let TrafficSim { net, cars, .. } = t;
    cars.iter_mut()
        .find(|c| c.id == id)
        .unwrap()
        .state
        .set_route(net, route, s);
}

/// Do two AI vehicles' bodies overlap (by more than `slack` m)?
fn any_overlap(t: &TrafficSim, slack: f64) -> Option<(u64, u64)> {
    let feet = t.footprints();
    for (a, fa) in feet.iter().enumerate() {
        for fb in feet.iter().skip(a + 1) {
            if fa.car != fb.car && fa.overlaps(fb, -slack) {
                return Some((t.cars[fa.car].id, t.cars[fb.car].id));
            }
        }
    }
    None
}

/// Does car `id`'s body overlap the parked car standing at `s` of `lane`, `lat` to the side?
fn hits_parked(t: &TrafficSim, id: u64, lane: usize, s: f32, lat: f32) -> bool {
    let c = car(t, id).unwrap();
    let (q, h) = t.net.lanes[lane].at(s);
    let hr = (h as f64).to_radians();
    let centre = q.truncate() + DVec2::new(hr.cos(), -hr.sin()) * lat as f64;
    let parked = Footprint::from_obb(
        usize::MAX,
        &Obb::vehicle(centre, h as f64, 2.3, 2.3, 0.9),
        0.0,
    );
    car_foot(c, 0.0).overlaps(&parked, -0.05)
}

/// Three lanes north side by side for 150 m (0 left, 1 middle, 2 right); after them the
/// middle goes on for 300 m, the outer two go on as bus lanes.
fn closing_outer_lanes() -> Network {
    let lanes = vec![
        street(-3.5, 0.0, 0.0, 150.0),
        street(0.0, 0.0, 0.0, 150.0),
        street(3.5, 0.0, 0.0, 150.0),
        bus_lane(street(-3.5, 150.0, 0.0, 300.0)),
        street(0.0, 150.0, 0.0, 2000.0),
        bus_lane(street(3.5, 150.0, 0.0, 300.0)),
    ];
    net_of(lanes, &[(0, 1), (1, 2)])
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
fn a_wish_to_change_lanes_holds_before_the_car_moves_over() {
    // a slow car ahead on the right lane, the left lane free: the overtake begins only once
    // the wish has held for a while
    let f = Fixture::new();
    let lanes = vec![
        street(-3.5, 0.0, 0.0, 1500.0),
        street(0.0, 0.0, 0.0, 1500.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    let slow = add_car(&mut t, &f, 1, 60.0, 0x505, Some(4.0));
    let me = add_car(&mut t, &f, 1, 25.0, 0x606, Some(12.0));
    car_mut(&mut t, slow).state.max_speed_kmh = 15.0;
    car_mut(&mut t, me).state.change_cooldown = 0.0;
    let (mut wished, mut moved) = (None, None);
    let (mut blinks, mut sideways, mut dark) = (None, None, false);
    for _ in 0..(20.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).unwrap();
        if wished.is_none() && c.sideways.wish.is_some() {
            wished = Some(t.time);
        }
        if moved.is_none() && c.state.change.is_some() {
            moved = Some(t.time);
        }
        // the indicator from the wish on, without a break, until the car moves sideways
        if blinks.is_none() && c.state.blinker == 1 {
            blinks = Some(t.time);
        }
        if sideways.is_none() && c.state.change.is_some_and(|x| x.t > 0.0) {
            sideways = Some(t.time);
        }
        dark |= blinks.is_some() && sideways.is_none() && c.state.blinker != 1;
    }
    let (w, m) = (
        wished.expect("it wants to overtake"),
        moved.expect("it overtakes"),
    );
    assert!(
        m - w >= lateral::WISH_HOLD - 0.05,
        "it moved over {:.2} s after it wished to",
        m - w
    );
    let (b, s) = (blinks.expect("it indicates"), sideways.expect("it moves"));
    assert!(
        s - b >= 3.0,
        "it indicated {:.2} s before it moved sideways",
        s - b
    );
    assert!(!dark, "the indicator went off before the move");
}

#[test]
fn a_car_moves_over_at_once_to_let_the_players_bus_out_of_its_bay() {
    // two lanes north, the car on the right one coming up behind a bus standing in a bay
    // on its right. The bus indicates left; the car takes the free lane beside it rather
    // than waiting for the bus to pull out in front of it.
    let f = Fixture::new();
    let lanes = vec![street(-3.5, 0.0, 0.0, 600.0), street(0.0, 0.0, 0.0, 600.0)];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    t.yield_out_lane_change = true;
    let id = add_car(&mut t, &f, 1, 60.0, 0x606, Some(5.0));
    // (a car driving along, not one just put on the road: those keep their lane for 5 s)
    car_mut(&mut t, id).state.change_cooldown = 0.0;
    let bus: PlayerBox = (DVec3::new(1.2, 95.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    t.player_blinker = 1; // left, out of the bay on the right
    t.tick(DT, Some(bus));

    let c = car(&t, id).expect("still on the road");
    let change = c.state.change.expect("the car changes lane for the bus");
    assert_eq!(change.to, 0, "it moves into the free lane on its left");
    assert!(
        change.bypass,
        "it is a short move, like going round an obstacle"
    );
    assert_eq!(c.sideways.why, "bypass");
}

#[test]
fn a_car_stops_to_let_the_players_bus_out_by_default() {
    // without `OMSI_AI_YIELD_OUT_CHANGE` the old behaviour stays: the car brakes for the
    // signalling bus instead of leaving its lane to get past it
    let f = Fixture::new();
    let lanes = vec![street(-3.5, 0.0, 0.0, 600.0), street(0.0, 0.0, 0.0, 600.0)];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    t.yield_out_lane_change = false;
    let id = add_car(&mut t, &f, 1, 60.0, 0x606, Some(5.0));
    // (a car driving along, not one just put on the road: those keep their lane for 5 s)
    car_mut(&mut t, id).state.change_cooldown = 0.0;
    let bus: PlayerBox = (DVec3::new(1.2, 95.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    t.player_blinker = 1;
    t.tick(DT, Some(bus));

    let c = car(&t, id).expect("still on the road");
    assert!(
        c.state.change.is_none(),
        "the default is to stop and let the bus out"
    );
    // (`AiCar::held`: a stop point holds it back this frame; `state.held` would mean it
    // already stands, which a car still 26 m off at 5 m/s cannot after one tick)
    assert!(c.held, "it is held back for the bus");
}

#[test]
fn an_early_yield_out_move_is_not_a_bypass_of_the_car_in_front() {
    // the bus signals 35 m ahead, but a moving car nearer than it is the lead: with the switch
    // on, the car must not use that car's gap to decide to change lanes
    let f = Fixture::new();
    let lanes = vec![street(-3.5, 0.0, 0.0, 600.0), street(0.0, 0.0, 0.0, 600.0)];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    t.yield_out_lane_change = true;
    let me = add_car(&mut t, &f, 1, 60.0, 0x606, Some(5.0));
    add_car(&mut t, &f, 1, 82.0, 0x707, Some(8.0));
    let bus: PlayerBox = (DVec3::new(1.75, 95.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    t.player_blinker = 1;
    t.tick(DT, Some(bus));

    let c = car(&t, me).expect("still on the road");
    assert!(
        c.state.change.is_none(),
        "the gap to the moving car ahead is not a reason to move over"
    );
}

#[test]
fn a_car_overtakes_on_a_road_built_of_short_pieces() {
    // two lanes north made of 40 m spline pieces: the move carries on across the joints,
    // so a car stuck behind a slow one closes up and goes past it (held to the end of each
    // piece, it never found the room)
    overtakes_on_pieces(40.0, 40, 15.0);
}

/// Greptile on #4943: on pieces of 10 m the wish to overtake holds across the joints (the
/// lane beside on the next piece is the same lane): restarted on each piece (behind one at
/// 30 km/h, a piece every 1.2 s), it never held for `WISH_HOLD` and the car stayed behind.
#[test]
fn a_car_overtakes_on_a_road_of_ten_metre_pieces() {
    overtakes_on_pieces(10.0, 160, 30.0);
}

fn overtakes_on_pieces(len: f64, n: usize, slow_kmh: f32) {
    let f = Fixture::new();
    let mut lanes = Vec::new();
    for k in 0..n {
        lanes.push(street(-3.5, k as f64 * len, 0.0, len));
        lanes.push(street(0.0, k as f64 * len, 0.0, len));
    }
    let pairs: Vec<(usize, usize)> = (0..n).map(|k| (2 * k, 2 * k + 1)).collect();
    let mut t = traffic(&f, net_of(lanes, &pairs));
    let slow = add_car(&mut t, &f, 3, 10.0, 0x515, Some(4.0));
    let me = add_car(&mut t, &f, 1, 10.0, 0x616, Some(10.0));
    car_mut(&mut t, slow).state.max_speed_kmh = slow_kmh;
    let mut past = false;
    for _ in 0..(40.0 / DT) as usize {
        t.tick(DT, None);
        let (a, b) = (car(&t, me).unwrap(), car(&t, slow).unwrap());
        past |= a.vehicle.position.y > b.vehicle.position.y + 10.0;
        assert_eq!(
            any_overlap(&t, 0.1),
            None,
            "bodies overlap at t={:.2}",
            t.time
        );
    }
    assert!(past, "it stayed behind the slow car");
}

#[test]
fn a_car_kept_from_swinging_back_indicates_as_long_before_it_moves() {
    // the car moved over the other way a moment ago: it may not swing back yet, and the
    // time it wanted to meanwhile does not count as indicating once it may
    let f = Fixture::new();
    let lanes = vec![
        street(-3.5, 0.0, 0.0, 1500.0),
        street(0.0, 0.0, 0.0, 1500.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    let slow = add_car(&mut t, &f, 1, 60.0, 0x505, Some(4.0));
    let me = add_car(&mut t, &f, 1, 25.0, 0x606, Some(12.0));
    car_mut(&mut t, slow).state.max_speed_kmh = 15.0;
    car_mut(&mut t, me).state.change_cooldown = 0.0;
    car_mut(&mut t, me).sideways.last = Some((-1, 4.0 - lateral::NO_SWING_BACK));
    let (mut blinks, mut sideways, mut dark) = (None, None, false);
    for _ in 0..(20.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).unwrap();
        if blinks.is_none() && c.state.blinker == 1 {
            blinks = Some(t.time);
        }
        if sideways.is_none() && c.state.change.is_some_and(|x| x.t > 0.0) {
            sideways = Some(t.time);
        }
        dark |= blinks.is_some() && sideways.is_none() && c.state.blinker != 1;
    }
    let (b, s) = (blinks.expect("it indicates"), sideways.expect("it moves"));
    assert!(
        b >= 4.0 - 0.05,
        "it indicated at {b:.2} s, while it could not move over"
    );
    assert!(
        s - b >= 3.0,
        "it indicated {:.2} s before it moved sideways",
        s - b
    );
    assert!(!dark, "the indicator went off before the move");
}

#[test]
fn cars_on_a_two_lane_road_do_not_swing_from_lane_to_lane() {
    // a dozen cars of all speeds on a long two-lane road: no car changes back within
    // `NO_SWING_BACK` of a change, and no two cars begin a change into one lane near each
    // other in the same step
    let f = Fixture::new();
    let lanes = vec![
        street(-3.5, 0.0, 0.0, 3000.0),
        street(0.0, 0.0, 0.0, 3000.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    let mut ids = Vec::new();
    for k in 0..12u64 {
        let lane = (k % 2) as usize;
        let id = add_car(
            &mut t,
            &f,
            lane,
            20.0 + k as f32 * 35.0,
            0x1000 + k * 0x3b1,
            Some(8.0),
        );
        if k % 3 == 0 {
            car_mut(&mut t, id).state.max_speed_kmh = 28.0 + k as f32;
        }
        ids.push(id);
    }
    let mut last: HashMap<u64, (i32, f32)> = HashMap::new();
    let mut changes = 0;
    for _ in 0..(120.0 / DT) as usize {
        let before: HashMap<u64, bool> = t
            .cars
            .iter()
            .map(|c| (c.id, c.state.change.is_some()))
            .collect();
        t.tick(DT, None);
        let begun: Vec<(u64, usize, f32, i32)> = t
            .cars
            .iter()
            .filter(|c| c.state.change.is_some() && !before.get(&c.id).copied().unwrap_or(true))
            .map(|c| {
                let ch = c.state.change.unwrap();
                (c.id, ch.to, ch.s_to, ch.dir)
            })
            .collect();
        for (k, a) in begun.iter().enumerate() {
            for b in &begun[k + 1..] {
                assert!(
                    a.1 != b.1 || (a.2 - b.2).abs() >= lateral::CHANGE_SPACING,
                    "cars {} and {} began moving into lane {} together",
                    a.0,
                    b.0,
                    a.1
                );
            }
            if let Some(&(dir, at)) = last.get(&a.0) {
                assert!(
                    dir == a.3 || t.time - at >= lateral::NO_SWING_BACK - 0.05,
                    "car {} swung back after {:.1} s",
                    a.0,
                    t.time - at
                );
            }
            last.insert(a.0, (a.3, t.time));
            changes += 1;
        }
        assert_eq!(
            any_overlap(&t, 0.1),
            None,
            "bodies overlap at t={:.2}",
            t.time
        );
    }
    assert!(changes > 3, "the cars hardly changed lanes ({changes})");
}

/// Lane 0 north (150 m, then 1 its way on), lane 2 beside it on the right (150 m, then 3).
fn route_fork() -> Network {
    let lanes = vec![
        street(0.0, 0.0, 0.0, 150.0),
        street(0.0, 150.0, 0.0, 300.0),
        street(3.5, 0.0, 0.0, 150.0),
        street(3.5, 150.0, 0.0, 300.0),
    ];
    net_of(lanes, &[(0, 2)])
}

#[test]
fn a_route_change_into_a_full_lane_waits_and_never_jumps() {
    // the route moves from lane 0 over to lane 2 and on to 3; lane 2 is full of standing
    // cars. The car waits before the end of its lane, indicating; it neither cuts in nor
    // turns up on lane 3 without having been on lane 2.
    let f = Fixture::new();
    let mut t = traffic(&f, route_fork());
    let me = add_car(&mut t, &f, 0, 10.0, 0x707, Some(8.0));
    set_route(&mut t, me, vec![0, 2, 3], 10.0);
    let mut blockers = Vec::new();
    let mut s = 3.0;
    while s < 148.0 {
        blockers.push(add_car(&mut t, &f, 2, s, 0x800 + s as u64, Some(0.0)));
        s += 6.5;
    }
    let hold = |t: &mut TrafficSim, ids: &[u64]| {
        for c in t.cars.iter_mut().filter(|c| ids.contains(&c.id)) {
            c.state.speed = 0.0;
            c.state.max_speed_kmh = 0.0;
        }
    };
    for _ in 0..(40.0 / DT) as usize {
        hold(&mut t, &blockers);
        t.tick(DT, None);
        let c = car(&t, me).expect("the car is still on the road");
        assert_eq!(
            c.state.lane, 0,
            "it left its lane for {} at s {:.1}",
            c.state.lane, c.state.s
        );
    }
    let c = car(&t, me).unwrap();
    assert!(
        c.state.speed < 0.1 && c.state.s < 150.0 - c.state.front,
        "it waits short of the end (s {:.1}, {:.1} m/s)",
        c.state.s,
        c.state.speed
    );
    assert!(c.state.change.is_none() && c.state.lateral.abs() < 0.05);
    assert_eq!(c.state.blinker, 2, "it indicates right while it waits");
    // the lane clears: over it goes, through lane 2
    t.cars.retain(|c| !blockers.contains(&c.id));
    let mut via_2 = false;
    let mut prev = car(&t, me).unwrap().vehicle.position;
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        let Some(c) = car(&t, me) else { break };
        via_2 |= c.state.lane == 2 || c.state.change.is_some_and(|ch| ch.to == 2);
        let p = c.vehicle.position;
        assert!(
            (p - prev).truncate().length() < 1.0,
            "the body jumped {:.2} m",
            (p - prev).truncate().length()
        );
        prev = p;
        if c.state.lane == 3 {
            break;
        }
    }
    let c = car(&t, me).expect("on the road");
    assert!(
        via_2 && c.state.lane == 3,
        "on lane {} (via lane 2: {via_2})",
        c.state.lane
    );
}

#[test]
fn a_required_change_comes_before_an_optional_way_round() {
    // three lanes; the middle one closes after 150 m, something stands in it ahead. The
    // car moves over to the lane on its own side (the change its way requires) rather
    // than pulling out round the obstacle to the left first.
    let f = Fixture::new();
    let lanes = vec![
        street(-3.5, 0.0, 0.0, 150.0),
        street(0.0, 0.0, 0.0, 150.0),
        street(3.5, 0.0, 0.0, 150.0),
        street(-3.5, 150.0, 0.0, 300.0),
        bus_lane(street(0.0, 150.0, 0.0, 300.0)),
        street(3.5, 150.0, 0.0, 300.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1), (1, 2)]));
    t.parked.entry(1).or_default().push((60.0, 0.0));
    let me = add_car(&mut t, &f, 1, 20.0, 0x909, Some(0.0));
    let mut went = None;
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).expect("on the road");
        if let Some(ch) = c.state.change {
            went.get_or_insert(ch.to);
        }
    }
    assert_eq!(went, Some(2), "it moved over to {went:?}");
}

/// A road with a lane each way: lane 0 north along x = 0, lane 1 south along x = `apart`
/// to the west - or along `oncoming` when given (the points of the southbound lane).
pub(super) fn two_way(apart: f64, oncoming: Option<Vec<DVec3>>) -> Network {
    let north = street(0.0, 0.0, 0.0, 400.0);
    let south = match oncoming {
        Some(points) => LaneBuilder::polyline(points, LaneKind::Street, 3.0),
        None => street(-apart, 400.0, 180.0, 400.0),
    };
    net_of(vec![north, south], &[])
}

/// Car `me` drives up to a car parked in the middle of lane 0 at 100 m: did it go round
/// it on the other half of the road within `secs`? (It never touches it.)
fn passes_parked(t: &mut TrafficSim, me: u64, secs: f32) -> bool {
    for _ in 0..(secs / DT) as usize {
        t.tick(DT, None);
        let Some(c) = car(t, me) else { return true };
        assert!(
            !hits_parked(t, me, 0, 100.0, 0.0),
            "it ran into the parked car"
        );
        if c.state.lane == 0 && c.state.s > 110.0 {
            return true;
        }
    }
    false
}

pub(super) fn parked_scene(f: &Fixture, net: Network) -> (TrafficSim, u64) {
    let mut t = traffic(f, net);
    t.parked.entry(0).or_default().push((100.0, 0.0));
    let me = add_car(&mut t, f, 0, 40.0, 0xa0a, Some(6.0));
    (t, me)
}

#[test]
fn a_car_passes_on_the_oncoming_lane_of_its_own_carriageway_only() {
    let f = Fixture::new();
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    assert!(
        passes_parked(&mut t, me, 30.0),
        "it does not go round the parked car"
    );
    // the other carriageway of a divided road is no oncoming lane to pass on (#126)
    let (mut t, me) = parked_scene(&f, two_way(5.5, None));
    assert!(
        !passes_parked(&mut t, me, 30.0),
        "it passed on the other carriageway"
    );
    assert!(car(&t, me).unwrap().passing.is_none());
}

/// By default a car stops behind a parked car standing in its lane (where it cannot go round
/// it, it waits); asked to drive through (`ai_drive_through_parked = 1`, as Omsi.exe), it does
/// not freeze there.
#[test]
fn a_car_drives_through_a_parked_one_only_when_asked() {
    let f = Fixture::new();
    assert!(
        !traffic(&f, two_way(5.5, None)).drive_through_parked,
        "driving through is opt-in"
    );
    // (the other carriageway of a divided road: no way round, it waits)
    let (mut t, me) = parked_scene(&f, two_way(5.5, None));
    assert!(!passes_parked(&mut t, me, 30.0));
    let (mut t, me) = parked_scene(&f, two_way(5.5, None));
    t.drive_through_parked = true;
    let mut past = false;
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        let Some(c) = car(&t, me) else {
            past = true;
            break;
        };
        if c.state.lane == 0 && c.state.s > 110.0 {
            past = true;
            break;
        }
    }
    assert!(
        past,
        "asked to drive through, it still waits behind the parked car"
    );
}

#[test]
fn an_island_beginning_after_the_pull_out_forbids_the_pass() {
    // the oncoming lane runs beside at 3.5 m where the car stands, but an island takes it
    // 6 m away just past the parked car
    let f = Fixture::new();
    let points = vec![
        DVec3::new(-6.0, 400.0, 0.0),
        DVec3::new(-6.0, 106.0, 0.0),
        DVec3::new(-3.5, 96.0, 0.0),
        DVec3::new(-3.5, 0.0, 0.0),
    ];
    let (mut t, me) = parked_scene(&f, two_way(3.5, Some(points)));
    assert!(
        !passes_parked(&mut t, me, 30.0),
        "it passed across the island"
    );
    // an island the lanes do not show, a kerb in the scenery between the two lanes
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    let island = Obb {
        center: DVec2::new(-1.75, 125.0),
        half: DVec2::new(0.4, 18.0),
        heading: 0.0,
        z0: 0.0,
        z1: 0.3,
        velocity: DVec2::ZERO,
        mass: 0.0,
        pole: None,
        id: -1,
    };
    t.scenery_probe = Some(Arc::new(move |b: &Obb| b.overlaps(&island)));
    assert!(
        !passes_parked(&mut t, me, 30.0),
        "it passed through the scenery"
    );
}

#[test]
fn somebody_on_the_other_half_of_the_road_forbids_the_pass() {
    let f = Fixture::new();
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    t.people = vec![(DVec3::new(-3.5, 106.0, 0.0), DVec2::ZERO, false)];
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        assert!(
            car(&t, me).unwrap().passing.is_none(),
            "it pulled out towards somebody on foot"
        );
    }
}

#[test]
fn a_wider_vehicle_does_not_start_a_pass_a_car_can_make() {
    // a car parked at the far kerb of the oncoming lane leaves room for a car out there,
    // not for a bus
    let f = Fixture::new();
    let wide = |t: &mut TrafficSim, me: u64| {
        let c = car_mut(t, me);
        c.half_width = 1.25;
    };
    let far_kerb = |t: &mut TrafficSim| t.parked.entry(1).or_default().push((400.0 - 106.0, 2.2));
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    far_kerb(&mut t);
    assert!(passes_parked(&mut t, me, 30.0), "the car does not pass");
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    wide(&mut t, me);
    assert!(
        passes_parked(&mut t, me, 30.0),
        "the wide one does not pass even with room"
    );
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    far_kerb(&mut t);
    wide(&mut t, me);
    assert!(
        !passes_parked(&mut t, me, 30.0),
        "the wide one passed the parked car out there"
    );
}

#[test]
fn a_pass_is_given_up_when_somebody_comes_the_other_way() {
    let f = Fixture::new();
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    let mut oncoming = None;
    let mut gave_up = false;
    for _ in 0..(40.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).expect("on the road");
        let y = c.vehicle.position.y as f32;
        if oncoming.is_none() && c.passing.is_some() {
            // the moment it pulls out, a car comes the other way, 55 m off
            oncoming = Some(add_car(
                &mut t,
                &f,
                1,
                400.0 - (y + 55.0),
                0xb0b,
                Some(13.0),
            ));
        }
        let c = car(&t, me).unwrap();
        gave_up |= c.passing.is_some_and(|p| p.aborted);
        assert!(
            !hits_parked(&t, me, 0, 100.0, 0.0),
            "it ran into the parked car"
        );
        assert_eq!(
            any_overlap(&t, 0.05),
            None,
            "the two met at t={:.2}",
            t.time
        );
    }
    assert!(oncoming.is_some(), "it never pulled out");
    assert!(gave_up, "it did not give the pass up");
}

/// Two lanes north (0 right, 1 left, 400 m), with a timetable bus standing at its stop on
/// lane 0 at 200 m and two cars queued behind it.
#[test]
fn a_queue_behind_a_bus_at_its_stop_goes_round_it() {
    let f = Fixture::new();
    let lanes = vec![street(0.0, 0.0, 0.0, 400.0), street(-3.5, 0.0, 0.0, 400.0)];
    let mut t = traffic(&f, net_of(lanes, &[(1, 0)]));
    let bus = add_car(&mut t, &f, 0, 200.0, 0xc0c, Some(0.0));
    {
        let day = t.day_time;
        let c = car_mut(&mut t, bus);
        let mut service = bus_service::BusService::new(Vec::new());
        service.phase = Phase::Waiting;
        service.leave_at = day + 600.0;
        c.bus = Some(Box::new(service));
    }
    let queue: Vec<u64> = [188.0, 180.0, 172.0]
        .iter()
        .map(|&s| add_car(&mut t, &f, 0, s, 0xd00 + s as u64, Some(0.0)))
        .collect();
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, None);
        assert_eq!(
            any_overlap(&t, 0.1),
            None,
            "bodies overlap at t={:.2}",
            t.time
        );
    }
    // (those gone have driven off the end of the road)
    for c in queue.iter().filter_map(|&id| car(&t, id)) {
        assert!(
            c.state.lane == 1 || c.state.s > 210.0,
            "car {} still queues on lane {} at {:.1}",
            c.id,
            c.state.lane,
            c.state.s
        );
    }
}

#[test]
fn a_timetable_bus_goes_round_a_parked_car_on_a_two_lane_road_and_back_onto_its_route() {
    let f = Fixture::new();
    let lanes = vec![
        street(0.0, 0.0, 0.0, 200.0),
        street(-3.5, 0.0, 0.0, 200.0),
        street(0.0, 200.0, 0.0, 300.0),
        street(-3.5, 200.0, 0.0, 300.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(1, 0), (3, 2)]));
    t.parked.entry(0).or_default().push((120.0, 0.0));
    let me = add_car(&mut t, &f, 0, 60.0, 0x1420, Some(6.0));
    set_route(&mut t, me, vec![0, 2], 60.0);
    {
        let day = t.day_time;
        let stop = bus_service::Stop {
            ri: 1,
            s: 250.0,
            bay: 0.0,
            depart: day + 600.0,
            id: 1,
            side: 0.0,
        };
        car_mut(&mut t, me).bus = Some(Box::new(bus_service::BusService::new(vec![stop])));
    }
    let mut round = false;
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).expect("on the road");
        assert!(
            !hits_parked(&t, me, 0, 120.0, 0.0),
            "it ran into the parked car"
        );
        round |= c.state.lane == 1;
        if c.state.lane == 2 {
            break;
        }
    }
    let c = car(&t, me).unwrap();
    assert!(
        round && c.state.lane == 2,
        "on lane {} at s {:.1} (went round: {round})",
        c.state.lane,
        c.state.s
    );
    let (ri, _) = c.next_stop().expect("its stop is still ahead");
    assert_eq!(c.state.route.get(ri), Some(&2), "its stop moved off lane 2");
    assert_eq!(c.state.route.get(c.state.route_index), Some(&2));
}

#[test]
fn a_queue_at_a_red_light_is_no_stop_to_go_round() {
    let f = Fixture::new();
    let lanes = vec![
        street(0.0, 0.0, 0.0, 200.0),
        street(-3.5, 0.0, 0.0, 200.0),
        street(0.0, 200.0, 0.0, 300.0),
        street(-3.5, 200.0, 0.0, 300.0),
    ];
    let mut net = net_of(lanes, &[(1, 0)]);
    net.lanes[2].traffic_light = Some((0, 0));
    let mut t = traffic(&f, net);
    t.lights
        .push(TrafficLightController::new(vec![vec![(0, 1000.0)]], 1000.0));
    let queue: Vec<u64> = [190.0, 182.0, 174.0, 166.0]
        .iter()
        .map(|&s| add_car(&mut t, &f, 0, s, 0xe00 + s as u64, Some(0.0)))
        .collect();
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, None);
    }
    for id in queue {
        let c = car(&t, id).expect("on the road");
        assert!(
            c.state.lane == 0 && c.state.change.is_none(),
            "car {id} left the queue at the red light for lane {}",
            c.state.lane
        );
    }
}

#[test]
fn a_bus_queueing_for_its_own_stop_does_not_go_round_the_queue() {
    // a road with a lane each way; ahead a bus serving the stop, a car behind it, and our
    // timetable bus behind that, its own next stop the same one
    let f = Fixture::new();
    let mut t = traffic(&f, two_way(3.5, None));
    let serving = add_car(&mut t, &f, 0, 200.0, 0xf0f, Some(0.0));
    {
        let day = t.day_time;
        let c = car_mut(&mut t, serving);
        let mut service = bus_service::BusService::new(Vec::new());
        service.phase = Phase::Waiting;
        service.leave_at = day + 600.0;
        c.bus = Some(Box::new(service));
    }
    add_car(&mut t, &f, 0, 190.0, 0xf10, Some(0.0));
    let me = add_car(&mut t, &f, 0, 160.0, 0xf11, Some(0.0));
    set_route(&mut t, me, vec![0], 160.0);
    {
        let day = t.day_time;
        let c = car_mut(&mut t, me);
        let stop = bus_service::Stop {
            ri: 0,
            s: 205.0,
            bay: 0.0,
            depart: day + 600.0,
            id: 1,
            side: 0.0,
        };
        c.bus = Some(Box::new(bus_service::BusService::new(vec![stop])));
    }
    for _ in 0..(40.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).expect("on the road");
        assert!(
            c.passing.is_none(),
            "the bus went round the queue for its own stop (s {:.1}, {:?})",
            c.state.s,
            c.bus.as_ref().map(|b| (b.phase, b.stops.len()))
        );
    }
}

fn player_before_red(f: &Fixture, short: f64) -> (TrafficSim, u64, PlayerBox) {
    let lanes = vec![
        street(0.0, 0.0, 0.0, 200.0),
        street(-3.5, 400.0, 180.0, 200.0),
        street(0.0, 200.0, 0.0, 200.0),
        street(-3.5, 200.0, 180.0, 200.0),
    ];
    let mut net = net_of(lanes, &[]);
    net.lanes[2].traffic_light = Some((0, 0));
    let mut t = traffic(f, net);
    t.lights
        .push(TrafficLightController::new(vec![vec![(0, 1000.0)]], 1000.0));
    let bus: PlayerBox = (
        DVec3::new(0.0, 200.0 - short - 6.0, 0.0),
        0.0,
        6.0,
        1.25,
        0.0,
    );
    let me = add_car(&mut t, f, 0, 80.0, 0xa1a, Some(10.0));
    (t, me, bus)
}

#[test]
fn a_car_does_not_go_round_the_players_bus_waiting_at_a_red_light() {
    let f = Fixture::new();
    let (mut t, me, bus) = player_before_red(&f, 30.0);
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, Some(bus));
        let c = car(&t, me).expect("on the road");
        assert!(
            c.passing.is_none() && c.state.lane == 0,
            "it went round the bus waiting at the red light (lane {}, s {:.1})",
            c.state.lane,
            c.state.s
        );
    }
    t.lights[0].lights[0] = vec![(6, 1000.0)];
    let mut went_round = None;
    for k in 0..(60.0 / DT) as usize {
        t.tick(DT, Some(bus));
        if went_round.is_none() && car(&t, me).expect("on the road").passing.is_some() {
            went_round = Some(k as f32 * DT);
        }
    }
    let after = went_round.expect("it does not go round the bus still standing at the green light");
    assert!(
        after > 9.0,
        "it went round the bus {after:.1} s after the light turned green"
    );
}

#[test]
fn a_car_goes_round_the_players_bus_standing_well_before_a_red_light() {
    let f = Fixture::new();
    let (mut t, me, bus) = player_before_red(&f, 60.0);
    let mut went_round = false;
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, Some(bus));
        let c = car(&t, me).expect("on the road");
        went_round |= c.passing.is_some();
        assert_eq!(c.state.lane, 0, "it drove through the red light");
    }
    assert!(
        went_round,
        "it does not go round the bus standing 60 m before the light"
    );
}

/// #2048: over a solid centre line (`[rule] overtaking_prohib`) a car does not go round a
/// vehicle that stands in its lane and will move on; it still goes round a parked car.
#[test]
fn no_pass_over_a_solid_centre_line_but_round_a_parked_car() {
    let f = Fixture::new();
    // the player's bus standing in the lane (not at a light): it will move on
    let passes_standing = |prohibited: bool| {
        let mut net = two_way(3.5, None);
        net.lanes[0].no_overtaking = prohibited;
        let mut t = traffic(&f, net);
        let me = add_car(&mut t, &f, 0, 40.0, 0xa0a, Some(6.0));
        let bus: PlayerBox = (DVec3::new(0.0, 106.0, 0.0), 0.0, 6.0, 1.25, 0.0);
        let mut passed = false;
        for _ in 0..(60.0 / DT) as usize {
            t.tick(DT, Some(bus));
            passed |= car(&t, me).is_some_and(|c| c.passing.is_some());
        }
        passed
    };
    assert!(
        passes_standing(false),
        "without the rule it never went round the standing bus"
    );
    assert!(
        !passes_standing(true),
        "it went over the solid line round a standing bus"
    );
    let mut net = two_way(3.5, None);
    net.lanes[0].no_overtaking = true;
    let (mut t, me) = parked_scene(&f, net);
    assert!(
        passes_parked(&mut t, me, 30.0),
        "it does not go round the parked car"
    );
}

/// #2424: on a road of two lanes that ends (the map's edge) the cars drive straight on to
/// the end and are taken off there - no lane changes, nobody steering off the road.
#[test]
fn cars_drive_straight_to_the_end_of_a_two_lane_road() {
    let f = Fixture::new();
    for one_way in [true, false] {
        // two lanes one way, or a lane each way (the oncoming one starting where this one ends)
        let net = if one_way {
            net_of(
                vec![street(0.0, 0.0, 0.0, 300.0), street(3.5, 0.0, 0.0, 300.0)],
                &[(0, 1)],
            )
        } else {
            two_way(3.5, None)
        };
        let mut t = traffic(&f, net);
        let ids: Vec<u64> = (0..6)
            .map(|k| {
                add_car(
                    &mut t,
                    &f,
                    if one_way { k % 2 } else { 0 },
                    20.0 + 25.0 * k as f32,
                    0xc00 + k as u64,
                    Some(10.0),
                )
            })
            .collect();
        let mut worst: f32 = 0.0;
        let mut changed = false;
        for _ in 0..(60.0 / DT) as usize {
            t.tick(DT, None);
            for c in t.cars.iter().filter(|c| ids.contains(&c.id)) {
                worst = worst.max(c.state.lateral.abs());
                changed |= c.state.change.is_some();
            }
        }
        assert!(!changed, "a car changed lanes at the end of the road");
        assert!(worst < 0.5, "a car steered {worst:.2} m off its lane");
        assert!(
            t.cars.iter().all(|c| !ids.contains(&c.id)),
            "cars still stand at the end"
        );
    }
}

#[test]
fn a_bus_serves_its_stop_before_moving_over_to_the_lane_its_route_goes_on() {
    let f = Fixture::new();
    let lanes = vec![street(-3.5, 0.0, 0.0, 300.0), street(0.0, 0.0, 0.0, 300.0)];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    let me = add_car(&mut t, &f, 1, 20.0, 0xb27, Some(8.0));
    set_route(&mut t, me, vec![1, 0], 20.0);
    {
        let day = t.day_time;
        let c = car_mut(&mut t, me);
        let stop = bus_service::Stop {
            ri: 0,
            s: 150.0,
            bay: 0.0,
            depart: day + 600.0,
            id: 1,
            side: 0.0,
        };
        c.bus = Some(Box::new(bus_service::BusService::new(vec![stop])));
    }
    for _ in 0..(15.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).expect("on the road");
        if c.state.s < 140.0 {
            assert!(
                c.state.change.is_none(),
                "moved over at s {:.1}, before its stop",
                c.state.s
            );
        }
    }
}

#[test]
fn a_car_behind_the_camera_is_drawn_as_far_as_the_mirrors_see() {
    let f = Fixture::new();
    let mut t = traffic(&f, net_of(vec![street(0.0, -400.0, 0.0, 800.0)], &[]));
    let near = add_car(&mut t, &f, 0, 250.0, 0xd01, Some(0.0));
    let far = add_car(&mut t, &f, 0, 50.0, 0xd02, Some(0.0));
    t.viewer = Some(viewer::Viewer::lan_player(DVec3::new(0.0, 0.0, 0.0), 0.0));
    t.tick(DT, None);
    assert!(
        car(&t, near).unwrap().vehicle.ai_visuals,
        "150 m behind the camera, in the mirrors' reach"
    );
    assert!(
        !car(&t, far).unwrap().vehicle.ai_visuals,
        "350 m behind the camera"
    );
}

#[test]
fn a_train_is_drawn_when_its_carriage_is_in_view_and_its_lead_is_not() {
    let f = Fixture::new();
    let mut t = traffic(&f, net_of(vec![street(0.0, -400.0, 0.0, 800.0)], &[]));
    let id = add_car(&mut t, &f, 0, 250.0, 0xd11, Some(0.0));
    let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
    c.vehicle.attach_trailer(f.ty.clone());
    // Round a bend: the lead car is beside the camera, while a carriage is ahead of it.
    c.vehicle.position = DVec3::new(0.0, -300.0, 0.0);
    c.vehicle.trailers[0].position = DVec3::new(150.0, 0.0, 0.0);
    t.viewer = Some(viewer::Viewer::lan_player(DVec3::ZERO, 90.0));
    t.set_visibility();
    assert!(
        car(&t, id).unwrap().vehicle.ai_visuals,
        "the carriage in the picture keeps its whole train drawn"
    );
}

#[test]
fn a_bus_whose_stop_lies_near_its_lane_end_still_gets_onto_its_route() {
    let f = Fixture::new();
    let lanes = vec![
        street(-3.5, 0.0, 0.0, 300.0),
        street(0.0, 0.0, 0.0, 300.0),
        street(-3.5, 300.0, 0.0, 300.0),
        street(0.0, 300.0, 0.0, 300.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1), (2, 3)]));
    let me = add_car(&mut t, &f, 1, 200.0, 0xb28, Some(8.0));
    set_route(&mut t, me, vec![1, 0, 2], 200.0);
    {
        let day = t.day_time;
        let c = car_mut(&mut t, me);
        let stop = bus_service::Stop {
            ri: 0,
            s: 290.0,
            bay: 0.0,
            depart: day + 5.0,
            id: 1,
            side: 0.0,
        };
        c.bus = Some(Box::new(bus_service::BusService::new(vec![stop])));
    }
    let mut prev = car(&t, me).unwrap().vehicle.position;
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).expect("on the road");
        let p = c.vehicle.position;
        assert!(
            (p - prev).truncate().length() < 1.0,
            "the body jumped {:.2} m on lane {}",
            (p - prev).truncate().length(),
            c.state.lane
        );
        prev = p;
    }
    let c = car(&t, me).unwrap();
    assert!(
        matches!(c.state.lane, 0 | 2),
        "ended on lane {}",
        c.state.lane
    );
}

#[test]
fn a_bus_whose_stop_lies_at_its_lane_end_neither_stands_nor_jumps() {
    let f = Fixture::new();
    let lanes = vec![
        street(-3.5, 0.0, 0.0, 300.0),
        street(0.0, 0.0, 0.0, 300.0),
        street(-3.5, 300.0, 0.0, 300.0),
        street(0.0, 300.0, 0.0, 300.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1), (2, 3)]));
    let me = add_car(&mut t, &f, 1, 200.0, 0xb29, Some(8.0));
    set_route(&mut t, me, vec![1, 0, 2], 200.0);
    {
        let day = t.day_time;
        let c = car_mut(&mut t, me);
        let stop = bus_service::Stop {
            ri: 0,
            s: 297.0,
            bay: 0.0,
            depart: day + 5.0,
            id: 1,
            side: 0.0,
        };
        c.bus = Some(Box::new(bus_service::BusService::new(vec![stop])));
    }
    let (mut prev, mut still, mut longest_still, mut served) =
        (car(&t, me).unwrap().vehicle.position, 0.0f32, 0.0f32, false);
    for _ in 0..(35.0 / DT) as usize {
        t.tick(DT, None);
        let c = car(&t, me).expect("on the road");
        let p = c.vehicle.position;
        let step = (p - prev).truncate();
        assert!(
            step.x.abs() < 0.3,
            "the body jumped {:.2} m sideways on lane {} at s {:.1}",
            step.x,
            c.state.lane,
            c.state.s
        );
        prev = p;
        served |= c.bus.as_ref().is_some_and(|b| b.stops.is_empty());
        if c.state.speed.abs() < 0.1 && served {
            still += DT
        } else {
            still = 0.0
        }
        longest_still = longest_still.max(still);
    }
    let c = car(&t, me).unwrap();
    assert!(
        longest_still < 2.0,
        "stood {longest_still:.1} s after its stop"
    );
    assert!(
        matches!(c.state.lane, 0 | 2),
        "ended on lane {}",
        c.state.lane
    );
}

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
