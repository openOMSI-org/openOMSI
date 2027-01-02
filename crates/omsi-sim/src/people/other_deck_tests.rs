//! Who is in a walker's way aboard a double-decker, where one aisle lies over the other.
use super::ticket_hook_tests::{boarding, human_type, player_bus};
use super::*;

/// What is in the way of a rider walking forward upstairs, and of one 0.3 m further forward
/// and `lower` metres down, walking the same way.
fn blocks(tag: &str, lower: f64) -> (u8, u8) {
    let bus = player_bus(tag);
    let ty = human_type(tag);
    let mut people = PeopleSim::new(Path::new("/nonexistent"), 200);
    for (id, y, z) in [(1, 0.0, 2.7), (2, 0.3, 2.7 - lower)] {
        let mut p = boarding(&ty, id, Task::InBusToPlace);
        let at = DVec3::new(0.0, y, z);
        (p.position, p.place) = (at, Place::Bus(bus.id, at.as_vec3()));
        if let State::Pax(x) = &mut p.state {
            (x.pos, x.yaw, x.st) = (at, 0.0, 5);
            x.inside = Some(bus.id);
        }
        people.people.push(p);
    }
    let ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
    let buses = [bus];
    let block = |i| people.pax_blockers(i, &buses, &ix).0;
    (block(0), block(1))
}

#[test]
fn somebody_on_the_lower_deck_is_not_in_the_way_upstairs() {
    assert_eq!(blocks("deck-below", 2.3), (0, 0));
}

#[test]
fn somebody_a_few_steps_down_the_stairs_still_is() {
    assert_eq!(blocks("deck-stairs", 0.8), (3, 1));
}
