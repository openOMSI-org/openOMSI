use super::*;

#[derive(Default)]
struct FlatWorld {
    collision: Arc<crate::collision::CollisionWorld>,
    parked: Arc<Vec<crate::collision::Obb>>,
    objects: crate::world_data::ObjectPlaces,
    ground_samples: std::sync::atomic::AtomicUsize,
}

impl World for FlatWorld {
    fn root(&self) -> &Path {
        Path::new("/nonexistent")
    }
    fn map_dir(&self) -> &Path {
        self.root()
    }
    fn walk_height(&self, _: f64, _: f64) -> Option<f64> {
        Some(0.0)
    }
    fn walk_height_near(&self, x: f64, y: f64, _: f64) -> Option<f64> {
        self.ground_samples
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
    fn collision(&self) -> &Arc<crate::collision::CollisionWorld> {
        &self.collision
    }
    fn parked_boxes(&self) -> &Arc<Vec<crate::collision::Obb>> {
        &self.parked
    }
    fn tiles_generation(&self) -> u64 {
        0
    }
}

#[test]
fn connection_rejects_unloaded_ground_and_large_steps() {
    let from = DVec3::ZERO;
    let to = DVec3::X * 10.0;
    assert!(connection_walkable(from, to, |_, _, _| Some(0.0)));
    assert!(!connection_walkable(from, to, |x, _, _| (x < 4.0
        || x > 6.0)
        .then_some(0.0)));
    assert!(!connection_walkable(from, to, |x, _, _| Some(if x < 5.0 {
        0.0
    } else {
        2.0
    })));
    assert!(!connection_walkable(from, DVec3::NAN, |_, _, _| Some(0.0)));
    assert!(!connection_walkable(from, DVec3::X * 81.0, |_, _, _| Some(
        0.0
    )));
}

#[test]
fn connection_keeps_identity_and_stops_after_two_transfers() {
    let (mut h, mut bus) = super::super::pax_stops::brt_tests::setup("connections-identity", None);
    h.transfer_percent = 100.0;
    bus.entry_open.fill(true);
    let mut other = bus.clone();
    other.id = BusId::Ai(4);
    other.entry_open.fill(true);
    let stop = h.stops.get_mut(&42).unwrap();
    stop.dests = vec![("Elsewhere".into(), 1.0)];
    stop.lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    stop.buses = vec![(other.id, true), (bus.id, true)];
    let id = h.people[0].id;
    let ty = h.people[0].ty.clone();
    let buses = [bus, other];
    let ix = buses.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
    let at = h.people[0].position;
    let world = FlatWorld::default();
    for count in 1..=2 {
        assert!(h.try_connection(
            0,
            at,
            0.0,
            Some(42),
            buses[(count - 1) % 2].id,
            &buses,
            &ix,
            &world
        ));
        assert_eq!(h.people.len(), 1);
        assert_eq!(h.people[0].id, id);
        assert!(Arc::ptr_eq(&h.people[0].ty, &ty));
        assert_eq!(h.pax(0).unwrap().transfer_count, count as u8);
        assert_eq!(h.pax(0).unwrap().task, Task::WalkingToBusstop);
        assert_eq!(
            h.pax(0).unwrap().transfer_from,
            Some(buses[(count - 1) % 2].id)
        );
    }
    assert!(!h.try_connection(0, at, 0.0, Some(42), buses[0].id, &buses, &ix, &world));
    assert_eq!(h.people[0].id, id);
}

#[test]
fn connections_need_a_service_and_disabled_path_does_not_draw_randomness() {
    let (mut h, bus) = super::super::pax_stops::brt_tests::setup("connections-service", None);
    let buses = [bus];
    let ix = [(buses[0].id, 0)].into_iter().collect();
    let at = h.people[0].position;
    let world = FlatWorld::default();
    let rng = h.rng;
    assert!(!h.try_connection(0, at, 0.0, Some(42), buses[0].id, &buses, &ix, &world));
    assert_eq!(h.rng, rng);
    h.transfer_percent = 100.0;
    let stop = h.stops.get_mut(&42).unwrap();
    stop.dests = vec![("Elsewhere".into(), 1.0)];
    stop.lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    assert!(!h.try_connection(0, at, 0.0, Some(42), buses[0].id, &buses, &ix, &world));
    assert_eq!(h.pax(0).unwrap().transfer_count, 0);
    assert_eq!(
        world
            .ground_samples
            .load(std::sync::atomic::Ordering::Relaxed),
        0,
        "stops without valid onward service must not trigger terrain sampling"
    );
}

#[test]
fn chance_zero_twenty_and_hundred_respect_draw_and_service() {
    let (mut h, mut bus) = super::super::pax_stops::brt_tests::setup("connections-chance", None);
    bus.entry_open.fill(true);
    let mut other = bus.clone();
    other.id = BusId::Ai(4);
    other.entry_open.fill(true);
    let stop = h.stops.get_mut(&42).unwrap();
    stop.dests = vec![("Elsewhere".into(), 1.0)];
    stop.lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    stop.buses = vec![(other.id, true), (bus.id, true)];
    let buses = [bus, other];
    let ix = buses.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
    let at = h.people[0].position;
    let world = FlatWorld::default();

    h.transfer_percent = 0.0;
    let before = h.rng;
    assert!(!h.try_connection(0, at, 0.0, Some(42), buses[0].id, &buses, &ix, &world));
    assert_eq!(h.rng, before);
    assert_eq!(
        world
            .ground_samples
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );

    h.transfer_percent = 20.0;
    let mut success_seed = None;
    let mut failure_seed = None;
    for seed in 1..=10000u64 {
        h.rng = seed;
        if h.rand_f() < 0.2 {
            success_seed.get_or_insert(seed);
        } else {
            failure_seed.get_or_insert(seed);
        }
        if success_seed.is_some() && failure_seed.is_some() {
            break;
        }
    }
    let fail = failure_seed.expect("20% should have a non-selected deterministic seed");
    h.rng = fail;
    let expected_next = {
        let _ = h.rand_f();
        h.rng
    };
    h.rng = fail;
    assert!(!h.try_connection(0, at, 0.0, Some(42), buses[0].id, &buses, &ix, &world));
    assert_eq!(
        h.rng, expected_next,
        "rejected draw must consume exactly one RNG sample"
    );

    h.rng = success_seed.expect("20% should have a selected deterministic seed");
    assert!(h.try_connection(0, at, 0.0, Some(42), buses[0].id, &buses, &ix, &world));
    assert_eq!(h.pax(0).unwrap().transfer_count, 1);

    h.transfer_percent = 100.0;
    assert!(h.try_connection(0, at, 0.0, Some(42), buses[1].id, &buses, &ix, &world));
    assert_eq!(h.pax(0).unwrap().transfer_count, 2);
}

#[test]
fn people_change_to_a_stop_across_the_road_round_the_rear_of_the_bus() {
    let (mut h, mut bus) = super::super::pax_stops::brt_tests::setup("connections-round", None);
    h.transfer_percent = 100.0;
    (bus.pos, bus.speed) = (DVec3::ZERO, 0.0);
    (bus.half, bus.centre) = (DVec2::new(1.25, 5.7), DVec2::ZERO);
    let mut other = bus.clone();
    other.id = BusId::Ai(4);
    other.pos = DVec3::new(-200.0, 0.0, 0.0);
    other.entry_open.fill(true);
    bus.terminus = Some("Here".into());
    let stop = h.stops.get_mut(&42).unwrap();
    stop.dests = vec![("Elsewhere".into(), 1.0)];
    stop.lines = vec![(
        "Elsewhere".into(),
        ["Elsewhere".into()].into_iter().collect(),
    )];
    stop.buses = vec![(other.id, true)];
    stop.spots.clear();
    stop.taken.clear();
    let world = FlatWorld::default();
    let turned = |at: DVec2, by: f64| {
        let (s, c) = by.to_radians().sin_cos();
        DVec2::new(at.x * c + at.y * s, at.y * c - at.x * s)
    };
    for heading in [0.0, 7.0, 90.0, -130.0] {
        for (sections, bend) in [(0, 0.0), (1, 0.0), (1, 12.0), (1, -12.0), (4, 0.0)] {
            bus.heading = heading;
            let (mut joint, mut way) = (turned(DVec2::new(0.0, -5.7), heading), heading);
            bus.trailers = (0..sections)
                .map(|_| {
                    way += bend;
                    let pos = joint + turned(DVec2::new(0.0, -4.5), way);
                    joint += turned(DVec2::new(0.0, -9.0), way);
                    PartFrame {
                        pos: pos.extend(0.0),
                        rot: Mat4::IDENTITY,
                        heading: way,
                        offset: Vec3::ZERO,
                        joint_y: 0.0,
                        half: DVec2::new(1.25, 4.5),
                        centre: DVec2::ZERO,
                    }
                })
                .collect();
            let buses = [bus.clone(), other.clone()];
            let ix = buses.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
            let blocks = buses[0].blocks();
            for (section, door, side) in [(0, 4.0), (0, -4.0), (sections, -3.5)]
                .into_iter()
                .flat_map(|(s, d)| [(s, d, 1.0), (s, d, -1.0)])
            {
                let door = blocks[section].world(DVec2::new(1.16 * side, door));
                for (x, y) in [
                    (-12.0, -31.0),
                    (-12.0, 2.0),
                    (-8.0, 30.0),
                    (-0.5, 21.0),
                    (3.0, 21.0),
                    (-1.0, 0.0),
                ] {
                    let at = turned(DVec2::new(x * side, y), heading);
                    let case = format!("{heading} {sections} {bend} {door} {side} {x} {y}");
                    let stop = h.stops.get_mut(&42).unwrap();
                    stop.pos = at.extend(0.0);
                    stop.gather = stop.pos;
                    h.people[0].state = State::Pax(Box::new(Pax::new(1.1, 0.5)));
                    let (id, out) = (buses[0].id, door.extend(0.0));
                    let facing = heading + 90.0 * side;
                    assert!(
                        h.try_connection(0, out, facing, Some(7), id, &buses, &ix, &world),
                        "{case}"
                    );
                    let mut walked = 0.0;
                    while h.pax(0).unwrap().st == 1 && walked < 150.0 {
                        h.pax_move(0, 0.05, 50.0, &world, &buses, &ix);
                        walked += 0.05;
                        let pos = h.pax(0).unwrap().pos.truncate();
                        let inside = |b: &Block| {
                            let d = b.local(pos).abs();
                            d.x < b.half.x - 0.15 && d.y < b.half.y && !b.near(at, 0.0)
                        };
                        assert!(!blocks.iter().any(inside), "{case}: {pos}");
                        let front = blocks[0].local(pos);
                        assert!(
                            x > -2.0 || front.x.abs() > 0.05 || !(5.7..9.5).contains(&front.y),
                            "{case}: {pos} in front of the bus"
                        );
                    }
                    assert_eq!(h.pax(0).unwrap().st, 3, "{case}");
                    assert!(x < 0.0 || walked < 60.0, "{case}: {walked}");
                }
            }
        }
    }
}

#[test]
fn a_stop_in_range_fills_up_a_person_a_frame_once_its_clock_runs_out() {
    let (mut h, _) = super::super::pax_stops::brt_tests::setup("stop-fill-pace", None);
    h.types = vec![h.people[0].ty.clone()];
    h.pool_types = 1;
    h.map_humans_done = true;
    let stop = h.stops.get_mut(&42).unwrap();
    h.center = stop.pos;
    stop.spots = (0..6)
        .map(|k| WaitSpot {
            pos: stop.pos + DVec3::X * k as f64,
            face: 0.0,
            height: 0.0,
        })
        .collect();
    stop.taken = vec![false; 6];
    stop.enter_max = 5.0;
    stop.enter_min = 5.0;
    stop.near = true;
    stop.clock_ms = 15_001.0;
    let world = FlatWorld::default();
    let waiting = |h: &PeopleSim| {
        h.people
            .iter()
            .filter(|p| matches!(&p.state, State::Pax(x) if x.stop == Some(42)))
            .count()
    };
    assert_eq!(waiting(&h), 1);
    // (0x61bf94 / 0x61bd44: its clock run out, a stop short of its number gets one more each
    // frame until it has it, and only then starts the clock again)
    for _ in 0..5 {
        h.stops_tick(0.1, &world);
    }
    assert_eq!(h.stops[&42].want, 5);
    assert_eq!(waiting(&h), 5);
    assert!(h.stops[&42].clock_ms < 1000.0);
    // short of it again, nobody comes until 10 to 15 s after it was full
    h.stops.get_mut(&42).unwrap().enter_max = 6.0;
    h.stops.get_mut(&42).unwrap().enter_min = 6.0;
    for _ in 0..5 {
        h.stops_tick(0.1, &world);
    }
    assert_eq!(h.stops[&42].want, 6);
    assert_eq!(waiting(&h), 5);
    h.stops.get_mut(&42).unwrap().clock_ms = 15_001.0;
    h.stops_tick(0.1, &world);
    assert_eq!(waiting(&h), 6);
}

/// A bus driven about among the waiting places: whoever comes next to the stop comes 10 to
/// 15 s after the last one it knocked down, not a person every frame (#4952).
#[test]
fn a_bus_among_the_waiting_places_makes_no_stream_of_people() {
    let (mut h, _) = super::super::pax_stops::brt_tests::setup("stop-run-over", None);
    h.types = vec![h.people[0].ty.clone()];
    h.pool_types = 1;
    h.map_humans_done = true;
    let stop = h.stops.get_mut(&42).unwrap();
    h.center = stop.pos;
    stop.spots = (0..3)
        .map(|k| WaitSpot {
            pos: stop.pos + DVec3::X * k as f64 * 0.5,
            face: 0.0,
            height: 0.0,
        })
        .collect();
    stop.taken = vec![false; 3];
    stop.enter_max = 3.0;
    stop.enter_min = 3.0;
    stop.near = true;
    stop.clock_ms = 15_001.0;
    let at = stop.pos;
    let dir = std::env::temp_dir().join(format!("omsi-run-over-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.bus"), "[model]\nmodel.cfg\n[mass]\n7\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let mut ty = crate::VehicleType::load_ai(&dir, &dir.join("a.bus")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    ty.def.bounding_box = Some([2.5, 9.0, 3.0, 0.0, 0.0, 1.5]);
    let host = crate::VehicleHost::new(Default::default());
    let mut bus = VehicleInstance::new(Arc::new(ty), host);
    bus.position = at;
    bus.physics.speed = 5.0;
    let world = FlatWorld::default();
    let mut hurt = 0;
    for _ in 0..600 {
        h.stops_tick(0.1, &world);
        for p in h.people.iter_mut() {
            if let State::Pax(x) = &mut p.state {
                x.task = Task::WaitingForBus;
            }
        }
        hurt += h.run_over(&bus);
    }
    assert!((2..=7).contains(&hurt), "{hurt} people in a minute");
}
