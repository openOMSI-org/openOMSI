//! Giving way after a halt and by length: a heavy vehicle at a side road, the order of
//! arrival at an all-way stop (`TrafficLaws::all_way_stop`).

use super::scenario_tests::{Fixture, add_car, street};
use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{Lane, LaneBuilder, LaneKey};

/// Traffic on `net` without lights.
fn plain(f: &Fixture, mut net: Network) -> TrafficSim {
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

/// A car put on `lane` at `s` driving at `v` (not slowed down for being placed).
fn car(t: &mut TrafficSim, f: &Fixture, lane: usize, s: f32, seed: u64, v: f32) -> u64 {
    let id = add_car(t, f, lane, s, seed, Some(v));
    let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
    c.fresh = 0.0;
    c.state.speed = v;
    id
}

fn get(t: &TrafficSim, id: u64) -> &AiCar {
    t.cars
        .iter()
        .find(|c| c.id == id)
        .expect("the car is still there")
}

/// Holds car `id` where it is.
fn hold_still(t: &mut TrafficSim, id: u64) {
    if let Some(c) = t.cars.iter_mut().find(|c| c.id == id) {
        c.state.speed = 0.0;
        c.state.max_speed_kmh = 0.0;
    }
}

/// The side road's car standing at its line (`heavy`: 8 m longer and half the pull, as a
/// bus or a lorry), the main road's coming at 12 m/s `d` m from the meeting place: does the
/// side road's set off before the main road's is past?
fn goes_before(d: f32, heavy: bool) -> bool {
    let f = Fixture::new();
    let mut t = plain(&f, super::scenario_tests::side_road());
    let side = car(&mut t, &f, 3, 96.0, 0x61, 0.0);
    let max = get(&t, side).state.max_speed_kmh;
    for _ in 0..(3.0 / super::fixed_step::SIM_DT) as usize {
        hold_still(&mut t, side);
        t.tick(super::fixed_step::SIM_DT, None);
    }
    let c = t.cars.iter_mut().find(|c| c.id == side).unwrap();
    c.state.max_speed_kmh = max;
    if heavy {
        c.tail += 8.0;
        c.state.accel *= 0.5;
    }
    let main = car(&mut t, &f, 0, 200.0 - d, 0x62, 12.0);
    for _ in 0..(20.0 / super::fixed_step::SIM_DT) as usize {
        t.tick(super::fixed_step::SIM_DT, None);
        let main_past = t.cars.iter().find(|c| c.id == main).is_none_or(|c| {
            c.state.lane == 2 || (c.state.lane == 1 && c.state.s - c.state.rear > 12.0)
        });
        if get(&t, side).state.speed > 1.0 {
            return !main_past;
        }
        if main_past {
            return false;
        }
    }
    false
}

/// A long, slow vehicle at a side road waits for a bigger gap in the main road's traffic
/// than a car: its own length and pull are in the time it needs to clear the way.
#[test]
fn a_heavy_vehicle_waits_for_a_bigger_gap_at_a_side_road() {
    let gap = |heavy| {
        (20..=200)
            .step_by(5)
            .find(|&d| goes_before(d as f32, heavy))
    };
    let (car_gap, heavy_gap) = (gap(false).expect("a car goes"), gap(true).expect("it goes"));
    assert!(
        heavy_gap >= car_gap + 15,
        "a car goes before the main road's car {car_gap} m off, the heavy one {heavy_gap} m"
    );
}

/// A crossroads with a stop sign on every approach, the laws of `country`; cars straight
/// on, put on the roads in (0..4) at (lane, s). The time each halted at its line and the
/// time each went in.
fn all_way(country: &str, cars: &[(usize, f32)], secs: f32) -> Vec<(Option<f32>, Option<f32>)> {
    stops_on(&[0, 1, 2, 3], country, cars, secs)
}

/// `all_way` with stop signs on the roads in `signs` only.
fn stops_on(
    signs: &[usize],
    country: &str,
    cars: &[(usize, f32)],
    secs: f32,
) -> Vec<(Option<f32>, Option<f32>)> {
    let f = Fixture::new();
    let mut net = super::scenario_tests::crossroads(150.0);
    // (roads past 3 in `signs`: that road's way through ranks above the others)
    for &k in signs.iter().filter(|&&k| k > 3) {
        net.lanes[k].priority += 1.0;
    }
    for l in signs.iter().filter(|&&k| k < 4).map(|k| 4 + k) {
        net.lanes[l].stop_sign = true;
    }
    let mut t = plain(&f, net);
    t.laws = super::laws::TrafficLaws::of_country(country).unwrap();
    let ids: Vec<u64> = cars
        .iter()
        .enumerate()
        .map(|(k, &(lane, s))| car(&mut t, &f, lane, s, 0x300 + k as u64, 8.0))
        .collect();
    let mut out = vec![(None, None); ids.len()];
    for k in 0..(secs / super::fixed_step::SIM_DT) as usize {
        t.tick(super::fixed_step::SIM_DT, None);
        let time = k as f32 * super::fixed_step::SIM_DT;
        for (n, id) in ids.iter().enumerate() {
            let Some(c) = t.cars.iter().find(|c| c.id == *id) else {
                continue;
            };
            if out[n].0.is_none() && c.sign_halted.is_some() {
                out[n].0 = Some(time);
            }
            if out[n].1.is_none() && (4..8).contains(&c.state.lane) {
                out[n].1 = Some(time);
            }
        }
    }
    out
}

/// At a crossroads with a stop sign on every approach (an all-way stop) on a map with the
/// United States' laws every car halts at its line, and they go by turns as they came: the
/// first to halt goes first, the one opposite it going straight on with it, then the other
/// two; four coming at once do not lock each other out. By OMSI's rules the right of way
/// decides after the halt: a car opposite the first may go before one across that halted
/// earlier.
#[test]
fn an_all_way_stop_is_taken_by_turns_as_the_cars_came() {
    // (1 and 3 cross the way of 0 and 2)
    for cars in [
        vec![(0usize, 110.0f32), (1, 100.0), (2, 90.0), (3, 80.0)],
        vec![(3, 110.0f32), (2, 100.0), (1, 90.0), (0, 80.0)],
        vec![(0usize, 100.0f32), (1, 100.0), (2, 100.0), (3, 100.0)],
        vec![(0usize, 80.0f32), (1, 110.0)],
    ] {
        let seen = all_way("us", &cars, 40.0);
        let (halt, went): (Vec<f32>, Vec<f32>) = seen
            .iter()
            .map(|&(h, w)| (h.expect("it halts at its line"), w.expect("it goes in")))
            .unzip();
        for n in 0..cars.len() {
            assert!(
                halt[n] < went[n],
                "{cars:?}: car {n} went in without halting"
            );
            for m in 0..cars.len() {
                let crossing = cars[n].0 % 2 != cars[m].0 % 2;
                if crossing && halt[n] + 0.5 < halt[m] {
                    assert!(
                        went[n] < went[m],
                        "{cars:?}: car {m} (halted {:.1} s) went in before car {n} ({:.1} s)",
                        halt[m],
                        halt[n]
                    );
                }
            }
        }
    }
    let omsi = all_way(
        "omsi",
        &[(0, 110.0), (1, 100.0), (2, 90.0), (3, 80.0)],
        40.0,
    );
    assert!(
        omsi[2].1 < omsi[1].1,
        "by OMSI's rules the car opposite the first goes with it: {omsi:?}"
    );
}

/// Greptile on #4944: where only two crossing ways in have a stop sign (the other two none)
/// the order of arrival is no rule: the right of way decides, so the car whose way ranks
/// above goes first though it halted second, as soon as it may.
#[test]
fn the_order_of_arrival_is_kept_only_at_an_all_way_stop() {
    // the way through from road 1 (lane 5) ranks above the one from road 0; road 0's car
    // halts first, road 1's after it
    let seen = stops_on(&[0, 1, 5], "us", &[(0, 110.0), (1, 100.0)], 40.0);
    let (halt, went) = (seen[1].0.expect("it halts"), seen[1].1.expect("it goes in"));
    assert!(
        went < seen[0].1.expect("it goes in"),
        "the car with the right of way went in second: {seen:?}"
    );
    assert!(
        went < halt + 8.0,
        "{:.1} s after its halt: {seen:?}",
        went - halt
    );
}

/// Queues on all four ways into an all-way stop (three cars each): by OMSI's rules and by
/// the order of arrival alike every car gets through; by the order of arrival the last
/// one goes in less than half as late again as by OMSI's rules.
#[test]
fn queues_on_every_way_into_an_all_way_stop_all_get_through() {
    let cars: Vec<(usize, f32)> = (0..4)
        .flat_map(|lane| [(lane, 135.0), (lane, 125.0), (lane, 115.0)])
        .collect();
    let last = |country| {
        all_way(country, &cars, 120.0)
            .iter()
            .map(|&(_, went)| went.expect("every car gets through"))
            .fold(0.0f32, f32::max)
    };
    let (omsi, us) = (last("omsi"), last("us"));
    assert!(
        us < omsi * 1.5,
        "the last went in at {us:.1} s (by OMSI's rules {omsi:.1} s)"
    );
}

/// At an all-way stop by the order of arrival, a car that halted first but stays standing
/// at its line (it waits for something else) does not hold the car across its way for good.
#[test]
fn a_car_stuck_at_an_all_way_stop_is_not_waited_for_for_good() {
    let f = Fixture::new();
    let mut net = super::scenario_tests::crossroads(150.0);
    for l in 4..8 {
        net.lanes[l].stop_sign = true;
    }
    let mut t = plain(&f, net);
    t.laws = super::laws::TrafficLaws::of_country("us").unwrap();
    let first = car(&mut t, &f, 0, 140.0, 0x301, 4.0);
    let second = car(&mut t, &f, 1, 120.0, 0x302, 8.0);
    let mut went = None;
    for k in 0..(40.0 / super::fixed_step::SIM_DT) as usize {
        if get(&t, first).sign_halted.is_some() {
            hold_still(&mut t, first);
        }
        t.tick(super::fixed_step::SIM_DT, None);
        if went.is_none() && (4..8).contains(&get(&t, second).state.lane) {
            went = Some(k as f32 * super::fixed_step::SIM_DT);
        }
    }
    let halted = |id| get(&t, id).sign_halted.map(|(_, at)| at);
    assert!(halted(first) < halted(second), "the first halted first");
    assert!(
        went.is_some(),
        "the second waits for the stuck car for good"
    );
}

/// The player's bus comes along the main road from the west at `v` m/s, `secs` s from where a
/// car standing in the side road to the south turns right into its lane: how many seconds the
/// bus was off when the car came into its lane (None: it waited), and the slowest the car got
/// in the junction. Once the car is in the junction the bus drives at `then`.
fn turns_in_before_the_bus(v: f32, secs: f32, then: f32, seed: u64) -> (Option<f32>, f32) {
    let f = Fixture::new();
    let object = |mut lane: Lane, path: u16, priority: f32| {
        (lane.source, lane.priority) = (2, priority);
        lane.key = Some(LaneKey {
            tile: (0, 0),
            id: 7,
            path,
        });
        lane
    };
    let quarter = 12.0 * std::f64::consts::FRAC_PI_2;
    let turn = LaneBuilder::arc(
        DVec3::new(0.0, -12.0, 0.0),
        0.0,
        quarter,
        12.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let mut net = Network {
        lanes: vec![
            street(DVec3::new(0.0, -112.0, 0.0), 0.0, 100.0),
            object(turn, 1, 64.0),
            street(DVec3::new(12.0, 0.0, 0.0), 90.0, 400.0),
            street(DVec3::new(-412.0, 0.0, 0.0), 90.0, 400.0),
            object(street(DVec3::new(-12.0, 0.0, 0.0), 90.0, 24.0), 0, 192.0),
        ],
        ..Default::default()
    };
    net.lanes[1].turn = 2;
    net.link(1.5);
    let mut t = plain(&f, net);
    let me = car(&mut t, &f, 0, 94.0, seed, 0.0);
    let max = get(&t, me).state.max_speed_kmh;
    let dt = super::fixed_step::SIM_DT;
    // (the bus's front, and where the car's way comes into its lane)
    let (mut front, meet) = (3.5 - (v * (secs + 3.0)) as f64, 3.5);
    let mut slowest = f32::MAX;
    for k in 0..(40.0 / dt) as usize {
        if k < (3.0 / dt) as usize {
            hold_still(&mut t, me);
        } else if k == (3.0 / dt) as usize {
            t.cars[0].state.max_speed_kmh = max;
        }
        let st = &get(&t, me).state;
        let inside = st.lane != 0;
        let v = if inside { then } else { v };
        if inside {
            slowest = slowest.min(st.speed);
        }
        let bus = (DVec3::new(front - 6.0, 0.0, 0.0), 90.0, 6.0, 1.25, v);
        t.tick(dt, Some(bus));
        front += (v * dt) as f64;
        if front > meet {
            break;
        }
        let c = get(&t, me);
        if c.state.lane != 0 && c.vehicle.position.y.abs() < 1.8 + c.state.front as f64 * 0.7 {
            return (Some(((meet - front) / v as f64) as f32), slowest);
        }
    }
    (None, slowest)
}

/// A car that turns into the player's road goes in one go or waits: it braked in the junction
/// for the bus it had just gone in ahead of, and then pulled out half a second before it.
#[test]
fn a_car_turning_into_the_players_road_does_not_stop_half_way_and_cut_in() {
    for v in [8.3, 13.9, 19.4] {
        for secs in 2..=11 {
            let (off, slowest) = turns_in_before_the_bus(v, secs as f32, v, 7919);
            assert!(
                off.is_none_or(|off| off > 1.5 && slowest > 2.0),
                "bus at {v} m/s, {secs} s off: went in {off:?} s before it, slowed to {slowest:.1} m/s"
            );
        }
    }
}

/// The bus speeds up once the car is in the junction: a car that brakes for it there stays
/// waiting. A metre and a half short of the bus's lane it took itself for one that could not
/// stop any more.
#[test]
fn a_car_braking_in_the_junction_for_the_players_bus_lets_it_by() {
    let mut waited = 0;
    for secs in 14..=24 {
        for then in [12.0, 14.0, 16.0] {
            let (off, slowest) = turns_in_before_the_bus(8.3, secs as f32 * 0.5, then, 7919);
            assert!(
                off.is_none_or(|off| off > 1.0 && slowest > 2.0),
                "{} s off, then {then} m/s: went in {off:?} s before it, slowed to {slowest:.1} m/s",
                secs as f32 * 0.5
            );
            waited += (off.is_none() && slowest < 1.0) as usize;
        }
    }
    assert!(waited > 0, "none had to brake in the junction");
}

/// Both directions share a one-lane passage of the map: the cars that meet there stop before
/// they touch, however fast the one comes that the other already waits for, and without braking
/// and speeding up by turns.
#[test]
fn cars_that_meet_in_a_one_lane_passage_do_not_touch() {
    use super::lateral_tests::{any_overlap, two_way};
    let f = super::lateral_tests::Fixture::new();
    for (first, second) in [(2.0, 8.0), (8.0, 8.0), (8.0, 2.0), (13.0, 13.0)] {
        let mut t = super::lateral_tests::traffic(&f, two_way(0.4, None));
        super::lateral_tests::add_car(&mut t, &f, 0, 150.0, 0x101, Some(first));
        let id = super::lateral_tests::add_car(&mut t, &f, 1, 150.0, 0x202, Some(second));
        let (mut braking, mut turns) = (false, 0);
        for k in 0..(30.0 / super::fixed_step::SIM_DT) as usize {
            t.tick(super::fixed_step::SIM_DT, None);
            let hit = any_overlap(&t, 0.0);
            assert!(hit.is_none(), "at {first} and {second} m/s, step {k}");
            let st = &super::lateral_tests::car(&t, id).unwrap().state;
            if st.speed > 0.5 && st.acc.abs() > 0.3 && braking != (st.acc < 0.0) {
                braking = !braking;
                turns += 1;
            }
        }
        assert!(turns <= 1, "{turns} turns at {first} and {second} m/s");
    }
}
