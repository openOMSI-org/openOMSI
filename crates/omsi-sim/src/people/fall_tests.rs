use super::fall::{CHANCE, Fall, MOST, way_down};
use super::ticket_hook_tests::{boarding, human_type, player_bus};
use super::*;
use crate::ai_traffic::autopilot::at_the_doors;

/// The player's bus with `n` riders on their feet, in a bend to the right.
fn standing(tag: &str, n: u32) -> PeopleSim {
    let ty = human_type(tag);
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.time = 10.0;
    h.comfort.slow_lat = 3.5;
    h.people = (0..n)
        .map(|id| boarding(&ty, id, Task::SittingInBus))
        .collect();
    for i in 0..h.people.len() {
        let p = h.pax_mut(i).unwrap();
        (p.bus, p.inside) = (Some(BusId::Player), Some(BusId::Player));
        p.pos = DVec3::Z * 0.5;
    }
    h
}

/// The player's bus, empty but for `seats`.
fn bus(tag: &str, seats: &[(f32, f32)]) -> BusNow {
    let mut b = player_bus(tag);
    (b.half, b.centre) = (DVec2::new(1.25, 6.0), DVec2::ZERO);
    let cabin = Arc::get_mut(&mut b.cabin).unwrap();
    let one = cabin.seats[0].clone();
    cabin.seats = seats
        .iter()
        .map(|(x, y)| Seat {
            pos: Vec3::new(*x, *y, 0.9),
            floor: Vec3::new(*x, *y, 0.5),
            seated: true,
            ..one.clone()
        })
        .collect();
    b
}

#[test]
fn they_go_down_where_the_floor_is_free() {
    let (at, right) = (DVec3::Z * 0.5, DVec2::X);
    assert_eq!(
        way_down(&bus("fall-free", &[]), at, DVec2::Y),
        Some(DVec2::Y)
    );
    // in the aisle a bend throws them along it, not into the seats beside
    let rows: Vec<(f32, f32)> = (-3..=3)
        .flat_map(|k| [(-0.55, k as f32 * 0.7), (0.55, k as f32 * 0.7)])
        .collect();
    let along = way_down(&bus("fall-aisle", &rows), at, right).unwrap();
    assert!(along.x.abs() < 0.2 && along.y.abs() > 0.9, "{along}");
    // nor where nobody walks or stands: something is there
    let along = way_down(&bus("fall-wall", &[]), at, right).unwrap();
    assert!(along.x.abs() < 0.3, "{along}");
    // hemmed in, they stay on their feet
    let round = [(0.0, 0.8), (0.0, -0.8), (0.8, 0.0), (-0.8, 0.0)];
    assert_eq!(way_down(&bus("fall-round", &round), at, right), None);
}

#[test]
fn nobody_falls_on_the_stairs_or_over_the_well_of_a_double_decker() {
    let mut b = bus(
        "fall-decks",
        &[(0.0, 0.8), (0.0, -0.8), (0.8, 0.0), (-0.8, 0.0)],
    );
    let cabin = Arc::get_mut(&mut b.cabin).unwrap();
    // the lower deck along the bus, the stairs up from its middle, the upper deck behind them
    let points = [(3.0, 0.5), (0.0, 0.5), (-2.0, 2.5), (-5.0, 2.5)];
    cabin.graph.points = points.map(|(y, z)| Vec3::new(0.0, y, z)).to_vec();
    cabin.links = vec![(0, 1, false), (1, 2, false), (2, 3, false)];
    let way = |y: f64, z: f64, dir| way_down(&b, DVec3::new(0.0, y, z), dir);
    for dir in [DVec2::Y, -DVec2::Y, DVec2::X] {
        assert_eq!(way(-1.0, 1.5, dir), None, "on the stairs");
    }
    // upstairs the seats below are in nobody's way, and the lower floor is not theirs
    assert_eq!(way(-3.0, 2.5, -DVec2::Y), Some(-DVec2::Y));
    assert_eq!(way(-2.2, 2.5, DVec2::Y), None);
}

fn fallen(h: &PeopleSim) -> usize {
    (0..h.people.len())
        .filter(|i| h.pax(*i).unwrap().fall.is_some())
        .count()
}

#[test]
fn a_few_of_those_on_their_feet_fall_and_cry_out() {
    let mut h = standing("fall-few", 10);
    let b = bus("fall-few-bus", &[]);
    let (mut falls, bends) = (0, 2000);
    for _ in 0..bends {
        h.throw_riders(&b);
        let n = fallen(&h);
        assert!(n <= MOST);
        assert_eq!(h.take_cries().len(), n);
        falls += n;
        for i in 0..10 {
            h.pax_mut(i).unwrap().fall = None;
        }
    }
    let share = falls as f64 / (10.0 * bends as f64);
    assert!((CHANCE * 0.8..CHANCE * 1.1).contains(&share), "{share}");
}

#[test]
fn a_full_bus_never_goes_down_together() {
    let mut h = standing("fall-most", 100);
    let b = bus("fall-most-bus", &[]);
    for _ in 0..50 {
        h.throw_riders(&b);
    }
    assert_eq!(fallen(&h), MOST);
}

#[test]
fn who_sits_or_has_a_wheelchair_does_not_fall_and_nobody_cries_with_the_voices_off() {
    let mut h = standing("fall-sit", 1000);
    let b = bus("fall-sit-bus", &[]);
    for i in 0..500 {
        h.pax_mut(i).unwrap().pax_state = 2.0;
        h.people[500 + i].carry = Carry::Wheelchair;
    }
    h.throw_riders(&b);
    assert_eq!(fallen(&h), 0);
    let mut h = standing("fall-mute", 1000);
    let b = bus("fall-mute-bus", &[]);
    h.voices = 1;
    h.throw_riders(&b);
    assert!(fallen(&h) > 0 && h.cries.is_empty());
}

#[test]
fn they_go_the_way_they_are_thrown_and_get_up_again() {
    let mut h = standing("fall-up", 1);
    // onto the hands facing that way, onto the back facing the rear
    let f = Fall::new(h.time, DVec2::Y, 0.5);
    let (ahead, rear) = (f.tumble(0.1), f.tumble(std::f64::consts::PI));
    assert!(!ahead.back && (ahead.turn + 5.7).abs() < 0.1, "{ahead:?}");
    assert!(rear.back && rear.turn.abs() < 0.1, "{rear:?}");
    assert!(!at_the_doors(&h));
    h.pax_mut(0).unwrap().fall = Some(f);
    let mut last = 0.0;
    while h.on_the_floor(0) {
        assert!(at_the_doors(&h), "the autopilot drives on");
        let at = h.pax(0).unwrap().fall.unwrap().tumble(0.0).at;
        assert!(at >= last && at < 3.0);
        last = at;
        h.time += 0.02;
    }
    assert!(last > 2.9 && h.time < 16.0 && fallen(&h) == 0);
}
