//! Native adapters must feed the same docking and collision inputs as the graphical host.
use glam::{DVec2, DVec3};
use omsi_sim::ai_traffic::setup::RandomTypes;
use omsi_sim::collision::{CollisionWorld, Obb};
use omsi_sim::traffic::{LaneBuilder, LaneKind, Network};
use omsi_sim::world_data::{WorldCell, WorldData};
use omsi_sim::{SimClock, VehicleHost, VehicleInstance, VehicleType};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture {
    dir: PathBuf,
    ty: Arc<VehicleType>,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omsi-native-ai-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("bus.bus"),
            "[model]\nmodel.cfg\n[mass]\n7\n[boundingbox]\n2.5\n12\n3\n0\n0\n1.5\n",
        )
        .unwrap();
        std::fs::write(dir.join("model.cfg"), "").unwrap();
        let mut ty = VehicleType::load_ai(&dir, &dir.join("bus.bus")).unwrap();
        ty.def.ai_brake_performance = Some([1.0, 1.0, 1.0, 1.0, -2.0]);
        let ty = Arc::new(ty);
        Self { dir, ty }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The stops of a bus put out on lane `start` of the section, as `dispatch::put_out` has them.
fn road_stops(
    net: &Network,
    section: &[usize],
    start: usize,
    raw: &[(usize, f32, f32, f64, i64, f32)],
    ty: &VehicleType,
) -> Vec<omsi_sim::ai_traffic::bus_service::Stop> {
    let mut stops = raw.to_vec();
    omsi_sim::timetable_run::place_stops(net, section, 0, &mut stops, ty, false);
    omsi_sim::timetable_run::stops_ahead(stops, start, 0.0)
        .into_iter()
        .map(omsi_sim::ai_traffic::bus_service::Stop::from_tuple)
        .collect()
}

#[test]
fn native_docking_takes_the_stop_side_and_offset() {
    let f = Fixture::new();
    for width in [2.4, 3.0, 5.0] {
        for left in [false, true] {
            let net = Network {
                lanes: vec![LaneBuilder::arc(
                    DVec3::ZERO,
                    0.0,
                    100.0,
                    0.0,
                    0.0,
                    LaneKind::Street,
                    width,
                )],
                left_hand: left,
                ..Default::default()
            };
            let sign = if left { -1.0 } else { 1.0 };
            let raw = [(0, 50.0, sign * 4.0, 60.0, 42, 0.0)];
            let stops = road_stops(&net, &[0], 0, &raw, &f.ty);
            // (the bay is no longer cut to the lane here: the bus keeps off a kerb it finds
            // there, `omsi_sim::ai_traffic::bus_service::kerb`, as a game's does)
            assert!(stops[0].bay * sign > 0.0, "docks on the stop's side");
            assert!(
                stops[0].s < 50.0,
                "stop alignment must include the authored stopping offset"
            );
            assert_eq!((stops[0].id, stops[0].depart), (42, 60.0));
        }
    }
}

#[test]
fn docking_shift_precedes_native_route_prefix_removal() {
    let f = Fixture::new();
    let a = LaneBuilder::arc(DVec3::ZERO, 0.0, 100.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let b = LaneBuilder::arc(a.end(), 0.0, 100.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let net = Network {
        lanes: vec![a, b],
        ..Default::default()
    };
    // Its pole is on lane 1, but the bus's origin must stand back on lane 0.
    let raw = [(1, 0.1, 4.0, 60.0, 42, 0.0)];
    let stops = road_stops(&net, &[0, 1], 0, &raw, &f.ty);
    assert_eq!(stops[0].ri, 0);
    assert!(stops[0].s > 90.0 && stops[0].s < 100.0);
    assert!(road_stops(&net, &[0, 1], 1, &raw, &f.ty).is_empty());
}

fn host_with_obstacle(f: &Fixture, turning: bool) -> (crate::simulation::CpuSimulation, Obb) {
    let first = LaneBuilder::arc(DVec3::ZERO, 0.0, 120.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let bend = LaneBuilder::arc(
        first.end(),
        0.0,
        15.0 * std::f64::consts::FRAC_PI_2,
        15.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let (at, heading) = if turning {
        bend.at(10.0)
    } else {
        first.at(100.0)
    };
    let tail = LaneBuilder::arc(bend.end(), 90.0, 200.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let net = Network {
        lanes: vec![first, bend, tail],
        ..Default::default()
    };
    let obstacle = Obb {
        center: at.truncate(),
        half: DVec2::new(4.0, 0.3),
        heading: f64::from(heading).to_radians(),
        z0: -0.5,
        z1: 3.0,
        ..Obb::point(DVec3::ZERO, 0.0)
    };
    let mut collision = CollisionWorld::default();
    collision.add(obstacle);
    let mut data = WorldData::default();
    Arc::make_mut(&mut data.lists).collision = Arc::new(collision);
    let world = Arc::new(WorldCell::new(data));
    let random = RandomTypes {
        types: vec![],
        groups: vec![],
        group_curves: false,
        group_uvg: vec![],
        uvg_defaults: vec![],
    };
    let mut traffic = crate::traffic::assemble(&f.dir, net, random, vec![], vec![], 0);
    let vehicle = VehicleInstance::new(f.ty.clone(), VehicleHost::new(SimClock::default()));
    traffic.place_car(
        vehicle,
        LaneKind::Street,
        0,
        30.0,
        f.ty.clone(),
        42,
        None,
        Some(1),
        Some(10.0),
        None,
    );
    (
        crate::simulation::CpuSimulation::new(&f.dir, world, traffic, 0),
        obstacle,
    )
}

#[test]
fn native_ai_observes_scenery_on_straights_and_tight_turns() {
    for length in [4.5, 12.0] {
        let mut f = Fixture::new();
        let def = &mut Arc::get_mut(&mut f.ty).unwrap().def;
        def.bounding_box.as_mut().unwrap()[1] = length;
        def.mass = if length < 5.0 { 1.4 } else { 7.0 };
        for turning in [false, true] {
            let (mut host, obstacle) = host_with_obstacle(&f, turning);
            let (mut graphical_inputs, _) = host_with_obstacle(&f, turning);
            graphical_inputs.traffic.occluders =
                Some(graphical_inputs.world.snapshot().lists.collision.clone());
            let mut stopped = 0;
            for _ in 0..1000 {
                host.step(0.02);
                // The graphical adapter supplies occluders before the shared traffic step.
                graphical_inputs.traffic.advance(0.02, None);
                let car = &host.traffic.cars[0];
                let reference = &graphical_inputs.traffic.cars[0];
                assert!(
                    (car.vehicle.position - reference.vehicle.position).length() < 1e-6,
                    "native trajectory differs from the graphical collision inputs: length={length}, turning={turning}, obstacle={:?}",
                    obstacle.center
                );
                assert!((car.state.speed - reference.state.speed).abs() < 1e-6);
                stopped += (car.state.speed < 0.05) as usize;
            }
            assert!(
                stopped > 50,
                "native AI never stopped for the obstacle, turning={turning}"
            );
            // Tile streaming/Chrono can replace the collision Arc. Do not hold the old world.
            host.world.update(|data| {
                Arc::make_mut(&mut data.lists).collision = Arc::new(CollisionWorld::default())
            });
            for _ in 0..1500 {
                host.step(0.02);
                if host.traffic.cars.is_empty() {
                    break;
                }
            }
            assert!(
                host.traffic.cars.is_empty() || host.traffic.cars[0].state.odometer > 140.0,
                "AI did not resume after obstacle removal"
            );
        }
    }
}
