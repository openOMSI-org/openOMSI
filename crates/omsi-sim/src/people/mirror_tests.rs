//! A LAN client and the host's people waiting at the stop its bus stands at: who is asked
//! for, and what becomes of those who are handed over and do not get in.

use super::pax_stops::brt_tests::setup;
use super::*;

/// Our bus at stop 42 with its doors open, showing `Elsewhere`, and the host's people there.
fn client(name: &str, dest: &str, people: u32) -> (PeopleSim, BusNow, HashMap<BusId, usize>) {
    let (mut h, mut bus) = setup(name, None);
    let someone = h.people.remove(0);
    for id in 1..=people {
        h.people.push(Person {
            id,
            ty: someone.ty.clone(),
            anim: OmsiAnim::default(),
            state: State::Idle,
            remote: true,
            ..person_like(&someone)
        });
        h.mirror_wait.insert(id, (42, 0));
    }
    h.mirror = true;
    h.max_people = 200;
    let s = h.stops.get_mut(&42).unwrap();
    s.dests = vec![(dest.into(), 1.0)];
    s.lines = vec![(dest.into(), HashSet::from_iter([dest.into()]))];
    s.pos = DVec3::new(-1.0, 0.0, 0.0);
    bus.id = BusId::Player;
    bus.entry_open.fill(true);
    let ix = HashMap::from_iter([(BusId::Player, 0)]);
    h.center = bus.pos;
    (h, bus, ix)
}

fn person_like(p: &Person) -> Person {
    Person {
        id: 0,
        ty: p.ty.clone(),
        variant: 0,
        base_variant: 0,
        position: p.position,
        heading: 0.0,
        lheading: 0.0,
        place: Place::Ground,
        vel: DVec2::ZERO,
        pace: 1.1,
        activity: Activity::Stand,
        anim: OmsiAnim::default(),
        state: State::Idle,
        t_state: 0.0,
        interior: 0.0,
        tilt: Mat4::IDENTITY,
        age: 40.0,
        stuck: 0.0,
        ghost: 0.0,
        stuck_total: 0.0,
        car_wait: 0.0,
        detour: 0.0,
        detour_side: 0.0,
        why: "",
        puppet: None,
        remote: false,
        carry: Default::default(),
    }
}

fn stand(h: &mut PeopleSim, bus: &BusNow, ix: &HashMap<BusId, usize>) -> Vec<u32> {
    h.register_buses(std::slice::from_ref(bus), 0.1);
    h.claim_waiting(std::slice::from_ref(bus), ix);
    h.take_claims()
}

#[test]
fn only_the_people_our_bus_takes_are_asked_for() {
    let (mut h, bus, ix) = client("mirror-ours", "Elsewhere", 3);
    assert_eq!(stand(&mut h, &bus, &ix), vec![1, 2, 3]);
    assert!(stand(&mut h, &bus, &ix).is_empty(), "asked once");
    // the same stop, everybody waiting for another terminus: they stay the host's
    let (mut h, bus, ix) = client("mirror-others", "Harbour", 3);
    for _ in 0..20 {
        h.time += 1.0;
        assert!(stand(&mut h, &bus, &ix).is_empty());
    }
    assert_eq!(h.mirror_wait.len(), 3);
}

/// A wheelchair user is left to the host by a bus that is not declared accessible: taken
/// over, they stood at the stop for good.
#[test]
fn a_wheelchair_user_is_asked_for_by_an_accessible_bus_only() {
    let (mut h, bus, ix) = client("mirror-chair", "Elsewhere", 2);
    assert!(!bus.cabin.accessible);
    h.people[0].carry = Carry::Wheelchair;
    assert_eq!(stand(&mut h, &bus, &ix), vec![2]);
}

/// Somebody handed over goes where they were asked for.
#[test]
fn a_handed_over_person_keeps_the_destination_they_were_asked_with() {
    let (mut h, bus, ix) = client("mirror-dest", "Elsewhere", 1);
    assert_eq!(stand(&mut h, &bus, &ix), vec![1]);
    h.stops.get_mut(&42).unwrap().dests = vec![("Harbour".into(), 1.0)];
    assert!(h.grant(1));
    assert_eq!(h.pax(0).unwrap().dest.as_deref(), Some("Elsewhere"));
    assert!(h.mirror_dest.is_empty());
}

/// Those who did not get in are let go once our bus is well away and nobody looks at them:
/// the host has put somebody else in their place.
#[test]
fn people_left_behind_go_once_the_bus_is_away() {
    let (mut h, mut bus, ix) = client("mirror-left", "Elsewhere", 1);
    stand(&mut h, &bus, &ix);
    assert!(h.grant(1));
    bus.pos = DVec3::Y * 80.0;
    h.center = bus.pos;
    stand(&mut h, &bus, &ix);
    assert_eq!(h.people.len(), 1, "still near");
    bus.pos = DVec3::Y * 160.0;
    h.center = bus.pos;
    // (looking back at them: they stay)
    let eye = |fwd: DVec3| Eye {
        pos: DVec3::Y * 160.0,
        fwd,
        cos_half: 0.7,
    };
    h.eye = Some(eye(-DVec3::Y));
    stand(&mut h, &bus, &ix);
    assert_eq!(h.people.len(), 1, "in sight");
    h.eye = Some(eye(DVec3::Y));
    stand(&mut h, &bus, &ix);
    assert!(h.people.is_empty());
}

/// What a person carries and wears is as their own game says, and only without its word as
/// this one draws it.
#[test]
fn another_players_people_carry_what_they_carry_there() {
    let (mut h, _, _) = client("mirror-looks", "Elsewhere", 1);
    let looks = |carry| Looks { carry, clothes: 0 };
    h.belongings = true;
    h.mirror_looks(1, looks(Carry::Wheelchair));
    assert_eq!(h.people[0].carry, Carry::Wheelchair);
    h.belongings = false;
    h.mirror_looks(1, looks(Carry::Pram));
    assert_eq!(h.people[0].carry, Carry::None, "switched off here");
    let told = h.people[0].looks();
    assert_eq!(told, looks(Carry::None));
}

/// Our bus brakes for the stop at 1 m/s² from 13 m/s, its doors shut until it has stood for two
/// seconds: where it was and how fast when the people were asked for (m before the pole, m/s).
fn asked_at(name: &str, handed_from: f64) -> (f64, f64) {
    let (mut h, mut bus, ix) = client(name, "Elsewhere", 2);
    h.handed_from = handed_from;
    let (mut y, mut v, mut stood) = (-84.5, 13.0_f64, 0.0);
    for _ in 0..400 {
        (v, y) = ((v - 0.1).max(0.0), y + v * 0.1);
        stood += if v == 0.0 { 0.1 } else { 0.0 };
        bus.pos = DVec3::new(0.0, y, 0.0);
        bus.speed = v;
        bus.entry_open.fill(stood > 2.0);
        h.center = bus.pos;
        h.time += 0.1;
        let asked = stand(&mut h, &bus, &ix);
        if !asked.is_empty() {
            assert_eq!(asked, vec![1, 2]);
            return (-y, v);
        }
    }
    panic!("nobody was asked for");
}

/// A server that takes them back hands them over while the bus is on its way to the stop. A
/// game that hosts keeps nobody: there they are asked for at the open doors, or a bus creeping
/// past in a queue took them out of the world for everybody.
#[test]
fn people_are_asked_for_while_our_bus_rolls_in() {
    let (_, speed) = asked_at("mirror-rolls-in", 0.0);
    assert_eq!(speed, 0.0);
    let (mut h, mut bus, ix) = client("mirror-creeps", "Elsewhere", 1);
    bus.entry_open.fill(false);
    for (y, speed) in [
        (-20.0, 5.0),
        (-4.0, 1.0),
        (0.0, 0.0),
        (4.0, 1.0),
        (9.0, 2.0),
    ] {
        (bus.pos, bus.speed) = (DVec3::Y * y, speed);
        assert!(
            stand(&mut h, &bus, &ix).is_empty(),
            "creeping past at {y} m"
        );
    }
    // (already on the way there, but near the stop only)
    let (far, speed) = asked_at("mirror-comes", 50.0 / 3.6);
    assert!(far > 45.0 && far < 55.0, "{far:.1} m before the stop");
    assert!(speed > 8.0, "at {speed:.1} m/s");
}

#[test]
fn a_bus_parked_shut_or_pulling_out_asks_for_nobody() {
    let (mut h, mut bus, ix) = client("mirror-parked", "Elsewhere", 1);
    h.handed_from = 50.0 / 3.6;
    bus.entry_open.fill(false);
    assert!(stand(&mut h, &bus, &ix).is_empty(), "parked here");
    // it closes its doors and pulls out: who comes to the stop now is not for it
    bus.entry_open.fill(true);
    stand(&mut h, &bus, &ix);
    bus.entry_open.fill(false);
    h.mirror_wait.insert(1, (42, 0));
    h.claimed.clear();
    for speed in [0.0, 1.0, 2.0, 2.9] {
        bus.speed = speed;
        assert!(stand(&mut h, &bus, &ix).is_empty(), "at {speed} m/s");
    }
    // under way again, the stop behind it
    bus.pos = DVec3::Y * 20.0;
    bus.speed = 8.0;
    assert!(stand(&mut h, &bus, &ix).is_empty(), "left behind");
}

/// Whoever is not handed over (the host had not heard that the bus is there, or the word was
/// lost) is asked for again within a second or so, then ever less often.
#[test]
fn people_not_handed_over_are_asked_for_again_soon() {
    let (mut h, bus, ix) = client("mirror-again", "Elsewhere", 1);
    let mut asked = Vec::new();
    for k in 0..300 {
        h.time = k as f64 * 0.1;
        if !stand(&mut h, &bus, &ix).is_empty() {
            asked.push(h.time.round() as i32);
        }
    }
    assert_eq!(asked, vec![0, 1, 3, 7, 15, 25]);
}

/// A game that joined and then hosts itself: its people's numbers fit a host's messages again.
#[test]
fn a_client_that_becomes_the_host_numbers_its_people_from_the_start() {
    let (mut h, _, _) = client("mirror-host", "Elsewhere", 3);
    h.mirror = false;
    h.people.truncate(1);
    h.people[0].remote = false;
    h.people[0].state = setup("mirror-host-rider", None).0.people.remove(0).state;
    if let State::Pax(x) = &mut h.people[0].state {
        x.bus = Some(BusId::Player);
    }
    h.set_mirror(true);
    assert_eq!(h.people.len(), 1, "our rider stays");
    assert!(h.people[0].id >= 1 << 30);
    h.set_mirror(false);
    assert_eq!(h.people.len(), 1);
    assert_eq!((h.people[0].id, h.next_id), (1, 2));
}
