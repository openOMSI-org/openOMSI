//! #3463: somebody who ran for the player's bus and got in thanks the driver now and then.

use super::runners::{Late, LatePhase};
use super::ticket_hook_tests::{boarding, human_type, player_bus};
use super::*;
use crate::world_data::WorldData;

/// Person 0 aboard the player's bus, `phase` the state of their run for it (`None`: they
/// did not run), and the ticket pack's `chattiness`.
fn aboard(tag: &str, phase: Option<LatePhase>, chattiness: f32) -> PeopleSim {
    let ty = human_type(tag);
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.tickets = Some(Arc::new(omsi_content::tickets::TicketPack {
        chattiness,
        ..Default::default()
    }));
    let mut person = boarding(&ty, 1, Task::InBusToPlace);
    if let State::Pax(x) = &mut person.state {
        x.inside = Some(BusId::Player);
        x.late = phase.map(|phase| Late {
            phase,
            walk: 1.1,
            run: 3.3,
            hurried: 2.0,
            stood: true,
        });
    }
    h.people = vec![person];
    h
}

fn step(h: &mut PeopleSim, tag: &str) -> Option<String> {
    let buses = vec![player_bus(tag)];
    let bus_ix: HashMap<BusId, usize> = [(BusId::Player, 0)].into_iter().collect();
    h.dialog = None;
    h.runner_step(0, 1.0 / 60.0, &WorldData::default(), &buses, &bus_ix);
    h.dialog.clone()
}

#[test]
fn somebody_who_ran_for_the_bus_thanks_the_driver_on_getting_in() {
    let mut h = aboard("ran", Some(LatePhase::Hurry), 0.5);
    assert_eq!(step(&mut h, "ran").as_deref(), Some("Thanks_1"));
    assert!(
        h.pax(0).unwrap().late.is_none(),
        "an ordinary passenger from now on"
    );
    assert_eq!(step(&mut h, "ran"), None, "once, not on every frame after");
}

#[test]
fn a_quiet_pack_and_those_who_did_not_run_say_nothing() {
    let mut h = aboard("quiet", Some(LatePhase::Hurry), 0.0);
    assert_eq!(step(&mut h, "quiet"), None, "chattiness 0");
    let mut h = aboard("walked", Some(LatePhase::Approach), 1.0);
    assert_eq!(step(&mut h, "walked"), None, "never had to hurry");
    let mut h = aboard("none", None, 1.0);
    assert_eq!(step(&mut h, "none"), None, "not late at all");
}

#[test]
fn the_thanks_are_likelier_than_a_word_at_the_desk() {
    // with a pack at 0.2, a fifth would say something at the desk; about three in five
    // runners thank the driver
    let thanked = (0..400)
        .filter(|n| {
            let tag = format!("odds-{n}");
            let mut h = aboard(&tag, Some(LatePhase::Hurry), 0.2);
            for _ in 0..*n {
                h.rand_f();
            }
            step(&mut h, &tag).is_some()
        })
        .count();
    assert!((180..300).contains(&thanked), "{thanked} of 400");
}
