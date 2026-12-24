//! #3462: the passengers complain when the doors of the player's bus stay shut at a stop, or
//! shut on somebody getting off.

use super::door_complaints::{SHUT_COMPLAIN_FOR, SHUT_FIRST};
use super::ticket_hook_tests::{boarding, human_type, player_bus};
use super::*;

/// The player's bus standing at stop 77 with its doors shut, somebody waiting for it there,
/// and a pack with `whinge`.
fn standing_shut(tag: &str, whinge: f32) -> (PeopleSim, Vec<BusNow>, HashMap<BusId, usize>) {
    let ty = human_type(tag);
    let world = crate::world_data::WorldData::default();
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.tickets = Some(Arc::new(omsi_content::tickets::TicketPack {
        whinge_prop: whinge,
        ..Default::default()
    }));
    let mut stop = h.build_pax_stop(&world, None, 77, DVec3::ZERO, 0.0, "Kotlářka");
    stop.buses.push((BusId::Player, true));
    h.stops.insert(77, stop);
    h.people = vec![boarding(&ty, 1, Task::WaitingForBus)];
    let mut bus = player_bus(tag);
    bus.speed = 0.0;
    bus.entry_open = vec![false];
    bus.exit_open = vec![false];
    let bus_ix: HashMap<BusId, usize> = [(BusId::Player, 0)].into_iter().collect();
    (h, vec![bus], bus_ix)
}

/// `secs` of frames; the lines said, with the second they were said at.
fn run(
    h: &mut PeopleSim,
    buses: &[BusNow],
    bus_ix: &HashMap<BusId, usize>,
    secs: f32,
) -> Vec<(f32, String)> {
    let dt = 0.1;
    let mut said = Vec::new();
    for k in 0..(secs / dt) as usize {
        h.time += dt as f64;
        h.dialog = None;
        h.door_complaints(dt, buses, bus_ix);
        if let Some(line) = h.dialog.take() {
            said.push((k as f32 * dt, line));
        }
    }
    said
}

#[test]
fn shut_doors_at_the_stop_bring_complaints_that_grow_louder() {
    let (mut h, buses, bus_ix) = standing_shut("shut", 0.5);
    let said = run(&mut h, &buses, &bus_ix, 60.0);
    let lines: Vec<&str> = said.iter().map(|(_, l)| l.as_str()).collect();
    assert!(lines.len() >= 3, "{said:?}");
    assert_eq!(
        &lines[..3],
        ["Pardon_1", "Pardon_2", "Pardon_3"],
        "{said:?}"
    );
    let first = said[0].0;
    assert!((SHUT_FIRST.0..=SHUT_FIRST.1).contains(&first), "{first}");
    let last = said.last().unwrap().0;
    assert!(
        last - first <= SHUT_COMPLAIN_FOR + 0.2,
        "half a minute at most: {said:?}"
    );
}

#[test]
fn the_grumpier_the_pack_the_sooner_and_a_quiet_one_never() {
    let first = |w: f32| {
        let (mut h, buses, bus_ix) = standing_shut(&format!("w{w}"), w);
        run(&mut h, &buses, &bus_ix, 20.0).first().map(|(t, _)| *t)
    };
    let grumpy = first(1.0).expect("a grumpy pack complains");
    let patient = first(0.1).expect("a patient one too, later");
    assert!(grumpy <= SHUT_FIRST.0 + 0.2, "{grumpy}");
    assert!(patient > grumpy, "{patient} vs {grumpy}");
    assert_eq!(first(0.0), None, "a pack that never whinges keeps quiet");
}

#[test]
fn nobody_complains_with_a_door_open_or_the_bus_rolling() {
    let (mut h, mut buses, bus_ix) = standing_shut("open", 1.0);
    buses[0].entry_open = vec![true];
    assert!(run(&mut h, &buses, &bus_ix, 20.0).is_empty());
    let (mut h, mut buses, bus_ix) = standing_shut("rolling", 1.0);
    buses[0].speed = 4.0;
    assert!(run(&mut h, &buses, &bus_ix, 20.0).is_empty());
    // and nobody waiting: nothing to say
    let (mut h, buses, bus_ix) = standing_shut("empty", 1.0);
    h.people.clear();
    assert!(run(&mut h, &buses, &bus_ix, 20.0).is_empty());
}

#[test]
fn a_door_shut_on_somebody_getting_off_gets_an_angry_word_at_once() {
    let (mut h, mut buses, bus_ix) = standing_shut("cut", 0.3);
    if let State::Pax(x) = &mut h.people[0].state {
        x.inside = Some(BusId::Player);
        x.task = Task::InBusToExit;
        x.st = 7;
        x.door = Some(0);
    }
    buses[0].exit_open = vec![true];
    assert!(
        run(&mut h, &buses, &bus_ix, 1.0).is_empty(),
        "the door open: out they go"
    );
    buses[0].exit_open = vec![false];
    let said = run(&mut h, &buses, &bus_ix, 0.2);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        matches!(said[0].1.as_str(), "Pardon_2" | "Pardon_3"),
        "{said:?}"
    );
}

#[test]
fn each_line_once_a_stop() {
    let (mut h, buses, bus_ix) = standing_shut("once", 1.0);
    let said = run(&mut h, &buses, &bus_ix, 60.0);
    let lines: Vec<&str> = said.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(lines, ["Pardon_1", "Pardon_2", "Pardon_3"], "{said:?}");
}

#[test]
fn somebody_waiting_for_another_line_keeps_quiet() {
    let (mut h, buses, bus_ix) = standing_shut("other", 1.0);
    h.stops.get_mut(&77).unwrap().lines =
        vec![("2".into(), ["Elsewhere".to_string()].into_iter().collect())];
    if let State::Pax(x) = &mut h.people[0].state {
        x.bus = None;
        x.line = Some(0);
    }
    // (only a rider of the player's bus has a dialog line: count what was said)
    run(&mut h, &buses, &bus_ix, 60.0);
    assert_eq!(h.shut_doors.said, 0);
}

#[test]
fn a_rider_ready_to_get_off_keeps_quiet_at_a_red_light() {
    let (mut h, buses, bus_ix) = standing_shut("light", 1.0);
    if let State::Pax(x) = &mut h.people[0].state {
        x.inside = Some(BusId::Player);
        x.task = Task::InBusToExit;
        x.st = 7;
        x.door = Some(0);
    }
    h.stops.get_mut(&77).unwrap().buses[0].1 = false;
    assert!(run(&mut h, &buses, &bus_ix, 60.0).is_empty());
    h.stops.get_mut(&77).unwrap().buses[0].1 = true;
    assert!(!run(&mut h, &buses, &bus_ix, 60.0).is_empty());
}
