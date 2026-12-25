//! Two sessions put different people at the same stops; one seed always the same.

use super::stuck_tests::Bare;
use super::*;
use crate::day_mood::DayMood;

const STOPS: i64 = 20;

/// How many people each stop asks for, and who waits there, in a session with `seed`.
fn waiting(seed: Option<u64>, varied_days: bool, wet: bool) -> (Vec<usize>, Vec<(i64, u32, i64)>) {
    let (mut h, _) =
        pax_stops::brt_tests::setup(&format!("mood-{seed:?}-{varied_days}-{wet}"), None);
    h.rng = spawn::session_rng(seed);
    h.mood = seed.map(DayMood::from_seed).unwrap_or_default();
    h.varied_days = varied_days;
    h.wet = wet;
    h.types = vec![h.people[0].ty.clone()];
    h.pool_types = 1;
    h.people.clear();
    h.map_humans_done = true;
    let first = h.stops.remove(&42).unwrap();
    h.center = first.pos;
    for id in 0..STOPS {
        let pos = first.pos + DVec3::Y * 10.0 * id as f64;
        h.stops.insert(
            id,
            PaxStop {
                pos,
                spots: (0..30)
                    .map(|k| WaitSpot {
                        pos: pos + DVec3::X * k as f64,
                        face: 0.0,
                        height: 0.0,
                    })
                    .collect(),
                taken: vec![false; 30],
                enter_min: 2.0,
                enter_max: 14.0,
                name: first.name.clone(),
                alias: String::new(),
                buses: Vec::new(),
                dests: Vec::new(),
                lines: Vec::new(),
                ..first
            },
        );
    }
    h.stops_tick(0.1, &Bare::default());
    let wants = (0..STOPS).map(|id| h.stops[&id].want).collect();
    let people = h
        .people
        .iter()
        .filter_map(|p| match &p.state {
            State::Pax(x) => Some((x.stop?, p.age.to_bits(), (p.position.x * 1000.0) as i64)),
            _ => None,
        })
        .collect();
    (wants, people)
}

#[test]
fn a_seed_repeats_its_passengers_and_two_seeds_differ() {
    println!("seed  off  dry  rain   (people wanted at {STOPS} stops)");
    let sum = |w: &[usize]| w.iter().sum::<usize>();
    for seed in 1..=8 {
        let off = waiting(Some(seed), false, false);
        let dry = waiting(Some(seed), true, false);
        let rain = waiting(Some(seed), true, true);
        println!(
            "{seed:>4}  {:>3}  {:>3}  {:>4}",
            sum(&off.0),
            sum(&dry.0),
            sum(&rain.0)
        );
        assert!(!off.1.is_empty());
        assert_eq!(off, waiting(Some(seed), false, true), "rain with it off");
        assert_eq!(dry, waiting(Some(seed), true, false));
        assert_ne!(off, waiting(Some(seed + 1), false, false));
        assert!(sum(&rain.0) > sum(&dry.0));
    }
    assert_eq!(spawn::session_rng(None), 0x1234_5678_9ABC_DEF1);
}
