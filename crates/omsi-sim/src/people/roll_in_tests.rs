//! People at a stop go to meet the bus that rolls in, or wait until it stands (the option).
use super::pax_stops::brt_tests::setup;
use super::*;
use crate::world_data::WorldData;

const DT: f64 = 1.0 / 30.0;

/// Somebody waiting `ahead` m along the stop from its pole while the bus brakes at 1 m/s²
/// from 10 m/s and stands with its middle `stands` m ahead of the pole: how far they walked
/// (m), how far it was from where they waited to where they got in, and whether they did.
/// `waits`: with the option to wait until the bus stands.
fn rolls_in(
    tag: &str,
    ahead: f64,
    stands: f64,
    seat: bool,
    full: bool,
    waits: bool,
) -> (f64, f64, bool) {
    let (mut h, mut bus) = setup(tag, None);
    h.board_when_stopped = waits;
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
    let (mut walked, mut last) = (0.0, from);
    for _ in 0..(90.0 / DT) as usize {
        v = (v - DT).max(0.0);
        y += v * DT;
        bus.pos = DVec3::new(0.0, y, 0.0);
        bus.speed = v;
        // (the timetable's bus is at its stop once it stands)
        bus.served = (v == 0.0).then_some(42);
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
            return (walked, (last - from).truncate().length(), true);
        }
        walked += (p.pos - last).truncate().length();
        last = p.pos;
    }
    (walked, (last - from).truncate().length(), false)
}

#[test]
fn with_the_option_nobody_walks_away_from_the_bus_to_come_back() {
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
            let (walked, straight, aboard) = rolls_in(&tag, ahead, stands, seat, false, true);
            assert!(aboard, "{tag}: got in");
            assert!(
                walked < straight + 0.8,
                "{tag}: walked {walked:.1} m to a door {straight:.1} m away"
            );
            let tag = format!("roll-in-met-{k}-{seat}");
            let (_, _, aboard) = rolls_in(&tag, ahead, stands, seat, false, false);
            assert!(aboard, "{tag}: got in");
        }
    }
    // no room: they wait on where they are
    let (walked, _, aboard) = rolls_in("roll-in-full", 14.0, 12.0, false, true, true);
    assert!(!aboard && walked < 0.1, "{walked:.1}");
}

#[test]
fn people_go_to_meet_the_bus_unless_they_wait_for_it_to_stand() {
    for (waits, tag) in [(false, "roll-in-meets"), (true, "roll-in-waits")] {
        let (mut h, _) = setup(tag, None);
        h.board_when_stopped = waits;
        let gather = h.stops[&42].gather;
        let p = h.pax_mut(0).unwrap();
        p.task = Task::Nothing;
        h.set_task(0, Task::ToBus, &[], &HashMap::new(), &WorldData::default());
        let p = h.pax(0).unwrap();
        assert_eq!(p.target == gather, !waits, "{tag}");
        assert_eq!(p.st == 1, !waits, "{tag}");
    }
}

/// Somebody running for the bus still goes for the stop while it rolls in.
#[test]
fn who_runs_for_the_bus_does_not_wait_for_it_to_stand() {
    let (mut h, _) = setup("roll-in-late", None);
    h.board_when_stopped = true;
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

#[test]
fn nobody_gets_in_through_the_front_or_the_back() {
    for (k, from) in [(-0.8, 10.0), (0.9, 9.0), (-1.4, 7.0), (0.5, -9.0)]
        .into_iter()
        .enumerate()
    {
        let (mut h, mut bus) = setup(&format!("round-the-corner-{k}"), None);
        bus.entry_open = vec![true; bus.cabin.entries.len()];
        let (world, buses) = (WorldData::default(), [bus]);
        let ix: HashMap<BusId, usize> = [(buses[0].id, 0)].into_iter().collect();
        let p = h.pax_mut(0).unwrap();
        (p.pos, p.task) = (DVec3::new(from.0, from.1, 0.0), Task::Nothing);
        h.set_task(0, Task::ToBus, &buses, &ix, &world);
        let mut aboard = false;
        for _ in 0..(60.0 / DT) as usize {
            let at = h.register_buses(&buses, DT as f32);
            h.pax_frame(
                DT as f32,
                &world,
                &buses,
                &ix,
                &at,
                None,
                &mut false,
                &mut Vec::new(),
            );
            h.time += DT;
            let p = h.pax(0).unwrap();
            if p.inside.is_some() {
                aboard = true;
                break;
            }
            let doorway = (p.pos.y.abs() - 4.0).abs() <= 1.0;
            assert!(
                doorway || p.pos.x.abs() > 1.25 || p.pos.y.abs() > 6.0,
                "from {from:?}: through the body at {:?}",
                p.pos
            );
        }
        assert!(aboard, "from {from:?}: got in");
    }
}
