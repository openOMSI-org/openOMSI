//! Standing riders and somebody on the way to a door (#4987): they step aside only when
//! asked to by the setting and where there is room, and are back at their place afterwards.
use super::ticket_hook_tests::{boarding, human_type, player_bus};
use super::*;

const DT: f32 = 0.05;

/// A bus with an aisle along its middle: a rider stands at `x`, somebody walks up the aisle
/// towards the rear door.
struct Aisle {
    people: PeopleSim,
    buses: Vec<BusNow>,
    ix: HashMap<BusId, usize>,
    home: DVec3,
}

impl Aisle {
    fn new(tag: &str, x: f32) -> Aisle {
        let mut bus = player_bus(tag);
        let cabin = Arc::get_mut(&mut bus.cabin).expect("the cabin is this test's own");
        let mut stand = cabin.seats[0].clone();
        stand.pos = Vec3::new(x, 1.0, 0.5);
        stand.seated = false;
        stand.rot = 0.0;
        cabin.seats.push(stand);
        let place = cabin.seats.len() - 1;
        let ty = human_type(tag);
        let mut people = PeopleSim::new(Path::new("/nonexistent"), 200);
        people.people = vec![
            boarding(&ty, 1, Task::SittingInBus),
            boarding(&ty, 2, Task::InBusToExit),
        ];
        let home = DVec3::new(x as f64, 1.0, 0.5);
        let rider = people.pax_mut(0).unwrap();
        (rider.inside, rider.seat, rider.pos) = (Some(BusId::Player), Some(place), home);
        let leaver = people.pax_mut(1).unwrap();
        leaver.inside = Some(BusId::Player);
        (leaver.st, leaver.pt) = (5, Some(2));
        leaver.pos = DVec3::new(0.0, 3.5, 0.5);
        Aisle {
            people,
            buses: vec![bus],
            ix: [(BusId::Player, 0)].into_iter().collect(),
            home,
        }
    }

    fn step(&mut self, secs: f32) {
        for _ in 0..(secs / DT).round() as usize {
            self.people.make_aisle_room(DT, &self.buses, &self.ix);
        }
    }

    fn walker_at(&mut self, y: f64) {
        self.people.pax_mut(1).unwrap().pos.y = y;
    }

    fn rider(&self) -> &Pax {
        self.people.pax(0).unwrap()
    }
}

#[test]
fn a_standing_rider_steps_aside_and_back_again() {
    let mut a = Aisle::new("aisle-aside", 0.2);
    a.people.aisle_room = true;
    a.step(1.0);
    assert_eq!(a.rider().pos, a.home, "nobody near yet");
    a.walker_at(2.2);
    a.step(1.0);
    let x = a.rider().pos.x;
    assert!((0.54..0.56).contains(&x), "out of the way: {x}");
    assert_eq!(a.rider().pos.y, a.home.y);
    a.walker_at(-2.0);
    a.step(3.0);
    assert_eq!(a.rider().pos, a.home, "back at their place");
    assert_eq!(a.rider().aside, None);
    assert_eq!(a.rider().pax_state, 0.0);
}

#[test]
fn nobody_steps_aside_with_the_setting_off() {
    let mut a = Aisle::new("aisle-off", 0.2);
    a.walker_at(2.2);
    a.step(1.0);
    assert_eq!(a.rider().pos, a.home);
}

/// Switched off while somebody stands aside: they still go back.
#[test]
fn switched_off_the_riders_return() {
    let mut a = Aisle::new("aisle-switched", 0.2);
    a.people.aisle_room = true;
    a.walker_at(2.2);
    a.step(1.0);
    assert_ne!(a.rider().pos, a.home);
    a.people.aisle_room = false;
    a.step(3.0);
    assert_eq!(a.rider().pos, a.home);
}

/// A seat on one side: the other is taken; seats on both: they stay where they are.
#[test]
fn a_rider_steps_only_where_there_is_room() {
    for (seats, wanted) in [(vec![0.6], -0.55), (vec![0.6, -0.6], 0.02)] {
        let mut a = Aisle::new(&format!("aisle-seats-{}", seats.len()), 0.02);
        let cabin = Arc::get_mut(&mut a.buses[0].cabin).unwrap();
        for x in seats {
            let mut seat = cabin.seats[0].clone();
            seat.seated = true;
            seat.pos = Vec3::new(x, 1.0, 0.9);
            cabin.seats.push(seat);
        }
        a.people.aisle_room = true;
        a.walker_at(2.2);
        a.step(2.0);
        let x = a.rider().pos.x;
        assert!((x - wanted).abs() < 0.01, "{x} for {wanted}");
    }
}

/// A rider who gets off themselves is no longer kept aside.
#[test]
fn a_rider_who_leaves_forgets_the_step() {
    let mut a = Aisle::new("aisle-leaves", 0.2);
    a.people.aisle_room = true;
    a.walker_at(2.2);
    a.step(0.2);
    assert!(a.rider().aside.is_some());
    a.people.pax_mut(0).unwrap().task = Task::InBusToExit;
    a.step(0.1);
    assert_eq!(a.rider().aside, None);
}
