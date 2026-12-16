//! The everyday habits of `manners`, and the zebra crossing that is not overtaken at.

use super::scenario_tests::{Fixture, add_car, street};
use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{LaneBuilder, LaneKey};

const DT: f32 = super::fixed_step::SIM_DT;

fn traffic(f: &Fixture, lanes: Vec<crate::traffic::Lane>) -> TrafficSim {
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

fn get(t: &TrafficSim, id: u64) -> Option<&AiCar> {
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
        road.speed_limit_kmh = limit;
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
