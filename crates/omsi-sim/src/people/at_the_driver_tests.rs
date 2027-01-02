//! Somebody goes to the driver with what they want, and back to their place.

use super::super::pax_stops::brt_tests::setup;
use super::super::talk::Moment;
use super::super::talk_facts::Whereabouts;
use super::*;

/// A rider on a seat at the back of the player's bus, which drives; the way to the front is
/// five metres long.
fn bus(tag: &str) -> (PeopleSim, BusNow) {
    let (mut h, mut bn) = setup(tag, None);
    let cabin = Arc::get_mut(&mut bn.cabin).unwrap();
    for (k, seat) in cabin.seats.iter_mut().enumerate() {
        seat.pos = Vec3::new(0.0, -1.5 - k as f32, 0.4);
        (seat.floor, seat.seated, seat.height) = (seat.pos, true, 0.45);
    }
    let ends = cabin.graph.points.iter().enumerate();
    let front = ends.max_by(|a, b| a.1.y.total_cmp(&b.1.y)).unwrap().0;
    cabin.sale = Some((Some(front), Vec3::ZERO));
    let (at, seats) = (cabin.seats[0].floor.as_dvec3(), cabin.seats.len());
    (bn.id, bn.speed, bn.served) = (BusId::Player, 8.0, None);
    bn.entry_open.fill(false);
    bn.exit_open.fill(false);
    h.time = 10.0;
    (h.talk.on, h.talk.pause) = (true, 1000.0);
    let p = h.pax_mut(0).unwrap();
    (p.inside, p.bus, p.stop) = (Some(bn.id), Some(bn.id), None);
    (p.task, p.st, p.seat, p.pos) = (Task::SittingInBus, 0, Some(0), at);
    p.ride_km = 50.0;
    h.people[0].place = Place::Bus(bn.id, Vec3::ZERO);
    let mut taken = vec![false; seats];
    taken[0] = true;
    h.seats.insert(bn.id, taken);
    (h, bn)
}

/// `secs` of frames, or until `done`; the longest step anybody took.
fn run(h: &mut PeopleSim, bn: &BusNow, secs: f64, done: impl Fn(&PeopleSim) -> bool) -> f64 {
    let world = crate::world_data::WorldData::default();
    let ix = HashMap::from_iter([(bn.id, 0)]);
    let mut longest = 0.0f64;
    for _ in 0..(secs * 20.0) as usize {
        if done(h) {
            break;
        }
        h.time += 0.05;
        let before = h.pax(0).unwrap().pos;
        let (at_stops, mut taken, mut remove) = (HashMap::default(), false, Vec::new());
        let buses = std::slice::from_ref(bn);
        h.pax_frame(
            0.05,
            &world,
            buses,
            &ix,
            &at_stops,
            None,
            &mut taken,
            &mut remove,
        );
        assert!(remove.is_empty());
        longest = longest.max(h.pax(0).unwrap().pos.distance(before));
    }
    longest
}

fn place(h: &PeopleSim) -> Option<Whereabouts> {
    h.whereabouts(&h.people[0], DVec3::ZERO)
}

/// The rider has gone to the front because the bus is late.
fn at_the_front(tag: &str) -> (PeopleSim, BusNow) {
    let (mut h, bn) = bus(tag);
    h.delay = 400.0;
    run(&mut h, &bn, 2.5, |_| false);
    while h.take_scene().is_some() {}
    let step = run(&mut h, &bn, 30.0, |h| {
        place(h) == Some(Whereabouts::AtDriver)
    });
    assert!(step < 0.3, "a jump of {step} m");
    (h, bn)
}

#[test]
fn a_rider_walks_to_the_driver_asks_hears_the_answer_and_goes_back() {
    let (mut h, bn) = at_the_front("visit");
    let front = bn.cabin.graph.points[bn.cabin.sale.unwrap().0.unwrap()].as_dvec3();
    assert!(h.pax(0).unwrap().pos.distance(front) < 0.5);
    assert!(h.pax(0).unwrap().look_driver && h.driver_waits());
    let scene = h.take_scene().unwrap();
    assert_eq!(scene.moment, Moment::Late(6));
    assert_eq!(scene.speakers[0].place, Whereabouts::AtDriver);
    assert!(h.speak(1, "Why are we so late?", 0.0, None));
    run(&mut h, &bn, 10.0, |_| false);
    h.talk.complained(1, "TooHot", h.time);
    assert!(h.take_scene().is_none(), "one thing at a time");
    assert_eq!(
        place(&h),
        Some(Whereabouts::AtDriver),
        "waits for the answer"
    );
    assert!(h.driver_says("There was an accident."));
    let scene = h.take_scene().unwrap();
    let asked = scene.speakers[0].asked.as_deref();
    assert_eq!(asked, Some("Why are we so late?"));
    assert!(h.speak(1, "Oh, I see. Thank you!", 0.0, None));
    let seated = |h: &PeopleSim| place(h) == Some(Whereabouts::Seated);
    run(&mut h, &bn, 40.0, seated);
    assert!(seated(&h));
    let p = h.pax(0).unwrap();
    assert!(p.seat == Some(0) && !p.look_driver && h.seats[&bn.id][0]);
}

#[test]
fn nobody_stays_at_the_front_without_an_answer_or_with_the_doors_open() {
    let seated = |h: &PeopleSim| place(h) == Some(Whereabouts::Seated);
    let (mut h, bn) = at_the_front("visit-alone");
    h.take_scene().unwrap();
    assert!(h.speak(1, "Why are we so late?", 0.0, None));
    run(&mut h, &bn, 60.0, seated);
    assert!(seated(&h), "no answer");
    let (mut h, mut bn) = at_the_front("visit-doors");
    bn.entry_open.fill(true);
    run(&mut h, &bn, 0.2, |_| false);
    assert!(h.talk.visit.is_none(), "the others want to get on");
    let (mut h, bn) = at_the_front("visit-off");
    h.talk.on = false;
    run(&mut h, &bn, 30.0, |h| {
        h.pax(0).unwrap().task == Task::SittingInBus
    });
    assert_eq!(h.pax(0).unwrap().task, Task::SittingInBus, "switched off");
}

#[test]
fn only_who_is_free_to_go_goes() {
    let (mut h, bn) = bus("visit-who");
    assert_eq!(h.may_go_to_driver(&bn), [1]);
    h.people[0].carry = Carry::Pram;
    assert!(h.may_go_to_driver(&bn).is_empty());
    h.people[0].carry = Carry::None;
    h.desk_busy = Some(7);
    assert!(h.may_go_to_driver(&bn).is_empty(), "somebody buys a ticket");
    h.desk_busy = None;
    h.talk.ride.coming = vec!["Rathaus".into()];
    h.pax_mut(0).unwrap().dest = Some("Rathaus".into());
    assert!(h.may_go_to_driver(&bn).is_empty(), "they get off next");
    h.pax_mut(0).unwrap().dest = None;
    h.pax_mut(0).unwrap().inside = Some(BusId::Ai(3));
    assert!(h.may_go_to_driver(&bn).is_empty(), "in another bus");
}

#[test]
#[ignore = "needs OMSI 2: set OMSI_ROOT"]
fn there_is_a_way_to_the_driver_in_real_buses() {
    let root = std::env::var("OMSI_ROOT").expect("OMSI_ROOT");
    let folders = std::fs::read_dir(format!("{root}/Vehicles")).unwrap();
    let files = folders.flatten().filter_map(|d| d.path().read_dir().ok());
    let (mut buses, mut reached) = (0, 0);
    for file in files.flatten().flatten().map(|f| f.path()) {
        if file
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("bus"))
        {
            continue;
        }
        let Ok(def) = omsi_vehicle::Vehicle::load(&file) else {
            continue;
        };
        let parts = [(&def, Vec3::ZERO, f32::INFINITY, false)];
        let Some(cabin) = Cabin::load_train(&parts) else {
            continue;
        };
        if cabin.seats.is_empty() || cabin.data.driver_positions.is_empty() {
            continue;
        }
        let desk = desk_of(&cabin);
        let way = |s: &&cabin::Seat| way_to(&cabin, s.floor.as_dvec3(), desk?).map(|_| ());
        let ways = cabin.seats.iter().filter(|s| way(s).is_some()).count();
        buses += 1;
        if 2 * ways > cabin.seats.len() {
            reached += 1;
        } else {
            println!("{ways} of {} places: {}", cabin.seats.len(), file.display());
        }
    }
    println!("{reached} of {buses}");
    assert!(buses > 0 && 10 * reached >= 8 * buses);
}
