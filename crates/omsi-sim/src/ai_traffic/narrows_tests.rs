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
