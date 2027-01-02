//! Smart passengers (`talk`): when they have something to say, who says it, and how little their
//! words can change.

use super::talk::{Character, LONGEST, Moment, Trouble};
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
            h.take_scene()
        })
        .unwrap();
    let b = again.speakers.iter().find(|s| s.id == b).unwrap();
    assert_eq!(b.memory, ["neighbour: Nice weather today."]);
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
    assert!(!speaker.seated);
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
fn a_bus_held_up_in_traffic_is_noticed_and_one_at_a_stop_is_not() {
    for (stop, noticed) in [(None, true), (Some(7), false)] {
        let (mut h, mut bus) = aboard("talk-jam", 4);
        bus.speed = 0.0;
        h.served_stop = stop;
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
    assert_eq!(memory[2], "driver: Number 9");
    h.people.remove(0);
    wait(&mut h, &bus, 2);
    assert_eq!(h.talk.mood(0), None);
    h.talk_tick(None);
    assert_eq!(h.talk.mood(1), None);
    assert!(h.talk.on && h.talk.memory == 3);
}
