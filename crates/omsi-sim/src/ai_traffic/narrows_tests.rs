//! Places too narrow for two cars to meet (`traffic::narrows`).

use super::manners_tests::{get, traffic};
use super::model::car_foot;
use super::scenario_tests::{Fixture, add_car, street};
use super::*;
use crate::traffic::{Lane, LaneBuilder, LaneKey};

const DT: f32 = super::fixed_step::SIM_DT;

/// One direction of a road north of 332 m, from `x` beside its middle to 0.6 m in the narrow
/// place, which is `pieces` lanes of 4 m; `back`: the other direction.
fn direction(pieces: usize, back: bool) -> Vec<Lane> {
    let end = 332.0 + 4.0 * (pieces as f64 - 3.0);
    let turned = |x: f64, y: f64, h: f64, len: f64| match back {
        true => street(DVec3::new(-x, end - y, 0.0), h + 180.0, len),
        false => street(DVec3::new(x, y, 0.0), h, len),
    };
    let (taper, slope) = (101f64.sqrt(), 0.1f64.atan().to_degrees());
    let mut lanes = vec![
        turned(1.6, 0.0, 0.0, 150.0),
        turned(1.6, 150.0, -slope, taper),
    ];
    let narrow = (0..pieces).map(|k| turned(0.6, 160.0 + 4.0 * k as f64, 0.0, 4.0));
    lanes.extend(narrow);
    let out = 160.0 + 4.0 * pieces as f64;
    lanes.push(turned(0.6, out, slope, taper));
    lanes.push(turned(1.6, out + 10.0, 0.0, 150.0));
    lanes
}

fn road(pieces: usize) -> Vec<Lane> {
    let mut lanes = direction(pieces, false);
    lanes.extend(direction(pieces, true));
    lanes
}

/// Two cars from each side come to the narrow place at the same time or one a little later:
/// all four get through, one direction after the other.
#[test]
fn cars_meeting_at_a_narrow_place_all_get_through() {
    let f = Fixture::new();
    for later in [0.0, 3.0, 8.0, 15.0, 30.0] {
        let mut t = traffic(&f, road(3));
        let mut cars = Vec::new();
        for (k, s) in [100.0, 80.0].into_iter().enumerate() {
            cars.push(add_car(&mut t, &f, 0, s, 0x51 + k as u64, Some(9.0)));
            let other = 0x61 + k as u64;
            cars.push(add_car(&mut t, &f, 7, s - later, other, Some(9.0)));
        }
        let mut through = [false; 4];
        for _ in 0..(60.0 / DT) as usize {
            t.tick(DT, None);
            for (k, &id) in cars.iter().enumerate() {
                let y = get(&t, id).map(|c| c.vehicle.position.y);
                through[k] |= y.is_none_or(|y| if k % 2 == 0 { y > 190.0 } else { y < 142.0 });
            }
            let feet: Vec<_> = t.cars.iter().map(|c| car_foot(c, 0.0)).collect();
            for (k, a) in feet.iter().enumerate() {
                let hit = feet[k + 1..].iter().any(|b| a.overlaps(b, 0.0));
                assert!(!hit, "{later} m later: two cars touch at t={:.1}", t.time);
            }
        }
        assert_eq!(through, [true; 4], "{later} m later: a car is stuck");
    }
}

/// A narrow place 2 m behind a junction: who has to wait for it waits before the junction.
#[test]
fn nobody_waits_for_a_narrow_place_inside_a_junction() {
    for deep in [12.0, 26.0] {
        junction_before_a_narrow_place(deep);
    }
}

fn junction_before_a_narrow_place(deep: f64) {
    let f = Fixture::new();
    let (from, middle) = (148.0 - deep, 148.0 - deep / 2.0);
    let path = |start, heading, path| {
        let mut l = street(start, heading, deep);
        l.source = 2;
        l.key = Some(LaneKey {
            tile: (0, 0),
            id: 1,
            path,
        });
        l
    };
    let p = |x: f64, y: f64| DVec3::new(x, y, 0.0);
    let mut lanes = vec![
        street(p(1.6, 0.0), 0.0, from),
        path(p(1.6, from), 0.0, 0),
        street(p(1.6, 148.0), 0.0, 2.0),
    ];
    lanes.extend(direction(3, false).into_iter().skip(1));
    let north = lanes.len();
    lanes.extend(direction(3, true));
    lanes.pop();
    lanes.extend([
        street(p(-1.6, 150.0), 180.0, 2.0),
        path(p(-1.6, 148.0), 180.0, 1),
        street(p(-1.6, from), 180.0, from),
    ]);
    let west = lanes.len();
    lanes.extend([
        street(p(-100.0 - deep / 2.0, middle), 90.0, 100.0),
        path(p(-deep / 2.0, middle), 90.0, 2),
        street(p(deep / 2.0, middle), 90.0, 100.0),
    ]);
    let mut t = traffic(&f, lanes);
    let south = add_car(&mut t, &f, 0, 102.0 - deep as f32, 0x51, Some(9.0));
    let mut others = vec![add_car(&mut t, &f, west, 20.0, 0x71, Some(9.0))];
    for (k, s) in (0..6).map(|k| 140.0 - 12.0 * k as f32).enumerate() {
        others.push(add_car(&mut t, &f, north, s, 0x61 + k as u64, Some(3.0)));
    }
    let mut waited = false;
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, None);
        let Some(c) = get(&t, south) else { break };
        let (y, st) = (c.vehicle.position.y as f32, &c.state);
        waited |= st.speed < 0.3;
        let inside = y + st.front > from as f32 + 1.0 && y - c.tail < 147.0;
        assert!(
            !inside || st.speed > 0.3,
            "stands at {y:.1} m, in the junction"
        );
    }
    assert!(waited, "nothing to wait for");
    let y = |id| get(&t, id).map(|c| c.vehicle.position.y);
    assert!(
        y(south).is_none_or(|y| y > 190.0),
        "stuck at {:?}",
        y(south)
    );
    for &id in &others[1..] {
        assert!(y(id).is_none_or(|y| y < from - 6.0), "stuck at {:?}", y(id));
    }
}

/// A narrow place on each side of a junction, without room to wait in between: cars from both
/// sides and from the side road all get through.
#[test]
fn narrow_places_on_both_sides_of_a_junction_do_not_block_each_other() {
    let f = Fixture::new();
    let length = 320.0;
    let side = |back: bool| {
        let turn = |p: DVec3| match back {
            true => DVec3::new(-p.x, length - p.y, 0.0),
            false => p,
        };
        let narrow = [(0.6, 110.0), (0.6, 116.0), (0.6, 122.0), (1.6, 132.0)];
        let mirrored = narrow.iter().rev().map(|&(x, y)| (x, length - y));
        let mut points = vec![(1.6, 0.0), (1.6, 100.0)];
        points.extend(narrow);
        points.extend([(1.6, 152.0), (1.6, 168.0)]);
        points.extend(mirrored);
        points.extend([(1.6, 220.0), (1.6, length)]);
        let lane = |w: &[(f64, f64)]| {
            let (a, b) = (
                DVec3::new(w[0].0, w[0].1, 0.0),
                DVec3::new(w[1].0, w[1].1, 0.0),
            );
            let (a, d) = (turn(a), turn(b) - turn(a));
            let mut l = street(a, d.x.atan2(d.y).to_degrees(), d.length());
            if w[0].1 == 152.0 {
                l.source = 2;
                l.key = Some(LaneKey {
                    tile: (0, 0),
                    id: 1,
                    path: back as u16,
                });
            }
            l
        };
        points.windows(2).map(lane).collect::<Vec<_>>()
    };
    let mut lanes = side(false);
    let north = lanes.len();
    lanes.extend(side(true));
    let west = lanes.len();
    lanes.push(street(DVec3::new(-108.0, 160.0, 0.0), 90.0, 100.0));
    let mut path = street(DVec3::new(-8.0, 160.0, 0.0), 90.0, 16.0);
    (path.source, path.key) = (2, lanes[6].key.map(|k| LaneKey { path: 2, ..k }));
    lanes.extend([path, street(DVec3::new(8.0, 160.0, 0.0), 90.0, 100.0)]);
    for later in [0.0, 6.0, 15.0, 30.0] {
        let mut t = traffic(&f, lanes.clone());
        let mut cars = Vec::new();
        for k in 0..3 {
            let s = 90.0 - 15.0 * k as f32;
            cars.push((add_car(&mut t, &f, 0, s, 0x51 + k, Some(8.0)), false));
            let s = s - later;
            cars.push((add_car(&mut t, &f, north, s, 0x61 + k, Some(8.0)), false));
        }
        cars.push((add_car(&mut t, &f, west, 50.0, 0x71, Some(8.0)), false));
        for _ in 0..(90.0 / DT) as usize {
            t.tick(DT, None);
            for (k, (id, through)) in cars.iter_mut().enumerate() {
                *through |= get(&t, *id).is_none_or(|c| {
                    let p = c.vehicle.position;
                    match k {
                        6 => p.x > 12.0,
                        _ if k % 2 == 0 => p.y > 225.0,
                        _ => p.y < 95.0,
                    }
                });
            }
        }
        let stuck: Vec<_> = (cars.iter().filter(|c| !c.1))
            .filter_map(|c| get(&t, c.0).map(|c| (c.id, c.vehicle.position.truncate())))
            .collect();
        assert!(stuck.is_empty(), "{later} m later: {stuck:?}");
    }
}

/// Narrow places in a row, 8 m apart: taken as one up to 120 m, and never cut inside a place.
#[test]
fn a_long_row_of_narrow_places_is_not_taken_as_one() {
    let f = Fixture::new();
    let row = |places: usize| {
        let length = 200.0 + 40.0 * places as f64;
        let mut lanes = Vec::new();
        for back in [false, true] {
            let mut y = 0.0;
            let mut lane = |x: f64, long: f64| {
                let (a, h) = match back {
                    true => (DVec3::new(-x, length - 8.0 - y, 0.0), 180.0),
                    false => (DVec3::new(x, y, 0.0), 0.0),
                };
                lanes.push(street(a, h, long));
                y += long;
            };
            lane(1.5, 100.0);
            for k in 0..places {
                lane(0.6, 32.0);
                lane(1.5, if k + 1 == places { 100.0 } else { 8.0 });
            }
        }
        traffic(&f, lanes)
    };
    let first = |t: &TrafficSim| {
        let mut way = vec![(0, 0.0)];
        while let Some(&n) = t.net.lanes[way[way.len() - 1].0].next.first() {
            let (l, d) = way[way.len() - 1];
            way.push((n, d + t.net.lanes[l].length()));
        }
        let jn = t.junction_ahead(&way).expect("a narrow place");
        jn.exit.expect("a way out").1 - jn.lanes[0].1
    };
    assert_eq!(first(&row(1)), 32.0);
    assert_eq!(first(&row(3)), 112.0);
    assert_eq!(first(&row(4)), 112.0);
}

/// A road of one lane for 100 m is no place to wait before, and neither is an ordinary one.
#[test]
fn only_a_short_narrow_place_is_one() {
    let f = Fixture::new();
    let narrow = |lanes| {
        let t = traffic(&f, lanes);
        (0..t.net.lanes.len())
            .filter(|&l| t.net.is_narrow(l))
            .count()
    };
    assert_eq!(narrow(road(3)), 10);
    assert_eq!(narrow(road(25)), 0);
    // (two lanes of 200 m that come 1.2 m near only in their middle)
    let long = |x: f64, y: f64, h: f64| {
        let start = DVec3::new(x, y, 0.0);
        LaneBuilder::arc(start, h, 200.0, 2083.0, 0.0, LaneKind::Street, 3.0)
    };
    let bent = vec![long(3.0, 0.0, -2.75), long(-3.0, 200.0, 177.25)];
    let apart = |s| (bent[0].at(s).0 - bent[1].at(200.0 - s).0).length();
    assert!(apart(100.0) < 1.5 && apart(0.0) > 5.0);
    assert_eq!(narrow(bent), 0);
    let wide = vec![
        street(DVec3::new(1.5, 0.0, 0.0), 0.0, 100.0),
        street(DVec3::new(-1.5, 100.0, 0.0), 180.0, 100.0),
    ];
    assert_eq!(narrow(wide), 0);
}
