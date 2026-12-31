//! The player's bus close behind an AI car (#4973): it is followed, not in the way.

use super::body_tests::{Fixture, add_car, traffic, turn};
use super::*;
use crate::traffic::LaneBuilder;

const DT: f32 = super::fixed_step::SIM_DT;

/// The point and heading `d` m along `lanes`.
fn along(t: &TrafficSim, lanes: &[usize], mut d: f32) -> (DVec3, f32) {
    for &l in lanes {
        let len = t.net.lanes[l].length();
        if d <= len || Some(&l) == lanes.last() {
            return t.net.lanes[l].at(d);
        }
        d -= len;
    }
    unreachable!()
}

/// How long car `id` takes to `goal` m along `lanes`, a 12 m bus `gap` m behind it all the way
/// (None: alone).
fn time_to_goal(t: &mut TrafficSim, id: u64, lanes: &[usize], goal: f32, gap: Option<f32>) -> f32 {
    let mut last = None;
    for k in 0..(60.0 / DT) as usize {
        let c = t
            .cars
            .iter()
            .find(|c| c.id == id)
            .expect("the car is there");
        let before: f32 = lanes
            .iter()
            .take_while(|&&l| l != c.state.lane)
            .map(|&l| t.net.lanes[l].length())
            .sum();
        let at = before + c.state.s;
        if at > goal {
            return k as f32 * DT;
        }
        let bus = gap.map(|g| {
            let d = (at - c.state.rear - g - 6.0).max(0.0);
            let v = last.map_or(c.state.speed, |b: f32| (d - b) / DT);
            last = Some(d);
            let (p, h) = along(t, lanes, d);
            (p, h as f64, 6.0, 1.25, v)
        });
        t.tick(DT, bus);
    }
    f32::MAX
}

#[test]
fn a_bus_close_behind_does_not_slow_a_car_in_a_turn() {
    let f = Fixture::new();
    for r in [8.0, 10.0, 12.0, 15.0, 20.0] {
        let run = |gap| {
            let mut t = traffic(&f, turn(r));
            let id = add_car(&mut t, &f, 0, 60.0, 0x42, Some(10.0));
            time_to_goal(&mut t, id, &[0, 1, 2], 220.0, gap)
        };
        let alone = run(None);
        for gap in [1.5, 3.0, 6.0] {
            let followed = run(Some(gap));
            assert!(
                followed < alone + 0.1,
                "radius {r}, {gap} m behind: {followed:.1} s, alone {alone:.1} s"
            );
        }
    }
}

/// A road that splits in two lanes side by side which join again.
#[test]
fn a_bus_close_behind_is_not_let_in_where_two_ways_join_again() {
    let f = Fixture::new();
    let way = |points: &[(f64, f64)]| {
        let points = points.iter().map(|&(x, y)| DVec3::new(x, y, 0.0));
        let mut lane = LaneBuilder::polyline(points.collect(), LaneKind::Street, 3.0);
        lane.speed_limit_kmh = Some(100.0);
        lane
    };
    let run = |gap| {
        let lanes = vec![
            way(&[(0.0, 0.0), (0.0, 120.0)]),
            way(&[(0.0, 120.0), (0.0, 180.0)]),
            way(&[(0.0, 180.0), (0.0, 400.0)]),
            way(&[(0.0, 120.0), (-3.5, 135.0), (-3.5, 165.0), (0.0, 180.0)]),
        ];
        let mut t = traffic(
            &f,
            Network {
                lanes,
                ..Default::default()
            },
        );
        let id = add_car(&mut t, &f, 0, 40.0, 0x42, Some(27.0));
        t.cars[0].state.planned_next = Some(1);
        time_to_goal(&mut t, id, &[0, 1, 2], 320.0, gap)
    };
    let alone = run(None);
    for gap in [1.5, 3.0, 6.0] {
        let followed = run(Some(gap));
        assert!(
            followed < alone + 0.1,
            "{gap} m behind: {followed:.1} s, alone {alone:.1} s"
        );
    }
}
