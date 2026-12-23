//! The player's bus close behind a car (#4973): nothing for the car to brake for, in a tight
//! bend or on a small roundabout as little as on a straight road.

use super::manners_tests::{get, traffic};
use super::obstacles::drives_away_ahead;
use super::scenario_tests::{Fixture, add_car};
use super::*;
use crate::traffic::LaneBuilder;

const DT: f32 = super::fixed_step::SIM_DT;
/// The straight road before the bend (m).
const ROAD: f64 = 100.0;

/// The slowest a car gets round a left bend of `radius` m after a straight road; `follow`:
/// the player's bus of 12 m keeps that far behind it (centre to centre, m), 2 m/s faster.
fn slowest_round_the_bend(f: &Fixture, radius: f64, follow: Option<f64>) -> f32 {
    let bend = radius * 4.5;
    let a = LaneBuilder::arc(DVec3::ZERO, 0.0, ROAD, 0.0, 0.0, LaneKind::Street, 3.0);
    let b = LaneBuilder::arc(a.end(), 0.0, bend, -radius, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(f, vec![a, b]);
    let me = add_car(&mut t, f, 0, 20.0, 0x5a1, Some(6.0));
    let mut least = f32::MAX;
    for _ in 0..(40.0 / DT) as usize {
        let (lane, s, v) = get(&t, me)
            .map(|c| (c.state.lane, c.state.s as f64, c.state.speed))
            .expect("the car is on the road");
        let s = s + if lane == 1 { ROAD } else { 0.0 };
        if s > ROAD + bend - 8.0 {
            return least;
        }
        if s > 60.0 {
            least = least.min(v);
        }
        let bus = follow.map(|d| {
            let u = s - d;
            let k = (u - ROAD).max(0.0) / radius;
            let at = DVec3::new(
                radius * (k.cos() - 1.0),
                u.min(ROAD) + radius * k.sin(),
                0.0,
            );
            (at, -k.to_degrees(), 6.0, 1.25, v + 2.0)
        });
        t.tick(DT, bus);
    }
    panic!("the car never got round");
}

#[test]
fn a_car_in_a_tight_bend_does_not_brake_for_the_bus_behind_it() {
    let f = Fixture::new();
    for radius in [8.0, 10.0, 14.0, 30.0] {
        let free = slowest_round_the_bend(&f, radius, None);
        for behind in [9.0, 10.0, 11.0, 12.0, 14.0] {
            let v = slowest_round_the_bend(&f, radius, Some(behind));
            assert!(
                v > free - 0.3,
                "radius {radius}, bus {behind} m behind: {v:.1} m/s ({free:.1} without it)"
            );
        }
    }
}

/// Only a car ahead that drives away from the bus is left out: not one that crosses its way,
/// comes towards it, or is behind it.
#[test]
fn only_a_car_driving_away_ahead_is_no_car_in_the_way() {
    let north = DVec2::Y;
    let away = |rel: (f64, f64), way: (f64, f64)| {
        drives_away_ahead(DVec2::from(rel), north, DVec2::from(way))
    };
    assert!(away((0.0, 10.0), (0.0, 3.0)));
    // (round a left bend of 8 m, 10 m on)
    assert!(away((-5.5, 7.6), (-2.85, 0.95)));
    // from the right across the bus's way, before it and in the middle of it
    assert!(!away((8.0, 12.0), (-3.0, 0.0)));
    assert!(!away((0.0, 12.0), (-3.0, 0.0)));
    // oncoming, turning across, behind
    assert!(!away((-3.0, 20.0), (0.0, -3.0)));
    assert!(!away((-3.0, 20.0), (3.0, 0.0)));
    assert!(!away((0.0, -10.0), (0.0, -3.0)));
}
