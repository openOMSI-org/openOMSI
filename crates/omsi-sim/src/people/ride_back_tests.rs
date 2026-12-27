//! Riders who stay aboard at the last stop for the player's next trip.
use super::*;

fn trip(name: &str, departure: f64, stops: &[(i64, &str)]) -> DutyTrip {
    DutyTrip {
        name: name.into(),
        departure,
        terminus: stops.last().unwrap().1.into(),
        public: true,
        stops: (stops.iter())
            .map(|(id, name)| (*id, name.to_string(), true))
            .collect(),
        previous_terminus: None,
        previous_end: None,
        next_trip: None,
    }
}

/// Out by five stops to the Harbour and back; the person of `setup` waits at stop 42.
fn duty(at: &str) -> Arc<DutyTrip> {
    let names = ["Market", "School", "Church", "Mill", "Harbour"];
    let out: Vec<_> = (names.iter().enumerate())
        .map(|(k, n)| (if *n == at { 42 } else { 100 + k as i64 }, *n))
        .collect();
    let back: Vec<_> = (names.iter().rev().enumerate())
        .map(|(k, n)| (200 + k as i64, *n))
        .collect();
    let mut trip_out = trip("out", 0.0, &out);
    trip_out.next_trip = Some(Arc::new(trip("back", 600.0, &back)));
    Arc::new(trip_out)
}

fn waiting(tag: &str, at: &str, next: usize) -> (PeopleSim, BusNow) {
    let (mut h, mut bus) = pax_stops::brt_tests::setup(tag, None);
    bus.id = BusId::Player;
    bus.terminus = Some("Harbour".into());
    bus.served = None;
    bus.next_stop = None;
    h.stops.get_mut(&42).unwrap().name = at.into();
    h.duty = Some((duty(at), next, false));
    h.ride_back = true;
    let pax = h.pax_mut(0).unwrap();
    pax.bus = Some(BusId::Player);
    pax.dest = Some("Harbour".into());
    (h, bus)
}

/// How many of 400 people getting in ride back, and where to.
fn riding_back(h: &mut PeopleSim) -> (usize, HashSet<String>) {
    let world = crate::world_data::WorldData::default();
    let (mut n, mut to) = (0, HashSet::new());
    for _ in 0..400 {
        let pax = h.pax_mut(0).unwrap();
        (pax.rides_back, pax.dest) = (None, Some("Harbour".into()));
        h.maybe_ride_back(0, BusId::Player, &world);
        let pax = h.pax(0).unwrap();
        if pax.rides_back.is_some() {
            n += 1;
            to.insert(pax.dest.clone().unwrap());
        } else {
            assert_eq!(pax.dest.as_deref(), Some("Harbour"));
        }
    }
    (n, to)
}

#[test]
fn some_who_get_in_near_the_end_go_to_a_stop_of_the_way_back() {
    let (mut h, _) = waiting("ride-back-some", "Church", 2);
    let (n, to) = riding_back(&mut h);
    assert!((60..140).contains(&n), "about one in four: {n}");
    // not the stops still ahead on the way out, nor the one they got in at
    assert_eq!(to, HashSet::from(["Market".into(), "School".into()]));

    h.ride_back = false;
    assert_eq!(riding_back(&mut h).0, 0, "off");
    h.ride_back = true;
    Arc::make_mut(&mut h.duty.as_mut().unwrap().0).next_trip = None;
    assert_eq!(riding_back(&mut h).0, 0, "no trip back");

    let (mut h, _) = waiting("ride-back-same-name", "School", 1);
    Arc::make_mut(&mut h.duty.as_mut().unwrap().0).stops[0].1 = "School".into();
    assert!(riding_back(&mut h).0 > 0, "two stops of one name in a row");

    let (mut h, _) = waiting("ride-back-early", "Market", 0);
    assert_eq!(riding_back(&mut h).0, 0, "too far from the end");
    let (mut h, _) = waiting("ride-back-end", "Harbour", 4);
    assert_eq!(riding_back(&mut h).0, 0, "the last stop itself");
}

/// One frame of a rider of the player's bus standing at stop 42.
fn step(h: &mut PeopleSim, bus: &BusNow) -> Task {
    let world = crate::world_data::WorldData::default();
    let bus_ix = [(BusId::Player, 0)].into_iter().collect();
    let at_stops = h.register_buses(std::slice::from_ref(bus), 0.0);
    assert!(at_stops[&BusId::Player].all_exit);
    h.pax_task(
        0,
        0.1,
        &world,
        std::slice::from_ref(bus),
        &bus_ix,
        &at_stops,
        None,
        &mut false,
        &mut Vec::new(),
    );
    h.pax(0).unwrap().task
}

fn riding(tag: &str) -> (PeopleSim, BusNow) {
    let (mut h, bus) = waiting(tag, "Harbour", 4);
    let back = h.duty.as_ref().unwrap().0.next_trip.clone();
    let pax = h.pax_mut(0).unwrap();
    pax.task = Task::SittingInBus;
    pax.inside = Some(BusId::Player);
    pax.boarded_km = Some(1.0);
    pax.dest = Some("Market".into());
    pax.rides_back = back;
    h.odometer.insert(BusId::Player, 5.0);
    (h, bus)
}

#[test]
fn they_stay_in_at_the_last_stop_until_the_bus_has_left_on_the_way_back() {
    let (mut h, bus) = riding("ride-back-stays");
    h.duty.as_mut().unwrap().2 = true;
    assert_eq!(step(&mut h, &bus), Task::SittingInBus, "trip over");

    let back = h.pax(0).unwrap().rides_back.clone().unwrap();
    h.duty = Some((back.clone(), 0, false));
    assert_eq!(step(&mut h, &bus), Task::SittingInBus, "sign not changed");

    h.duty = Some((back, 1, false));
    assert_eq!(step(&mut h, &bus), Task::SittingInBus, "just left");
    assert!(h.pax(0).unwrap().rides_back.is_none());
    h.odometer.insert(BusId::Player, 5.2);
    assert_eq!(
        step(&mut h, &bus),
        Task::InBusToExit,
        "a rider like any other"
    );
}

#[test]
fn everybody_else_gets_off_and_so_do_they_when_the_way_back_is_off() {
    let (mut h, bus) = riding("ride-back-others");
    h.pax_mut(0).unwrap().rides_back = None;
    assert_eq!(step(&mut h, &bus), Task::InBusToExit);

    let (mut h, mut bus) = riding("ride-back-out-of-service");
    bus.terminus = None;
    assert_eq!(step(&mut h, &bus), Task::InBusToExit, "not in service");

    let (mut h, bus) = riding("ride-back-other-duty");
    h.duty = Some((Arc::new(trip("other", 900.0, &[(1, "Zoo")])), 0, false));
    assert_eq!(step(&mut h, &bus), Task::InBusToExit, "another duty");
}
