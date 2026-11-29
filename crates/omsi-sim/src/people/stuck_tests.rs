//! #3790: a pedestrian no step can free is deleted after two minutes of walking in place
//! (a zebra whose kerb is too close, a bus standing over the crossing), while one that the
//! crowd only held up for a moment goes on walking.

use super::*;
use std::path::Path;

/// An empty world: the fixture adds the wall and the two thin parked boxes.
#[derive(Default)]
struct Bare {
    collision: Arc<crate::collision::CollisionWorld>,
    parked: Arc<Vec<crate::collision::Obb>>,
    objects: crate::world_data::ObjectPlaces,
}

impl World for Bare {
    fn root(&self) -> &Path {
        Path::new("/nonexistent")
    }
    fn map_dir(&self) -> &Path {
        self.root()
    }
    fn walk_height(&self, _: f64, _: f64) -> Option<f64> {
        Some(0.0)
    }
    fn walk_height_near(&self, _: f64, _: f64, _: f64) -> Option<f64> {
        Some(0.0)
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
    fn waiting_places(&self) -> &[(i64, DVec3, f64, f32)] {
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

/// One pavement path north along y, wide enough to walk.
fn pavement() -> Network {
    let mut net = Network::default();
    net.lanes.push(crate::traffic::LaneBuilder::polyline(
        vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 2000.0, 0.0)],
        LaneKind::Sidewalk,
        2.5,
    ));
    net.link(1.5);
    net
}

/// A pedestrian set on walking up the pavement, exactly where `STUCK_GONE_S` says.
struct Stuck {
    sim: PeopleSim,
    world: Bare,
    traffic: crate::ai_traffic::TrafficSim,
    dt: f32,
    wall_y: Option<f64>,
}

impl Stuck {
    fn new() -> Stuck {
        let world = Bare::default();
        let net = pavement();
        let mut sim = PeopleSim::new(Path::new("/nonexistent"), 40);
        sim.players_only = true;
        sim.lan_centers.push(DVec3::new(0.0, 2.0, 0.0));
        sim.max_people = 1;
        // one figure to put on the pavement (the map's own `.hum`s are not here)
        // (a folder of its own: the tests of this file run side by side)
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("omsi-stuck-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
        std::fs::write(dir.join("model.cfg"), "").unwrap();
        sim.types
            .push(Arc::new(HumanType::load(&dir.join("person.hum")).unwrap()));
        let leg = Leg {
            lane: 0,
            a: 0.0,
            b: 2000.0,
        };
        sim.spawn(
            &world,
            DVec3::new(0.0, 2.0, 0.0),
            0.0,
            State::Strolling(PedWalk::new(vec![leg], true, 0.0)),
        )
        .expect("a person to walk");
        let random = crate::ai_traffic::setup::RandomTypes {
            types: Vec::new(),
            groups: Vec::new(),
            group_curves: false,
            group_uvg: Vec::new(),
            uvg_defaults: Vec::new(),
        };
        let traffic = crate::ai_traffic::TrafficSim::assemble(
            Path::new("/nonexistent"),
            net,
            random,
            Vec::new(),
            HashMap::new(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            (1.0, 0),
            0,
        );
        let mut s = Stuck {
            sim,
            world,
            traffic,
            dt: 1.0 / 15.0,
            wall_y: None,
        };
        s.set_wall(2.5);
        s.place_bumper();
        s
    }

    fn set_wall(&mut self, wall_y: f64) {
        self.wall_y = Some(wall_y);
        let mut collision = crate::collision::CollisionWorld::default();
        collision.add(crate::collision::Obb {
            center: DVec2::new(0.0, wall_y),
            half: DVec2::new(50.0, 0.25),
            heading: 0.0,
            z0: -1.0,
            z1: 3.0,
            velocity: DVec2::ZERO,
            mass: 0.0,
            pole: None,
            id: 1,
        });
        self.world.collision = Arc::new(collision);
        self.sim.wall_cells.clear();
        self.sim.wall_key.0 = usize::MAX;
    }

    fn place_bumper(&mut self) {
        let y = self.sim.people.first().map_or(2.0, |p| p.position.y);
        let box_at = |cx: f64, id: i64| crate::collision::Obb {
            center: DVec2::new(cx, y),
            half: DVec2::new(0.01, 50.0),
            heading: 0.0,
            z0: -1.0,
            z1: 3.0,
            velocity: DVec2::ZERO,
            mass: 0.0,
            pole: None,
            id,
        };
        self.world.parked = Arc::new(vec![box_at(-0.45, 2), box_at(0.45, 3)]);
    }

    /// One frame driven through normal people update (`tick_inner`).
    fn frame(&mut self, wall_advance: f64) {
        let y = self.sim.people.first().map_or(2.0, |p| p.position.y);
        let wall_y = self.wall_y.unwrap_or(y + 0.50) + wall_advance;
        if self.wall_y != Some(wall_y) {
            self.set_wall(wall_y);
            self.place_bumper();
        }
        self.sim
            .tick_inner(self.dt, &self.world, None, Some(&self.traffic));
    }
}

#[test]
fn two_minutes_of_trampling_in_one_place_gets_a_pedestrian_deleted() {
    let mut s = Stuck::new();
    // a minute and a half: trampling, but not yet deleted
    for _ in 0..(90.0 / s.dt) as usize {
        s.frame(0.0);
    }
    assert_eq!(s.sim.people.len(), 1);
    let walked = s.sim.people[0].stuck_total;
    assert!(
        (walked - 90.0).abs() < 2.0,
        "wanting to walk for {walked:.1} s"
    );
    // Collision assigns nonzero detour velocity, but actual progress is blocked by wall
    assert!(s.sim.people[0].vel.length() > 0.0);

    // two minutes and a bit: normal update deletes them where they stand
    for _ in 0..(35.0 / s.dt) as usize {
        s.frame(0.0);
    }
    assert!(
        s.sim.people.is_empty(),
        "deleted by normal update after two minutes"
    );
}

#[test]
fn a_step_frees_a_pedestrian_the_crowd_only_held_up() {
    let mut s = Stuck::new();
    // A jam that moves in bursts - encountering an obstruction throughout the run,
    // accumulating stuck time, then taking a step that resets the counter, over and over:
    // ten minutes in the crowd and never two minutes in one place.
    for _ in 0..150 {
        // Obstructed: counter rises
        for _ in 0..50 {
            s.frame(0.0);
        }
        assert_eq!(s.sim.people.len(), 1);
        let stuck = s.sim.people[0].stuck_total;
        assert!(stuck >= 0.9, "counter should rise while blocked: {stuck}");

        // Freed: the jam moves on and the step resets the counter
        for _ in 0..15 {
            s.frame(0.09);
        }
        assert_eq!(s.sim.people.len(), 1);
        assert_eq!(
            s.sim.people[0].stuck_total, 0.0,
            "counter should reset after moving"
        );
    }
    assert_eq!(s.sim.people.len(), 1);
}

#[test]
fn a_pedestrian_standing_still_on_purpose_is_not_the_maps_fault() {
    let mut s = Stuck::new();
    s.sim.people[0].activity = Activity::Stand;
    s.sim.people[0].pace = 0.0;
    if let State::Strolling(ref mut w) = s.sim.people[0].state {
        w.legs.clear();
    }
    for _ in 0..(600.0 / s.dt) as usize {
        s.frame(0.0);
    }
    assert_eq!(s.sim.people.len(), 1);
    assert_eq!(s.sim.people[0].stuck_total, 0.0);
}

#[test]
fn onboard_passenger_stuck_counter_uses_bus_local_coordinates() {
    let mut s = Stuck::new();
    let bus_id = BusId::Player;
    let local_pos = Vec3::new(0.5, 2.0, 0.0);
    s.sim.people[0].place = Place::Bus(bus_id, local_pos);
    s.sim.people[0].position = DVec3::new(500.0, 1000.0, 0.0);

    let want = Want {
        vel: DVec2::new(0.0, 1.1),
        face: None,
        give: 1.0,
        corridor: None,
        idle: Activity::Stand,
    };
    let w = Walker::new(DVec2::new(local_pos.x as f64, local_pos.y as f64), 0.25, 0);
    s.sim.apply(
        0,
        &w,
        &want,
        s.dt,
        &s.world,
        Some(&s.traffic.net),
        &[],
        &HashMap::new(),
    );

    assert!(
        (s.sim.people[0].stuck - s.dt).abs() < 1e-4,
        "onboard stuck counter should build up: {}",
        s.sim.people[0].stuck
    );
}

#[test]
fn stationary_bus_beside_crossing_does_not_lock_pedestrians_in_traffic() {
    let mut net = Network::default();
    net.lanes.push(crate::traffic::LaneBuilder::polyline(
        vec![DVec3::new(1.2, 60.0, 0.0), DVec3::new(-10.0, 60.0, 0.0)],
        LaneKind::Sidewalk,
        1.0,
    ));
    net.lanes.push(crate::traffic::LaneBuilder::polyline(
        vec![DVec3::ZERO, DVec3::new(0.0, 200.0, 0.0)],
        LaneKind::Street,
        3.0,
    ));
    net.link(1.5);
    let mut ped = PedNet::build(&net);
    let people = PeopleSim::new(Path::new("/nonexistent"), 0);
    let crossing = Leg {
        lane: 0,
        a: 0.0,
        b: 11.2,
    };
    // A 12 m bus in the adjacent lane: its side is 2.75 m from the
    // crossing point. A circle with radius half its length falsely blocks it.
    let cars = [Block {
        center: DVec2::new(4.0, 60.0),
        vel: DVec2::ZERO,
        half: DVec2::new(1.25, 6.0),
        heading: 0.0,
    }];
    assert!(
        people
            .may_cross(Some(&mut ped), &net, &crossing, None, &cars, 1.2, 30.0)
            .is_ok(),
        "an adjacent stationary bus must not keep a pedestrian in the other lane"
    );
    for (center, heading) in [
        (DVec2::new(0.0, 60.0), 0.0),
        (DVec2::new(4.0, 60.0), std::f64::consts::FRAC_PI_2),
    ] {
        let obstructing = [Block {
            center,
            heading,
            ..cars[0]
        }];
        assert!(
            people
                .may_cross(
                    Some(&mut ped),
                    &net,
                    &crossing,
                    None,
                    &obstructing,
                    1.2,
                    30.0
                )
                .is_err(),
            "a body actually over the crossing must still block it, including a rotated bus"
        );
    }
}

/// Run the production traffic/people loop with a long bus held in an adjacent
/// lane and a pedestrian crossing in front of an approaching vehicle.
#[test]
fn simulated_adjacent_bus_does_not_deadlock_crossing_and_traffic() {
    for fps in [15, 30, 60] {
        let mut s = Stuck::new();
        s.world = Bare::default();
        s.sim.people.clear();
        s.sim.ped = None;
        let lane = |a, b, kind| crate::traffic::LaneBuilder::polyline(vec![a, b], kind, 3.0);
        let mut net = Network::default();
        net.lanes = vec![
            lane(DVec3::ZERO, DVec3::new(0.0, 300.0, 0.0), LaneKind::Street),
            lane(
                DVec3::new(4.0, 0.0, 0.0),
                DVec3::new(4.0, 300.0, 0.0),
                LaneKind::Street,
            ),
            lane(
                DVec3::new(0.2, 55.0, 0.0),
                DVec3::new(0.2, 60.0, 0.0),
                LaneKind::Sidewalk,
            ),
            lane(
                DVec3::new(0.2, 60.0, 0.0),
                DVec3::new(-10.0, 60.0, 0.0),
                LaneKind::Sidewalk,
            ),
        ];
        net.link(1.5);
        net.build_grid();
        s.traffic.net = net;
        s.sim
            .spawn(
                &s.world,
                DVec3::new(0.2, 59.8, 0.0),
                270.0,
                State::Strolling(PedWalk::new(
                    vec![
                        Leg {
                            lane: 2,
                            a: 4.8,
                            b: 5.0,
                        },
                        Leg {
                            lane: 3,
                            a: 0.0,
                            b: 10.2,
                        },
                    ],
                    false,
                    0.0,
                )),
            )
            .unwrap();
        let dir =
            std::env::temp_dir().join(format!("omsi-crossing-bus-{}-{fps}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("bus.bus"),
            "[model]\nmodel.cfg\n[mass]\n7\n[boundingbox]\n2.5\n12\n3\n0\n0\n1.5\n",
        )
        .unwrap();
        std::fs::write(dir.join("model.cfg"), "").unwrap();
        let ty = Arc::new(crate::VehicleType::load_ai(&dir, &dir.join("bus.bus")).unwrap());
        let mut ids = Vec::new();
        for (lane, dist, speed) in [(0, 30.0, 8.0), (1, 60.0, 0.0)] {
            let v = crate::VehicleInstance::new(
                ty.clone(),
                crate::VehicleHost::new(crate::SimClock::default()),
            );
            ids.push(s.traffic.place_car(
                v,
                LaneKind::Street,
                lane,
                dist,
                ty.clone(),
                42 + lane as u64,
                None,
                None,
                Some(speed),
                None,
            ));
        }
        for c in &mut s.traffic.cars {
            c.fresh = 0.0;
        }
        let dt = 1.0 / fps as f32;
        let mut longest_wait = 0.0_f32;
        let mut furthest_y = 30.0_f64;
        for _ in 0..45 * fps {
            let bus = s.traffic.cars.iter_mut().find(|c| c.id == ids[1]).unwrap();
            bus.state.speed = 0.0;
            bus.state.max_speed_kmh = 0.0;
            s.sim.strollers_into(&mut s.traffic.walkers);
            s.sim.on_foot_into(&mut s.traffic.people);
            s.traffic.advance(dt, None);
            s.sim.tick_inner(dt, &s.world, None, Some(&s.traffic));
            if let Some(car) = s.traffic.cars.iter().find(|c| c.id == ids[0]) {
                longest_wait = longest_wait.max(car.stopped);
                furthest_y = furthest_y.max(car.vehicle.position.y);
            }
        }
        let person = &s.sim.people[0];
        eprintln!(
            "crossing fps={fps}: pedestrian x={:.2}; vehicle furthest y={furthest_y:.2}; longest stop={longest_wait:.2}s",
            person.position.x
        );
        assert!(
            person.position.x < -3.0,
            "pedestrian never cleared the road at {fps} Hz"
        );
        assert!(furthest_y > 100.0, "traffic remained locked at {fps} Hz");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
#[ignore = "manual hot-path measurement, not a timing assertion"]
fn crossing_query_cost_with_160_vehicles() {
    use std::hint::black_box;
    use std::time::Instant;
    let mut net = Network::default();
    net.lanes = vec![
        crate::traffic::LaneBuilder::polyline(
            vec![DVec3::new(1.2, 60.0, 0.0), DVec3::new(-10.0, 60.0, 0.0)],
            LaneKind::Sidewalk,
            1.0,
        ),
        crate::traffic::LaneBuilder::polyline(
            vec![DVec3::ZERO, DVec3::new(0.0, 200.0, 0.0)],
            LaneKind::Street,
            3.0,
        ),
    ];
    net.link(1.5);
    let mut ped = PedNet::build(&net);
    assert!(!ped.crossings(&net, 0).is_empty());
    let people = PeopleSim::new(Path::new("/nonexistent"), 0);
    let crossing = Leg {
        lane: 0,
        a: 0.0,
        b: 11.2,
    };
    // Fixed, non-blocking inputs: all implementations make the same decisions.
    // This intentionally scans all 160 vehicles instead of exiting on the first.
    let cars: Vec<Block> = (0..160)
        .map(|i| Block {
            center: DVec2::new(20.0 + (i % 16) as f64 * 3.0, 50.0 + (i / 16) as f64 * 2.0),
            half: if i % 8 == 0 {
                DVec2::new(1.25, 6.0)
            } else {
                DVec2::new(1.0, 2.25)
            },
            heading: i as f64 * 0.07,
            vel: DVec2::ZERO,
        })
        .collect();
    let mut times = Vec::new();
    for trial in 0..8 {
        let start = Instant::now();
        let mut accepted = 0;
        for _ in 0..10_000 {
            accepted += black_box(
                people
                    .may_cross(
                        Some(&mut ped),
                        black_box(&net),
                        black_box(&crossing),
                        None,
                        black_box(&cars),
                        1.2,
                        0.0,
                    )
                    .is_ok(),
            ) as usize;
        }
        assert_eq!(accepted, 10_000);
        if trial > 0 {
            times.push(start.elapsed().as_nanos() as f64 / 10_000.0);
        }
    }
    times.sort_by(f64::total_cmp);
    eprintln!(
        "crossing-query 160 vehicles, ns/query: min={:.1} median={:.1} max={:.1}",
        times[0], times[3], times[6]
    );
}
