//! Standing riders and somebody on the way to a door (#4987): they step aside only when
//! asked to by the setting and where there is room, and are back at their place afterwards.
use super::aisle_room::in_section;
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

/// Somebody crossing the bus to a door beside its rear end: a rider there steps forward, not
/// through the end wall, and stays where a seat leaves no room forward either.
#[test]
fn a_rider_at_the_end_wall_does_not_step_through_it() {
    for (dir, seat_ahead) in [(0.0, false), (0.5, false), (0.0, true)] {
        let mut a = Aisle::new(&format!("aisle-end-{dir}-{seat_ahead}"), 0.0);
        let home = DVec3::new(0.0, -5.5, 0.5);
        a.home = home;
        a.people.pax_mut(0).unwrap().pos = home;
        let place = a.people.pax(0).unwrap().seat.unwrap();
        let cabin = Arc::get_mut(&mut a.buses[0].cabin).unwrap();
        cabin.seats[place].pos = home.as_vec3();
        if seat_ahead {
            let mut seat = cabin.seats[0].clone();
            seat.seated = true;
            seat.pos = Vec3::new(0.0, -4.9, 0.9);
            cabin.seats.push(seat);
        }
        // (straight across the bus, or aslant: 4 cm in front of the rider's middle, whose
        // own side of the way is therefore the one of the wall)
        let way = DVec2::new(1.0, dir).normalize();
        let from = home.truncate() - way * 0.9 + DVec2::new(-way.y, way.x) * 0.04;
        let leaver = a.people.pax_mut(1).unwrap();
        leaver.pt = None;
        leaver.pos = from.extend(0.5);
        leaver.yaw = way.x.atan2(way.y);
        a.people.aisle_room = true;
        a.step(2.0);
        let at = a.rider().pos;
        if seat_ahead {
            assert_eq!(at, home, "no room on either side");
        } else {
            assert!(at.y > home.y + 0.3, "forward, off the wall: {at}");
        }
    }
}

/// In the rear section of an articulated bus the section's own ends count.
#[test]
fn the_rear_section_has_its_own_walls() {
    let mut bus = player_bus("aisle-rear");
    bus.trailers.push(PartFrame {
        pos: DVec3::ZERO,
        rot: Mat4::IDENTITY,
        heading: 0.0,
        offset: Vec3::new(0.0, -10.0, 0.0),
        joint_y: -6.0,
        step: false,
        half: DVec2::new(1.25, 3.5),
        centre: DVec2::ZERO,
    });
    let home = DVec3::new(0.0, -12.0, 0.5);
    assert!(in_section(&bus, home, DVec2::new(0.0, -13.1)));
    assert!(!in_section(&bus, home, DVec2::new(0.0, -13.3)));
    assert!(!in_section(&bus, home, DVec2::new(1.0, -12.0)));
    let front = DVec3::new(0.0, 5.0, 0.5);
    assert!(!in_section(&bus, front, DVec2::new(0.0, 5.8)));
}
