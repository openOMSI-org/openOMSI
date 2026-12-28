//! Which door of the player's bus a boarding passenger walks to (#3124).

use super::entry_doors::EntryDoors;
use super::*;

fn bus_with_cabin_entries(tag: &str, cabin_entries: &str) -> (PeopleSim, BusNow) {
    bus_with_paths(
        tag,
        "[pathpnt]\n-1.1\n4\n0.4\n\n[pathpnt]\n-1.1\n0\n0.5\n\n[pathpnt]\n-1.1\n-4\n0.5\n\n[pathlink]\n0\n1\n\n[pathlink]\n1\n2\n",
        cabin_entries,
    )
}

fn bus_with_paths(tag: &str, paths: &str, cabin_entries: &str) -> (PeopleSim, BusNow) {
    let dir = std::env::temp_dir().join(format!("omsi-entry-doors-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("test.bus"),
        "[boundingbox]\n2.5\n12\n3\n0\n0\n1.5\n\n[passengercabin]\ncabin.cfg\n\n[paths]\npaths.cfg\n",
    )
    .unwrap();
    std::fs::write(dir.join("paths.cfg"), paths).unwrap();
    std::fs::write(
        dir.join("cabin.cfg"),
        format!("{cabin_entries}[passpos]\n-0.5\n0\n0.9\n0.45\n0\n"),
    )
    .unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let def = omsi_vehicle::Vehicle::load(&dir.join("test.bus")).unwrap();
    let cabin = Arc::new(Cabin::load_train(&[(&def, Vec3::ZERO, f32::INFINITY, false)]).unwrap());
    let ty = Arc::new(HumanType::load(&dir.join("person.hum")).unwrap());
    std::fs::remove_dir_all(&dir).ok();

    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    let mut pax = Pax::new(1.1, 0.5);
    pax.stop = Some(42);
    pax.bus = Some(BusId::Player);
    pax.pos = DVec3::new(-3.0, 0.2, 0.0);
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
        stuck_total: 0.0,
        ghost: 0.0,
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
            name: "Kerb".into(),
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
        id: BusId::Player,
        next_stop: Some(RequestStop {
            id: 42,
            name: "Kerb".into(),
            alias: String::new(),
            pos: DVec3::new(-4.0, 0.0, 0.0),
        }),
        entry_open: vec![true; cabin.entries.len()],
        exit_open: vec![false; cabin.exits.len()],
        ramp_ready: true,
        ramp_doors_ready: Vec::new(),
        ramp_anchor: None,
        lift_at: None,
        walk_open: None,
        cabin,
        pos: DVec3::ZERO,
        rot: Mat4::IDENTITY,
        heading: 0.0,
        speed: 0.0,
        interior: 0.0,
        air: CabinAir::default(),
        half: DVec2::new(1.25, 6.0),
        centre: DVec2::ZERO,
        accel: DVec2::ZERO,
        trailers: Vec::new(),
        terminus: None,
        takes: Takes::Terminus,
        places_off: Vec::new(),
        served: Some(42),
        route: None,
    };
    (h, bus)
}

fn bus_with_three_doors(tag: &str) -> (PeopleSim, BusNow) {
    bus_with_cabin_entries(
        tag,
        "[entry]\n0\n\n[entry]\n1\n\n[entry]\n2\n\n[exit]\n2\n\n",
    )
}

fn bus_with_hitched_trailer(tag: &str) -> (PeopleSim, BusNow) {
    let dir = std::env::temp_dir().join(format!("omsi-entry-trailer-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("paths_bus.cfg"),
        "[pathpnt]\n-1.1\n4\n0.4\n[pathpnt]\n-1.1\n0\n0.5\n[pathlink]\n0\n1\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("paths_trail.cfg"),
        "[pathpnt]\n-1.1\n-2\n0.5\n[pathpnt]\n-1.1\n-5\n0.5\n[pathlink]\n0\n1\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("cabin_bus.cfg"),
        "[entry]\n0\n[passpos]\n-0.5\n2\n0.9\n0.45\n0\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("cabin_trail.cfg"),
        "[entry]\n0\n[passpos]\n-0.5\n-3\n0.9\n0.45\n0\n",
    )
    .unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();

    let def = |cabin: &str, paths: &str, coupling: Option<f32>| omsi_vehicle::Vehicle {
        path: dir.join("bus.bus"),
        passenger_cabin: Some(cabin.into()),
        paths: Some(paths.into()),
        bounding_box: Some([2.5, 9.0, 3.0, 0.0, 0.0, 1.5]),
        coupling_front_character: coupling.map(|kind| [30.0, -10.0, 10.0, kind]),
        ..Default::default()
    };
    let bus_def = def("cabin_bus.cfg", "paths_bus.cfg", None);
    let trail_def = def("cabin_trail.cfg", "paths_trail.cfg", Some(0.0));
    let cabin = Arc::new(
        Cabin::load_train(&[
            (&bus_def, Vec3::ZERO, f32::INFINITY, false),
            (&trail_def, Vec3::new(0.0, -10.0, 0.0), -5.0, false),
        ])
        .unwrap(),
    );
    let ty = Arc::new(HumanType::load(&dir.join("person.hum")).unwrap());
    std::fs::remove_dir_all(&dir).ok();

    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    let mut pax = Pax::new(1.1, 0.5);
    pax.stop = Some(42);
    pax.bus = Some(BusId::Player);
    pax.pos = DVec3::new(-3.0, -3.0, 0.0);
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
        stuck_total: 0.0,
        ghost: 0.0,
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
            name: "Kerb".into(),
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
        id: BusId::Player,
        next_stop: Some(RequestStop {
            id: 42,
            name: "Kerb".into(),
            alias: String::new(),
            pos: DVec3::new(-4.0, 0.0, 0.0),
        }),
        entry_open: vec![true; cabin.entries.len()],
        exit_open: vec![false; cabin.exits.len()],
        ramp_ready: true,
        ramp_doors_ready: Vec::new(),
        ramp_anchor: None,
        lift_at: None,
        walk_open: None,
        cabin,
        pos: DVec3::ZERO,
        rot: Mat4::IDENTITY,
        heading: 0.0,
        speed: 0.0,
        interior: 0.0,
        air: CabinAir::default(),
        half: DVec2::new(1.25, 6.0),
        centre: DVec2::ZERO,
        accel: DVec2::ZERO,
        trailers: Vec::new(),
        terminus: None,
        takes: Takes::Terminus,
        places_off: Vec::new(),
        served: Some(42),
        route: None,
    };
    (h, bus)
}

fn door_chosen(h: &mut PeopleSim, bus: &BusNow) -> Option<usize> {
    h.choose_entry(
        0,
        std::slice::from_ref(bus),
        &[(bus.id, 0)].into_iter().collect(),
    );
    h.pax(0).unwrap().door
}

#[test]
fn the_door_set_decides_which_doors_a_passenger_walks_to() {
    let (mut h, bus) = bus_with_three_doors("sets");
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
    h.entry_doors = EntryDoors::First;
    assert_eq!(door_chosen(&mut h, &bus), Some(0));
    h.entry_doors = EntryDoors::FirstTwo;
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
    h.entry_doors = EntryDoors::Last;
    assert_eq!(door_chosen(&mut h, &bus), Some(2));
    h.entry_doors = EntryDoors::AsBus;
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
}

#[test]
fn a_door_the_set_leaves_out_is_not_used_even_when_nearest() {
    let (mut h, bus) = bus_with_three_doors("near");
    h.people[0].position = DVec3::new(-3.0, -1.0, 0.0);
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, -1.0, 0.0);
    h.entry_doors = EntryDoors::First;
    assert_eq!(door_chosen(&mut h, &bus), Some(0));
    h.entry_doors = EntryDoors::AsBus;
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
}

#[test]
fn with_the_rear_door_only_a_shut_rear_door_is_still_the_one_asked_for() {
    let (mut h, mut bus) = bus_with_three_doors("shut-rear");
    bus.entry_open = vec![true, true, false];
    h.entry_doors = EntryDoors::Last;
    assert_eq!(door_chosen(&mut h, &bus), Some(2));
}

#[test]
fn ai_and_remote_buses_keep_their_own_doors_regardless_of_entry_doors_setting() {
    let (mut h, mut bus) = bus_with_three_doors("ai-doors");
    bus.id = BusId::Ai(5);
    h.pax_mut(0).unwrap().bus = Some(BusId::Ai(5));
    h.entry_doors = EntryDoors::First;
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
    h.entry_doors = EntryDoors::Last;
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
}

#[test]
fn ticket_buyers_avoid_noticketsale_doors_when_setting_selects_only_those_doors() {
    let (mut h, bus) = bus_with_cabin_entries(
        "no-ticket-sale",
        "[entry]\n0\n\n[entry]\n1\n{noticketsale}\n\n[entry]\n2\n{noticketsale}\n\n[exit]\n2\n\n",
    );
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    h.entry_doors = EntryDoors::First;
    assert_eq!(door_chosen(&mut h, &bus), Some(0));
    h.entry_doors = EntryDoors::FirstTwo;
    assert_eq!(
        door_chosen(&mut h, &bus),
        Some(0),
        "the selling door of the two"
    );
}

#[test]
fn a_ticket_buyer_whose_doors_all_sell_none_still_boards_at_one() {
    let (mut h, bus) = bus_with_cabin_entries(
        "no-ticket-sale-only",
        "[entry]\n0\n\n[entry]\n1\n{noticketsale}\n\n[entry]\n2\n{noticketsale}\n\n[exit]\n2\n\n",
    );
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    // Only the rear door, and it sells no tickets: as Omsi.exe's second search without the
    // `{noticketsale}` rule, the buyer goes to it rather than standing at the stop for good.
    h.entry_doors = EntryDoors::Last;
    assert_eq!(door_chosen(&mut h, &bus), Some(2));
}

#[test]
fn passengers_in_disconnected_cabin_section_preserve_reachable_doors() {
    let (mut h, bus) = bus_with_hitched_trailer("trailer");
    h.pax_mut(0).unwrap().seat = Some(1);
    h.entry_doors = EntryDoors::First;
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
}

/// #3759: with the selling front door shut (no button) and the rear door that sells no
/// tickets open, a ticket buyer walks to the open rear door, as Omsi.exe searches again
/// without avoiding `{noticketsale}` (sub_72506c, 0x725227) - not to the shut front door.
#[test]
fn ticket_buyers_take_an_open_noticketsale_door_when_the_selling_door_is_shut() {
    let (mut h, mut bus) = bus_with_cabin_entries(
        "shut-selling-open-nosale",
        "[entry]\n0\n\n[entry]\n1\n{noticketsale}\n\n[exit]\n1\n\n",
    );
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    bus.entry_open = vec![false, true];
    h.entry_doors = EntryDoors::AsBus;
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
    // (an AI bus the same)
    bus.id = BusId::Ai(4);
    h.pax_mut(0).unwrap().bus = Some(BusId::Ai(4));
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
    // both open: the selling door, though the other is as near
    bus.entry_open = vec![true, true];
    assert_eq!(door_chosen(&mut h, &bus), Some(0));
}

#[test]
fn ai_bus_ticket_buyers_keep_fallback_when_all_doors_are_noticketsale() {
    let (mut h, mut bus) = bus_with_cabin_entries(
        "ai-all-nosale",
        "[entry]\n0\n{noticketsale}\n\n[entry]\n1\n{noticketsale}\n\n[exit]\n1\n\n",
    );
    bus.id = BusId::Ai(3);
    h.pax_mut(0).unwrap().bus = Some(BusId::Ai(3));
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    assert!(door_chosen(&mut h, &bus).is_some());
}

#[test]
fn player_default_as_bus_ticket_buyers_keep_fallback_when_all_doors_are_noticketsale() {
    let (mut h, bus) = bus_with_cabin_entries(
        "player-as-bus-all-nosale",
        "[entry]\n0\n{noticketsale}\n\n[entry]\n1\n{noticketsale}\n\n[exit]\n1\n\n",
    );
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    h.entry_doors = EntryDoors::AsBus;
    assert!(door_chosen(&mut h, &bus).is_some());
}

/// The stock MAN EN92 as its own files declare it (`passengercabin_EN92.cfg`,
/// `paths_EN92.cfg`): entries at path points 0 and 2 - the two front leaves,
/// a button each in `door-3.osc` (`bus_doorfront0`/`1`, combined off) - exits
/// at 10 and 12, the middle ramp door, no bay, standing places by the middle
/// door. The lift stands between the front leaves (`ramplift.osc` measures
/// the ground at y 4.824), nearer the rear leaf's point, so that leaf is the
/// accessible entry - and opening only the front leaf must still board by
/// the lift, with the middle door shut and its ramp stowed. It did not: the
/// door check read the rear leaf alone, so the wheelchair waited at an open
/// front door until the other leaf was opened too.
#[test]
fn the_stock_man_boards_by_either_front_leaf_alone() {
    use super::access_signals::{AccessSignals, CompleteSystem, LiftAt, SystemPlace};
    let dir = std::env::temp_dir().join(format!("omsi-entry-man-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let points = [
        (1.226, 5.189, 0.440),
        (0.244, 4.982, 0.450),
        (1.226, 4.496, 0.440),
        (0.180, 4.348, 0.450),
        (0.090, 4.073, 0.450),
        (0.0, 3.584, 0.480),
        (0.0, 2.705, 0.480),
        (0.0, 1.750, 0.480),
        (0.0, 0.666, 0.480),
        (0.0, 0.007, 0.494),
        (1.222, 0.007, 0.440),
        (0.0, -0.691, 0.533),
        (1.222, -0.691, 0.440),
        (0.0, -1.096, 0.553),
        (0.0, -1.874, 0.632),
        (0.0, -3.155, 0.684),
        (0.0, -4.616, 0.756),
    ];
    let links = [
        (0, 1),
        (1, 3),
        (2, 3),
        (3, 4),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 8),
        (8, 9),
        (9, 10),
        (9, 11),
        (11, 12),
        (11, 13),
        (13, 14),
        (14, 15),
        (15, 16),
    ];
    let mut paths = String::new();
    for (x, y, z) in points {
        paths += &format!("[pathpnt]\n{x}\n{y}\n{z}\n");
    }
    for (a, b) in links {
        paths += &format!("[pathlink]\n{a}\n{b}\n");
    }
    std::fs::write(dir.join("paths.cfg"), paths).unwrap();
    std::fs::write(
        dir.join("cabin.cfg"),
        "[entry]\n0\n[entry]\n2\n{noticketsale}\n[exit]\n10\n[exit]\n12\n\
         [stamper]\n5\n0.412\n3.178\n1.741\n[ticket_sale]\n1\n-0.064\n5.075\n1.515\n\
         [passpos]\n-0.526\n1.083\n0.482\n0\n-120\n[passpos]\n-0.893\n0.784\n0.479\n0\n90\n\
         [passpos]\n-0.631\n0.378\n0.482\n0\n-90\n[passpos]\n-0.893\n-0.032\n0.492\n0\n90\n\
         [passpos]\n-0.421\n-0.364\n0.516\n0\n90\n[passpos]\n-0.784\n-0.865\n0.543\n0\n0\n",
    )
    .unwrap();
    let def = omsi_vehicle::Vehicle {
        path: dir.join("MAN_EN92_main.bus"),
        passenger_cabin: Some("cabin.cfg".into()),
        paths: Some("paths.cfg".into()),
        bounding_box: Some([2.472, 11.663, 2.491, 0.0, 0.001, 1.622]),
        ..Default::default()
    };
    let mut cabin = Cabin::load_train(&[(&def, Vec3::ZERO, f32::INFINITY, false)]).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    cabin.apply_access_signals(
        AccessSignals {
            strong: vec!["the stock ramplift.osc"],
            complete: Some(CompleteSystem::StockLift),
            lift_place: SystemPlace {
                platform_at: None,
                ready_var: None,
                platform_mesh: Some("hublift_2".into()),
                at: Some(Vec3::new(1.0, 4.824, 0.4)),
                part: 0,
            },
            ramp_place: SystemPlace {
                ready_var: None,
                at: Some(Vec3::new(1.0, -0.363, 0.4)),
                ..Default::default()
            },
            ..Default::default()
        },
        None,
        false,
        "MAN_EN92_main.bus",
    );
    assert_eq!(cabin.ramp_mode, RampMode::Lift);
    assert_eq!(cabin.access_entry, Some(1), "the rear front leaf");
    assert_eq!(cabin.accessible_door_point(None), Some(2));
    assert_eq!(cabin.access_exit, None, "no exit at the front door");
    let cabin = Arc::new(cabin);
    // only front door open (either leaf, or both) + lift down + middle shut
    // and ramp stowed boards; the middle door/ramp alone, and the lift up,
    // do not - and alighting is by the same front doorway in reverse
    for (name, entry, exit, lift, boards) in [
        (
            "front leaf",
            vec![true, false],
            vec![false, false],
            LiftAt::Down,
            true,
        ),
        (
            "rear leaf",
            vec![false, true],
            vec![false, false],
            LiftAt::Down,
            true,
        ),
        (
            "both leaves",
            vec![true, true],
            vec![false, false],
            LiftAt::Down,
            true,
        ),
        (
            "middle only",
            vec![false, false],
            vec![true, true],
            LiftAt::Down,
            false,
        ),
        (
            "lift up",
            vec![true, false],
            vec![false, false],
            LiftAt::Up,
            false,
        ),
    ] {
        let (mut h, mut bus) = crate::people::pax_stops::brt_tests::setup("man-leaf", None);
        bus.cabin = cabin.clone();
        bus.entry_open = entry;
        bus.exit_open = exit;
        bus.lift_at = Some(lift);
        bus.ramp_ready = lift == LiftAt::Down;
        bus.half = DVec2::new(1.236, 5.83);
        h.people[0].carry = Carry::Wheelchair;
        h.people[0].position = DVec3::new(3.0, 4.8, 0.0);
        {
            let s = h.stops.get_mut(&42).unwrap();
            s.pos = DVec3::new(4.0, 0.0, 0.0);
            s.gather = DVec3::new(3.0, 4.8, 0.0);
            s.side = 0;
        }
        {
            let p = h.pax_mut(0).unwrap();
            p.pos = DVec3::new(3.0, 4.8, 0.0);
            p.task = Task::WaitingForBus;
            p.bus = None;
        }
        // the ask names both front leaves, never the middle exits
        h.pax_mut(0).unwrap().access_door_point = Some(2);
        h.pax_req.insert(bus.id, (vec![false; 2], vec![false; 2]));
        h.request_access_door(0, &bus);
        assert_eq!(
            h.pax_req[&bus.id],
            (vec![true, true], vec![false, false]),
            "{name}"
        );
        h.pax_mut(0).unwrap().access_door_point = None;
        let ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
        let world = crate::world_data::WorldData::default();
        for _ in 0..200 {
            h.time += 0.1;
            h.stops.get_mut(&42).unwrap().buses = vec![(bus.id, true)];
            let at_stops: HashMap<BusId, BusAtStops> = [(
                bus.id,
                BusAtStops {
                    next: Some(42),
                    near: vec![42],
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect();
            h.pax_frame(
                0.1,
                &world,
                std::slice::from_ref(&bus),
                &ix,
                &at_stops,
                None,
                &mut false,
                &mut Vec::new(),
            );
            if h.pax(0).unwrap().inside.is_some() {
                break;
            }
        }
        assert_eq!(h.pax(0).unwrap().inside.is_some(), boards, "{name}");
        if boards {
            // out by the same doorway: either front leaf open, platform up
            bus.lift_at = Some(LiftAt::Up);
            bus.entry_open = vec![true, false];
            bus.exit_open = vec![false, false];
            assert!(
                h.access_alight_ready(0, &bus),
                "{name}: alight by the front leaf"
            );
            bus.entry_open = vec![false, false];
            bus.exit_open = vec![true, true];
            assert!(
                !h.access_alight_ready(0, &bus),
                "{name}: not by the middle door"
            );
        }
    }
}

/// #5113: one wing of the front double door locked, the other open.
#[test]
fn the_open_wing_serves_for_the_shut_one_beside_it() {
    let paths = "[pathpnt]\n-1.1\n4\n0.4\n\n[pathpnt]\n-1.1\n3.3\n0.4\n\n[pathpnt]\n-1.1\n-4\n0.5\n\n[pathlink]\n0\n1\n\n[pathlink]\n1\n2\n";
    for (tag, front) in [
        ("plain", "[entry]\n0\n\n[entry]\n1\n{noticketsale}\n\n"),
        (
            "button",
            "[entry]\n0\n{withbutton}\n\n[entry]\n1\n{noticketsale}\n\n",
        ),
    ] {
        let (mut h, mut bus) = bus_with_paths(
            &format!("wing-{tag}"),
            paths,
            &format!("{front}[entry]\n2\n\n[exit]\n2\n\n"),
        );
        h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, 5.0, 0.0);
        for doors in [EntryDoors::AsBus, EntryDoors::First, EntryDoors::FirstTwo] {
            h.entry_doors = doors;
            for ticket in [TICKET_NONE, TICKET_BUY] {
                h.pax_mut(0).unwrap().ticket = ticket;
                bus.entry_open = vec![false, true, false];
                assert_eq!(
                    door_chosen(&mut h, &bus),
                    Some(1),
                    "{tag} {doors:?} {ticket}"
                );
                bus.entry_open = vec![true, false, false];
                assert_eq!(
                    door_chosen(&mut h, &bus),
                    Some(0),
                    "{tag} {doors:?} {ticket}"
                );
            }
        }
        h.entry_doors = EntryDoors::First;
        bus.entry_open = vec![false, false, true];
        assert_eq!(
            door_chosen(&mut h, &bus),
            Some(0),
            "{tag}: not the rear door"
        );
    }
}

/// #5056: two exits at one path point, the wings of a double door, and only the second opens.
#[test]
fn riders_leave_by_the_open_wing_of_a_door_whose_wings_share_a_point() {
    let (mut h, mut bus) = bus_with_cabin_entries(
        "exit-wings",
        "[entry]\n0\n\n[exit]\n0\n\n[exit]\n0\n{withbutton}\n\n",
    );
    bus.exit_open = vec![false, true];
    let p = h.pax_mut(0).unwrap();
    p.task = Task::InBusToExit;
    p.inside = Some(BusId::Player);
    p.pos = DVec3::new(-1.1, 4.0, 0.4);
    p.pt = Some(0);
    p.pt_target = Some(0);
    p.door = Some(0);
    p.st = 7;
    let bus_ix = [(BusId::Player, 0)].into_iter().collect();
    let stop = BusAtStops {
        next: Some(42),
        ..Default::default()
    };
    let at_stops = [(BusId::Player, stop)].into_iter().collect();
    let world = crate::world_data::WorldData::default();
    // the way is found once with the timer run out, then taken
    for _ in 0..2 {
        h.pax_mut(0).unwrap().timer = -1.0;
        h.task_to_exit(
            0,
            std::slice::from_ref(&bus),
            &bus_ix,
            &at_stops,
            &world,
            &mut Vec::new(),
        );
    }
    assert!(h.pax(0).is_none_or(|p| p.inside.is_none()), "got off");
}

/// #5480: the stock MAN's cabin, its rear door an `[exit]` only.
#[test]
fn rear_door_boarding_lets_people_in_through_a_door_that_is_an_exit_only() {
    let (mut h, mut bus) = bus_with_cabin_entries(
        "exit-only",
        "[entry]\n0\n\n[entry]\n0\n{noticketsale}\n\n[exit]\n2\n\n",
    );
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, -4.0, 0.0);
    bus.entry_open = vec![true, true];
    bus.exit_open = vec![true];
    let rear = 2;
    assert_ne!(door_chosen(&mut h, &bus), Some(rear), "off: the front door");
    h.entry_doors = EntryDoors::Last;
    assert_eq!(door_chosen(&mut h, &bus), Some(rear), "the rear door only");
    h.entry_doors = EntryDoors::First;
    h.rear_door_boarding = true;
    assert_eq!(
        door_chosen(&mut h, &bus),
        Some(rear),
        "whatever the other setting"
    );
    h.pax_mut(0).unwrap().ticket = TICKET_BUY;
    assert_ne!(
        door_chosen(&mut h, &bus),
        Some(rear),
        "tickets are sold in front"
    );

    h.pax_mut(0).unwrap().ticket = TICKET_NONE;
    h.pax_mut(0).unwrap().door_since = None;
    bus.exit_open = vec![false];
    assert_eq!(
        door_chosen(&mut h, &bus),
        Some(rear),
        "shut: asked for first"
    );
    h.pax_mut(0).unwrap().door_since = Some(h.time - OTHER_DOOR_AFTER * 1.1);
    assert_ne!(door_chosen(&mut h, &bus), Some(rear), "then the open one");
    assert_eq!(h.pax(0).unwrap().access_door_point, None);

    // and in they go, with nothing of the way in left for the way out
    let bus_ix: HashMap<BusId, usize> = [(BusId::Player, 0)].into_iter().collect();
    let world = crate::world_data::WorldData::default();
    h.pax_mut(0).unwrap().door_since = None;
    h.left_shut.clear();
    bus.exit_open = vec![true];
    h.pax_mut(0).unwrap().seat = Some(0);
    h.set_task(
        0,
        Task::WalkingToBus,
        std::slice::from_ref(&bus),
        &bus_ix,
        &world,
    );
    assert_eq!(h.pax(0).unwrap().access_door_point, Some(2));
    assert_eq!(h.boarding_point(0, &bus), Some(2));
    h.set_task(
        0,
        Task::InBusToPlace,
        std::slice::from_ref(&bus),
        &bus_ix,
        &world,
    );
    let p = h.pax(0).unwrap();
    assert_eq!((p.inside, p.access_door_point), (Some(BusId::Player), None));
}
