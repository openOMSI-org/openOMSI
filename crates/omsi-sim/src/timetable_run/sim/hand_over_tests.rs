use super::*;
use crate::ai_traffic::model::BusSetup;
use crate::ai_traffic::service_tests::Fixture;
use crate::timetable_run::sim::boards::tests::{schedule, tours};
use crate::traffic::{LaneBuilder, LaneKey, LaneKind, Network};
use glam::DVec3;

struct MapWorld {
    path: PathBuf,
    ai: omsi_map::AiLists,
    positions: crate::world_data::ObjectPlaces,
}

impl TimetableWorld for MapWorld {
    fn root(&self) -> &Path {
        &self.path
    }
    fn map_dir(&self) -> &Path {
        &self.path
    }
    fn chrono_dirs(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn ailists(&self) -> &omsi_map::AiLists {
        &self.ai
    }
    fn raw_tiles(&self) -> Vec<(i32, i32)> {
        Vec::new()
    }
    fn has_tile(&self, _: (i32, i32)) -> bool {
        true
    }
    fn date(&self) -> i32 {
        20221010
    }
    fn object_positions(&self) -> &crate::world_data::ObjectPlaces {
        &self.positions
    }
    fn stop_side(&self, _: i64) -> f32 {
        0.0
    }
}

const KEY: fn(i64) -> LaneKey = |id| LaneKey {
    tile: (0, 0),
    id,
    path: 0,
};

/// A road north of three lanes of 500 m (splines 1, 2, 3) with stops 42 at 100 m, 43 at 700 m
/// and 44 at 1300 m, and tour "1" along it at 10:00, 11:00 and 12:00 (tour "2" at 11:30).
fn town(f: &Fixture) -> (ScheduleSim, TrafficSim, MapWorld) {
    let mut lanes: Vec<_> = (0..3)
        .map(|k| {
            let from = DVec3::new(0.0, 500.0 * k as f64, 0.0);
            LaneBuilder::arc(from, 0.0, 500.0, 0.0, 0.0, LaneKind::Street, 3.5)
        })
        .collect();
    for (k, l) in lanes.iter_mut().enumerate() {
        l.key = Some(KEY(k as i64 + 1));
    }
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net.build_grid();
    net.compute_reach();
    for k in 0..3 {
        net.by_key.insert(KEY(k as i64 + 1), vec![k]);
    }
    let mut t = TrafficSim::assemble(
        f.ty.def.path.parent().unwrap(),
        net,
        crate::ai_traffic::setup::RandomTypes {
            types: Vec::new(),
            groups: Vec::new(),
            group_curves: false,
            group_uvg: Vec::new(),
            uvg_defaults: Vec::new(),
        },
        Vec::new(),
        Default::default(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    );
    t.lane_tiles.insert((0, 0));
    let mut sim = schedule();
    tours(
        &mut sim,
        &[
            (36_000.0, "1", None),
            (39_600.0, "1", Some(0)),
            (41_400.0, "2", None),
            (43_200.0, "1", Some(1)),
        ],
    );
    sim.tile_coords = vec![(0, 0)];
    sim.data.trips[0].stations = vec![42, 43, 44];
    let tt = &mut sim.times[0][0];
    tt.stations = vec![(0.0, 0.0), (60.0, 80.0), (140.0, 140.0)];
    tt.stops = vec![true; 3];
    tt.duration = 140.0;
    let link = |from: i64, ids: &[i64]| omsi_timetable::StnLink {
        from_id: from,
        to_id: from + 1,
        entries: ids
            .iter()
            .map(|&id| omsi_timetable::StnLinkEntry {
                values: [id as f64, 0.0, 0.0, 500.0, 0.0, 0.0, 0.0],
            })
            .collect(),
        ..Default::default()
    };
    sim.data.stn_links = vec![link(42, &[1, 2]), link(43, &[2, 3])];
    let mut positions = crate::world_data::ObjectPlaces::default();
    let at = |y: f64| (DVec3::new(2.0, y, 0.0), [0.0; 3]);
    positions.add_index([(42, at(100.0)), (43, at(700.0)), (44, at(1300.0))], []);
    let world = MapWorld {
        path: PathBuf::new(),
        ai: Default::default(),
        positions,
    };
    (sim, t, world)
}

fn duty(next: usize) -> PlayerDuty {
    let trip = |departure: f64| PlannedTrip {
        name: String::new(),
        line: "1".into(),
        terminus: "Bahnhof".into(),
        departure,
        end: departure + 140.0,
        stops: Vec::new(),
    };
    let trips = vec![trip(36_000.0), trip(39_600.0), trip(43_200.0)];
    let mut d = PlayerDuty::new("1".into(), "1".into(), trips, 1, 0, false);
    d.next_stop = next;
    d
}

fn at(x: f64, y: f64, heading: f64, speed: f32) -> Given {
    Given {
        at: DVec3::new(x, y, 0.0),
        heading,
        speed,
        parts: Vec::new(),
    }
}

#[test]
fn the_bus_goes_on_from_where_it_is_to_the_stops_still_to_come() {
    let f = Fixture::new();
    let (mut sim, mut t, world) = town(&f);
    let i = sim.duty_departure(&duty(1)).expect("the 11:00");
    assert_eq!(i, 1);
    // 300 m along, a metre off the middle, a little askew: 43 and 44 are to come
    let bus = at(1.0, 300.0, 5.0, 9.0);
    let w = sim
        .place_given(i, 1, false, &bus, &f.ty, &world, &mut t)
        .expect("on its way");
    let p = &w.placing;
    assert!(!w.at_stop);
    assert!((p.s - 300.0).abs() < 0.1, "{}", p.s);
    assert_eq!(p.section, [0, 1, 2]);
    assert_eq!(p.stops.iter().map(|s| s.4).collect::<Vec<_>>(), [43, 44]);
    assert_eq!(p.served, [true, true, true]);
    assert_eq!((p.stops[0].0, p.stops[1].0), (1, 2));

    // on the second lane, past the 43: from there on
    let bus = at(0.0, 900.0, 0.0, 9.0);
    let w = sim
        .place_given(i, 2, false, &bus, &f.ty, &world, &mut t)
        .unwrap();
    assert_eq!(w.placing.section, [1, 2]);
    assert!((w.placing.s - 400.0).abs() < 0.1);
    let ids: Vec<_> = w.placing.stops.iter().map(|s| (s.0, s.4)).collect();
    assert_eq!(ids, [(1, 44)]);
}

#[test]
fn a_bus_standing_at_its_stop_serves_it_there() {
    let f = Fixture::new();
    let (mut sim, mut t, world) = town(&f);
    // (six metres past the point where the AI would stop, in the bay)
    let bus = at(1.4, 706.0, 0.0, 0.0);
    let w = sim
        .place_given(1, 1, true, &bus, &f.ty, &world, &mut t)
        .unwrap();
    assert!(w.at_stop);
    let first = w.placing.stops[0];
    assert_eq!((first.0, first.4), (0, 43));
    assert_eq!(first.1, w.placing.s);
    assert_eq!(w.placing.stops.len(), 2);
}

#[test]
fn off_its_way_or_turned_round_the_bus_is_not_on_its_trip() {
    let f = Fixture::new();
    let (mut sim, mut t, world) = town(&f);
    for bus in [
        at(12.0, 300.0, 0.0, 0.0),
        at(0.0, 300.0, 180.0, 0.0),
        at(0.0, 300.0, 90.0, 0.0),
        Given {
            at: DVec3::new(0.0, 300.0, 6.0),
            ..at(0.0, 0.0, 0.0, 0.0)
        },
    ] {
        let w = sim.place_given(1, 1, false, &bus, &f.ty, &world, &mut t);
        assert!(w.is_none(), "{bus:?}");
        assert!(t.lane_for_given(&bus).is_none(), "{bus:?}");
    }
    assert_eq!(t.lane_for_given(&at(3.0, 620.0, 20.0, 0.0)).unwrap().0, 1);
}

#[test]
fn the_tours_later_trips_are_the_ais_again() {
    let (mut sim, ..) = town(&Fixture::new());
    assert_eq!(sim.reserve_tour("1", "1"), 3);
    sim.bus_runs(9, 1);
    sim.give_tour_back(Some(1));
    let out: Vec<bool> = sim.departures.iter().map(|d| d.spawned).collect();
    assert_eq!(out, [true, true, false, false], "the 12:00 is to come");
    assert!(!sim.is_player_tour(1));
    assert_eq!(sim.car_of_departure(1), Some(9));
    // without a trip to go on with: whatever leaves from now on
    sim.reserve_tour("1", "1");
    sim.last_tod = 37_000.0;
    sim.give_tour_back(None);
    let out: Vec<bool> = sim.departures.iter().map(|d| d.spawned).collect();
    assert_eq!(out, [true, false, false, false]);
}

#[test]
fn nobody_waits_for_the_later_trips_of_a_tour_that_does_not_run_today() {
    let (mut sim, ..) = town(&Fixture::new());
    for d in &mut sim.departures {
        d.mask = 0;
    }
    sim.reserve_tour("1", "1");
    let mut driven: Vec<_> = sim.off_day_driven.iter().copied().collect();
    driven.sort_unstable();
    assert_eq!(driven, [0, 1, 3]);
    sim.give_tour_back(Some(1));
    assert!(sim.off_day_driven.iter().eq([&1]), "the trip the AI drives");
    sim.reserve_tour("1", "1");
    sim.give_tour_back(None);
    assert!(sim.off_day_driven.is_empty());
}

/// The bus is where the player left it and drives on without a jump, onto the middle of its
/// lane, and serves the stops to come.
#[test]
fn the_bus_given_drives_on_without_a_jump() {
    let f = Fixture::new();
    let (mut sim, mut t, world) = town(&f);
    let bus = at(1.2, 300.0, 6.0, 9.0);
    let p = sim
        .place_given(1, 1, false, &bus, &f.ty, &world, &mut t)
        .unwrap()
        .placing;
    t.day_time = 39_620.0;
    let setup = BusSetup {
        route: p.section.clone(),
        stops: p
            .stops
            .iter()
            .copied()
            .map(crate::ai_traffic::bus_service::Stop::from_tuple)
            .collect(),
        number: None,
        hof: None,
        timetable: sim.ai_timetable(1),
    };
    let vehicle = crate::VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let id = t.place_car(
        vehicle,
        LaneKind::Street,
        0,
        p.s,
        f.ty.clone(),
        7,
        None,
        None,
        Some(bus.speed),
        Some(setup),
    );
    t.stand_given(id, &bus, false);
    let car = |t: &TrafficSim| t.cars.iter().position(|c| c.id == id).unwrap();
    let c = &t.cars[car(&t)];
    assert!((c.vehicle.position - bus.at).truncate().length() < 0.05);
    assert!(
        (c.vehicle.heading - 6.0).abs() < 0.5,
        "{}",
        c.vehicle.heading
    );
    assert_eq!(c.state.speed, 9.0);
    let dt = crate::ai_traffic::fixed_step::SIM_DT;
    let (mut last, mut turned) = (c.vehicle.position, c.vehicle.heading);
    let mut served = false;
    for k in 0..(120.0 / dt) as usize {
        t.tick(dt, None);
        let c = &t.cars[car(&t)];
        let step = (c.vehicle.position - last).truncate().length();
        assert!(step < 20.0 * dt as f64, "{step:.2} m at once at step {k}");
        let turn = (c.vehicle.heading - turned + 540.0).rem_euclid(360.0) - 180.0;
        assert!(turn.abs() < 1.5, "turned {turn:.1} degrees at step {k}");
        (last, turned) = (c.vehicle.position, c.vehicle.heading);
        served |= c.at_station();
        if c.vehicle.position.y > 400.0 && c.vehicle.position.y < 500.0 {
            assert!(c.vehicle.position.x.abs() < 0.3, "back in the lane");
        }
    }
    assert!(served, "it stops at the 43");
}

/// Given `s` m along the last lane, 500 m long and with no road after it, at `speed`.
fn given_on_the_last_lane(f: &Fixture, s: f64, speed: f32) -> (TrafficSim, u64) {
    let (_, mut t, _) = town(f);
    let bus = at(0.0, 1000.0 + s, 0.0, speed);
    let vehicle = crate::VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let (lane, s) = t.lane_for_given(&bus).unwrap();
    assert_eq!(lane, 2);
    let (kind, ty) = (LaneKind::Street, f.ty.clone());
    let id = t.place_car(vehicle, kind, lane, s, ty, 7, None, None, Some(speed), None);
    t.stand_given(id, &bus, false);
    (t, id)
}

#[test]
fn a_given_bus_stands_at_the_end_of_its_road_while_the_player_is_in_it() {
    let f = Fixture::new();
    // (from 480 m on it cannot brake in time)
    for s in [300.0, 480.0] {
        let (mut t, id) = given_on_the_last_lane(&f, s, 13.0);
        t.aboard = Some(id);
        let mut told = 0;
        for _ in 0..(150.0 / crate::ai_traffic::fixed_step::SIM_DT) as usize {
            t.tick(crate::ai_traffic::fixed_step::SIM_DT, None);
            told += t.road_ended.take().is_some() as u32;
            let c = t.cars.iter().find(|c| c.id == id).expect("on the road");
            assert!(!c.gone, "the wheel can be taken back");
        }
        let c = &t.cars[0];
        assert!(c.state.speed.abs() < 0.05 && c.vehicle.position.y > 1480.0);
        assert_eq!(told, 1, "the player is told once");
        assert!(t.kept(0));

        // the player has got off and gone: it leaves as any other
        t.aboard = None;
        t.tick(crate::ai_traffic::fixed_step::SIM_DT, None);
        assert!(!t.kept(0) && t.cars[0].gone);
    }
}

#[test]
fn a_given_bus_let_go_by_the_timetable_stays_with_the_player() {
    let f = Fixture::new();
    let (mut t, id) = given_on_the_last_lane(&f, 100.0, 0.0);
    t.aboard = Some(id);
    t.release(0);
    assert!(!t.cars[0].gone);
    t.aboard = None;
    t.release(0);
    assert!(t.cars[0].gone);
}

/// OMSI 2's "Driving as Amplifyer": the tour the player drives stays the AI's as well.
#[test]
fn an_extra_bus_leaves_the_tour_to_the_ai() {
    let (mut sim, ..) = town(&Fixture::new());
    sim.set_extra_bus(true);
    assert_eq!(sim.reserve_tour("1", "1"), 0);
    assert!(sim.departures.iter().all(|d| !d.spawned));
    sim.bus_runs(9, 1);
    assert!(sim.begin_tick(36_000.0).is_empty(), "its bus stays");
    assert_eq!(sim.car_of_departure(1), Some(9));

    // back to driving in its place: the AI's bus goes and no other comes
    sim.set_extra_bus(false);
    assert!(sim.is_player_tour(1) && sim.departures[1].spawned);
    assert_eq!(sim.begin_tick(36_000.0), [9]);

    // and an extra bus again in the middle of the day: the AI has what leaves from now on
    sim.last_tod = 37_000.0;
    sim.set_extra_bus(true);
    let out: Vec<bool> = sim.departures.iter().map(|d| d.spawned).collect();
    assert_eq!(out, [true, false, false, false]);
    sim.set_extra_bus(false);
    let out: Vec<bool> = sim.departures.iter().map(|d| d.spawned).collect();
    assert_eq!(
        out,
        [true, true, false, true],
        "the player's tour is known still"
    );
}

/// Departures are looked for every two seconds: a bus due since the last look stands at its
/// first stop, where it may come in view (it was put a few metres on, and never came).
#[test]
fn a_bus_due_since_the_last_look_starts_at_its_first_stop() {
    let f = Fixture::new();
    let (mut sim, mut t, world) = town(&f);
    let mut placed = |late: f64| {
        let p = sim.place_departure(0, &world, &mut t, 36_000.0 + late, None);
        let p = p.ok().expect("on the road");
        (p.leg, (p.frac * 100.0).round())
    };
    assert_eq!(placed(0.0), (0, 0.0));
    assert_eq!(placed(2.0), (0, 0.0));
    assert_eq!(placed(30.0), (0, 50.0));
    assert_eq!(placed(110.0), (1, 50.0));
}
