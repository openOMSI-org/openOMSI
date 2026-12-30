//! Preferential seats (`{preferential}`): who takes them first and who leaves them.
use super::brt_tests::setup;
use super::*;

/// The test bus's places: 0 an ordinary seat, 1 a standing place, 2 a preferential seat.
fn places(name: &str) -> (PeopleSim, Vec<Seat>, BusId) {
    let (h, bus) = setup(name, None);
    let seat = bus.cabin.seats[0].clone();
    assert!(seat.seated);
    let mut standing = seat.clone();
    (standing.seated, standing.height) = (false, 0.0);
    let mut pref = seat.clone();
    pref.preferential = true;
    (h, vec![seat, standing, pref], bus.id)
}

#[test]
fn a_preferential_seat_goes_to_who_needs_it_first() {
    let (mut h, places, bus) = places("pref-priority");
    // somebody who needs it takes the preferential seat over the ordinary one,
    // and sits rather than stands whatever the stand chance
    h.stand_chance = 1.0;
    h.seats.insert(bus, vec![false; 3]);
    assert_eq!(h.reserve_place_as(bus, &places, &[], true), Some(2));
    // taken: the ordinary seat, still before standing
    assert_eq!(h.reserve_place_as(bus, &places, &[], true), Some(0));
    // a rollator user the same: the preferential seat first
    h.seats.insert(bus, vec![false; 3]);
    assert_eq!(h.reserve_sitting(bus, &places, &[]), Some(2));
}

#[test]
fn others_leave_the_preferential_seat_while_an_ordinary_one_is_free() {
    let (mut h, places, bus) = places("pref-others");
    h.stand_chance = 0.0;
    h.seats.insert(bus, vec![false; 3]);
    assert_eq!(h.reserve_place(bus, &places, &[]), Some(0));
    // no ordinary seat free: the preferential one is still a seat to take
    assert_eq!(h.reserve_place(bus, &places, &[]), Some(2));
    // and one switched off (#721) is taken by nobody
    h.seats.insert(bus, vec![true, false, false]);
    assert_eq!(
        h.reserve_place_as(bus, &places, &[false, false, true], true),
        Some(1)
    );
}

#[test]
fn a_cane_a_rollator_or_age_asks_for_a_preferential_seat() {
    let (mut h, _, _) = places("pref-who");
    h.people.truncate(1);
    let p = &mut h.people[0];
    (p.carry, p.age) = (Carry::None, 30.0);
    assert!(!h.wants_priority_seat(0));
    h.people[0].age = 4.0;
    assert!(h.wants_priority_seat(0));
    h.people[0].age = PRIORITY_SEAT_AGE;
    assert!(h.wants_priority_seat(0));
    for carry in [Carry::Cane, Carry::Rollator] {
        (h.people[0].carry, h.people[0].age) = (carry, 30.0);
        assert!(h.wants_priority_seat(0));
    }
    assert!(!h.wants_priority_seat(5), "nobody there");
}

#[test]
fn a_preferential_mark_on_a_standing_place_is_ignored() {
    let place = |height: f32| omsi_vehicle::cabin::PassPos {
        height,
        preferential: true,
        ..Default::default()
    };
    let seats = crate::people::cabin::cabin_seats(&[
        (place(0.45), Vec3::ZERO, 1, 0, 0),
        (place(0.0), Vec3::ZERO, 2, 0, 0),
    ]);
    assert!(seats[0].preferential);
    assert!(!seats[1].preferential);
}
