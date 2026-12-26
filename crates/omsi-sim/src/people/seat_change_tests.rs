//! Standing riders and the seats given up (`seat_change`).
use super::super::pax_stops::brt_tests::setup;
use super::*;

const SEAT: usize = 0;
const STAND: usize = 1;
const PREF: usize = 2;
const STAND_2: usize = 3;

/// A bus with an ordinary seat, a standing place, a preferential seat and a second standing
/// place, and a rider settled in each place of `at`.
fn bus(name: &str, at: &[usize]) -> (PeopleSim, BusNow) {
    let (mut h, mut bn) = setup(name, None);
    let cabin = Arc::get_mut(&mut bn.cabin).unwrap();
    let seat = cabin.seats[0].clone();
    let place = |y: f32, seated: bool, preferential: bool| {
        let mut s = seat.clone();
        (s.pos.y, s.floor.y) = (y, y);
        (s.seated, s.preferential) = (seated, preferential);
        s.height = if seated { 0.45 } else { 0.0 };
        s
    };
    cabin.seats = vec![
        place(0.0, true, false),
        place(1.0, false, false),
        place(2.0, true, true),
        place(3.0, false, false),
    ];
    bn.places_off = Vec::new();
    h.people.clear();
    let mut taken = vec![false; 4];
    for (n, &k) in at.iter().enumerate() {
        let mut p = setup(&format!("{name}-{n}"), None).0.people.remove(0);
        p.id = n as u32 + 1;
        p.age = 40.0;
        p.carry = Carry::None;
        let State::Pax(x) = &mut p.state else {
            unreachable!()
        };
        (x.inside, x.bus) = (Some(bn.id), Some(bn.id));
        (x.task, x.st, x.seat) = (Task::SittingInBus, 0, Some(k));
        x.ride_km = 5.0;
        x.pos = bn.cabin.seats[k].floor.as_dvec3();
        taken[k] = true;
        h.people.push(p);
    }
    h.seats.insert(bn.id, taken);
    (h, bn)
}

fn look(h: &mut PeopleSim, bn: &BusNow) {
    h.time += LOOK_EVERY;
    let ix = HashMap::from_iter([(bn.id, 0)]);
    h.seats_come_free(std::slice::from_ref(bn), &ix);
}

fn place_of(h: &PeopleSim, i: usize) -> (usize, Task) {
    let p = h.pax(i).unwrap();
    (p.seat.unwrap(), p.task)
}

#[test]
fn who_stands_takes_the_seat_that_comes_free() {
    let (mut h, bn) = bus("seat-free", &[SEAT, STAND, PREF]);
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 1), (STAND, Task::SittingInBus), "all taken");
    // the rider on the seat gets up: while they are still at it, nobody takes it
    let gone = h.pax_mut(0).unwrap();
    (gone.task, gone.seat, gone.st) = (Task::InBusToExit, None, 5);
    h.free_seat(bn.id, SEAT);
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 1).0, STAND);
    h.pax_mut(0).unwrap().pos.y = -4.0;
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 1), (SEAT, Task::InBusToPlace), "walks there");
    assert_eq!(h.seats[&bn.id], [true, false, true, false]);
}

#[test]
fn who_chose_to_stand_or_gets_off_soon_goes_on_standing() {
    let (mut h, bn) = bus("seat-stays", &[STAND]);
    h.pax_mut(0).unwrap().stands = true;
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 0).0, STAND);
    let p = h.pax_mut(0).unwrap();
    (p.stands, p.ride_km) = (false, 0.2);
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 0).0, STAND);
    h.pax_mut(0).unwrap().ride_km = 5.0;
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 0).0, SEAT);
}

#[test]
fn a_seat_switched_off_or_out_of_reach_is_left_alone() {
    let (mut h, mut bn) = bus("seat-off", &[STAND]);
    bn.places_off = vec![true, false, true, false];
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 0).0, STAND);
    bn.places_off.clear();
    for s in [SEAT, PREF] {
        // (the upper deck)
        Arc::get_mut(&mut bn.cabin).unwrap().seats[s].floor.z += 2.0;
    }
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 0).0, STAND);
}

#[test]
fn who_needs_a_seat_comes_first_and_takes_the_preferential_one() {
    let (mut h, bn) = bus("seat-priority", &[STAND, STAND_2]);
    h.people[1].age = 70.0;
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 1), (PREF, Task::InBusToPlace));
    assert_eq!(
        place_of(&h, 0),
        (STAND, Task::SittingInBus),
        "one at a time"
    );
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 0), (SEAT, Task::InBusToPlace));
}

#[test]
fn a_preferential_seat_is_given_up_for_who_needs_it() {
    // (a free standing place: whoever gets up goes there)
    let (mut h, bn) = bus("seat-gives", &[SEAT, STAND, PREF]);
    h.people[1].age = 70.0;
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 1), (PREF, Task::InBusToPlace));
    assert_eq!(place_of(&h, 2), (STAND_2, Task::InBusToPlace));
    assert_eq!(place_of(&h, 0), (SEAT, Task::SittingInBus));
    assert_eq!(h.seats[&bn.id], [true, false, true, true]);
    // (a full bus: they change places)
    let (mut h, bn) = bus("seat-swaps", &[SEAT, STAND, PREF, STAND_2]);
    h.people[1].carry = Carry::Cane;
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 1), (PREF, Task::InBusToPlace));
    assert_eq!(place_of(&h, 2), (STAND, Task::InBusToPlace));
    assert_eq!(h.seats[&bn.id], [true; 4]);
}

#[test]
fn nobody_who_needs_it_too_is_sent_off_a_preferential_seat() {
    let (mut h, bn) = bus("seat-both", &[SEAT, STAND, PREF]);
    (h.people[1].age, h.people[2].age) = (70.0, 80.0);
    look(&mut h, &bn);
    assert_eq!(place_of(&h, 1), (STAND, Task::SittingInBus));
    assert_eq!(place_of(&h, 2), (PREF, Task::SittingInBus));
}

#[test]
fn a_standing_place_taken_with_seats_free_was_chosen() {
    let (mut h, bn) = bus("seat-chosen", &[STAND]);
    h.stand_chance = 0.0;
    h.take_place(0, STAND, &bn, &[]);
    assert!(h.pax(0).unwrap().stands);
    h.seats.insert(bn.id, vec![true; 4]);
    h.take_place(0, STAND, &bn, &[]);
    assert!(!h.pax(0).unwrap().stands, "the seats were full");
    h.stand_chance = 1.0;
    h.take_place(0, STAND, &bn, &[]);
    assert!(h.pax(0).unwrap().stands, "\"always\" stands");
    h.people[0].age = 70.0;
    h.take_place(0, STAND, &bn, &[]);
    assert!(!h.pax(0).unwrap().stands);
}

/// The whole way, frame by frame: over the cabin's paths to the seat, and settled on it.
#[test]
fn the_way_to_the_seat_is_walked_and_ends_sitting() {
    let (mut h, mut bn) = bus("seat-walk", &[STAND]);
    let cabin = Arc::get_mut(&mut bn.cabin).unwrap();
    // (the aisle's two ends: they stand at one, the seat is by the other)
    for (k, y) in [(SEAT, -1.5), (STAND, 3.8)] {
        (cabin.seats[k].floor, cabin.seats[k].pos) =
            (Vec3::new(0.0, y, 0.4), Vec3::new(0.0, y, 0.4));
    }
    cabin.seats[PREF].seated = false;
    h.pax_mut(0).unwrap().pos = DVec3::new(0.0, 3.8, 0.4);
    let ix = HashMap::from_iter([(bn.id, 0)]);
    let world = crate::world_data::WorldData::default();
    let (mut before, mut walked) = (h.pax(0).unwrap().pos, 0);
    for _ in 0..30 * 20 {
        h.time += 1.0 / 30.0;
        let (at_stops, mut taken, mut remove) = (HashMap::default(), false, Vec::new());
        let buses = std::slice::from_ref(&bn);
        h.pax_frame(
            1.0 / 30.0,
            &world,
            buses,
            &ix,
            &at_stops,
            None,
            &mut taken,
            &mut remove,
        );
        assert!(remove.is_empty());
        let p = h.pax(0).unwrap();
        if p.task == Task::InBusToPlace {
            let step = (p.pos - before).length();
            assert!(step < 0.2, "a jump of {step} m to {:?}", p.pos);
            walked += 1;
        }
        before = p.pos;
    }
    let p = h.pax(0).unwrap();
    assert_eq!(place_of(&h, 0), (SEAT, Task::SittingInBus), "{:?}", p.pos);
    assert!(walked > 60, "{walked} frames under way");
    assert!((p.pos.y + 1.5).abs() < 0.3, "{:?}", p.pos);
    assert_eq!(p.pax_state, 2.0);
}
