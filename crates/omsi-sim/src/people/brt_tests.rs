//! Synthetic regressions for platform registration and actual boarding targets.
use super::*;

pub(crate) fn setup(name: &str, trailer: Option<f32>) -> (PeopleSim, BusNow) {
    setup_with_cabin(
        name,
        trailer,
        "[entry]\n0\n[entry]\n1\n{noticketsale}\n[entry]\n2\n{withbutton}\n[exit]\n0\n[exit]\n1\n[passpos]\n0\n0\n1\n0.45\n0\n",
    )
}

fn setup_with_cabin(name: &str, trailer: Option<f32>, cabin: &str) -> (PeopleSim, BusNow) {
    let dir = std::env::temp_dir().join(format!("omsi-brt-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in [
        (
            "paths.cfg",
            "[pathpnt]\n1.1\n4\n0.4\n[pathpnt]\n-1.1\n4\n0.4\n[pathpnt]\n-1.1\n-4\n0.4\n[pathlink]\n0\n1\n[pathlink]\n1\n2\n[pathpnt]\n0\n4\n0.4\n[pathpnt]\n0\n-4\n0.4\n[pathlink]\n1\n3\n[pathlink]\n3\n4\n",
        ),
        ("cabin.cfg", cabin),
        ("person.hum", "[model]\nmodel.cfg\n"),
        ("model.cfg", ""),
    ] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let def = omsi_vehicle::Vehicle {
        path: dir.join("bus.bus"),
        passenger_cabin: Some("cabin.cfg".into()),
        paths: Some("paths.cfg".into()),
        bounding_box: Some([2.5, 9.0, 3.0, 0.0, 0.0, 1.5]),
        ..Default::default()
    };
    let rear = omsi_vehicle::Vehicle {
        coupling_front_character: trailer.map(|kind| [30.0, -10.0, 10.0, kind]),
        ..def.clone()
    };
    let mut parts = vec![(&def, Vec3::ZERO, f32::INFINITY, false)];
    if trailer.is_some() {
        parts.push((&rear, Vec3::new(0.0, -10.0, 0.0), -5.0, false));
    }
    let cabin = Arc::new(Cabin::load_train(&parts).unwrap());
    let ty = Arc::new(HumanType::load(&dir.join("person.hum")).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    let mut pax = Pax::new(1.1, 0.5);
    pax.stop = Some(42);
    pax.bus = Some(BusId::Ai(3));
    pax.pos = DVec3::new(-3.0, 4.0, 0.0);
    h.people.push(Person {
        id: 1,
        ty,
        variant: 0,
        base_variant: 0,
        position: pax.pos,
        heading: 0.0,
        lheading: 0.0,
        place: Place::Ground,
        vel: DVec2::ZERO,
        pace: 1.1,
        activity: Activity::Stand,
        anim: OmsiAnim::default(),
        state: State::Pax(Box::new(pax)),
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
    });
    h.stops.insert(
        42,
        PaxStop {
            name: "Platform".into(),
            alias: String::new(),
            pos: DVec3::new(-4.0, 0.0, 0.0),
            heading: 0.0,
            side: 1,
            gather: DVec3::new(-3.0, 1.0, 0.0),
            spots: Vec::new(),
            taken: Vec::new(),
            enter_max: 1.0,
            enter_min: 0.0,
            length: 30.0,
            lane: None,
            was_near: false,
            near: false,
            out_of_reach: 0.0,
            clock_ms: 0.0,
            want: 0,
            factor: 1.0,
            buses: Vec::new(),
            dests: Vec::new(),
            lines: Vec::new(),
        },
    );
    let bus = BusNow {
        id: BusId::Ai(3),
        next_stop: Some(RequestStop {
            id: 42,
            name: "Platform".into(),
            alias: String::new(),
            pos: DVec3::new(-4.0, 0.0, 0.0),
        }),
        entry_open: vec![false; cabin.entries.len()],
        exit_open: vec![false; cabin.exits.len()],
        ramp_ready: true,
        ramp_doors_ready: Vec::new(),
        ramp_anchor: None,
        lift_at: None,
        cabin,
        pos: DVec3::ZERO,
        rot: Mat4::IDENTITY,
        heading: 0.0,
        speed: 0.0,
        walk_open: None,
        interior: 0.0,
        air: CabinAir::default(),
        half: DVec2::new(1.25, 6.0),
        centre: DVec2::ZERO,
        accel: DVec2::ZERO,
        trailers: Vec::new(),
        terminus: Some("Elsewhere".into()),
        takes: Takes::Terminus,
        places_off: Vec::new(),
        served: Some(42),
        route: None,
    };
    (h, bus)
}

fn choose(h: &mut PeopleSim, bus: &BusNow) -> usize {
    h.choose_entry(
        0,
        std::slice::from_ref(bus),
        &[(bus.id, 0)].into_iter().collect(),
    );
    h.pax(0)
        .unwrap()
        .door
        .expect("a reachable platform-facing target")
}

#[test]
fn brt_rear_door_boarding_walks_to_the_nearest_door() {
    let (mut h, bus) = setup("rear-boarding", None);
    // By the front-left door, which is shut and has no `{withbutton}`: as OMSI 2 the queue
    // walks back to the door with the button instead.
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, 4.0, 0.0);
    assert_eq!(choose(&mut h, &bus), 2, "off: the door with the button");
    // #4055: on, the door they stand at counts, shut or not, so the nearest one wins.
    h.rear_door_boarding = true;
    assert_eq!(
        choose(&mut h, &bus),
        1,
        "on: the nearest door of their side"
    );
}

#[test]
fn brt_rear_door_boarding_returns_to_an_open_door_when_the_nearest_stays_shut() {
    let (mut h, mut bus) = setup("rear-boarding-fallback", None);
    let world = crate::world_data::WorldData::default();
    let bus_ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
    // The button door is open and the front-left one is not: the queue waits there, so
    // rear door boarding sends nobody to a door that will not open for good.
    bus.entry_open[2] = true;
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, 4.0, 0.0);
    h.rear_door_boarding = true;
    assert_eq!(choose(&mut h, &bus), 1, "the nearest door, still shut");
    h.pax_mut(0).unwrap().door_since = Some(h.time - OTHER_DOOR_AFTER * 0.9);
    assert_eq!(choose(&mut h, &bus), 1, "it may still open on request");
    // `OTHER_DOOR_AFTER` at it, and the open door takes them back.
    h.pax_mut(0).unwrap().door_since = Some(h.time - OTHER_DOOR_AFTER * 1.1);
    assert_eq!(choose(&mut h, &bus), 2, "the open door, after the wait");

    // Multi-tick regression: walking to the open door across multiple ticks preserves
    // the fallback choice without turning back to the closed door.
    for _ in 0..5 {
        h.time += 0.1;
        h.pax_task(
            0,
            0.1,
            &world,
            std::slice::from_ref(&bus),
            &bus_ix,
            &HashMap::new(),
            None,
            &mut false,
            &mut Vec::new(),
        );
        assert_eq!(
            h.pax(0).unwrap().door,
            Some(2),
            "stays directed to open door while walking"
        );
    }
}

/// #5190: the next in the queue does not wait at the shut door all over again.
#[test]
fn brt_rear_door_boarding_the_others_follow_to_the_open_door() {
    let (mut h, mut bus) = setup("rear-boarding-follow", None);
    bus.entry_open[2] = true;
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, 4.0, 0.0);
    h.rear_door_boarding = true;
    assert_eq!(choose(&mut h, &bus), 1, "the nearest door, still shut");
    h.pax_mut(0).unwrap().door_since = Some(h.time - OTHER_DOOR_AFTER * 1.1);
    assert_eq!(choose(&mut h, &bus), 2);
    // the next one, who has not waited anywhere
    let next = |h: &mut PeopleSim| {
        let p = h.pax_mut(0).unwrap();
        p.door_since = None;
        p.door = None;
    };
    next(&mut h);
    assert_eq!(choose(&mut h, &bus), 2, "follows at once");
    bus.entry_open[1] = true;
    next(&mut h);
    assert_eq!(choose(&mut h, &bus), 1, "it opened after all");
    bus.entry_open[1] = false;
    next(&mut h);
    assert_eq!(choose(&mut h, &bus), 1, "and is worth waiting at again");
    // the bus leaves: its doors are tried afresh at the next stop
    h.pax_mut(0).unwrap().door_since = Some(h.time - OTHER_DOOR_AFTER * 1.1);
    assert_eq!(choose(&mut h, &bus), 2);
    next(&mut h);
    bus.speed = 8.0;
    h.register_buses(std::slice::from_ref(&bus), 0.0);
    assert_eq!(choose(&mut h, &bus), 1);
}

#[test]
fn brt_ticket_buyers_preserve_selling_door_when_fallback_triggers_and_noticketsale_door_is_open() {
    let (mut h, mut bus) = setup("rear-boarding-ticket-fallback", None);
    let world = crate::world_data::WorldData::default();
    let bus_ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();

    // Passenger needs to buy a ticket; door 1 is {noticketsale} (open), door 2 is selling (shut)
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    h.rear_door_boarding = true;
    bus.entry_open[1] = true;
    bus.entry_open[2] = false;

    // Initially chooses selling door 2
    assert_eq!(choose(&mut h, &bus), 2, "initial choice is selling door");

    // Timeout triggers fallback, but ticket buyer still avoids {noticketsale} door 1
    h.pax_mut(0).unwrap().door_since = Some(h.time - DOOR_GIVE_UP * 0.6);
    assert_eq!(
        choose(&mut h, &bus),
        2,
        "ticket buyer stays at selling door after fallback"
    );

    // Multi-tick regression: continues targeting selling door over multiple ticks
    for _ in 0..5 {
        h.time += 0.1;
        h.pax_task(
            0,
            0.1,
            &world,
            std::slice::from_ref(&bus),
            &bus_ix,
            &HashMap::new(),
            None,
            &mut false,
            &mut Vec::new(),
        );
        assert_eq!(
            h.pax(0).unwrap().door,
            Some(2),
            "stays directed to selling door despite open noticketsale door"
        );
    }
}

#[test]
fn brt_ticket_buyers_fall_back_to_open_door_when_rear_boarding_is_disabled() {
    let (mut h, mut bus) = setup("rear-boarding-disabled-ticket-fallback", None);

    // Passenger needs to buy a ticket; door 1 is {noticketsale} (open), door 2 is selling (shut)
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    h.rear_door_boarding = false;
    bus.entry_open[1] = true;
    bus.entry_open[2] = false;

    // With rear door boarding off, as Omsi.exe: the shut button door that sells counts
    assert_eq!(choose(&mut h, &bus), 2, "waits at the selling button door");
    // and without its button they fall back to the open {noticketsale} door
    Arc::get_mut(&mut bus.cabin).unwrap().entries[2].button = false;
    assert_eq!(
        choose(&mut h, &bus),
        1,
        "falls back to open door when rear boarding is disabled"
    );
}

#[test]
fn brt_rear_door_boarding_leaves_a_shut_button_door_after_the_wait() {
    let (mut h, mut bus) = setup("rear-boarding-button-fallback", None);
    bus.entry_open[1] = true;
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, -4.0, 0.0);
    h.rear_door_boarding = true;
    assert_eq!(choose(&mut h, &bus), 2, "the nearest door has a button");
    h.pax_mut(0).unwrap().door_since = Some(h.time - DOOR_GIVE_UP * 0.6);
    assert_eq!(choose(&mut h, &bus), 1, "the open door, after the wait");
}

#[test]
fn brt_side_configuration_respects_both_traffic_hands() {
    for left in [false, true] {
        let kerb = if left { -1.0 } else { 1.0 };
        // The stop box may lie on the centreline or the opposite side; metadata wins.
        for x in [-4.0, 0.0, 4.0] {
            assert_eq!(boarding_side(0, left, x), Some(kerb));
            assert_eq!(boarding_side(1, left, x), Some(-kerb));
        }
        assert_eq!(boarding_side(2, left, -3.0), Some(-1.0));
        assert_eq!(boarding_side(2, left, 3.0), Some(1.0));
        assert_eq!(boarding_side(2, left, 0.0), None);
        assert_eq!(boarding_side(2, left, f32::NAN), None);
    }
}

#[test]
fn brt_shut_left_doors_keep_a_target_and_ignore_an_open_right_door() {
    let (mut h, mut bus) = setup("shut", None);
    // Closed button door is worth walking to even when the opposite side is open.
    bus.entry_open[0] = true;
    assert_eq!(choose(&mut h, &bus), 2);
    bus.entry_open[1] = true;
    assert_eq!(choose(&mut h, &bus), 1);
    // Ticket buyers prefer the selling left door, preserving vehicle flags.
    bus.entry_open[2] = true;
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    assert_eq!(choose(&mut h, &bus), 2);
    // Without buttons or open doors, retain a valid left target (slot 0 is filtered).
    Arc::get_mut(&mut bus.cabin).unwrap().entries[2].button = false;
    bus.entry_open.fill(false);
    assert_eq!(choose(&mut h, &bus), 2);
    assert!(h.pax(0).unwrap().target.x < 0.0);
}

#[test]
fn brt_two_sided_stop_uses_the_passengers_side_with_a_centreline_box() {
    let (mut h, bus) = setup("two-sides", None);
    h.stops.get_mut(&42).unwrap().side = 2;
    h.stops.get_mut(&42).unwrap().pos = DVec3::ZERO;
    assert_ne!(choose(&mut h, &bus), 0);
    h.pax_mut(0).unwrap().pos.x = 3.0;
    assert_eq!(choose(&mut h, &bus), 0);
}

fn wait_at_first_duty_stop(h: &mut PeopleSim, bus: &mut BusNow) {
    bus.id = BusId::Player;
    bus.served = None;
    bus.pos = h.stops[&42].pos - DVec3::Y * 7.;
    bus.takes = Takes::Duty {
        trip: Arc::new(DutyTrip {
            name: "Outbound".into(),
            departure: 0.,
            terminus: "Elsewhere".into(),
            public: true,
            stops: vec![
                (42, "Platform".into(), true),
                (43, "Elsewhere".into(), true),
            ],
            previous_terminus: None,
            previous_end: None,
            next_trip: None,
        }),
        next: 0,
        done: false,
    };
    let p = h.pax_mut(0).unwrap();
    p.bus = None;
    p.task = Task::WaitingForBus;
}

#[test]
fn riders_wait_for_boarding_when_the_stand_is_inside_the_first_stop_box() {
    let (mut h, mut bus) = setup("origin-stand", None);
    wait_at_first_duty_stop(&mut h, &mut bus);
    let world = crate::world_data::WorldData::default();
    let ix = [(bus.id, 0)].into_iter().collect();
    for open in [false, true] {
        bus.entry_open.fill(open);
        let buses = std::slice::from_ref(&bus);
        let at = h.register_buses(buses, 0.);
        assert!(h.in_stop_box(42, bus.id));
        h.pax_task(
            0,
            0.05,
            &world,
            buses,
            &ix,
            &at,
            None,
            &mut false,
            &mut Vec::new(),
        );
        assert_eq!(h.pax(0).unwrap().task == Task::ToBus, open);
    }
}

#[test]
fn first_duty_stop_accepts_an_open_exit_only_rear_door_when_enabled() {
    use crate::people::entry_doors::EntryDoors;
    let world = crate::world_data::WorldData::default();
    let mut walking = Vec::new();
    for (rear, doors, open, speed) in [
        (false, EntryDoors::AsBus, true, 0.),
        (true, EntryDoors::AsBus, false, 0.),
        (false, EntryDoors::Last, false, 0.),
        (true, EntryDoors::AsBus, true, 1.),
        (false, EntryDoors::Last, true, 1.),
        (true, EntryDoors::AsBus, true, 0.),
        (false, EntryDoors::Last, true, 0.),
    ] {
        let (mut h, mut bus) = setup_with_cabin(
            "origin-rear",
            None,
            "[entry]\n1\n[exit]\n2\n[passpos]\n0\n0\n1\n0.45\n0\n",
        );
        wait_at_first_duty_stop(&mut h, &mut bus);
        h.rear_door_boarding = rear;
        h.entry_doors = doors;
        h.board_when_stopped = true;
        h.board_at_standstill = true;
        bus.exit_open[0] = open;
        bus.speed = speed;
        let ix = [(bus.id, 0)].into_iter().collect();
        let buses = std::slice::from_ref(&bus);
        let at = h.register_buses(buses, 0.);
        assert!(h.in_stop_box(42, bus.id));
        h.pax_task(
            0,
            0.05,
            &world,
            buses,
            &ix,
            &at,
            None,
            &mut false,
            &mut Vec::new(),
        );
        walking.push(h.pax(0).unwrap().task == Task::ToBus);
    }
    assert_eq!(walking, [false, false, false, false, false, true, true]);
}

#[test]
fn a_rider_gets_off_at_the_players_planned_platform_beside_another_one() {
    let (mut h, mut bus) = setup("player-platform", None);
    let world = crate::world_data::WorldData::default();
    bus.id = BusId::Player;
    bus.served = None;
    bus.terminus = Some("Terminus".into());
    h.set_player_next_stop(Some((42, "Platform", Some(h.stops[&42].pos))));
    bus.exit_open.fill(true);
    let other = h.build_pax_stop(&world, None, 99, DVec3::Y * 15.0, 0.0, "Neighbour");
    h.stops.insert(99, other);
    let p = h.pax_mut(0).unwrap();
    p.bus = Some(bus.id);
    p.inside = Some(bus.id);
    p.task = Task::SittingInBus;
    p.dest = Some("Platform".into());
    p.seat = Some(0);
    p.pos = bus.cabin.seats[0].pos.as_dvec3();
    let ix = [(bus.id, 0)].into_iter().collect();
    let buses = std::slice::from_ref(&bus);
    let at = h.register_buses(buses, 0.0);
    assert_eq!(at[&bus.id].next, Some(42));
    for _ in 0..600 {
        h.time += 0.05;
        h.pax_frame(
            0.05,
            &world,
            buses,
            &ix,
            &at,
            None,
            &mut false,
            &mut Vec::new(),
        );
        if h.pax(0).is_none_or(|p| p.inside.is_none()) {
            break;
        }
    }
    assert!(
        h.pax(0).is_none_or(|p| p.inside.is_none()),
        "rider stayed aboard"
    );
    h.set_player_next_stop(None);
    bus.exit_open.fill(false);
    let buses = std::slice::from_ref(&bus);
    let at = h.register_buses(buses, 0.0);
    assert_eq!(
        at[&bus.id].next,
        Some(99),
        "without a duty the fallback still works"
    );
}

#[test]
fn brt_served_platform_is_registered_without_serving_its_neighbour() {
    let (mut h, bus) = setup("register", None);
    let mut other = h.stops.remove(&42).unwrap();
    // Opposite-facing stop object is still the exact scheduled berth.
    other.heading = 180.0;
    h.stops.insert(42, other);
    let mut neighbour = h.build_pax_stop(
        &crate::world_data::WorldData::default(),
        None,
        99,
        DVec3::ZERO,
        0.0,
        "Neighbour",
    );
    neighbour.lines.clear();
    h.stops.insert(99, neighbour);
    let reg = h.register_buses(std::slice::from_ref(&bus), 0.0);
    assert_eq!(reg[&bus.id].next, Some(42));
    assert!(h.in_stop_box(42, bus.id));
    assert!(!h.listed_at(99, bus.id));
    let ix = [(bus.id, 0)].into_iter().collect();
    assert_eq!(
        h.bus_for(0, 42, std::slice::from_ref(&bus), &ix),
        Some((bus.id, Fit::Any))
    );
    // A bus without any valid left entry must not attract these passengers.
    let mut bus = bus;
    Arc::get_mut(&mut bus.cabin)
        .unwrap()
        .entries
        .retain(|d| d.side > 0.0);
    assert!(h.bus_for(0, 42, std::slice::from_ref(&bus), &ix).is_none());
}

#[test]
fn brt_disconnected_trailer_keeps_its_own_door_indices() {
    let (mut h, mut bus) = setup("trailer", Some(0.0));
    assert_eq!(bus.cabin.groups, 2);
    h.pax_mut(0).unwrap().seat = Some(1);
    assert!(
        choose(&mut h, &bus) >= 4,
        "use the rear group's left entries"
    );
    // A rotated whole bus keeps local platform side and the same door slot.
    let before = choose(&mut h, &bus);
    bus.rot = Mat4::from_rotation_z(1.2);
    bus.heading = -1.2_f64.to_degrees();
    let local = h.pax(0).unwrap().pos.as_vec3();
    h.pax_mut(0).unwrap().pos = bus.world(local);
    assert_eq!(choose(&mut h, &bus), before);
}

#[test]
fn brt_articulated_rear_uses_its_rotated_frame_at_a_two_sided_platform() {
    let (mut h, mut bus) = setup("articulated", Some(1.0));
    assert_eq!(bus.cabin.groups, 1);
    h.stops.get_mut(&42).unwrap().side = 2;
    bus.trailers.push(PartFrame {
        pos: DVec3::new(0.0, -10.0, 0.0),
        rot: Mat4::from_rotation_z(0.4),
        heading: -0.4_f64.to_degrees(),
        offset: Vec3::new(0.0, -10.0, 0.0),
        joint_y: -5.0,
        step: false,
        half: DVec2::new(1.25, 4.5),
        centre: DVec2::ZERO,
    });
    let position = bus.world(Vec3::new(-3.0, -14.0, 0.0));
    h.pax_mut(0).unwrap().pos = position;
    h.people[0].position = position;
    bus.entry_open.fill(true);
    assert_eq!(
        choose(&mut h, &bus),
        5,
        "nearest left entry in the angled rear"
    );
    h.pax_mut(0).unwrap().pos = bus.world(Vec3::new(3.0, -6.0, 0.0));
    assert_eq!(
        choose(&mut h, &bus),
        3,
        "right rear entry with original request index"
    );
}

#[test]
fn brt_boarding_reservation_respects_script_disabled_seats_and_reachable_groups() {
    let (mut h, mut bus) = setup("reservation", Some(0.0));
    // The trailer has seats but no left entry. Its seats must stay unreserved.
    Arc::get_mut(&mut bus.cabin)
        .unwrap()
        .entries
        .retain(|d| d.group == 0 || d.side > 0.0);
    bus.places_off = vec![true, false];
    h.pax_mut(0).unwrap().task = Task::ToBus;
    h.register_buses(std::slice::from_ref(&bus), 0.0);
    let ix = [(bus.id, 0)].into_iter().collect();
    let world = crate::world_data::WorldData::default();
    h.pax_task(
        0,
        0.1,
        &world,
        std::slice::from_ref(&bus),
        &ix,
        &HashMap::new(),
        None,
        &mut false,
        &mut Vec::new(),
    );
    assert_eq!(
        h.pax(0).unwrap().seat,
        None,
        "do not reserve an unreachable or disabled seat"
    );
    bus.places_off[0] = false;
    h.pax_task(
        0,
        0.1,
        &world,
        std::slice::from_ref(&bus),
        &ix,
        &HashMap::new(),
        None,
        &mut false,
        &mut Vec::new(),
    );
    assert_eq!(h.pax(0).unwrap().seat, Some(0));
    assert_eq!(h.pax(0).unwrap().task, Task::WalkingToBus);
    assert!(bus.cabin.entries[h.pax(0).unwrap().door.unwrap()].side < 0.0);
}

#[test]
fn optional_hailing_is_cosmetic_and_ignores_out_of_service_buses() {
    let (mut h, mut bus) = setup("optional-hail", None);
    h.pax_mut(0).unwrap().task = Task::WaitingForBus;
    h.pax_mut(0).unwrap().line = Some(0);
    h.stops.get_mut(&42).unwrap().lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    bus.pos = DVec3::new(-4.0, -20.0, 0.0);
    bus.speed = 4.0;
    let before = (
        h.people[0].position,
        h.pax(0).unwrap().task,
        h.pax(0).unwrap().bus,
    );
    assert_eq!(
        h.visual_hail_bus(0, std::slice::from_ref(&bus)),
        Some((bus.id, true, bus.pos))
    );
    assert_eq!(
        (
            h.people[0].position,
            h.pax(0).unwrap().task,
            h.pax(0).unwrap().bus
        ),
        before
    );
    // A passenger committed to a bus still hails it while standing at the gather
    // point or a shut door, but not on the way there: turning a walking pose would
    // visibly drag the feet (#4356).
    for task in [Task::ToBus, Task::WalkingToBus] {
        h.pax_mut(0).unwrap().task = task;
        h.pax_mut(0).unwrap().bus = Some(bus.id);
        h.pax_mut(0).unwrap().st = 1;
        assert_eq!(h.visual_hail_bus(0, std::slice::from_ref(&bus)), None);
        for st in [2, 3] {
            h.pax_mut(0).unwrap().st = st;
            assert_eq!(
                h.visual_hail_bus(0, std::slice::from_ref(&bus)),
                Some((bus.id, true, bus.pos))
            );
        }
        h.pax_mut(0).unwrap().bus = None;
        assert_eq!(h.visual_hail_bus(0, std::slice::from_ref(&bus)), None);
        h.pax_mut(0).unwrap().bus = Some(bus.id);
    }
    // A bus that has stopped in the stop still gets the arm, even though its speed
    // no longer marks it as approaching for the full-bus reaction.
    bus.speed = 0.0;
    h.pax_mut(0).unwrap().task = Task::ToBus;
    h.pax_mut(0).unwrap().st = 3;
    assert_eq!(
        h.visual_hail_bus(0, std::slice::from_ref(&bus)),
        Some((bus.id, false, bus.pos))
    );
    bus.speed = 4.0;
    h.pax_mut(0).unwrap().task = Task::WaitingForBus;
    bus.takes = Takes::Nobody;
    assert_eq!(h.visual_hail_bus(0, std::slice::from_ref(&bus)), None);
}

#[test]
fn full_bus_snapshot_counts_standing_and_disabled_places() {
    let (mut h, mut bus) = setup("optional-full", None);
    h.visual_full_bus_reaction = true;
    h.pax_mut(0).unwrap().task = Task::WaitingForBus;
    h.pax_mut(0).unwrap().line = Some(0);
    h.stops.get_mut(&42).unwrap().lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    bus.pos = DVec3::new(-4.0, -20.0, 0.0);
    bus.speed = 4.0;
    let mut standing = bus.cabin.seats[0].clone();
    standing.seated = false;
    standing.height = 0.0;
    Arc::get_mut(&mut bus.cabin).unwrap().seats.push(standing);
    h.seats.insert(bus.id, vec![true, false]);
    h.last_buses = Arc::new(vec![bus.clone()]);
    let mut frame = crate::view_events::PeopleFrame::default();
    h.snapshot_into(&mut frame);
    assert!(
        !frame.people[0].hail_full,
        "a standing place is still available"
    );
    h.seats.get_mut(&bus.id).unwrap()[1] = true;
    h.snapshot_into(&mut frame);
    assert!(frame.people[0].hail_full);
    bus.places_off = vec![false, true];
    h.last_buses = Arc::new(vec![bus.clone()]);
    h.seats.get_mut(&bus.id).unwrap()[1] = false;
    h.snapshot_into(&mut frame);
    assert!(
        frame.people[0].hail_full,
        "script-disabled places do not add capacity"
    );
    bus.places_off = vec![true, true];
    h.last_buses = Arc::new(vec![bus]);
    h.snapshot_into(&mut frame);
    assert!(
        !frame.people[0].hail_full,
        "zero known capacity is not proof of a full bus"
    );
    h.visual_full_bus_reaction = false;
    h.snapshot_into(&mut frame);
    assert!(frame.people[0].hail_target.is_none());
}

#[test]
fn full_bus_detection_respects_all_four_settings_combinations() {
    let (mut h, mut bus) = setup("visual-combinations", None);
    h.pax_mut(0).unwrap().task = Task::WaitingForBus;
    h.pax_mut(0).unwrap().line = Some(0);
    h.stops.get_mut(&42).unwrap().lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    bus.pos = DVec3::new(-4.0, -20.0, 0.0);
    bus.speed = 4.0;
    h.last_buses = Arc::new(vec![bus.clone()]);
    h.seats.insert(bus.id, vec![true; bus.cabin.seats.len()]);
    let mut frame = crate::view_events::PeopleFrame::default();
    for hailing in [false, true] {
        for reaction in [false, true] {
            h.visual_hailing = hailing;
            h.visual_full_bus_reaction = reaction;
            h.snapshot_into(&mut frame);
            let p = &frame.people[0];
            assert_eq!(p.hail_target.is_some(), hailing || reaction);
            assert_eq!(p.hail_full, hailing || reaction);
            assert_eq!(p.hail_signal_enabled, hailing);
            assert_eq!(p.hail_reaction_enabled, reaction);
        }
    }
}

#[test]
fn rhd_bus_with_left_entries_serves_ordinary_kerb_stop() {
    let (mut h, bus) = setup("rhd-bus", None);
    // Convert stop 42 to an ordinary kerb stop (side 0) on right-hand traffic (left = false)
    h.stops.get_mut(&42).unwrap().side = 0;
    // Bus with only left entries (RHD bus)
    let mut rhd_bus = bus;
    Arc::get_mut(&mut rhd_bus.cabin)
        .unwrap()
        .entries
        .retain(|d| d.side < 0.0);
    assert!(!rhd_bus.cabin.entries.is_empty());
    assert!(rhd_bus.cabin.entries.iter().all(|d| d.side < 0.0));

    h.register_buses(std::slice::from_ref(&rhd_bus), 0.0);
    let ix = [(rhd_bus.id, 0)].into_iter().collect();
    assert_eq!(
        h.bus_for(0, 42, std::slice::from_ref(&rhd_bus), &ix),
        Some((rhd_bus.id, Fit::Any)),
        "an RHD bus with only left entries can board at an ordinary kerb stop (#4062)"
    );
}

#[test]
fn only_one_of_the_waiting_group_raises_a_hand() {
    let (mut h, mut bus) = setup("one-hand", None);
    h.visual_hailing = true;
    h.pax_mut(0).unwrap().task = Task::WaitingForBus;
    h.pax_mut(0).unwrap().line = Some(0);
    h.stops.get_mut(&42).unwrap().lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    bus.pos = DVec3::new(-4.0, -20.0, 0.0);
    bus.speed = 4.0;
    h.last_buses = Arc::new(vec![bus]);
    let mut frame = crate::view_events::PeopleFrame::default();
    h.snapshot_into(&mut frame);
    assert!(frame.people[0].hail_signal_enabled);
    let one = frame.people[0].clone();
    let raised = |group: &mut [crate::view_events::PersonFrame],
                  leaders: &mut Vec<(BusId, u32)>| {
        for p in group.iter_mut() {
            p.hail_signal_enabled = true;
        }
        crate::view_events::one_hand_per_bus(group, leaders, Some(false));
        group
            .iter()
            .filter(|p| p.hail_signal_enabled && p.hail_bus.is_some())
            .map(|p| p.id)
            .collect::<Vec<u32>>()
    };
    let mut group: Vec<_> = [7, 3, 9, 2]
        .into_iter()
        .map(|id| crate::view_events::PersonFrame { id, ..one.clone() })
        .collect();
    group[3].facts.activity = crate::human::Activity::Sit;
    let mut other_bus = one.clone();
    other_bus.id = 11;
    other_bus.hail_bus = Some(BusId::Ai(9999));
    assert_ne!(other_bus.hail_bus, one.hail_bus);
    group.push(other_bus);
    let mut leaders = Vec::new();
    assert_eq!(
        raised(&mut group, &mut leaders),
        [3, 11],
        "one hand per bus, never a seated passenger's"
    );
    // A lower id coming into range later does not take the signal over.
    group.push(crate::view_events::PersonFrame {
        id: 1,
        ..one.clone()
    });
    assert_eq!(raised(&mut group, &mut leaders), [3, 11]);
    // Once the one signalling cannot any more, the lowest id left takes over.
    group[1].hail_bus = None;
    assert_eq!(raised(&mut group, &mut leaders), [11, 1]);
    // Nor can somebody with both hands full: the next one does (#5486).
    group[5].carry = crate::people::Carry::Pram;
    assert_eq!(raised(&mut group, &mut leaders), [7, 11]);
    assert!(group.iter().all(|p| p.hail_target.is_some()));
}

/// #4969: with `hail_requests_only` nobody signals where the bus stops anyway.
#[test]
fn people_signal_at_request_stops_only_when_so_set() {
    let (mut h, mut bus) = setup("request-stops", None);
    h.visual_hailing = true;
    h.pax_mut(0).unwrap().task = Task::WaitingForBus;
    h.pax_mut(0).unwrap().line = Some(0);
    h.stops.get_mut(&42).unwrap().lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    bus.pos = DVec3::new(-4.0, -20.0, 0.0);
    bus.speed = 4.0;
    bus.id = BusId::Player;
    h.seats.insert(bus.id, vec![false; bus.cabin.seats.len()]);
    h.last_buses = Arc::new(vec![bus]);
    h.duty = Some((
        Arc::new(DutyTrip {
            name: "trip".into(),
            departure: 60.0,
            terminus: "Elsewhere".into(),
            public: true,
            stops: vec![(42, "Platform".into(), true)],
            previous_terminus: None,
            previous_end: None,
            next_trip: None,
        }),
        0,
        false,
    ));
    let mut frame = crate::view_events::PeopleFrame::default();
    let mut signals = |only: bool, name: &str, anyway: Vec<i64>| {
        h.hail_requests_only = only;
        h.duty_stops_anyway = Some((name.into(), 60.0, anyway));
        h.list_stops_anyway(None);
        h.snapshot_into(&mut frame);
        assert!(frame.people[0].hail_target.is_some(), "the bus is seen");
        frame.people[0].hail_signal_enabled
    };
    assert!(signals(false, "trip", vec![42]), "off: everywhere");
    assert!(!signals(true, "trip", vec![42]), "it stops there anyway");
    assert!(signals(true, "trip", vec![41, 43]), "a request stop");
    assert!(signals(true, "another trip", vec![42]), "not this trip's");
}

/// #4969: that a bus comes in full is seen where it stops anyway too, with signalling on or
/// off: `hail_requests_only` is about the raised hand alone.
#[test]
fn a_full_bus_is_noticed_where_it_stops_anyway() {
    let (mut h, mut bus) = setup("full-anyway", None);
    h.pax_mut(0).unwrap().task = Task::WaitingForBus;
    h.pax_mut(0).unwrap().line = Some(0);
    h.stops.get_mut(&42).unwrap().lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    bus.pos = DVec3::new(-4.0, -20.0, 0.0);
    bus.speed = 4.0;
    h.seats.insert(bus.id, vec![true; bus.cabin.seats.len()]);
    h.stops_anyway.insert(bus.id, vec![42]);
    h.last_buses = Arc::new(vec![bus]);
    h.hail_requests_only = true;
    h.visual_full_bus_reaction = true;
    let mut frame = crate::view_events::PeopleFrame::default();
    for hailing in [false, true] {
        h.visual_hailing = hailing;
        h.snapshot_into(&mut frame);
        let p = &frame.people[0];
        assert!(p.hail_target.is_some() && p.hail_full, "hailing {hailing}");
        assert!(!p.hail_signal_enabled, "hailing {hailing}");
        assert_eq!(
            crate::human::visual_hail_action(
                p.hail_signal_enabled,
                p.hail_reaction_enabled,
                p.hail_full
            ),
            (false, true),
            "hailing {hailing}"
        );
    }
}

/// A bus on its break at the stop is not waved at; the same bus coming to board is (#5006).
#[test]
fn nobody_waves_at_a_bus_on_its_break() {
    let (mut h, mut bus) = resting_setup("resting");
    h.visual_hailing = true;
    h.last_buses = Arc::new(vec![bus.clone()]);
    let mut frame = crate::view_events::PeopleFrame::default();
    let mut signals = |h: &PeopleSim| {
        h.snapshot_into(&mut frame);
        let p = &frame.people[0];
        p.hail_signal_enabled.then_some(p.hail_bus).flatten()
    };
    assert_eq!(signals(&h), Some(bus.id));
    h.resting_buses.insert(bus.id);
    assert_eq!(signals(&h), None, "on its break");
    // another bus of the line coming in behind it is waved at, though it is farther away
    let resting = bus.clone();
    bus.id = BusId::Ai(4);
    bus.pos = DVec3::new(-4.0, -30.0, 0.0);
    bus.speed = 4.0;
    h.last_buses = Arc::new(vec![resting.clone(), bus.clone()]);
    assert_eq!(signals(&h), Some(bus.id), "the one coming in");
    // one who has chosen the bus and stands at its shut door does not wave either
    let p = h.pax_mut(0).unwrap();
    p.task = Task::ToBus;
    p.st = 3;
    p.bus = Some(resting.id);
    assert_eq!(signals(&h), None);
    h.resting_buses.clear();
    assert_eq!(signals(&h), Some(resting.id), "the break is over");
}

/// #5006: that a bus is full is seen on its break too, with signalling on or off: the break
/// is about the raised hand alone.
#[test]
fn a_full_bus_on_its_break_is_seen_to_be_full() {
    let (mut h, bus) = resting_setup("resting-full");
    h.visual_full_bus_reaction = true;
    h.seats.insert(bus.id, vec![true; bus.cabin.seats.len()]);
    h.resting_buses.insert(bus.id);
    h.last_buses = Arc::new(vec![bus]);
    let mut frame = crate::view_events::PeopleFrame::default();
    for hailing in [false, true] {
        h.visual_hailing = hailing;
        h.snapshot_into(&mut frame);
        let p = &frame.people[0];
        assert!(p.hail_target.is_some() && p.hail_full, "hailing {hailing}");
        assert!(!p.hail_signal_enabled, "hailing {hailing}");
        assert!(p.hail_reaction_enabled, "hailing {hailing}");
    }
}

/// #5006: the buses on their break are listed only while signalling is on; switched off, the
/// next step empties the list.
#[test]
fn buses_on_their_break_are_listed_only_with_signalling_on() {
    let (mut h, bus) = resting_setup("resting-listed");
    h.note_rest(bus.id, || panic!("not asked with signalling off"));
    assert!(h.resting_buses.is_empty());
    h.visual_hailing = true;
    h.note_rest(bus.id, || false);
    assert!(h.resting_buses.is_empty(), "not on its break");
    h.note_rest(bus.id, || true);
    assert!(h.resting_buses.contains(&bus.id));
    h.visual_hailing = false;
    h.gather_buses(&crate::world_data::WorldData::default(), None, None);
    assert!(h.resting_buses.is_empty(), "nothing left from before");
}

/// Person 0 waiting for a bus that stands at their stop.
fn resting_setup(name: &str) -> (PeopleSim, BusNow) {
    let (mut h, mut bus) = setup(name, None);
    let p = h.pax_mut(0).unwrap();
    p.task = Task::WaitingForBus;
    p.line = Some(0);
    h.stops.get_mut(&42).unwrap().lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    bus.pos = DVec3::new(-4.0, -5.0, 0.0);
    (h, bus)
}

/// Braking pushes each rider by the way they face.
#[test]
fn the_floor_is_felt_by_the_way_somebody_faces() {
    let (_, mut bus) = setup("sway-facing", None);
    bus.accel = DVec2::new(0.0, -2.0);
    let near =
        |a: glam::Vec2, x: f32, y: f32| assert!((a - glam::Vec2::new(x, y)).length() < 1e-5, "{a}");
    near(bus.sway_facing(0.0), 0.0, -2.0);
    near(bus.sway_facing(180.0), 0.0, 2.0);
    // facing the bus's right side, its front is on their left
    near(bus.sway_facing(90.0), 2.0, 0.0);
}

/// #5114: the terminus of the bus lies within 60 m of the stop somebody got in at (another
/// platform, the other side of the square). They stay in until the bus has driven on.
#[test]
fn nobody_gets_out_again_where_they_got_in() {
    let (mut h, mut bus) = setup("just-boarded", None);
    let world = crate::world_data::WorldData::default();
    let mut end = h.build_pax_stop(
        &world,
        None,
        43,
        DVec3::new(30.0, 30.0, 0.0),
        0.0,
        "Elsewhere",
    );
    end.side = 0;
    h.stops.insert(43, end);
    bus.served = None;
    bus.next_stop = None;
    let bus_ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
    let boarded = |h: &mut PeopleSim, at: Option<f64>| {
        let pax = h.pax_mut(0).unwrap();
        pax.task = Task::SittingInBus;
        pax.inside = Some(BusId::Ai(3));
        pax.dest = Some("Far away".into());
        pax.boarded_km = at;
    };
    let step = |h: &mut PeopleSim, bus: &BusNow| {
        let at_stops = h.register_buses(std::slice::from_ref(bus), 0.1);
        assert!(at_stops[&bus.id].all_exit || bus.terminus.is_none());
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
    };
    h.odometer.insert(bus.id, 12.0);
    boarded(&mut h, Some(12.0));
    assert_eq!(step(&mut h, &bus), Task::SittingInBus);
    h.odometer.insert(bus.id, 12.2);
    assert_eq!(
        step(&mut h, &bus),
        Task::InBusToExit,
        "driven on: as before"
    );
    // somebody aboard from before gets off there
    boarded(&mut h, None);
    assert_eq!(step(&mut h, &bus), Task::InBusToExit);
    // and a bus taken out of service at the stop empties at once
    boarded(&mut h, Some(12.2));
    bus.terminus = None;
    assert_eq!(step(&mut h, &bus), Task::InBusToExit);
}

#[test]
fn count_a_player_exit_once_then_close_the_visit() {
    let (mut h, mut bus) = setup("count-exits", None);
    let world = crate::world_data::WorldData::default();
    bus.id = BusId::Player;
    bus.terminus = Some("Terminus".into());
    h.set_player_next_stop(Some((42, "Platform", Some(h.stops[&42].pos))));
    bus.exit_open.fill(true);
    let p = h.pax_mut(0).unwrap();
    p.bus = Some(bus.id);
    p.inside = Some(bus.id);
    p.task = Task::SittingInBus;
    p.dest = Some("Platform".into());
    p.seat = Some(0);
    p.pos = bus.cabin.seats[0].pos.as_dvec3();
    let ix = [(bus.id, 0)].into_iter().collect();
    let buses = std::slice::from_ref(&bus);
    let at = h.register_buses(buses, 0.0);
    assert_eq!(at[&bus.id].next, Some(42));
    for _ in 0..600 {
        h.time += 0.05;
        h.pax_frame(
            0.05,
            &world,
            buses,
            &ix,
            &at,
            None,
            &mut false,
            &mut Vec::new(),
        );
        if h.pax(0).is_none_or(|p| p.inside.is_none()) {
            break;
        }
    }
    assert_eq!(h.alightings, Some((42, 1)));
    h.set_player_next_stop(None);
    bus.exit_open.fill(false);
    let buses = std::slice::from_ref(&bus);
    let at = h.register_buses(buses, 0.0);
    h.pax_frame(
        0.05,
        &world,
        buses,
        &ix,
        &at,
        None,
        &mut false,
        &mut Vec::new(),
    );
    assert_eq!(h.alightings, None);
}
