//! The timetable's vehicles on a small map of their own: a bus, a tram, a train of three cars.
use crate::timetable::CpuTimetable;
use glam::DVec3;
use omsi_cfg::transport::{ModeSet, TransportMode};
use omsi_sim::SimClock;
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::ai_traffic::setup::RandomTypes;
use omsi_sim::ai_traffic::viewer::Viewer;
use omsi_sim::traffic::{LaneBuilder, LaneKey, LaneKind, Network};
use omsi_sim::world_data::{WorldCell, WorldData};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const NOON: f64 = 12.0 * 3600.0;

/// A straight way of four lanes (300 m each) running north along x = 0, with stops at 100 m
/// and 1100 m, served by one line.
struct Town {
    dir: PathBuf,
    world: Arc<WorldCell>,
    kind: LaneKind,
}

impl Drop for Town {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Lane `n` (1..=4) of the way, whose last two lie on the next tile, or (5..=8) of the way back.
fn key(n: i64) -> LaneKey {
    LaneKey {
        tile: (0, if (3..=6).contains(&n) { 1 } else { 0 }),
        id: n,
        path: 0,
    }
}

impl Town {
    /// `group`: the `ailists.cfg` group "Cars".
    fn new(kind: LaneKind, group: &str) -> Town {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omsi-server-town-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let write = |name: &str, text: &str| {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("model.cfg", "");
        let body = "[model]\nmodel.cfg\n[boundingbox]\n2.5\n12\n3\n0\n0\n1.5\n";
        write("bus.bus", &format!("{body}[mass]\n7\n"));
        write("tram.bus", &format!("{body}[mass]\n30\n[boogies]\n6\n"));
        write("train.zug", "tram.bus\n0\ntram.bus\n0\ntram.bus\n1\n");
        write("map/ailists.cfg", group);
        write(
            "map/TTData/Busstops.cfg",
            "[busstop]\nAlpha\n0\n101\n0\n0\n0\n[busstop]\nBeta\n0\n102\n0\n0\n0\n",
        );
        write(
            "map/TTData/A.ttp",
            "[trip]\nA\nBeta\n7\n[station_typ2]\n101\n[station_typ2]\n102\n[profile]\nNormal\n3\n",
        );
        let track = |lanes: std::ops::RangeInclusive<i64>| -> String {
            lanes
                .map(|n| format!("[track_entry]\n{n}\n0\n{}\n0\n300\n0\n0\n", key(n).tile.1))
                .collect()
        };
        write("map/TTData/A.ttr", &track(1..=4));
        write("map/TTData/B.ttr", &track(5..=8));
        write(
            "map/TTData/B.ttp",
            "[trip]\nB\nAlpha\n7\n[trainreverse]\n[station_typ2]\n102\n[station_typ2]\n101\n[profile]\nNormal\n3\n",
        );
        let back = if kind == LaneKind::Rail {
            "[addtrip]\nB\n0\n725\n"
        } else {
            ""
        };
        write(
            "map/TTData/7.ttl",
            &format!("[newtour]\n1\nCars\n1023\n[addtrip]\nA\n0\n720\n{back}"),
        );
        let mut data = WorldData::default();
        let map = Arc::make_mut(&mut data.map);
        map.root = dir.clone();
        map.map_dir = dir.join("map");
        map.raw_tiles = vec![(0, 0), (0, 1)];
        map.date = 20221010;
        map.ailists = omsi_map::AiLists::load(&dir.join("map/ailists.cfg")).unwrap();
        data.tile_files = Some(Arc::new([(0, 0), (0, 1)].into_iter().collect()));
        let at = |y: f64| (DVec3::new(3.0, y, 0.0), [0.0; 3]);
        Arc::make_mut(&mut data.objects).add_index([(101, at(100.0)), (102, at(1100.0))], []);
        let flat = omsi_map::Terrain::flat();
        let ground = Arc::make_mut(&mut data.ground);
        for y in 0..5 {
            ground.terrains.insert((0, y), Arc::new(flat.clone()));
        }
        Town {
            dir,
            world: Arc::new(WorldCell::new(data)),
            kind,
        }
    }

    /// The first `lanes` lanes of the way are loaded.
    fn traffic(&self, lanes: usize) -> TrafficSim {
        let mut net = Network::default();
        net.extend(self.lanes(0..lanes), omsi_sim::traffic::LINK_TOLERANCE);
        let random = RandomTypes {
            types: vec![],
            groups: vec![],
            group_curves: false,
            group_uvg: vec![],
            uvg_defaults: vec![],
        };
        let mut t = crate::traffic::assemble(&self.dir, net, random, vec![], vec![], 0);
        t.lane_tiles.extend((1..=lanes as i64).map(|n| key(n).tile));
        t.day_time = NOON - 5.0;
        t
    }

    /// The rails back south, beside the way (their lanes 5..=8).
    fn way_back(&self, t: &mut TrafficSim) {
        let lanes = (0..4).map(|k| {
            let from = DVec3::new(0.0, 1200.0 - 300.0 * k as f64, 0.0);
            let mut l = LaneBuilder::arc(from, 180.0, 300.0, 0.0, 0.0, self.kind, 3.0);
            l.key = Some(key(k as i64 + 5));
            l
        });
        t.net
            .extend(lanes.collect(), omsi_sim::traffic::LINK_TOLERANCE);
    }

    fn lanes(&self, range: std::ops::Range<usize>) -> Vec<omsi_sim::traffic::Lane> {
        range
            .map(|k| {
                let from = DVec3::new(0.0, 300.0 * k as f64, 0.0);
                let mut l = LaneBuilder::arc(from, 0.0, 300.0, 0.0, 0.0, self.kind, 3.0);
                l.key = Some(key(k as i64 + 1));
                l
            })
            .collect()
    }

    fn timetable(&self, modes: ModeSet) -> CpuTimetable {
        CpuTimetable::new(&self.dir, &self.world, modes, &SimClock::default(), 8)
    }

    /// The server's world until `until` seconds past noon: its timetable, its roads, what it takes away.
    fn run(&self, timetable: &mut CpuTimetable, t: &mut TrafficSim, until: f64) {
        let clock = SimClock::default();
        while t.day_time < NOON + until {
            timetable.tick(&self.world, t, &clock, 1.0);
            for _ in 0..20 {
                t.advance(0.05, None);
            }
            crate::dispatch::clear_away(t, &self.world.snapshot());
        }
    }
}

fn buses() -> String {
    "[aigroup_2]\nCars\n\nbus.bus\t1\n[end]\n".into()
}

#[test]
fn a_bus_leaves_on_time_serves_its_stops_and_goes_at_the_end_of_its_tour() {
    let town = Town::new(LaneKind::Street, &buses());
    let mut timetable = town.timetable(ModeSet::of(TransportMode::Bus));
    let mut t = town.traffic(4);
    town.run(&mut timetable, &mut t, 30.0);
    assert_eq!(t.cars.len(), 1, "the departure of 12:00 is out");
    let y = t.cars[0].vehicle.position.y;
    assert!((60.0..115.0).contains(&y), "at its first stop: {y}");
    town.run(&mut timetable, &mut t, 90.0);
    assert!(t.cars[0].vehicle.position.y > 150.0, "it has left");
    town.run(&mut timetable, &mut t, 400.0);
    assert!(t.cars.is_empty(), "its tour is over, nobody sees it go");
}

#[test]
fn a_bus_goes_on_with_the_tiles_and_waits_for_them_at_their_edge() {
    let town = Town::new(LaneKind::Street, &buses());
    let mut timetable = town.timetable(ModeSet::of(TransportMode::Bus));
    let mut t = town.traffic(2);
    // (somebody stands at the edge of the map: the bus waits there in their sight)
    t.lan_eyes = vec![Viewer::lan_player(DVec3::new(10.0, 560.0, 0.0), 180.0)];
    town.run(&mut timetable, &mut t, 95.0);
    let id = t.cars[0].id;
    assert!(t.cars[0].route_open(), "more of its way is to come");
    let y = t.cars[0].vehicle.position.y;
    assert!((570.0..600.0).contains(&y), "at the edge: {y}");
    t.lanes_generation += 1;
    t.lane_tiles.insert((0, 1));
    let more = town.lanes(2..4);
    t.net.extend(more, omsi_sim::traffic::LINK_TOLERANCE);
    town.run(&mut timetable, &mut t, 130.0);
    let bus = t.cars.iter().find(|c| c.id == id).expect("the same bus");
    assert!(bus.vehicle.position.y > 650.0, "{}", bus.vehicle.position.y);
}

#[test]
fn trams_and_trains_run_with_all_their_cars() {
    for (file, cars) in [("tram.bus", 1), ("train.zug", 3)] {
        let group = format!("[aigroup_2]\nCars\n\n{file}\t1\n[end]\n");
        let town = Town::new(LaneKind::Rail, &group);
        let mut timetable = town.timetable(ModeSet::of(TransportMode::Tram));
        let mut t = town.traffic(4);
        town.run(&mut timetable, &mut t, 15.0);
        assert_eq!(t.cars.len(), 1, "{file} is out");
        assert_eq!(1 + t.cars[0].vehicle.trailers.len(), cars, "{file}");
        town.run(&mut timetable, &mut t, 90.0);
        let train = &t.cars[0];
        assert!(train.vehicle.position.y > 150.0, "{file} runs");
        for car in &train.vehicle.trailers {
            assert!(car.position.x.abs() < 0.2, "{file}: a car off the rails");
        }
    }
}

#[test]
fn players_see_every_car_of_a_train_and_it_turns_round_at_its_terminus() {
    let group = "[aigroup_2]\nCars\n\ntrain.zug\t1\n[end]\n";
    let town = Town::new(LaneKind::Rail, group);
    let mut timetable = town.timetable(ModeSet::of(TransportMode::Tram));
    let mut t = town.traffic(4);
    town.way_back(&mut t);
    let mut sync = crate::ai_sync::HeadlessTrafficSync::default();
    let mut rows = |t: &mut TrafficSim| {
        sync.update(t, &town.dir);
        let shown = sync.table.iter().map(|slot| {
            let look = sync.table.look(slot.look).unwrap();
            let (file, alone) = omsi_lan::coupled::file_of(look);
            assert_eq!(file, "tram.bus");
            assert_eq!(omsi_lan::coupled::car_of(slot.key), t.cars[0].id);
            let north = slot.row.heading_deg() < 1.0;
            (
                alone,
                north,
                slot.row.speed.signum(),
                slot.row.position()[1],
            )
        });
        let mut shown: Vec<_> = shown.collect();
        shown.sort_by(|a, b| b.3.total_cmp(&a.3));
        shown
    };
    town.run(&mut timetable, &mut t, 90.0);
    let going = rows(&mut t);
    let ways: Vec<_> = going.iter().map(|r| (r.0, r.1, r.2)).collect();
    let (alone, turned) = ((true, true, 1), (true, false, -1));
    assert_eq!(ways, [(false, true, 1), alone, turned], "front to back");
    assert!(going[0].3 > going[1].3 + 5.0 && going[1].3 > going[2].3 + 5.0);
    // 12:05: the last car leads the way back
    let id = t.cars[0].id;
    let leads = |t: &TrafficSim| {
        let c = &t.cars[0];
        c.consist_reversed && c.state.speed > 1.0 && c.vehicle.position.y < 1000.0
    };
    let mut until = 90.0;
    while !leads(&t) && until < 420.0 {
        until += 2.0;
        town.run(&mut timetable, &mut t, until);
    }
    assert!(until > 300.0, "it waited for its departure");
    assert_eq!(t.cars[0].id, id, "the same train");
    let back = rows(&mut t);
    let ways: Vec<_> = back.iter().map(|r| (r.0, r.1, r.2)).collect();
    assert_eq!(ways.len(), 3);
    assert_eq!(ways[2], (false, false, 1), "it leads, southward: {back:?}");
    assert_eq!(ways[..2], [(true, true, -1); 2], "{back:?}");
    // its tour is over: it goes, nobody sees it
    town.run(&mut timetable, &mut t, 800.0);
    assert!(t.cars.is_empty(), "the train is taken away at the end");
}

#[test]
fn a_map_for_trams_leaves_its_buses_in_the_depot() {
    let town = Town::new(LaneKind::Street, &buses());
    let mut timetable = town.timetable(ModeSet::of(TransportMode::Tram));
    let mut t = town.traffic(4);
    town.run(&mut timetable, &mut t, 30.0);
    assert!(t.cars.is_empty());
}

#[test]
fn nothing_comes_or_goes_before_a_players_eyes() {
    let town = Town::new(LaneKind::Street, &buses());
    let mut t = town.traffic(4);
    let at = DVec3::new(0.0, 100.0, 0.0);
    let data = town.world.snapshot();
    assert!(
        crate::dispatch::unseen(&t, &data, at, 6.0),
        "nobody is there"
    );
    t.lan_eyes = vec![Viewer::lan_player(at + DVec3::new(30.0, 0.0, 0.0), 180.0)];
    assert!(!crate::dispatch::unseen(&t, &data, at, 6.0));
}

/// A player joined to a host of their own, telling `pose`.
pub(crate) fn joined(pose: &omsi_net::Pose) -> (omsi_net::LanSession, omsi_net::LanSession) {
    use omsi_net::{LanSession, Pose, WorldInfo};
    let mut host = LanSession::host(0, "Dedicated", WorldInfo::default(), true).unwrap();
    let port = host.local_addr().unwrap().port();
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut player = LanSession::join_addr(vec![addr], None, "a", WorldInfo::default()).unwrap();
    for _ in 0..180 {
        host.tick(0.06, &Pose::default());
        player.tick(0.06, pose);
        if host.peers().any(|p| p.has_pose && p.has_info) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(host.peers().any(|p| p.has_pose && p.has_info));
    (host, player)
}

#[test]
fn a_tour_a_player_takes_has_no_bus_of_the_timetable_beside_it() {
    let town = Town::new(LaneKind::Street, &buses());
    let mut timetable = town.timetable(ModeSet::of(TransportMode::Bus));
    let mut t = town.traffic(4);
    town.run(&mut timetable, &mut t, 30.0);
    assert_eq!(t.cars.len(), 1, "the departure of 12:00 is out");
    let (host, _player) = joined(&omsi_net::Pose {
        bus: "Vehicles/Bus.bus".into(),
        flags: omsi_net::FLAG_VEHICLE,
        tour: "7/1".into(),
        ..Default::default()
    });
    let mut people = omsi_sim::people::PeopleSim::new(&town.dir, 0);
    timetable.follow_players(&host, &mut people);
    town.run(&mut timetable, &mut t, 60.0);
    assert!(t.cars.is_empty(), "the tour is the player's now");
}

#[test]
fn a_player_on_foot_is_told_of_every_car_around_the_nearest_first() {
    use omsi_sim::{VehicleHost, VehicleInstance, VehicleType};
    let town = Town::new(LaneKind::Street, &buses());
    let mut t = town.traffic(4);
    let ty = Arc::new(VehicleType::load_ai(&town.dir, &town.dir.join("bus.bus")).unwrap());
    // (the nearest is the last of the list)
    for i in (1..=200).rev() {
        let y = i * 3;
        let car = VehicleInstance::new(ty.clone(), VehicleHost::new(SimClock::default()));
        let (lane, s) = ((y / 300) as usize, (y % 300) as f32);
        t.place_car(
            car,
            LaneKind::Street,
            lane,
            s,
            ty.clone(),
            1,
            None,
            None,
            None,
            None,
        );
    }
    let mut cars = crate::ai_sync::HeadlessTrafficSync::default();
    cars.update(&mut t, &town.dir);
    let nearest = cars.table.id_of(t.cars[199].id).unwrap().raw();
    let pose = omsi_net::Pose {
        walker: Some(omsi_net::Walker::default()),
        ..Default::default()
    };
    let (mut host, mut player) = joined(&pose);
    let mut sync = crate::context_sync::HeadlessContextSync::default();
    let mut told: Vec<u32> = Vec::new();
    for _ in 0..400 {
        sync.tick(&mut host, &t, &cars.table, 0.1);
        std::thread::sleep(std::time::Duration::from_millis(1));
        player.tick(0.1, &pose);
        let packets = player.take_ai_contexts();
        told.extend(
            packets
                .iter()
                .map(|p| u32::from_le_bytes(p[2..6].try_into().unwrap())),
        );
    }
    assert_eq!(told.first(), Some(&nearest));
    told.sort_unstable();
    let times: Vec<_> = told.chunk_by(|a, b| a == b).map(|c| c.len()).collect();
    assert_eq!(times.len(), 200);
    assert!(times.iter().all(|&n| n > 4), "the far ones too: {times:?}");
}

/// The town with doors on its bus, people to spawn and their places at the stop "Alpha".
fn town_with_passengers() -> (Town, CpuTimetable, crate::simulation::CpuSimulation) {
    let town = Town::new(LaneKind::Street, &buses());
    for (name, text) in [
        (
            "bus.bus",
            "[model]\nmodel.cfg\n[boundingbox]\n2.5\n12\n3\n0\n0\n1.5\n[mass]\n7\n[passengercabin]\ncabin.cfg\n[paths]\npaths.cfg\n",
        ),
        (
            "paths.cfg",
            "[pathpnt]\n1.1\n4\n0.4\n[pathpnt]\n0\n4\n0.4\n[pathpnt]\n0\n-4\n0.4\n[pathpnt]\n1.1\n-4\n0.4\n[pathlink]\n0\n1\n[pathlink]\n1\n2\n[pathlink]\n2\n3\n",
        ),
        ("Humans/A/person.hum", "[model]\nmodel.cfg\n"),
        ("Humans/A/model.cfg", ""),
    ] {
        let path = town.dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut cabin = String::from("[entry]\n0\n{noticketsale}\n[exit]\n3\n");
    for k in 0..12 {
        let (x, y) = ([-0.7, 0.7][k % 2], -3.0 + (k / 2) as f64);
        cabin += &format!("[passpos]\n{x}\n{y}\n0.4\n0.45\n0\n");
    }
    std::fs::write(town.dir.join("cabin.cfg"), cabin).unwrap();
    town.world.update(|data| {
        let lists = Arc::make_mut(&mut data.lists);
        for (id, y, name) in [(101, 100.0, "Alpha"), (102, 1100.0, "Beta")] {
            let at = DVec3::new(3.0, y, 0.0);
            lists.bus_stops.push((id, at, 0.0, name.into()));
        }
        for k in 0..8 {
            let at = DVec3::new(9.0, 92.0 + k as f64, 0.0);
            lists
                .waiting_places
                .push(omsi_sim::world_data::WaitingPlace {
                    object: 200 + k,
                    origin: at,
                    pos: at,
                    face: 270.0,
                    height: 0.0,
                });
        }
    });
    let timetable = town.timetable(ModeSet::of(TransportMode::Bus));
    let mut sim =
        crate::simulation::CpuSimulation::new(&town.dir, town.world.clone(), town.traffic(4), 64);
    sim.people.players_only = true;
    sim.people.density = 1.0;
    sim.people.stop_targets = Some(timetable.sim.stop_targets());
    let world = town.world.snapshot();
    sim.people.populate(&*world, DVec3::new(10.0, 100.0, 0.0));
    // (nobody comes on their own)
    sim.people.stops.get_mut(&101).unwrap().enter_max = 0.0;
    (town, timetable, sim)
}

/// A second of the server's world.
fn second(town: &Town, timetable: &mut CpuTimetable, sim: &mut crate::simulation::CpuSimulation) {
    timetable.tick(&town.world, &mut sim.traffic, &SimClock::default(), 1.0);
    for _ in 0..20 {
        sim.step(0.05);
        sim.discard_presentation_events_after_publish();
    }
}

#[test]
fn a_bus_waits_until_everybody_at_its_stop_is_in() {
    let (town, mut timetable, mut sim) = town_with_passengers();
    sim.people.lan_centers = vec![DVec3::new(10.0, 100.0, 0.0)];
    let world = town.world.snapshot();
    for _ in 0..8 {
        assert!(sim.people.spawn_waiting(&*world, 101).is_some());
    }
    let mut seconds = 0;
    while !(sim.traffic.cars.iter()).any(|c| c.vehicle.position.y > 120.0) {
        second(&town, &mut timetable, &mut sim);
        seconds += 1;
        assert!(seconds < 120, "it never left");
    }
    let outside = sim.people.people.iter();
    let outside = outside.filter(|p| p.place == omsi_sim::people::Place::Ground);
    assert_eq!(outside.count(), 0, "left behind after {seconds} s");
    assert!(sim.people.holds.is_empty());
}

#[test]
fn a_bus_stops_for_a_player_on_foot_and_for_one_who_asks_to_get_off() {
    let (town, mut timetable, mut sim) = town_with_passengers();
    let on_foot = |at: DVec3, speed: f32| omsi_net::Pose {
        walker: Some(omsi_net::Walker {
            x: at.x,
            y: at.y,
            z: at.z,
            speed,
            ..Default::default()
        }),
        ..Default::default()
    };
    let stop = DVec3::new(3.0, 100.0, 0.0);
    let wanted = |sim: &crate::simulation::CpuSimulation| {
        let wishes = sim.traffic.stop_wishes.as_ref().unwrap();
        wishes.1.contains(&101)
    };
    let (mut host, _walks) = joined(&on_foot(stop, 1.4));
    sim.sync_host_clients(&mut host);
    sim.step(0.05);
    assert!(!wanted(&sim), "they only walk past");
    let (mut host, _stands) = joined(&on_foot(stop, 0.0));
    sim.sync_host_clients(&mut host);
    sim.step(0.05);
    assert!(wanted(&sim));

    while sim.people.last_buses.is_empty() {
        second(&town, &mut timetable, &mut sim);
        assert!(sim.traffic.day_time < NOON + 60.0);
    }
    let id = sim.traffic.cars[0].id;
    let mut cars = crate::ai_sync::HeadlessTrafficSync::default();
    cars.update(&mut sim.traffic, &town.dir);
    let told = cars.table.id_of(id).unwrap().raw();
    assert_ne!(u64::from(told), id);
    let bus = &sim.people.last_buses[0];
    let exit = bus.world(bus.cabin.exits[0].inside);
    let (host, _rides) = joined(&on_foot(exit, 0.0));
    let from = host.peers().next().unwrap().pose.id;
    let request = format!("ai {told} exit 0");
    let table = Some(&cars.table);
    omsi_lan::door_requests::receive(&host, &mut sim.people, table, from, &request);
    sim.step(0.05);
    assert!(sim.traffic.stop_wishes.unwrap().0.contains(&id));
}

#[test]
fn without_passengers_the_buses_call_at_every_stop() {
    let (_town, _timetable, mut sim) = town_with_passengers();
    sim.people.density = 0.0;
    sim.step(0.05);
    assert!(sim.traffic.stop_wishes.is_none());
}

#[test]
fn the_server_knows_the_signals_of_the_map() {
    let town = Town::new(LaneKind::Rail, &buses());
    let routes = "[signalroute]\n0\n[signal]\n900\n0\n\
                  [entry]\n2\n0\n0\n0\n[entry]\n3\n0\n1\n0\n";
    std::fs::write(town.dir.join("map/signalroutes.cfg"), routes).unwrap();
    let mut timetable = town.timetable(ModeSet::of(TransportMode::Tram));
    let mut t = town.traffic(4);
    town.run(&mut timetable, &mut t, 0.0);
    assert_eq!(t.signal_routes.count(), 1);
}

#[test]
fn a_train_that_gives_up_at_a_signal_goes_once_nobody_sees_it() {
    let group = "[aigroup_2]\nCars\n\ntrain.zug\t1\n[end]\n";
    let town = Town::new(LaneKind::Rail, group);
    let car = town.dir.join("tram.bus");
    let text = std::fs::read_to_string(&car).unwrap();
    std::fs::write(&car, text + "[type]\n2\n").unwrap();
    let mut timetable = town.timetable(ModeSet::of(TransportMode::Tram));
    let mut t = town.traffic(4);
    town.run(&mut timetable, &mut t, 90.0);
    let c = &mut t.cars[0];
    assert!(c.is_train() && !c.at_station() && !c.trip_done());
    (c.stopped, c.light_at) = (300.0, Some(20.0));
    let back = c.vehicle.position - DVec3::new(0.0, 400.0, 0.0);
    let data = town.world.snapshot();
    t.lan_eyes = vec![Viewer::lan_player(back, 0.0)];
    assert_eq!(crate::dispatch::clear_away(&mut t, &data), 0, "in view");
    t.cars[0].gone = true;
    assert_eq!(crate::dispatch::clear_away(&mut t, &data), 0, "in view");
    t.lan_eyes = vec![Viewer::lan_player(back, 180.0)];
    assert_eq!(crate::dispatch::clear_away(&mut t, &data), 1);
}
