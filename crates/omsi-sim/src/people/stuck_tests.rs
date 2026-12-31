//! #3790: a pedestrian no step can free is deleted after two minutes of walking in place
//! (a zebra whose kerb is too close, a bus standing over the crossing), while one that the
//! crowd only held up for a moment goes on walking.

use super::*;
use std::path::Path;

/// An empty world: the fixture adds the wall and the two thin parked boxes.
#[derive(Default)]
pub(super) struct Bare {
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
fn waiting_to_cross_keeps_the_walker_clear_of_the_first_lane() {
    use crate::traffic::LaneBuilder;
    let mut s = Stuck::new();
    let mut net = Network::default();
    let path = |a, b| {
        LaneBuilder::polyline(
            vec![DVec3::new(0.0, a, 0.0), DVec3::new(0.0, b, 0.0)],
            LaneKind::Sidewalk,
            1.8,
        )
    };
    net.lanes.push(path(-4.0, 0.0));
    net.lanes.push(path(0.0, 15.0));
    net.lanes.push(LaneBuilder::polyline(
        vec![DVec3::new(-10.0, 0.6, 0.0), DVec3::new(10.0, 0.6, 0.0)],
        LaneKind::Street,
        3.4,
    ));
    net.link(1.5);
    let mut ped = PedNet::build(&net);
    let cars = [(DVec2::new(-4.0, 0.6), DVec2::ZERO, 6.0)];
    for id in 1..=15 {
        let mut walk = PedWalk::new(
            vec![
                Leg {
                    lane: 0,
                    a: 0.0,
                    b: 4.0,
                },
                Leg {
                    lane: 1,
                    a: 0.0,
                    b: 15.0,
                },
            ],
            true,
            0.0,
        );
        walk.s = 4.0;
        s.sim.people[0].id = id;
        s.sim.people[0].position = DVec3::ZERO;
        for _ in 0..150 {
            let want = s
                .sim
                .walk_want_with(Some(&mut ped), 0, &mut walk, &net, None, &cars, s.dt);
            s.sim.people[0].position += want.vel.extend(0.0) * s.dt as f64;
        }
        assert_eq!(walk.leg, 0);
        assert!(s.sim.people[0].position.y <= 0.6 - 1.7 - BODY_OUTSIDE);
        s.sim
            .walk_want_with(Some(&mut ped), 0, &mut walk, &net, None, &[], s.dt);
        assert_eq!(walk.leg, 1);
    }
}

#[test]
fn a_walker_at_the_middle_of_a_stopped_bumper_walks_round_it() {
    let mut s = Stuck::new();
    s.world = Bare::default();
    let front = 2.0 + BODY_OUTSIDE;
    s.world.parked = Arc::new(vec![crate::collision::Obb {
        center: DVec2::new(0.0, front + 4.8),
        half: DVec2::new(1.24, 4.8),
        heading: 0.0,
        z0: -1.0,
        z1: 3.0,
        velocity: DVec2::ZERO,
        mass: 0.0,
        pole: None,
        id: 1,
    }]);
    let mut cleared = false;
    for _ in 0..(35.0 / s.dt) as usize {
        s.frame(0.0);
        let p = &s.sim.people[0];
        let at = p.position;
        if (front..front + 9.6).contains(&at.y) {
            assert!(at.x.abs() >= 1.24, "walked through the bus at {at:?}");
        }
        cleared |= at.x.abs() > 1.24 + BODY_OUTSIDE;
        if at.y > front + 10.0 {
            assert!(cleared);
            return;
        }
    }
    panic!("walker still at {:?}", s.sim.people[0].position);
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
