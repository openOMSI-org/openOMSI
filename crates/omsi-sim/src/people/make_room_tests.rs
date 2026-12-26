//! The waiting passengers' answer to the horn (#3440): a honk moves them back, a change of
//! bus does not, they return after `AWAY_SECS`, and they step back only where there is
//! level pavement with nothing in the way.
use super::*;
use crate::collision::{CollisionWorld, Obb};
use crate::horn_events::{HornEvents, HornPress};
use std::path::Path;
use std::sync::Arc;

/// Pavement at height 0 out to `edge` metres from the bus's side (a platform's edge: the
/// ground then drops 0.9 m), and a wall where `set_wall` puts one.
struct Stop {
    /// The bus's side line: its position and its right-hand unit vector.
    bus: (DVec3, DVec3),
    heading: f64,
    edge: f64,
    collision: Arc<CollisionWorld>,
    parked: Arc<Vec<Obb>>,
    objects: crate::world_data::ObjectPlaces,
}

impl Stop {
    fn new(bus: &PlayerBusView) -> Stop {
        let h = bus.heading.to_radians();
        Stop {
            bus: (bus.position, DVec3::new(h.cos(), -h.sin(), 0.0)),
            heading: h,
            edge: 100.0,
            collision: Arc::default(),
            parked: Arc::default(),
            objects: Default::default(),
        }
    }

    /// A wall along the bus, `off` metres out from its centre line.
    fn set_wall(&mut self, off: f64) {
        let (pos, right) = self.bus;
        let at = pos + right * off;
        let mut c = CollisionWorld::default();
        c.add(Obb {
            center: at.truncate(),
            half: glam::DVec2::new(0.1, 40.0),
            heading: self.heading,
            z0: -1.0,
            z1: 3.0,
            velocity: glam::DVec2::ZERO,
            mass: 0.0,
            pole: None,
            id: 1,
        });
        self.collision = Arc::new(c);
    }
}

impl World for Stop {
    fn root(&self) -> &Path {
        Path::new("/nonexistent")
    }
    fn map_dir(&self) -> &Path {
        self.root()
    }
    fn walk_height(&self, x: f64, y: f64) -> Option<f64> {
        let (pos, right) = self.bus;
        let out = (DVec3::new(x, y, 0.0) - pos)
            .truncate()
            .dot(right.truncate())
            .abs();
        Some(if out <= self.edge { 0.0 } else { -0.9 })
    }
    fn walk_height_near(&self, x: f64, y: f64, _: f64) -> Option<f64> {
        self.walk_height(x, y)
    }
    fn has_ground(&self, _: f64, _: f64) -> bool {
        true
    }
    fn stop_exit_weight(&self, _: i64) -> f32 {
        0.5
    }
    fn stop_enter(&self, _: i64) -> (f32, f32) {
        (1.0, 0.0)
    }
    fn stop_side(&self, _: i64) -> f32 {
        1.0
    }
    fn stop_length(&self, _: i64) -> f32 {
        30.0
    }
    fn bus_stops(&self) -> &[(i64, DVec3, f64, String)] {
        &[]
    }
    fn waiting_places(&self) -> &[crate::world_data::WaitingPlace] {
        &[]
    }
    fn object_positions(&self) -> &crate::world_data::ObjectPlaces {
        &self.objects
    }
    fn collision(&self) -> &Arc<CollisionWorld> {
        &self.collision
    }
    fn parked_boxes(&self) -> &Arc<Vec<Obb>> {
        &self.parked
    }
    fn tiles_generation(&self) -> u64 {
        0
    }
}

/// A stop with the people waiting there, the horns heard and the bus that honks.
struct Honking {
    people: PeopleSim,
    world: Stop,
    horns: HornEvents,
    view: PlayerBusView,
}

impl Honking {
    /// The bus `key` (2.5 m wide, 12 m long) honked `count` times so far.
    fn press(&mut self, key: u64, count: u32) {
        let press = HornPress {
            key,
            position: self.view.position,
            heading: self.view.heading,
            bounding_box: HornPress::outline(None),
        };
        self.horns.note_count(count, press);
    }

    fn step(&mut self, secs: f64) {
        self.people.time += secs;
        self.people.make_room(&self.world, Some(&self.horns));
    }

    fn room(&self, i: usize) -> Option<make_room::Room> {
        self.people.pax(i).unwrap().kerb_room
    }

    /// Presses on bus `key` from `from` up, until passenger 0 steps back (at most six).
    fn honk_until_room(&mut self, key: u64, from: u32) -> u32 {
        for n in from..from + 6 {
            self.press(key, n);
            self.step(0.1);
            if self.room(0).is_some() {
                return n;
            }
        }
        panic!("six honks and no step back");
    }
}

/// A waiting passenger `out` metres from the player's bus's centre line, on its right.
fn waiting(tag: &str, out: f64) -> (Honking, DVec3) {
    let (mut people, view) = super::destination_tests::setup(tag);
    let h = view.heading.to_radians();
    let home = view.position + DVec3::new(h.cos(), -h.sin(), 0.0) * out;
    let p = people.pax_mut(0).unwrap();
    p.pos = home;
    p.st = 0;
    p.pax_state = 0.0;
    let world = Stop::new(&view);
    let mut s = Honking {
        people,
        world,
        horns: HornEvents::default(),
        view,
    };
    // (the bus is seen before its first press: that is no honk)
    s.press(1, 0);
    s.step(0.1);
    (s, home)
}

#[test]
fn a_change_of_bus_is_no_honk_but_a_press_on_either_is() {
    let (mut s, _) = waiting("make_room_change_bus", 3.0);
    // honks in bus A, then they walk back after the ten seconds
    let a = s.honk_until_room(1, 1);
    for _ in 0..200 {
        s.step(0.1);
    }
    assert!(s.room(0).is_none());
    // to a fresh bus B, then back to A: A(n) -> B(0) -> A(n), no honk
    s.press(2, 0);
    s.step(0.1);
    s.press(1, a);
    s.step(0.1);
    assert!(s.room(0).is_none(), "going back to A is no honk");
    // a press on B counts, and one on A again
    s.honk_until_room(2, 1);
    for _ in 0..200 {
        s.step(0.1);
    }
    s.honk_until_room(1, a + 1);
}

#[test]
fn honks_move_them_back_up_to_the_limit_and_they_return_after_a_while() {
    let (mut s, home) = waiting("make_room_honks", 3.0);
    s.step(0.1);
    assert!(s.room(0).is_none(), "no honk, no step");
    for n in 1..=6 {
        s.press(1, n);
        s.step(0.1);
    }
    // walk to where they mean to stand, walking as they go
    s.step(0.1);
    let p = s.people.pax(0).unwrap();
    assert!(p.pax_state == 1.0 && p.speed > 0.0, "walking");
    assert!(
        s.room(0).unwrap().walked() > 0.0,
        "the walk animation is fed"
    );
    for _ in 0..40 {
        s.step(0.1);
    }
    let away = (s.people.pax(0).unwrap().pos - home).truncate().length();
    assert!(away > 0.4 && away <= 2.0 + 1e-6, "stepped back {away} m");
    // ten seconds after the last honk they walk back to their place
    for _ in 0..200 {
        s.step(0.1);
    }
    let p = s.people.pax(0).unwrap();
    assert!(p.kerb_room.is_none());
    assert!((p.pos - home).truncate().length() < 1e-6);
}

/// No room behind them - a wall right behind, or the edge of a narrow platform - and
/// nobody steps back; a wall a metre behind, and they step back short of it.
#[test]
fn nobody_steps_into_a_wall_or_off_a_platform() {
    for (what, set) in [
        ("wall", (|w: &mut Stop| w.set_wall(3.2)) as fn(&mut Stop)),
        ("edge", |w: &mut Stop| w.edge = 3.1),
    ] {
        let (mut s, home) = waiting(&format!("make_room_{what}"), 3.0);
        set(&mut s.world);
        for n in 1..=6 {
            s.press(1, n);
            s.step(0.1);
        }
        assert!(
            s.room(0).is_none(),
            "{what}: no room behind, nobody stepped back"
        );
        assert!((s.people.pax(0).unwrap().pos - home).length() < 1e-9);
    }
    let (mut s, home) = waiting("make_room_wall_back", 3.0);
    s.world.set_wall(4.1);
    for n in 1..=6 {
        s.press(1, n);
        s.step(0.1);
    }
    for _ in 0..40 {
        s.step(0.1);
    }
    let away = (s.people.pax(0).unwrap().pos - home).truncate().length();
    assert!(away > 0.2 && away < 1.1, "short of the wall: {away} m");
}

/// A passenger 5.75 m from a 2.5 m wide bus's side (7 m from its middle) hears the honk.
#[test]
fn the_reach_is_measured_from_the_bus_side() {
    let (mut s, _) = waiting("make_room_side", 1.25 + 5.75);
    s.honk_until_room(1, 1);
    let (mut s, _) = waiting("make_room_far", 1.25 + 6.5);
    for n in 1..=6 {
        s.press(1, n);
        s.step(0.1);
    }
    assert!(s.room(0).is_none(), "6.5 m from the side is too far");
}

/// A LAN player's horn, heard as it starts, moves the people waiting beside their bus.
#[test]
fn a_lan_players_horn_makes_room_too() {
    let (mut s, _) = waiting("make_room_lan", 3.0);
    let press = HornPress {
        key: HornEvents::remote_key(4),
        position: s.view.position,
        heading: s.view.heading,
        bounding_box: HornPress::outline(None),
    };
    s.horns.note_sounding(false, press);
    for _ in 0..6 {
        s.horns.note_sounding(true, press);
        s.step(0.1);
        s.horns.note_sounding(false, press);
        s.step(0.1);
    }
    assert!(s.room(0).is_some());
}

#[test]
fn a_passenger_boarding_is_left_alone() {
    let (mut s, _) = waiting("make_room_boarding", 3.0);
    for n in 1..=6 {
        s.press(1, n);
        s.step(0.1);
    }
    s.people.pax_mut(0).unwrap().task = Task::ToBus;
    s.step(0.1);
    assert!(s.room(0).is_none());
}

/// A crowd at the stop: `beside` waiting passengers along the bus's right side, within reach
/// of the horn, and `others` waiting farther off, for the people pool `make_room` walks.
fn crowd(tag: &str, beside: usize, others: usize) -> (Honking, Vec<DVec3>) {
    let (mut s, _) = waiting(tag, 3.0);
    let h = s.view.heading.to_radians();
    let (fwd, right) = (
        DVec3::new(h.sin(), h.cos(), 0.0),
        DVec3::new(h.cos(), -h.sin(), 0.0),
    );
    for k in 1..beside + others {
        let (mut more, _) = super::destination_tests::setup(&format!("{tag}_{k}"));
        s.people.people.push(more.people.pop().unwrap());
    }
    let mut homes = Vec::new();
    for i in 0..s.people.people.len() {
        let at = if i < beside {
            let (row, col) = (i % 4, i / 4);
            s.view.position + right * (1.5 + row as f64) + fwd * (col as f64 * 0.7 - 8.0)
        } else {
            s.view.position + right * 40.0 + fwd * (i as f64 * 0.5)
        };
        let p = s.people.pax_mut(i).unwrap();
        (p.pos, p.st, p.pax_state) = (at, 0, 0.0);
        homes.push(at);
    }
    (s, homes)
}

/// A crowded stop exercises the whole path: most of the people beside the bus step back
/// over six honks, those farther off are left alone, and all of them are back in their
/// places once the horn has been quiet for a while. Prints the cost of a people step with
/// the crowd stepping back (run with `--release -- --nocapture` for the figure).
#[test]
fn a_crowd_steps_back_and_returns() {
    let (beside, others) = (24, 76);
    let (mut s, homes) = crowd("make_room_crowd", beside, others);
    let mut spent = std::time::Duration::ZERO;
    let mut steps = 0;
    for n in 1..=6 {
        s.press(1, n);
        for _ in 0..10 {
            let t = std::time::Instant::now();
            s.step(0.1);
            spent += t.elapsed();
            steps += 1;
        }
    }
    let back = (0..beside).filter(|&i| s.room(i).is_some()).count();
    assert!(back * 4 >= beside * 3, "{back} of {beside} stepped back");
    assert_eq!(s.people.rooms, back);
    for i in beside..beside + others {
        assert!(s.room(i).is_none(), "{i} is not beside the bus");
        assert!(
            (s.people.pax(i).unwrap().pos - homes[i])
                .truncate()
                .length()
                < 1e-9
        );
    }
    for _ in 0..200 {
        let t = std::time::Instant::now();
        s.step(0.1);
        spent += t.elapsed();
        steps += 1;
    }
    for (i, home) in homes.iter().enumerate() {
        let p = s.people.pax(i).unwrap();
        assert!(p.kerb_room.is_none(), "{i} still away");
        assert!(
            (p.pos - *home).truncate().length() < 1e-6,
            "{i} not back in place"
        );
    }
    assert_eq!(s.people.rooms, 0);
    eprintln!(
        "make_room with {back} of {} people stepping back and returning: {:.2} µs a step over {steps} steps",
        beside + others,
        spent.as_secs_f64() * 1e6 / steps as f64
    );
}
