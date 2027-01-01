//! The everyday habits of `manners`, and the zebra crossing that is not overtaken at.

use super::scenario_tests::{Fixture, add_car, street};
use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{LaneBuilder, LaneKey};

const DT: f32 = super::fixed_step::SIM_DT;

pub(super) fn traffic(f: &Fixture, lanes: Vec<crate::traffic::Lane>) -> TrafficSim {
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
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

pub(super) fn get(t: &TrafficSim, id: u64) -> Option<&AiCar> {
    t.cars.iter().find(|c| c.id == id)
}

/// Holds car `id` where it stands.
fn hold(t: &mut TrafficSim, id: u64) {
    if let Some(c) = t.cars.iter_mut().find(|c| c.id == id) {
        c.state.speed = 0.0;
        c.state.max_speed_kmh = 0.0;
    }
}

/// A car passes what stands close beside its way slowly - the closer, the slower - and at
/// its own speed where there is room: a car parked at the kerb, a vehicle standing in the
/// lane beside.
#[test]
fn a_car_slows_down_to_squeeze_past_what_stands_close_beside_it() {
    let f = Fixture::new();
    // its speed there with nothing beside it
    let free = {
        let mut t = traffic(&f, vec![street(DVec3::ZERO, 0.0, 400.0)]);
        let me = add_car(&mut t, &f, 0, 20.0, 0x5a1, Some(13.0));
        let mut v = 0.0;
        for _ in 0..(20.0 / DT) as usize {
            t.tick(DT, None);
            let c = get(&t, me).unwrap();
            if (c.state.s - 150.0).abs() < 2.0 {
                v = c.state.speed;
            }
        }
        v
    };
    // (lateral place of the parked car from the lane's middle: 2.0 m leaves 0.2 m)
    for (lat, slow) in [(2.0f32, true), (3.0, false)] {
        let mut t = traffic(&f, vec![street(DVec3::ZERO, 0.0, 400.0)]);
        t.parked.entry(0).or_default().push((150.0, lat));
        let me = add_car(&mut t, &f, 0, 20.0, 0x5a1, Some(13.0));
        let mut beside = f32::MAX;
        for _ in 0..(20.0 / DT) as usize {
            t.tick(DT, None);
            let c = get(&t, me).unwrap();
            if (c.state.s - 150.0).abs() < 2.0 {
                beside = beside.min(c.state.speed);
            }
        }
        let cap = manners::squeeze_cap(lat - 1.8);
        if slow {
            assert!(
                beside < cap + 1.0,
                "lat {lat}: {beside:.1} m/s beside it (cap {cap:.1})"
            );
        } else {
            assert!(
                beside > free - 0.3,
                "lat {lat}: it slowed to {beside:.1} m/s with room ({free:.1} free)"
            );
        }
    }
    // a car standing in the narrow lane beside (2.2 m apart: 0.4 m between the bodies)
    for (apart, slow) in [(2.2f64, true), (3.5, false)] {
        let mut t = traffic(
            &f,
            vec![
                street(DVec3::ZERO, 0.0, 400.0),
                street(DVec3::new(apart, 0.0, 0.0), 0.0, 400.0),
            ],
        );
        let other = add_car(&mut t, &f, 1, 150.0, 0x5a2, Some(0.0));
        let me = add_car(&mut t, &f, 0, 20.0, 0x5a1, Some(13.0));
        let mut beside = f32::MAX;
        for _ in 0..(20.0 / DT) as usize {
            hold(&mut t, other);
            t.tick(DT, None);
            let c = get(&t, me).unwrap();
            if (c.state.s - 150.0).abs() < 2.0 {
                beside = beside.min(c.state.speed);
            }
        }
        if slow {
            let cap = manners::squeeze_cap(apart as f32 - 1.8);
            assert!(
                beside < cap + 1.0,
                "apart {apart}: {beside:.1} m/s (cap {cap:.1})"
            );
        } else {
            assert!(
                beside > free - 0.3,
                "apart {apart}: it slowed to {beside:.1} m/s ({free:.1} free)"
            );
        }
    }
}

/// Behind a bus or a lorry a car keeps further back than behind a car.
#[test]
fn a_car_keeps_further_back_behind_a_heavy_vehicle() {
    let f = Fixture::new();
    let gap = |long: bool| {
        let mut t = traffic(&f, vec![street(DVec3::ZERO, 0.0, 1500.0)]);
        let lead = add_car(&mut t, &f, 0, 80.0, 0x6b1, Some(10.0));
        let me = add_car(&mut t, &f, 0, 20.0, 0x6b2, Some(10.0));
        {
            let c = t.cars.iter_mut().find(|c| c.id == lead).unwrap();
            c.state.max_speed_kmh = 36.0;
            if long {
                c.state.front = 6.0;
                c.state.rear = 6.0;
            }
        }
        for _ in 0..(60.0 / DT) as usize {
            t.tick(DT, None);
        }
        let (l, m) = (get(&t, lead).unwrap(), get(&t, me).unwrap());
        assert!((m.state.speed - l.state.speed).abs() < 0.3, "steady");
        l.state.s - l.state.rear - (m.state.s + m.state.front)
    };
    let (car, heavy) = (gap(false), gap(true));
    assert!(
        heavy > car + 2.5,
        "{heavy:.1} m behind the bus, {car:.1} m behind the car"
    );
}

/// Coming fast up to traffic standing on the road, a car flashes its hazards until it has
/// stopped (and a moment after); at town speed it does not.
#[test]
fn a_car_coming_fast_up_to_a_jam_puts_its_hazards_on() {
    let f = Fixture::new();
    for (limit, warns) in [(80.0f32, true), (50.0, false)] {
        let mut road = street(DVec3::ZERO, 0.0, 1500.0);
        road.speed_limit_kmh = Some(limit);
        let mut t = traffic(&f, vec![road]);
        let jam = add_car(&mut t, &f, 0, 700.0, 0x7c1, Some(0.0));
        let me = add_car(&mut t, &f, 0, 20.0, 0x7c2, Some(limit / 3.6));
        let (mut on, mut stood_at) = (false, None);
        let mut off_after = None;
        for k in 0..(80.0 / DT) as usize {
            hold(&mut t, jam);
            t.tick(DT, None);
            let at = k as f32 * DT;
            let c = get(&t, me).unwrap();
            if c.state.blinker == 3 {
                on = true;
            }
            if c.state.speed < 0.1 && stood_at.is_none() {
                stood_at = Some(at);
            }
            if on && off_after.is_none() && c.state.blinker != 3 {
                off_after = stood_at.map(|s| at - s);
            }
        }
        assert_eq!(on, warns, "limit {limit}");
        if warns {
            let off = off_after.expect("the hazards went off again");
            assert!(off < 5.0, "off {off:.1} s after it stopped");
        }
    }
}

/// A car that stands at a zebra crossing for somebody on foot is not passed on the other
/// half of the road (StVO §26(3)): whoever follows waits behind it. (The follower gives way
/// to the people on the crossing itself, so it never takes the car ahead for something to go
/// round: this keeps it so.)
#[test]
fn a_car_standing_for_somebody_on_a_zebra_is_not_overtaken() {
    let f = Fixture::new();
    let object = |mut l: crate::traffic::Lane, path: u16| {
        l.source = 2;
        l.key = Some(LaneKey {
            tile: (0, 0),
            id: 7,
            path,
        });
        l
    };
    let lanes = vec![
        street(DVec3::ZERO, 0.0, 100.0),
        object(street(DVec3::new(0.0, 100.0, 0.0), 0.0, 4.0), 0),
        street(DVec3::new(0.0, 104.0, 0.0), 0.0, 296.0),
        street(DVec3::new(-3.5, 400.0, 0.0), 180.0, 296.0),
        object(street(DVec3::new(-3.5, 104.0, 0.0), 180.0, 4.0), 1),
        street(DVec3::new(-3.5, 100.0, 0.0), 180.0, 100.0),
        object(
            LaneBuilder::arc(
                DVec3::new(-8.0, 102.0, 0.0),
                90.0,
                12.0,
                0.0,
                0.0,
                LaneKind::Sidewalk,
                2.0,
            ),
            2,
        ),
    ];
    let mut t = traffic(&f, lanes);
    assert!(
        t.net.walks[1].iter().any(|w| w.0 == 6),
        "the zebra crosses the road"
    );
    // somebody on the zebra, in the middle of the northbound lane
    t.walkers = vec![(6, 8.0)];
    let first = add_car(&mut t, &f, 0, 80.0, 0x8d1, Some(5.0));
    let me = add_car(&mut t, &f, 0, 30.0, 0x8d2, Some(8.0));
    let mut out = 0.0f32;
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        let c = get(&t, me).unwrap();
        out = out.max(-c.state.lateral);
    }
    let (a, c) = (get(&t, first).unwrap(), get(&t, me).unwrap());
    assert!(a.state.speed < 0.1, "the first stands for the walker");
    assert!(
        out < 1.0 && c.passing.is_none(),
        "it pulled out {out:.1} m to pass the car at the zebra"
    );
}

/// Two lanes north for 150 m; the right one (1) goes on as a bus lane (3), the left (0) as
/// lane 2. A car on the right lane has to move over into a queue rolling on the left at
/// `v` m/s, a car every `spacing` m. Seconds until it begins to move over (None: not within
/// `secs`).
fn move_over_into_queue(f: &Fixture, v: f32, spacing: f32, secs: f32) -> Option<f32> {
    let mut lanes = vec![
        street(DVec3::ZERO, 0.0, 150.0),
        street(DVec3::new(3.5, 0.0, 0.0), 0.0, 150.0),
        street(DVec3::new(0.0, 150.0, 0.0), 0.0, 1500.0),
        street(DVec3::new(3.5, 150.0, 0.0), 0.0, 300.0),
    ];
    lanes[3].no_cars = true;
    lanes[3].rule_bus = true;
    lanes[0].right = Some(1);
    lanes[1].left = Some(0);
    let mut t = traffic(f, lanes);
    let me = add_car(&mut t, f, 1, 60.0, 0x9e1, Some(v));
    let mut seed = 0x900;
    let mut s = 3.0;
    while s < 145.0 {
        seed += 0x101;
        add_car(&mut t, f, 0, s, seed, Some(v));
        s += spacing;
    }
    let mut time = 0.0;
    while time < secs {
        if !t
            .cars
            .iter()
            .any(|c| c.state.lane == 0 && c.state.s < spacing)
        {
            seed += 0x101;
            add_car(&mut t, f, 0, 2.0, seed, Some(v));
        }
        for c in t.cars.iter_mut().filter(|c| c.id != me) {
            c.state.max_speed_kmh = v * 3.6;
            // (every driver of the queue would let it in)
            c.state.desire = c.state.desire.min(1.0);
        }
        t.tick(DT, None);
        time += DT;
        if get(&t, me).is_none_or(|c| {
            c.state.lane == 0 || c.state.lane == 2 || c.state.change.is_some_and(|ch| ch.to == 0)
        }) {
            return Some(time);
        }
    }
    None
}

/// A car whose lane closes, indicating to move over into a rolling queue, is let in by the
/// car coming up behind its place within a few seconds.
#[test]
fn a_car_indicating_to_move_over_into_a_queue_is_let_in() {
    let f = Fixture::new();
    for (v, spacing) in [(5.0f32, 12.0f32), (8.0, 16.0)] {
        let at = move_over_into_queue(&f, v, spacing, 40.0);
        assert!(
            at.is_some_and(|t| t < 20.0),
            "queue at {v} m/s, a car every {spacing} m: moved over after {at:?} s"
        );
    }
}

/// Two cars meeting on a road `apart` m between the lanes' middles, both at 13 m/s: the
/// lowest speeds of each while they are alongside.
fn meet_on_road(f: &Fixture, apart: f64) -> (f32, f32) {
    let mut t = traffic(
        f,
        vec![
            street(DVec3::ZERO, 0.0, 400.0),
            street(DVec3::new(apart, 400.0, 0.0), 180.0, 400.0),
        ],
    );
    let north = add_car(&mut t, f, 0, 20.0, 0x5a1, Some(13.0));
    let south = add_car(&mut t, f, 1, 20.0, 0x5a2, Some(13.0));
    let (mut a, mut b) = (f32::MAX, f32::MAX);
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        let (Some(n), Some(s)) = (get(&t, north), get(&t, south)) else {
            break;
        };
        if (n.vehicle.position.y - s.vehicle.position.y).abs() < 3.0 {
            a = a.min(n.state.speed);
            b = b.min(s.state.speed);
        }
    }
    (a, b)
}

/// On a narrow road two cars coming the other way slow down to meet - the narrower, the
/// slower - and on a road with room they meet at their own speed.
#[test]
fn two_cars_meeting_on_a_narrow_road_slow_down_to_pass() {
    let f = Fixture::new();
    // (2.3 m between the lanes' middles: 0.5 m between the bodies)
    let (a, b) = meet_on_road(&f, 2.3);
    let cap = manners::squeeze_cap(2.3 - 1.8);
    assert!(
        a < cap + 1.0 && b < cap + 1.0,
        "narrow: {a:.1} / {b:.1} m/s (cap {cap:.1})"
    );
    assert!(
        a > 1.0 && b > 1.0,
        "narrow: they stopped ({a:.1} / {b:.1} m/s)"
    );
    let (a, b) = meet_on_road(&f, 3.5);
    assert!(
        a > 12.0 && b > 12.0,
        "wide: they slowed to {a:.1} / {b:.1} m/s"
    );
}

/// Two lanes north; the player's bus on the right one (1) at `bus_v` m/s, slowing gently
/// (1 m/s²) for its stop `stop_at` m up the road; a car on the left one beside it at 14 m/s.
/// When the car moves back over in front of the bus: (the gap between the bus's front and
/// the car's rear then, the bus's speed then, the least gap in the 5 s after). None: it did
/// not within 40 s.
fn back_in_front_of_players_bus(f: &Fixture, bus_v: f32, stop_at: f64) -> Option<(f32, f32, f32)> {
    let mut lanes = vec![
        street(DVec3::ZERO, 0.0, 1500.0),
        street(DVec3::new(3.5, 0.0, 0.0), 0.0, 1500.0),
    ];
    lanes[0].right = Some(1);
    lanes[1].left = Some(0);
    let mut t = traffic(f, lanes);
    let me = add_car(&mut t, f, 0, 60.0, 0x5a1, Some(14.0));
    let (mut y, mut v) = (50.0f64, bus_v);
    let mut cut: Option<(f32, f32, f32, f32)> = None;
    for _ in 0..(40.0 / DT) as usize {
        v = v.min((2.0 * (stop_at - y).max(0.0) as f32).sqrt());
        y += (v * DT) as f64;
        let bus: PlayerBox = (DVec3::new(3.5, y, 0.0), 0.0, 6.0, 1.25, v);
        t.tick(DT, Some(bus));
        let c = get(&t, me)?;
        let gap = c.vehicle.position.y as f32 - c.state.rear - (y as f32 + 6.0);
        match &mut cut {
            None if c.state.change.is_some_and(|ch| ch.to == 1) && gap > -10.0 => {
                cut = Some((gap, v, gap, 0.0));
            }
            Some((_, _, least, since)) => {
                *least = least.min(gap);
                *since += DT;
                if *since >= 5.0 {
                    break;
                }
            }
            None => {}
        }
    }
    cut.map(|(gap, v, least, _)| (gap, v, least))
}

/// A car that has gone past the player's bus on a road of two lanes does not move back
/// over right in front of it as it slows for its stop: it leaves the bus a second and more
/// and some metres, and does not slow down in front of it after.
#[test]
fn a_car_does_not_cut_in_front_of_the_players_bus_slowing_for_its_stop() {
    let f = Fixture::new();
    for (bus_v, stop_at) in [(8.0f32, 100.0), (8.0, 130.0), (11.0, 140.0), (11.0, 180.0)] {
        let (gap, v, least) = back_in_front_of_players_bus(&f, bus_v, stop_at)
            .expect("the car goes past the bus and back to its side of the road");
        assert!(
            gap >= 3.0 + v,
            "bus at {bus_v} m/s, stop {stop_at} m: back in {gap:.1} m ahead at {v:.1} m/s"
        );
        assert!(
            least >= gap - 1.0,
            "bus at {bus_v} m/s, stop {stop_at} m: closed in to {least:.1} m after ({gap:.1})"
        );
    }
}

/// A road north with a light 200 m up, red.
fn before_light(f: &Fixture) -> TrafficSim {
    let lanes = vec![
        street(DVec3::ZERO, 0.0, 200.0),
        street(DVec3::new(0.0, 200.0, 0.0), 0.0, 600.0),
    ];
    let mut t = traffic(f, lanes);
    t.net.lanes[1].traffic_light = Some((0, 0));
    t.lights.push(crate::traffic::TrafficLightController::new(
        vec![vec![(0, 1000.0)]],
        1000.0,
    ));
    t
}

/// The road of the zebra test without anybody on foot: a car held standing `ahead` m past
/// the start of the lane beyond the crossing (y 100 to 104), and one coming up behind it.
/// Where the follower's body stands at last: (rear y, front y).
fn queue_past_zebra(f: &Fixture, ahead: f32) -> (f32, f32) {
    let object = |mut l: crate::traffic::Lane, path: u16| {
        l.source = 2;
        l.key = Some(LaneKey {
            tile: (0, 0),
            id: 7,
            path,
        });
        l
    };
    let lanes = vec![
        street(DVec3::ZERO, 0.0, 100.0),
        object(street(DVec3::new(0.0, 100.0, 0.0), 0.0, 4.0), 0),
        street(DVec3::new(0.0, 104.0, 0.0), 0.0, 296.0),
        street(DVec3::new(-3.5, 400.0, 0.0), 180.0, 296.0),
        object(street(DVec3::new(-3.5, 104.0, 0.0), 180.0, 4.0), 1),
        street(DVec3::new(-3.5, 100.0, 0.0), 180.0, 100.0),
        object(
            LaneBuilder::arc(
                DVec3::new(-8.0, 102.0, 0.0),
                90.0,
                12.0,
                0.0,
                0.0,
                LaneKind::Sidewalk,
                2.0,
            ),
            2,
        ),
    ];
    let mut t = traffic(f, lanes);
    let first = add_car(&mut t, f, 2, ahead, 0x8d1, Some(0.0));
    let me = add_car(&mut t, f, 0, 40.0, 0x8d2, Some(8.0));
    for _ in 0..(30.0 / DT) as usize {
        hold(&mut t, first);
        t.tick(DT, None);
    }
    let c = get(&t, me).unwrap();
    let y = c.vehicle.position.y as f32;
    (y - c.state.rear, y + c.state.front)
}

/// A car does not stop on a zebra crossing behind a queue standing beyond it: where the
/// room past the crossing does not take its whole body it waits before it.
#[test]
fn a_car_does_not_stop_on_a_zebra_crossing_behind_a_queue() {
    let f = Fixture::new();
    for ahead in [4.0f32, 6.0, 8.0, 10.0, 12.0, 16.0] {
        let (rear, front) = queue_past_zebra(&f, ahead);
        assert!(
            front < 100.0 || rear > 104.0,
            "queue {ahead} m past the crossing: it stands from {rear:.1} to {front:.1}"
        );
    }
}

/// A car coming up to a red light at town speed eases off early and stops gently at its
/// line.
#[test]
fn a_car_eases_off_early_for_a_red_light() {
    let f = Fixture::new();
    for v in [10.0f32, 14.0] {
        let mut t = before_light(&f);
        let me = add_car(&mut t, &f, 0, 10.0, 0x5a1, Some(v));
        let (mut hardest, mut from) = (0.0f32, None);
        for _ in 0..(40.0 / DT) as usize {
            t.tick(DT, None);
            let c = get(&t, me).unwrap();
            hardest = hardest.min(c.state.acc);
            if from.is_none() && c.state.acc < -0.3 {
                from = Some(200.0 - c.state.s);
            }
        }
        let c = get(&t, me).unwrap();
        let short = 200.0 - c.state.s - c.state.front;
        assert!(hardest > -2.0, "{v} m/s: braked at {hardest:.2} m/s²");
        assert!(
            from.is_some_and(|d| d > 50.0),
            "{v} m/s: began braking {from:?} m off"
        );
        assert!(
            (0.0..3.0).contains(&short) && c.state.speed < 0.1,
            "{v} m/s: stands {short:.1} m short"
        );
    }
}

/// A queue standing at a red light sets off one car after the other when it turns green,
/// each a moment after the one ahead, not all at once.
#[test]
fn a_queue_sets_off_one_car_after_the_other_at_green() {
    let f = Fixture::new();
    let mut t = before_light(&f);
    let ids: Vec<u64> = (0..5)
        .map(|k| add_car(&mut t, &f, 0, 190.0 - 8.0 * k as f32, 0x700 + k, Some(0.0)))
        .collect();
    for _ in 0..(40.0 / DT) as usize {
        t.tick(DT, None);
    }
    t.lights[0].lights[0] = vec![(6, 1000.0)];
    let mut starts = vec![None; ids.len()];
    for k in 0..(20.0 / DT) as usize {
        t.tick(DT, None);
        for (n, id) in ids.iter().enumerate() {
            if starts[n].is_none() && get(&t, *id).is_some_and(|c| c.state.speed > 0.5) {
                starts[n] = Some(k as f32 * DT);
            }
        }
    }
    let starts: Vec<f32> = starts
        .into_iter()
        .map(|s| s.expect("every car sets off"))
        .collect();
    for w in starts.windows(2) {
        let after = w[1] - w[0];
        assert!(
            (0.7..3.0).contains(&after),
            "set off {after:.2} s after the car ahead: {starts:?}"
        );
    }
}

/// Greptile on #4944: a car parked just past the end of the car's lane is seen in time. On a
/// road of short lane pieces it was looked for only on the lane the car was on: it entered
/// the next piece 10 m short of the parked car and brushed past it at its own speed. It now
/// slows as it does with the parked car on its own lane, the lanes' lengths added up.
#[test]
fn a_car_slows_in_time_for_a_parked_car_beyond_its_lane() {
    let f = Fixture::new();
    // (lateral place 2.0 m from the lane's middle leaves 0.2 m: as close as it gets)
    let lat = 2.0f32;
    let cap = manners::squeeze_cap(lat - 1.8);
    let beside = |pieces: bool| {
        let mut t = if pieces {
            // two pieces joined at 120 m: the parked car 10 m into the second
            traffic(
                &f,
                vec![
                    street(DVec3::ZERO, 0.0, 120.0),
                    street(DVec3::new(0.0, 120.0, 0.0), 0.0, 280.0),
                ],
            )
        } else {
            traffic(&f, vec![street(DVec3::ZERO, 0.0, 400.0)])
        };
        let (lane, s) = if pieces { (1, 10.0) } else { (0, 130.0) };
        t.parked.entry(lane).or_default().push((s, lat));
        let me = add_car(&mut t, &f, 0, 20.0, 0x5a1, Some(13.0));
        let mut v = f32::MAX;
        for _ in 0..(20.0 / DT) as usize {
            t.tick(DT, None);
            let Some(c) = get(&t, me) else {
                break;
            };
            let along = if c.state.lane == 1 {
                120.0 + c.state.s
            } else {
                c.state.s
            };
            if (along - 130.0).abs() < 2.0 {
                v = v.min(c.state.speed);
            }
        }
        v
    };
    let (one_lane, two_pieces) = (beside(false), beside(true));
    assert!(
        one_lane < cap + 1.0,
        "one lane: {one_lane:.1} m/s (cap {cap:.1})"
    );
    assert!(
        two_pieces < cap + 1.0,
        "two pieces: {two_pieces:.1} m/s beside it (cap {cap:.1}, {one_lane:.1} on one lane)"
    );
}

/// The player's bus at `y` m on the road (north), `v` m/s, of half length `half_len`.
fn player_at(y: f64, v: f32, half_len: f32) -> PlayerBox {
    (DVec3::new(0.0, y, 0.0), 0.0, half_len, 1.25, v)
}

/// Greptile on #4944: behind the player's bus a car keeps the longer gap it keeps behind an
/// AI bus (`HEAVY_HEADWAY`): it was judged by `lead_info`, which names AI cars only.
#[test]
fn a_car_keeps_further_back_behind_the_players_bus() {
    let f = Fixture::new();
    let gap = |half_len: f32| {
        let mut t = traffic(&f, vec![street(DVec3::ZERO, 0.0, 1500.0)]);
        let me = add_car(&mut t, &f, 0, 20.0, 0x6c2, Some(10.0));
        let mut y = 80.0;
        for _ in 0..(60.0 / DT) as usize {
            t.tick(DT, Some(player_at(y, 10.0, half_len)));
            y += 10.0 * DT as f64;
        }
        let m = get(&t, me).unwrap();
        assert!((m.state.speed - 10.0).abs() < 0.3, "steady");
        (y as f32 - half_len) - (m.state.s + m.state.front)
    };
    // (a car's length, and a bus's)
    let (car, bus) = (gap(2.3), gap(6.0));
    assert!(
        bus > car + 2.5,
        "{bus:.1} m behind the player's bus, {car:.1} m behind a car-sized one"
    );
}

/// Greptile on #4944: coming fast up to the player's bus standing on the road, a car puts its
/// hazards on as it does for an AI car standing there.
#[test]
fn a_car_coming_fast_up_to_the_players_standing_bus_puts_its_hazards_on() {
    let f = Fixture::new();
    let mut road = street(DVec3::ZERO, 0.0, 1500.0);
    road.speed_limit_kmh = Some(80.0);
    let mut t = traffic(&f, vec![road]);
    let me = add_car(&mut t, &f, 0, 20.0, 0x7c3, Some(80.0 / 3.6));
    let mut on = false;
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, Some(player_at(700.0, 0.0, 6.0)));
        on |= get(&t, me).unwrap().state.blinker == 3;
    }
    assert!(on, "the hazards came on");
}

/// Greptile on #4944: the hazards go off again once the queue moves off, even when the car
/// never came to a stop behind it (it kept rolling above 2 m/s all the while).
#[test]
fn the_hazards_go_off_once_the_queue_moves_off() {
    let f = Fixture::new();
    let mut road = street(DVec3::ZERO, 0.0, 3000.0);
    road.speed_limit_kmh = Some(80.0);
    let mut t = traffic(&f, vec![road]);
    let me = add_car(&mut t, &f, 0, 20.0, 0x7c4, Some(80.0 / 3.6));
    let (mut y, mut v, mut on_at) = (700.0, 0.0f32, None);
    for k in 0..(90.0 / DT) as usize {
        t.tick(DT, Some(player_at(y, v, 6.0)));
        y += (v * DT) as f64;
        let c = get(&t, me).unwrap();
        if on_at.is_none() && c.state.blinker == 3 {
            // the queue moves off before the car is up to it
            on_at = Some(k);
            v = 15.0;
        }
    }
    let c = get(&t, me).unwrap();
    assert!(on_at.is_some(), "the hazards came on");
    assert!(
        c.state.speed > 2.0,
        "it kept rolling: {:.1} m/s",
        c.state.speed
    );
    assert_ne!(c.state.blinker, 3, "the hazards went off again");
}

/// Greptile on #4944: a LAN player's bus ahead is judged by its own body, not the local
/// player's (both lead as `usize::MAX`): standing, the car puts its hazards on with no local
/// player at all; moving, it keeps the longer gap behind it while the local player is small.
#[test]
fn a_car_judges_the_lan_players_bus_it_follows_by_that_bus() {
    let f = Fixture::new();
    let mut road = street(DVec3::ZERO, 0.0, 1500.0);
    road.speed_limit_kmh = Some(80.0);
    let mut t = traffic(&f, vec![road]);
    let me = add_car(&mut t, &f, 0, 20.0, 0x7c5, Some(80.0 / 3.6));
    let mut on = false;
    for _ in 0..(60.0 / DT) as usize {
        // (taken each tick)
        t.others = vec![(5, player_at(700.0, 0.0, 6.0))];
        t.tick(DT, None);
        on |= get(&t, me).unwrap().state.blinker == 3;
    }
    assert!(
        on,
        "the hazards came on behind the LAN player's standing bus"
    );

    let gap = |half_len: f32| {
        let mut t = traffic(&f, vec![street(DVec3::ZERO, 0.0, 1500.0)]);
        let me = add_car(&mut t, &f, 0, 20.0, 0x6c3, Some(10.0));
        let mut y = 80.0;
        for _ in 0..(60.0 / DT) as usize {
            t.others = vec![(5, player_at(y, 10.0, half_len))];
            // the local player: a small car standing far behind
            t.tick(DT, Some(player_at(-400.0, 0.0, 2.3)));
            y += 10.0 * DT as f64;
        }
        let m = get(&t, me).unwrap();
        assert!((m.state.speed - 10.0).abs() < 0.3, "steady");
        (y as f32 - half_len) - (m.state.s + m.state.front)
    };
    let (car, bus) = (gap(2.3), gap(6.0));
    assert!(
        bus > car + 2.5,
        "{bus:.1} m behind the LAN player's bus, {car:.1} m behind a car-sized one"
    );
}

/// Yazouv on #4944: a car that began to let a merging car in just outside a comfortable stop
/// keeps letting it in though braking takes the gap below one: it does not let go of it half
/// way and speed up again into the gap the merger waits for.
#[test]
fn a_car_that_began_to_let_a_car_in_keeps_letting_it_in() {
    let f = Fixture::new();
    // (its lane goes on as a bus lane: it has to move over, as in `move_over_into_queue`)
    let mut lanes = vec![
        street(DVec3::ZERO, 0.0, 150.0),
        street(DVec3::new(3.5, 0.0, 0.0), 0.0, 150.0),
        street(DVec3::new(0.0, 150.0, 0.0), 0.0, 1500.0),
        street(DVec3::new(3.5, 150.0, 0.0), 0.0, 300.0),
    ];
    lanes[3].no_cars = true;
    lanes[3].rule_bus = true;
    lanes[0].right = Some(1);
    lanes[1].left = Some(0);
    let mut t = traffic(&f, lanes);
    let merger = add_car(&mut t, &f, 1, 120.0, 0x9e2, Some(0.0));
    // (a car standing beside it keeps it waiting, indicating, until the other comes)
    let beside = add_car(&mut t, &f, 0, 120.0, 0x9e4, Some(0.0));
    for _ in 0..(3.0 / DT) as usize {
        t.tick(DT, None);
        for c in t.cars.iter_mut() {
            c.state.speed = 0.0;
        }
    }
    let signalled = get(&t, merger).unwrap().sideways.signalled;
    assert!(signalled >= super::manners::LET_IN_AFTER, "it indicates");
    t.cars.retain(|c| c.id != beside);
    let m = get(&t, merger).unwrap().state.clone();
    let me = add_car(&mut t, &f, 0, m.s - m.rear - 34.5 - 2.3, 0x9e3, Some(13.0));
    let (mut began, mut moved) = (false, false);
    for _ in 0..(20.0 / DT) as usize {
        t.tick(DT, None);
        let Some(o) = get(&t, merger) else { break };
        if o.state.lane != 1 || o.state.change.is_some() {
            moved = true;
            break;
        }
        let c = get(&t, me).unwrap();
        let letting = c.letting_in == Some(merger);
        let gap = o.state.s - o.state.rear - (c.state.s + c.state.front);
        assert!(
            !began || letting || gap < 1.0,
            "t={:.1}: it let go of the merger half way ({gap:.1} m)",
            t.time
        );
        began |= letting;
        let c = t.cars.iter_mut().find(|c| c.id == merger).unwrap();
        c.state.speed = 0.0;
    }
    assert!(began, "it began to let the car in");
    assert!(moved, "the car moved over");
}

/// Yazouv on #4944: a car that came fast up to a crawling queue and then crawls behind it at
/// its speed no longer closes in: its hazards go off `JAM_WARN_AFTER` later, not only when
/// the queue speeds up.
#[test]
fn the_hazards_go_off_while_the_car_crawls_behind_the_queue() {
    let f = Fixture::new();
    let mut road = street(DVec3::ZERO, 0.0, 3000.0);
    road.speed_limit_kmh = Some(80.0);
    let mut t = traffic(&f, vec![road]);
    let me = add_car(&mut t, &f, 0, 20.0, 0x7c6, Some(80.0 / 3.6));
    let (mut y, v, mut on) = (500.0, 2.5f32, false);
    for _ in 0..(90.0 / DT) as usize {
        t.tick(DT, Some(player_at(y, v, 6.0)));
        y += (v * DT) as f64;
        on |= get(&t, me).unwrap().state.blinker == 3;
    }
    let c = get(&t, me).unwrap();
    assert!(on, "the hazards came on");
    assert!(
        (c.state.speed - v).abs() < 0.5,
        "it crawls behind: {:.1} m/s",
        c.state.speed
    );
    assert_ne!(c.state.blinker, 3, "the hazards went off again");
}

/// Greptile on #4944: a car slows to squeeze past a LAN player's bus standing close beside
/// its lane as it does past the local player's.
#[test]
fn a_car_squeezes_slowly_past_a_lan_players_standing_bus() {
    let f = Fixture::new();
    let slowest = |lan: bool| {
        let mut t = traffic(&f, vec![street(DVec3::ZERO, 0.0, 1500.0)]);
        let me = add_car(&mut t, &f, 0, 20.0, 0x7c7, Some(13.0));
        let bus: PlayerBox = (DVec3::new(2.6, 200.0, 0.0), 0.0, 6.0, 1.25, 0.0);
        let mut least = f32::MAX;
        for _ in 0..(40.0 / DT) as usize {
            if lan {
                t.others = vec![(5, bus)];
                t.tick(DT, None);
            } else {
                t.tick(DT, Some(bus));
            }
            let c = get(&t, me).unwrap();
            if (c.vehicle.position.y - 200.0).abs() < 8.0 {
                least = least.min(c.state.speed);
            }
        }
        least
    };
    let (local, lan) = (slowest(false), slowest(true));
    assert!(
        local < 10.0,
        "past the local player's bus at {local:.1} m/s"
    );
    assert!(
        lan < local + 0.5,
        "past the LAN player's at {lan:.1} m/s, the local's at {local:.1}"
    );
}

/// How far one of `cars` cars standing nose to tail rolls back within 40 s behind the player's
/// bus standing on a road with one lane, `heading` degrees to it, the first `served` of them
/// serving its stop.
fn rolls_back_behind(cars: usize, heading: f64, served: f32) -> f32 {
    let mut f = Fixture::new();
    // (a car's own size: without one it is taken to be as long as a bus)
    let small = f.dir.join("small.bus");
    let text = "[model]\nmodel.cfg\n[mass]\n1.2\n[boundingbox]\n1.7\n4.4\n1.5\n0\n0\n0.75\n";
    std::fs::write(&small, text).unwrap();
    f.ty = std::sync::Arc::new(crate::vehicle::VehicleType::load_ai(&f.dir, &small).unwrap());
    let mut t = traffic(&f, vec![street(DVec3::ZERO, 0.0, 1500.0)]);
    let ids: Vec<u64> = (0..cars)
        .map(|k| {
            add_car(
                &mut t,
                &f,
                0,
                91.0 - 5.5 * k as f32,
                0x7d1 + k as u64,
                Some(0.0),
            )
        })
        .collect();
    let bus = player_at(100.0, 0.0, 6.0);
    let bus = (bus.0, heading, bus.2, bus.3, bus.4);
    let mut furthest = vec![f32::MIN; cars];
    let mut back = 0.0f32;
    for k in 0..(40.0 / DT) as usize {
        t.player_at_stop = (k as f32) * DT < served;
        t.tick(DT, Some(bus));
        for (id, far) in ids.iter().zip(&mut furthest) {
            let s = get(&t, *id).unwrap().state.s;
            *far = far.max(s);
            back = back.max(*far - s);
        }
    }
    back
}

/// Close up behind the player's bus a car makes itself room with a short reverse to get past,
/// but not while the bus serves its stop, nor while it waits to pull out with the doors shut:
/// it goes on by itself.
#[test]
fn nobody_backs_up_behind_the_players_bus_at_its_stop() {
    for (cars, heading) in [(1, 0.0), (2, 0.0), (3, 0.0), (1, 180.0)] {
        for served in [40.0, 25.0] {
            let back = rolls_back_behind(cars, heading, served);
            assert!(
                back < 0.05,
                "{cars} cars: rolled back {back:.1} m, {served} s at the stop"
            );
        }
    }
    for served in [0.0, 5.0] {
        let stuck = rolls_back_behind(1, 0.0, served);
        assert!(stuck > 1.0, "a blocked road: {stuck:.1} m");
    }
}

/// Another player's bus that indicates out of its stop is let out like one's own, and passed
/// when it does not indicate or stays for good.
#[test]
fn a_car_lets_another_players_bus_out_of_its_stop() {
    let f = Fixture::new();
    // (the car's place along the road after `secs`, the bus at 200 m)
    let place = |lan: bool, blinker: u8, secs: f32| {
        let mut t = traffic(&f, vec![street(DVec3::ZERO, 0.0, 1500.0)]);
        let me = add_car(&mut t, &f, 0, 120.0, 0x7c8, Some(11.0));
        let bus: PlayerBox = (DVec3::new(2.9, 200.0, 0.0), 0.0, 6.0, 1.25, 0.0);
        for _ in 0..(secs / DT) as usize {
            if lan {
                t.others = vec![(5, bus)];
                t.other_blinkers.insert(5, blinker);
                t.tick(DT, None);
            } else {
                t.player_blinker = blinker;
                t.tick(DT, Some(bus));
            }
        }
        get(&t, me).unwrap().vehicle.position.y
    };
    for lan in [false, true] {
        let (waits, passes) = (place(lan, 1, 15.0), place(lan, 0, 15.0));
        assert!(waits < 194.0, "lan {lan}: it drove on to {waits:.1} m");
        assert!(passes > 210.0, "lan {lan}: it stood at {passes:.1} m");
        let later = place(lan, 1, 40.0);
        assert!(later > 210.0, "lan {lan}: it still waits at {later:.1} m");
    }
}
