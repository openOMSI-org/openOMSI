//! The waiting passengers' answer to the horn (#3440): a honk moves them back, a change of
//! bus does not, and they return after `AWAY_SECS`.
use super::*;

/// A waiting passenger 3 m beside the player's bus.
fn beside_the_bus(tag: &str) -> (PeopleSim, PlayerBusView, DVec3) {
    let (mut people, view) = super::destination_tests::setup(tag);
    let h = view.heading.to_radians();
    let home = view.position + DVec3::new(h.cos(), -h.sin(), 0.0) * 3.0;
    let p = people.pax_mut(0).unwrap();
    p.pos = home;
    p.st = 0;
    p.pax_state = 0.0;
    (people, view, home)
}

fn step(people: &mut PeopleSim, view: &PlayerBusView, secs: f64) {
    people.time += secs;
    people.make_room(Some(view));
}

/// Presses on bus `id` from `from` up, until the passenger steps back (at most six).
fn honk_until_room(people: &mut PeopleSim, view: &mut PlayerBusView, id: u64, from: u32) -> u32 {
    for n in from..from + 6 {
        view.honks = (id, n);
        step(people, view, 0.1);
        if people.pax(0).unwrap().kerb_room.is_some() {
            return n;
        }
    }
    panic!("six honks and no step back");
}

#[test]
fn a_change_of_bus_is_no_honk_but_a_press_on_either_is() {
    let (mut people, mut view, _) = beside_the_bus("make_room_change_bus");
    // honks in bus A, then they walk back after the ten seconds
    let a = honk_until_room(&mut people, &mut view, 1, 1);
    for _ in 0..200 {
        step(&mut people, &view, 0.1);
    }
    assert!(people.pax(0).unwrap().kerb_room.is_none());
    // to a fresh bus B, then back to A: A(n) -> B(0) -> A(n), no honk
    view.honks = (0, 0);
    step(&mut people, &view, 0.1);
    view.honks = (2, 0);
    step(&mut people, &view, 0.1);
    view.honks = (1, a);
    step(&mut people, &view, 0.1);
    assert!(
        people.pax(0).unwrap().kerb_room.is_none(),
        "going back to A is no honk"
    );
    // a press on B counts, and one on A again
    honk_until_room(&mut people, &mut view, 2, 1);
    for _ in 0..200 {
        step(&mut people, &view, 0.1);
    }
    honk_until_room(&mut people, &mut view, 1, a + 1);
}

#[test]
fn honks_move_them_back_up_to_the_limit_and_they_return_after_a_while() {
    let (mut people, mut view, home) = beside_the_bus("make_room_honks");
    step(&mut people, &view, 0.1);
    assert!(
        people.pax(0).unwrap().kerb_room.is_none(),
        "no honk, no step"
    );
    for n in 1..=6 {
        view.honks = (1, n);
        step(&mut people, &view, 0.1);
    }
    // walk to where they mean to stand
    for _ in 0..40 {
        step(&mut people, &view, 0.1);
    }
    let away = (people.pax(0).unwrap().pos - home).truncate().length();
    assert!(away > 0.4 && away <= 2.0 + 1e-6, "stepped back {away} m");
    // ten seconds after the last honk they walk back to their place
    for _ in 0..200 {
        step(&mut people, &view, 0.1);
    }
    let p = people.pax(0).unwrap();
    assert!(p.kerb_room.is_none());
    assert!((p.pos - home).truncate().length() < 1e-6);
}

#[test]
fn a_passenger_boarding_is_left_alone() {
    let (mut people, mut view, _) = beside_the_bus("make_room_boarding");
    for n in 1..=6 {
        view.honks = (1, n);
        step(&mut people, &view, 0.1);
    }
    people.pax_mut(0).unwrap().task = Task::ToBus;
    step(&mut people, &view, 0.1);
    assert!(people.pax(0).unwrap().kerb_room.is_none());
}

/// A crowd at the stop: `beside` waiting passengers along the bus's right side, within reach
/// of the horn, and `others` waiting farther off, for the people pool `make_room` walks.
fn crowd(tag: &str, beside: usize, others: usize) -> (PeopleSim, PlayerBusView, Vec<DVec3>) {
    let (mut people, view, _) = beside_the_bus(tag);
    let h = view.heading.to_radians();
    let (fwd, right) = (
        DVec3::new(h.sin(), h.cos(), 0.0),
        DVec3::new(h.cos(), -h.sin(), 0.0),
    );
    for k in 1..beside + others {
        let (mut more, _, _) = beside_the_bus(&format!("{tag}_{k}"));
        people.people.push(more.people.pop().unwrap());
    }
    let mut homes = Vec::new();
    for i in 0..people.people.len() {
        let at = if i < beside {
            let (row, col) = (i % 4, i / 4);
            view.position + right * (1.5 + row as f64) + fwd * (col as f64 * 0.7 - 8.0)
        } else {
            view.position + right * 40.0 + fwd * (i as f64 * 0.5)
        };
        people.pax_mut(i).unwrap().pos = at;
        homes.push(at);
    }
    (people, view, homes)
}

/// A crowded stop exercises the whole path: most of the people beside the bus step back
/// over six honks, those farther off are left alone, and all of them are back in their
/// places once the horn has been quiet for a while. Prints the cost of a people step with
/// the crowd stepping back (run with `--release -- --nocapture` for the figure).
#[test]
fn a_crowd_steps_back_and_returns() {
    let (beside, others) = (24, 76);
    let (mut people, mut view, homes) = crowd("make_room_crowd", beside, others);
    let mut spent = std::time::Duration::ZERO;
    let mut steps = 0;
    for n in 1..=6 {
        view.honks = (1, n);
        for _ in 0..10 {
            let t = std::time::Instant::now();
            step(&mut people, &view, 0.1);
            spent += t.elapsed();
            steps += 1;
        }
    }
    let back = (0..beside)
        .filter(|&i| people.pax(i).unwrap().kerb_room.is_some())
        .count();
    assert!(back * 4 >= beside * 3, "{back} of {beside} stepped back");
    assert_eq!(people.rooms, back);
    for i in beside..beside + others {
        assert!(
            people.pax(i).unwrap().kerb_room.is_none(),
            "{i} is not beside the bus"
        );
        assert!((people.pax(i).unwrap().pos - homes[i]).truncate().length() < 1e-9);
    }
    for _ in 0..200 {
        let t = std::time::Instant::now();
        step(&mut people, &view, 0.1);
        spent += t.elapsed();
        steps += 1;
    }
    for (i, home) in homes.iter().enumerate() {
        let p = people.pax(i).unwrap();
        assert!(p.kerb_room.is_none(), "{i} still away");
        assert!(
            (p.pos - *home).truncate().length() < 1e-6,
            "{i} not back in place"
        );
    }
    assert_eq!(people.rooms, 0);
    eprintln!(
        "make_room with {back} of {} people stepping back and returning: {:.2} µs a step over {steps} steps",
        beside + others,
        spent.as_secs_f64() * 1e6 / steps as f64
    );
}
