//! #4986: the passengers knock on the shut door of the player's bus.

use super::door_knock::{KNOCK_WAIT, KNOCKS_AT_A_DOOR};
use super::ticket_hook_tests::{boarding, human_type, player_bus};
use super::*;

/// The player's bus standing with its doors shut, and somebody who has just come to its door.
fn at_the_door(tag: &str, whinge: f32) -> (PeopleSim, Vec<BusNow>, HashMap<BusId, usize>) {
    let ty = human_type(tag);
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.tickets = Some(Arc::new(omsi_content::tickets::TicketPack {
        whinge_prop: whinge,
        ..Default::default()
    }));
    h.people = vec![boarding(&ty, 1, Task::WalkingToBus)];
    let mut bus = player_bus(tag);
    bus.entry_open = vec![false];
    bus.exit_open = vec![false];
    let door = bus.world(bus.cabin.entries[0].inside);
    let since = h.time;
    let p = h.pax_mut(0).unwrap();
    p.door = Some(0);
    p.door_since = Some(since);
    p.pos = door + DVec3::new(0.9, 0.0, 0.0);
    h.door_knocks.in_service = true;
    let bus_ix: HashMap<BusId, usize> = [(BusId::Player, 0)].into_iter().collect();
    (h, vec![bus], bus_ix)
}

/// `secs` of frames; the seconds somebody knocked at.
fn run(h: &mut PeopleSim, buses: &[BusNow], bus_ix: &HashMap<BusId, usize>, secs: f64) -> Vec<f64> {
    let dt = 0.1;
    let from = h.time;
    let mut at = Vec::new();
    for _ in 0..(secs / dt) as usize {
        h.time += dt;
        h.knock_on_doors(buses, bus_ix);
        at.extend(h.take_knocks().iter().map(|_| h.time - from));
    }
    at
}

#[test]
fn a_shut_door_is_knocked_on_after_a_few_seconds_and_three_times_at_most() {
    for whinge in [0.05, 0.2, 0.4, 1.0] {
        let (mut h, buses, bus_ix) = at_the_door(&format!("knock{whinge}"), whinge);
        let at = run(&mut h, &buses, &bus_ix, 60.0);
        assert_eq!(at.len(), KNOCKS_AT_A_DOOR as usize, "{whinge}: {at:?}");
        let (lo, hi) = (f64::from(KNOCK_WAIT.0), f64::from(KNOCK_WAIT.1));
        assert!((lo - 0.01..=hi + 0.2).contains(&at[0]), "{whinge}: {at:?}");
    }
}

#[test]
fn stepping_aside_does_not_start_the_knocks_anew_but_the_door_opening_does() {
    let (mut h, mut buses, bus_ix) = at_the_door("knockaside", 1.0);
    let all = KNOCKS_AT_A_DOOR as usize;
    assert_eq!(run(&mut h, &buses, &bus_ix, 30.0).len(), all);
    // pushed off the door for a second, then back at it
    h.pax_mut(0).unwrap().door_since = None;
    assert!(run(&mut h, &buses, &bus_ix, 1.0).is_empty());
    let back = h.time;
    h.pax_mut(0).unwrap().door_since = Some(back);
    let again = run(&mut h, &buses, &bus_ix, 30.0);
    assert!(again.is_empty(), "{again:?}");
    // the door opened and shut in their face
    buses[0].entry_open = vec![true];
    run(&mut h, &buses, &bus_ix, 1.0);
    buses[0].entry_open = vec![false];
    assert_eq!(run(&mut h, &buses, &bus_ix, 30.0).len(), all);
}

#[test]
fn nobody_knocks_on_an_open_door_or_with_a_quiet_pack_or_silenced() {
    let (mut h, mut buses, bus_ix) = at_the_door("knockopen", 1.0);
    buses[0].entry_open = vec![true];
    assert!(run(&mut h, &buses, &bus_ix, 20.0).is_empty());
    let (mut h, buses, bus_ix) = at_the_door("knockquiet", 0.0);
    assert!(run(&mut h, &buses, &bus_ix, 20.0).is_empty());
    let (mut h, buses, bus_ix) = at_the_door("knocksilent", 1.0);
    h.voices = 2;
    assert!(run(&mut h, &buses, &bus_ix, 20.0).is_empty());
}

#[test]
fn nobody_knocks_while_the_door_swings_open() {
    let (mut h, buses, bus_ix) = at_the_door("knockajar", 1.0);
    h.door_knocks.ajar = true;
    assert!(run(&mut h, &buses, &bus_ix, 20.0).is_empty());
    h.door_knocks.ajar = false;
    assert!(!run(&mut h, &buses, &bus_ix, 20.0).is_empty());
}

#[test]
fn nobody_knocks_before_the_bus_is_ready() {
    let (mut h, mut buses, bus_ix) = at_the_door("knockready", 1.0);
    h.door_knocks.in_service = false;
    assert!(run(&mut h, &buses, &bus_ix, 60.0).is_empty(), "just taken");
    buses[0].entry_open = vec![true];
    run(&mut h, &buses, &bus_ix, 1.0);
    buses[0].entry_open = vec![false];
    h.door_knocks.no_sign = true;
    assert!(run(&mut h, &buses, &bus_ix, 60.0).is_empty(), "no sign");
    buses[0].speed = 0.8;
    assert!(run(&mut h, &buses, &bus_ix, 3.0).is_empty(), "pulling away");
    buses[0].speed = 0.0;
    h.door_knocks.no_sign = false;
    assert!(!run(&mut h, &buses, &bus_ix, 20.0).is_empty());
}

#[test]
fn a_bus_pulling_away_is_knocked_on_at_once_and_once() {
    let (mut h, mut buses, bus_ix) = at_the_door("knockaway", 0.1);
    // they have only just come up: too early for the first knock
    assert!(run(&mut h, &buses, &bus_ix, 1.0).is_empty());
    buses[0].speed = 0.8;
    let at = run(&mut h, &buses, &bus_ix, 3.0);
    assert_eq!(at.len(), 1, "{at:?}");
    assert!(at[0] < 0.2, "at once: {at:?}");
}

#[test]
fn a_bus_pulling_away_from_somebody_far_off_is_left_alone() {
    let (mut h, mut buses, bus_ix) = at_the_door("knockfar", 1.0);
    let p = h.pax_mut(0).unwrap();
    p.pos += DVec3::new(8.0, 0.0, 0.0);
    p.door_since = None;
    run(&mut h, &buses, &bus_ix, 1.0);
    buses[0].speed = 0.8;
    assert!(run(&mut h, &buses, &bus_ix, 3.0).is_empty());
}

#[test]
fn a_bus_only_rolling_in_is_not_knocked_on() {
    let (mut h, mut buses, bus_ix) = at_the_door("knockroll", 1.0);
    buses[0].speed = 1.0;
    assert!(run(&mut h, &buses, &bus_ix, 5.0).is_empty());
}
