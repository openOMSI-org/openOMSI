//! The people in a bus the player gives to the AI.

use super::*;

/// The player's bus given to the AI keeps its riders - and nobody is seated in it as in a
/// bus that comes into sight -, and the stop they asked for is asked of the AI.
#[test]
fn a_bus_given_to_the_ai_keeps_its_riders() {
    use super::ticket_hook_tests::{boarding, human_type, player_bus};
    let ty = human_type("given");
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.people = vec![boarding(&ty, 1, Task::SittingInBus)];
    let p = h.pax_mut(0).unwrap();
    p.bus = Some(BusId::Player);
    p.inside = Some(BusId::Player);
    h.last_buses = Arc::new(vec![player_bus("given")]);
    h.stop_request = true;
    h.give_to_ai(5);
    let p = h.pax_mut(0).unwrap();
    assert_eq!((p.bus, p.inside), (Some(BusId::Ai(5)), Some(BusId::Ai(5))));
    assert!(h.bus_here(BusId::Ai(5)) && !h.bus_here(BusId::Player));
    assert_eq!(h.ai_riders_due.get(&5), Some(&0));
    assert!(!h.stop_request);
    assert_eq!(h.take_ai_stop_requests(), vec![5]);
}

/// The kilometres of a bus go with it: whoever boarded on the way still gets off, given to
/// the AI and taken back.
#[test]
fn a_bus_given_and_taken_back_keeps_its_kilometres() {
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.odometer.insert(BusId::Player, 5.0);
    h.give_to_ai(5);
    assert_eq!(h.odometer.get(&BusId::Ai(5)), Some(&5.0));
    assert_eq!(h.odometer.get(&BusId::Player), None);
    h.remap_bus(BusId::Ai(5), BusId::Player);
    assert_eq!(h.odometer.get(&BusId::Player), Some(&5.0));
}
