//! Two sessions put different people at the same stops; one seed always the same.

use super::stuck_tests::Bare;
use super::*;
use crate::day_mood::DayMood;

const STOPS: i64 = 20;

/// How many people the stops ask for with the setting off, on, and on in the rain, and who
/// waits there with it off, in a session with `seed`.
fn waiting(seed: u64) -> ([usize; 3], Vec<(i64, u32, i64)>) {
    let (mut h, _) = pax_stops::brt_tests::setup(&format!("mood-{seed}"), None);
    h.rng = spawn::session_rng(Some(seed));
    h.mood = DayMood::from_seed(seed);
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
    let world = Bare::default();
    h.stops_tick(0.1, &world);
    let people = h
        .people
        .iter()
        .filter_map(|p| match &p.state {
            State::Pax(x) => Some((x.stop?, p.age.to_bits(), (p.position.x * 1000.0) as i64)),
            _ => None,
        })
        .collect();
    // (the stops keep the share they drew on the first look)
    let wants = [(false, true), (true, false), (true, true)].map(|(varied_days, wet)| {
        (h.varied_days, h.wet) = (varied_days, wet);
        h.stops_tick(0.1, &world);
        h.stops.values().map(|s| s.want).sum()
    });
    (wants, people)
}

#[test]
fn a_seed_repeats_its_passengers_and_two_seeds_differ() {
    println!("seed  off  dry  rain   (people wanted at {STOPS} stops)");
    for seed in 1..=8 {
        let (wants, people) = waiting(seed);
        let [off, dry, rain] = wants;
        println!("{seed:>4}  {off:>3}  {dry:>3}  {rain:>4}");
        assert!(!people.is_empty() && rain > dry);
        assert_eq!((wants, people.clone()), waiting(seed));
        assert_ne!(people, waiting(seed + 1).1);
    }
    assert_eq!(spawn::session_rng(None), 0x1234_5678_9ABC_DEF1);
}
