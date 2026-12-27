//! Who waits at a stop does not walk away from the bus that rolls in, only to come back.
use super::pax_stops::brt_tests::setup;
use super::*;
use crate::world_data::WorldData;

const DT: f64 = 1.0 / 30.0;
/// Below which speed (m/s) the bus as good as stands.
const STANDS_YET: f64 = 0.5;

/// Somebody waiting `ahead` m along the stop from its pole while the bus brakes at 1 m/s²
/// from 10 m/s and stands with its middle `stands` m ahead of the pole: how far they walked
/// (m), how far it was from where they waited to where they got in, whether they did, and how
/// fast the bus still was when they had gone half a metre.
fn rolls_in(tag: &str, ahead: f64, stands: f64, seat: bool, full: bool) -> (f64, f64, bool, f64) {
    let (mut h, mut bus) = setup(tag, None);
    bus.entry_open = vec![true; bus.cabin.entries.len()];
    let stop = h.stops.get_mut(&42).unwrap();
    stop.spots = vec![WaitSpot {
        pos: DVec3::new(-6.0, ahead, if seat { 0.45 } else { 0.0 }),
        face: 90.0,
        height: if seat { 0.45 } else { 0.0 },
    }];
    stop.taken = vec![true];
    let world = WorldData::default();
    let ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
    let p = h.pax_mut(0).unwrap();
    (p.spot, p.bus, p.task) = (Some(0), None, Task::Nothing);
    h.set_task(0, Task::WaitingForBus, &[], &HashMap::new(), &world);
    if full {
        h.pax_mut(0).unwrap().ride_km = 5.0;
        bus.places_off = vec![true; bus.cabin.seats.len()];
    }
    let from = h.pax(0).unwrap().pos;
    let (mut y, mut v) = (stands - 50.0, 10.0);
    let (mut walked, mut last, mut set_off) = (0.0, from, None);
    for _ in 0..(90.0 / DT) as usize {
        v = (v - DT).max(0.0);
        y += v * DT;
        bus.pos = DVec3::new(0.0, y, 0.0);
        bus.speed = v;
        // (in the stop's box while it still rolls, as the player's bus is)
        bus.served = (v < 3.0).then_some(42);
        let buses = std::slice::from_ref(&bus);
        let at = h.register_buses(buses, DT as f32);
        h.pax_frame(
            DT as f32,
            &world,
            buses,
            &ix,
            &at,
            None,
            &mut false,
            &mut Vec::new(),
        );
        h.time += DT;
        let p = h.pax(0).unwrap();
        if p.inside.is_some() {
            let straight = (last - from).truncate().length();
            return (walked, straight, true, set_off.unwrap_or(0.0));
        }
        walked += (p.pos - last).truncate().length();
        last = p.pos;
        if walked > 0.5 {
            set_off.get_or_insert(v);
        }
    }
    let straight = (last - from).truncate().length();
    (walked, straight, false, set_off.unwrap_or(0.0))
}

#[test]
fn nobody_walks_away_from_the_bus_to_come_back() {
    for (k, (ahead, stands)) in [
        (0.0, 0.0),
        (14.0, 12.0),
        (14.0, 0.0),
        (-8.0, -10.0),
        (22.0, 18.0),
        (4.0, 15.0),
    ]
    .into_iter()
    .enumerate()
    {
        for seat in [false, true] {
            let tag = format!("roll-in-{k}-{seat}");
            let (walked, straight, aboard, _) = rolls_in(&tag, ahead, stands, seat, false);
            assert!(aboard, "{tag}: got in");
            assert!(
                walked < straight + 0.8,
                "{tag}: walked {walked:.1} m to a door {straight:.1} m away"
            );
        }
    }
    // no room: they wait on where they are
    let (walked, _, aboard, _) = rolls_in("roll-in-full", 14.0, 12.0, false, true);
    assert!(!aboard && walked < 0.1, "{walked:.1}");
}

/// Who will have to walk to the doors in any case sets off while the bus still rolls (#5418).
#[test]
fn who_waits_behind_the_doors_sets_off_before_the_bus_stands() {
    let (walked, straight, aboard, speed) = rolls_in("roll-in-early", -8.0, 12.0, false, false);
    assert!(aboard && speed > STANDS_YET, "set off at {speed:.2} m/s");
    assert!(
        walked < straight + 0.8,
        "walked {walked:.1} m to a door {straight:.1} m away"
    );
}

/// Somebody running for the bus still goes for the stop while it rolls in.
#[test]
fn who_runs_for_the_bus_does_not_wait_for_it_to_stand() {
    let (mut h, _) = setup("roll-in-late", None);
    let p = h.pax_mut(0).unwrap();
    p.task = Task::Nothing;
    p.late = Some(super::runners::Late {
        phase: super::runners::LatePhase::Hurry,
        walk: 1.1,
        run: 3.3,
        hurried: 0.0,
        stood: false,
    });
    h.set_task(0, Task::ToBus, &[], &HashMap::new(), &WorldData::default());
    let gather = h.stops[&42].gather;
    let p = h.pax(0).unwrap();
    assert!(p.target == gather && p.st == 1);
}
