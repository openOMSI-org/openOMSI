//! Smart passengers (`talk`): when they have something to say, who says it, and how little their
//! words can change.

use super::talk::{By, Character, LONGEST, Moment, Said, Trouble};
use super::talk_facts::{Whereabouts, Worry};
use super::ticket_hook_tests::{boarding, human_type, player_bus};
use super::*;

fn aboard(tag: &str, n: u32) -> (PeopleSim, BusNow) {
    let ty = human_type(tag);
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.time = 10.0;
    h.talk.on = true;
    h.people = (0..n)
        .map(|id| boarding(&ty, id, Task::SittingInBus))
        .collect();
    for i in 0..h.people.len() {
        h.people[i].place = Place::Bus(BusId::Player, Vec3::ZERO);
        h.people[i].position = DVec3::new(0.0, i as f64, 0.0);
        let p = h.pax_mut(i).unwrap();
        (p.bus, p.inside) = (Some(BusId::Player), Some(BusId::Player));
    }
    let mut bus = player_bus(tag);
    bus.speed = 8.0;
    (h, bus)
}

fn wait(h: &mut PeopleSim, bus: &BusNow, secs: u32) {
    for _ in 0..secs {
        h.time += 1.0;
        h.talk_tick(Some(bus));
    }
}

#[test]
fn a_character_is_drawn_once_and_differs_between_people() {
    assert_eq!(Character::of(5), Character::of(5));
    let all: Vec<Character> = (0..200).map(Character::of).collect();
    let mean = all.iter().map(|c| c.patience).sum::<f32>() / 200.0;
    assert!((0.4..0.6).contains(&mean), "{mean}");
    assert!(all.iter().all(|c| (0.0..=1.0).contains(&c.warmth)));
    assert_ne!(all[0], all[1]);
}

#[test]
fn nothing_happens_while_it_is_off() {
    let (mut h, bus) = aboard("talk-off", 4);
    h.talk.on = false;
    h.delay = 900.0;
    wait(&mut h, &bus, 60);
    assert!(!h.driver_says("Hello"));
    assert_eq!(h.take_scene(), None);
    assert!(!h.speak(0, "Hello", 0.0, None));
}

#[test]
fn neighbours_talk_now_and_then_and_remember_it() {
    let (mut h, bus) = aboard("talk-small", 3);
    wait(&mut h, &bus, 2);
    let scene = h.take_scene().unwrap();
    assert_eq!(scene.moment, Moment::Smalltalk);
    assert_eq!((scene.speakers.len(), scene.riders), (2, 3));
    let (a, b) = (scene.speakers[0].id, scene.speakers[1].id);
    assert!(h.speak(a, "Nice weather today.", 0.1, Some(b)));
    let line = h.talk.take_line().unwrap();
    assert!(line.who == a && !line.to_driver);
    wait(&mut h, &bus, 60);
    let again = (0..60)
        .find_map(|_| {
            wait(&mut h, &bus, 1);
            h.take_scene().filter(|s| s.moment == Moment::Smalltalk)
        })
        .unwrap();
    let b = again.speakers.iter().find(|s| s.id == b).unwrap();
    let heard = Said {
        by: By::Neighbour,
        text: "Nice weather today.".into(),
    };
    assert_eq!(b.memory, [heard]);
}

#[test]
fn nobody_talks_to_a_neighbour_when_nobody_would_hear_it() {
    let (mut h, bus) = aboard("talk-unheard", 3);
    h.talk.chatter = false;
    h.talk.went_past("Market", h.time);
    for _ in 0..90 {
        wait(&mut h, &bus, 1);
        let scene = h.take_scene();
        assert!(scene.is_none_or(|s| !s.moment.is_private()));
    }
    assert!(!h.talk.ride.worries.is_empty());
    assert!(h.driver_says("Hello"));
    assert!(h.take_scene().is_some());
}

#[test]
fn the_driver_is_spoken_to_until_the_moment_for_an_answer_is_over() {
    let (mut h, bus) = aboard("talk-hint", 3);
    wait(&mut h, &bus, 2);
    assert!(!h.driver_is_spoken_to());
    assert!(h.speak(0, "Nice weather.", 0.0, Some(1)));
    assert!(!h.driver_is_spoken_to(), "they talk to each other");
    assert!(h.speak(0, "When do we go on?", 0.0, None));
    assert!(h.driver_is_spoken_to());
    wait(&mut h, &bus, 31);
    assert!(!h.driver_is_spoken_to());
}

#[test]
fn who_waits_at_the_door_still_hears_the_driver_and_answers() {
    let (mut h, bus) = aboard("talk-door", 2);
    for i in 0..2 {
        h.pax_mut(i).unwrap().task = Task::InBusToExit;
    }
    wait(&mut h, &bus, 2);
    assert!(h.driver_says("The next stop is closed."));
    let speaker = h.take_scene().unwrap().speakers.remove(0);
    assert_eq!(speaker.place, Whereabouts::Leaving);
    assert!(h.speak(speaker.id, "Then I walk.", 0.0, None));
    for p in &mut h.people {
        p.place = Place::Ground;
    }
    assert!(!h.speak(speaker.id, "Goodbye.", 0.0, None));
}

#[test]
fn people_apart_from_each_other_do_not_chat() {
    let (mut h, bus) = aboard("talk-apart", 2);
    h.people[1].position = DVec3::Y * 9.0;
    wait(&mut h, &bus, 2);
    assert_eq!(h.take_scene(), None);
}

#[test]
fn what_happens_is_told_once_and_the_gravest_first() {
    let (mut h, bus) = aboard("talk-events", 12);
    h.delay = 420.0;
    wait(&mut h, &bus, 2);
    h.talk.jolted(h.time);
    h.talk.jolted(h.time);
    h.talk.complained(3, "TooCold_1", h.time);
    assert!(h.driver_says("  We wait\nfor the police.  "));
    let told: Vec<Moment> = std::iter::from_fn(|| h.take_scene())
        .map(|s| s.moment)
        .collect();
    assert_eq!(
        told,
        [
            Moment::Announcement("We wait for the police.".into()),
            Moment::Jolt,
            Moment::Trouble(Trouble::Cold),
            Moment::Late(7),
        ]
    );
    wait(&mut h, &bus, 20);
    assert!(!matches!(
        h.take_scene().map(|s| s.moment),
        Some(Moment::Late(_) | Moment::Jolt)
    ));
}

#[test]
fn a_bus_held_up_in_traffic_is_noticed_and_one_that_waits_is_not() {
    for (stop, delay, noticed) in [
        (None, 0.0, true),
        (Some(7), 0.0, false),
        (None, -900.0, false),
    ] {
        let (mut h, mut bus) = aboard("talk-jam", 4);
        bus.speed = 0.0;
        (h.served_stop, h.delay) = (stop, delay);
        wait(&mut h, &bus, 100);
        let held = matches!(h.take_scene().map(|s| s.moment), Some(Moment::HeldUp(2)));
        assert_eq!(held, noticed);
    }
}

#[test]
fn words_are_cut_and_move_a_mood_only_a_little() {
    let (mut h, bus) = aboard("talk-words", 2);
    wait(&mut h, &bus, 2);
    let before = h.talk.mood(0).unwrap();
    assert!(h.speak(0, &"word ".repeat(200), -50.0, None));
    let line = h.talk.take_line().unwrap();
    assert!(line.to_driver && line.text.chars().count() <= LONGEST);
    assert!(h.talk.mood(0).unwrap() >= before - 0.301);
    assert!(h.speak(1, "Well.", f32::NAN, None));
    assert!(h.talk.mood(1).unwrap().is_finite());
    assert!(!h.speak(0, "\n\t ", 0.0, None));
    assert!(!h.speak(77, "I am not here.", 0.0, None));
    let (rating, toll) = (h.upset, h.pax(0).unwrap().discomfort);
    for _ in 0..50 {
        h.speak(0, "I am furious!", -1.0, None);
    }
    assert_eq!((h.upset, h.pax(0).unwrap().discomfort), (rating, toll));
    assert_eq!(h.talk.mood(0), Some(-1.0));
}

#[test]
fn a_memory_is_short_and_goes_with_its_owner() {
    let (mut h, bus) = aboard("talk-memory", 2);
    h.talk.memory = 3;
    wait(&mut h, &bus, 2);
    while h.take_scene().is_some() {}
    for k in 0..10 {
        h.driver_says(&format!("Number {k}"));
    }
    let scene = h.take_scene().unwrap();
    let memory = &scene.speakers[0].memory;
    assert_eq!(memory.len(), 3);
    assert_eq!((memory[2].by, &*memory[2].text), (By::Driver, "Number 9"));
    h.people.remove(0);
    wait(&mut h, &bus, 2);
    assert_eq!(h.talk.mood(0), None);
    h.talk_tick(None);
    assert_eq!(h.talk.mood(1), None);
    assert!(h.talk.on && h.talk.memory == 3);
}

fn trip(stops: &[(i64, &str, bool)]) -> Arc<DutyTrip> {
    Arc::new(DutyTrip {
        name: "137_01".into(),
        departure: 0.0,
        terminus: " Freudstr. ".into(),
        public: true,
        stops: (stops.iter())
            .map(|(id, name, calls)| (*id, name.to_string(), *calls))
            .collect(),
        previous_terminus: None,
        previous_end: None,
        next_trip: None,
    })
}

#[test]
fn a_scene_has_the_real_stops_weather_and_delay() {
    let (mut h, mut bus) = aboard("talk-facts", 1);
    let stops = [
        (1, "Rathaus", true),
        (2, "Siegener Str.", true),
        (3, "Depot", false),
        (4, "4711", true),
        (5, "Freudstr.", true),
    ];
    h.duty = Some((trip(&stops), 1, false));
    (h.delay, h.time_of_day, h.wet) = (250.0, 8.0 * 3600.0 + 120.0, true);
    (bus.air.outside, bus.air.brightness) = (7.0, 1.0);
    h.pax_mut(0).unwrap().dest = Some("Freudstr.".into());
    wait(&mut h, &bus, 2);
    assert!(h.driver_says("Where do you get off?") && h.driver_waits());
    let scene = h.take_scene().unwrap();
    assert!(!h.driver_waits());
    let ride = &scene.ride;
    assert_eq!(ride.coming, ["Siegener Str.", "Freudstr."]);
    assert_eq!(ride.terminus.as_deref(), Some("Freudstr."));
    assert_eq!((ride.late, ride.clock), (4, 482));
    assert!(ride.moving && ride.wet && !ride.dark && ride.at.is_none());
    let speaker = &scene.speakers[0];
    assert_eq!(speaker.trip.to.as_deref(), Some("Freudstr."));
    assert_eq!(speaker.place, Whereabouts::Seated);
    assert_eq!(speaker.trip.stops_left, Some(2));
    assert_eq!(ride.past, ["Rathaus"]);

    bus.speed = 0.0;
    h.served_stop = Some(2);
    h.stop_names = Some(HashMap::from([(2, "Siegener Str.".to_string())]));
    wait(&mut h, &bus, 2);
    assert!(h.driver_says("Hello"));
    let ride = h.take_scene().unwrap().ride;
    assert_eq!(ride.at.as_deref(), Some("Siegener Str."));
    assert_eq!(ride.coming, ["Freudstr."]);
}

#[test]
fn who_waits_outside_knows_it_and_hears_only_a_standing_bus() {
    let (mut h, mut bus) = aboard("talk-outside", 2);
    for p in &mut h.people {
        p.place = Place::Ground;
    }
    for i in 0..2 {
        let p = h.pax_mut(i).unwrap();
        (p.inside, p.task) = (None, Task::WaitingForBus);
    }
    wait(&mut h, &bus, 2);
    assert!(!h.driver_says("Hello"), "the bus drives past");
    bus.speed = 0.0;
    wait(&mut h, &bus, 2);
    assert!(h.driver_says("Hello"));
    let scene = h.take_scene().unwrap();
    assert_eq!(scene.speakers[0].place, Whereabouts::Waiting);
    assert_eq!(scene.riders, 0);
    h.people[1].position = DVec3::Y * 60.0;
    wait(&mut h, &bus, 2);
    assert!(!h.speak(1, "Hello!", 0.0, None), "too far away");
}

#[test]
fn a_talk_with_the_driver_goes_on_with_the_same_passenger() {
    let (mut h, bus) = aboard("talk-goes-on", 8);
    wait(&mut h, &bus, 2);
    for k in 0..4 {
        assert!(h.driver_says("And now?"));
        let scene = std::iter::from_fn(|| h.take_scene())
            .find(|s| matches!(s.moment, Moment::Announcement(_)))
            .expect("somebody answers every time");
        let who = scene.speakers[0].id;
        if k == 0 {
            assert!(h.speak(5, "I do not know.", 0.0, None));
        } else {
            assert_eq!(who, 5);
            assert!(h.speak(who, "Still not.", 0.0, None));
        }
        wait(&mut h, &bus, 5);
    }
}

/// The stop 77 "Kotlářka" where the bus is, and the rider 0 who has asked for it.
fn asks_for_the_stop(tag: &str) -> (PeopleSim, BusNow) {
    let (mut h, bus) = aboard(tag, 3);
    let world = crate::world_data::WorldData::default();
    let stop = h.build_pax_stop(&world, None, 77, DVec3::ZERO, 0.0, "Kotlářka");
    h.stops.insert(77, stop);
    let p = h.pax_mut(0).unwrap();
    (p.task, p.st) = (Task::InBusToExit, 7);
    p.dest = Some("Kotlářka".into());
    (h, bus)
}

fn answers(h: &mut PeopleSim) -> super::talk::Scene {
    assert!(h.driver_says("Hello"));
    h.take_scene().unwrap()
}

#[test]
fn a_bus_at_its_stop_is_known_to_be_there() {
    let (mut h, mut bus) = asks_for_the_stop("talk-served");
    let world = crate::world_data::WorldData::default();
    bus.served = None;
    let mut frames = |h: &mut PeopleSim, bus: &BusNow| {
        for _ in 0..15 {
            h.time += 0.1;
            let buses = std::slice::from_ref(bus);
            let at = h.register_buses(buses, 0.1);
            let ix = [(bus.id, 0)].into_iter().collect();
            let (mut ticket, mut gone) = (false, Vec::new());
            h.pax_frame(0.1, &world, buses, &ix, &at, None, &mut ticket, &mut gone);
        }
    };
    bus.exit_open = vec![false];
    bus.entry_open = vec![false];
    frames(&mut h, &bus);
    assert_eq!(h.served_stop, None, "it drives");
    bus.speed = 0.0;
    frames(&mut h, &bus);
    assert_eq!(h.served_stop, Some(77));
    let scene = answers(&mut h);
    assert_eq!(scene.ride.at.as_deref(), Some("Kotlářka"));
    assert!(!scene.ride.open && scene.ride.wanted);
    bus.pos = DVec3::Y * 45.0;
    frames(&mut h, &bus);
    assert_eq!(h.served_stop, None, "a queue before the stop");
}

#[test]
fn who_asked_for_a_stop_that_was_driven_past_says_so() {
    let (mut h, bus) = asks_for_the_stop("talk-missed");
    wait(&mut h, &bus, 2);
    while h.take_scene().is_some() {}
    h.missed_stop_complaints(Some(&bus), &[77]);
    h.missed_stop_complaints(Some(&bus), &[]);
    assert!(h.dialog.is_none(), "this pack has no voice for it");
    wait(&mut h, &bus, 1);
    let scene = h.take_scene().unwrap();
    assert_eq!(scene.moment, Moment::MissedStop("Kotlářka".into()));
    assert_eq!(scene.speakers[0].id, 0);
    assert!(scene.speakers[0].trip.missed);
    let mut stands = bus.clone();
    (stands.speed, stands.exit_open) = (0.0, vec![true]);
    h.missed_stop_complaints(Some(&stands), &[78]);
    wait(&mut h, &stands, 1);
    h.people.truncate(1);
    assert!(!answers(&mut h).speakers[0].trip.missed);
}

#[test]
fn shut_doors_at_a_stop_are_noticed_by_who_wants_them_open() {
    let (mut h, mut bus) = asks_for_the_stop("talk-shut");
    (bus.speed, h.served_stop) = (0.0, Some(77));
    (bus.entry_open, bus.exit_open) = (vec![false], vec![false]);
    let asked = |h: &mut PeopleSim| {
        let mut all = std::iter::from_fn(|| h.take_scene());
        all.find(|s| s.moment == Moment::DoorsShut)
    };
    wait(&mut h, &bus, 4);
    assert!(asked(&mut h).is_none(), "the driver has a moment to open");
    wait(&mut h, &bus, 5);
    let scene = asked(&mut h).unwrap();
    assert_eq!((scene.speakers[0].id, scene.ride.stands), (0, 8));
    bus.exit_open = vec![true];
    wait(&mut h, &bus, 90);
    assert!(asked(&mut h).is_none());
}

#[test]
fn a_standing_rider_is_not_told_to_be_sitting_and_free_seats_are_counted() {
    let (mut h, mut bus) = aboard("talk-seats", 1);
    let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
    let seat = cabin.seats[0].clone();
    cabin.seats = vec![seat; 4];
    cabin.seats[3].seated = false;
    h.player_cabin = Some(bus.cabin.clone());
    h.seats
        .insert(BusId::Player, vec![true, false, false, true]);
    h.pax_mut(0).unwrap().seat = Some(3);
    wait(&mut h, &bus, 2);
    let scene = answers(&mut h);
    assert_eq!(scene.speakers[0].place, Whereabouts::Standing);
    assert_eq!(scene.ride.free_seats, Some(2));
    h.pax_mut(0).unwrap().seat = Some(0);
    wait(&mut h, &bus, 1);
    assert_eq!(answers(&mut h).speakers[0].place, Whereabouts::Seated);
    h.talk.jolted(h.time);
    wait(&mut h, &bus, 2);
    assert!(answers(&mut h).ride.jolted);
    wait(&mut h, &bus, 60);
    assert!(!answers(&mut h).ride.jolted);
}

#[test]
fn neighbours_worry_when_something_is_wrong_and_not_all_the_time() {
    let worry = |h: &mut PeopleSim| {
        std::iter::from_fn(|| h.take_scene()).find_map(|s| match s.moment {
            Moment::Worry(w) => Some((w, s.speakers.len())),
            _ => None,
        })
    };
    let (mut h, bus) = aboard("talk-worry", 3);
    wait(&mut h, &bus, 3);
    assert_eq!(worry(&mut h), None, "all is well");
    h.delay = 900.0;
    wait(&mut h, &bus, 20);
    assert_eq!(worry(&mut h), Some((Worry::Late, 2)));
    wait(&mut h, &bus, 100);
    assert_eq!(worry(&mut h), None, "said already");
    h.talk.went_past("Rathaus", h.time);
    wait(&mut h, &bus, 16);
    assert_eq!(worry(&mut h), Some((Worry::WentPast, 2)));
}

#[test]
fn a_bus_that_leaves_its_way_is_noticed_and_one_put_elsewhere_is_not() {
    let (mut h, mut bus) = aboard("talk-astray", 2);
    h.duty = Some((trip(&[(1, "A", true), (2, "B", true)]), 1, false));
    h.set_player_next_stop(Some((2, "B", Some(DVec3::new(0.0, 500.0, 0.0)))));
    let mut drive = |h: &mut PeopleSim, metres: f64, steps: u32| {
        for _ in 0..steps {
            bus.pos.y += metres;
            wait(h, &bus, 1);
        }
        h.talk.ride.worries.contains(&Worry::Astray)
    };
    assert!(!drive(&mut h, 10.0, 50), "to the stop");
    assert!(!drive(&mut h, -10.0, 50), "a way round");
    assert!(drive(&mut h, -10.0, 20));
    assert!(!drive(&mut h, -3000.0, 1), "put elsewhere");
}
