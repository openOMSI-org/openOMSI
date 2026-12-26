//! #4935: a bus station's stops all get people, those along a platform's row of objects too.

use super::*;
use crate::world_data::{ObjectPlaces, WaitingPlace};

#[derive(Default)]
struct Station {
    collision: Arc<crate::collision::CollisionWorld>,
    parked: Arc<Vec<crate::collision::Obb>>,
    objects: ObjectPlaces,
    places: Vec<WaitingPlace>,
}

impl World for Station {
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
        self.walk_height(x, y)
    }
    fn has_ground(&self, _: f64, _: f64) -> bool {
        true
    }
    fn stop_exit_weight(&self, _: i64) -> f32 {
        0.5
    }
    fn stop_enter(&self, _: i64) -> (f32, f32) {
        (10.0, 10.0)
    }
    fn stop_side(&self, _: i64) -> f32 {
        0.0
    }
    fn stop_length(&self, _: i64) -> f32 {
        30.0
    }
    fn bus_stops(&self) -> &[(i64, DVec3, f64, String)] {
        &[]
    }
    fn waiting_places(&self) -> &[WaitingPlace] {
        &self.places
    }
    fn object_positions(&self) -> &ObjectPlaces {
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

fn asks(id: i64, distance: f64, count: usize, want: usize) -> Asks {
    Asks {
        id,
        distance,
        count,
        want,
    }
}

#[test]
fn with_room_for_all_every_stop_gets_what_it_asks_for() {
    let stops = [asks(1, 10.0, 0, 10), asks(2, 20.0, 4, 6)];
    let shares = fair_shares(&stops, 16);
    assert_eq!((shares[&1], shares[&2]), (10, 6));
}

#[test]
fn short_of_people_every_stop_gets_its_part_and_the_nearest_the_odd_ones() {
    let stops = [
        asks(1, 300.0, 0, 10),
        asks(2, 200.0, 0, 10),
        asks(3, 10.0, 0, 10),
        asks(4, 5.0, 0, 0),
    ];
    let shares = fair_shares(&stops, 10);
    assert_eq!(shares.values().sum::<usize>(), 10, "all there are");
    assert_eq!((shares[&1], shares[&2], shares[&3]), (3, 3, 4));
    assert_eq!(shares[&4], 0, "a stop asking for nobody gets nobody");
    assert!(fair_shares(&stops, 0).values().all(|n| *n == 0));
}

/// Stops 1..=`n` a hundred metres apart eastwards, ten waiting places each, asking for ten
/// people each; the player at `player`.
fn station(name: &str, n: i64, people: usize, player: DVec3) -> (PeopleSim, Station) {
    let world = Station::default();
    let (mut h, _) = pax_stops::brt_tests::setup(name, None);
    h.types = vec![h.people[0].ty.clone()];
    h.pool_types = 1;
    h.people.clear();
    h.stops.clear();
    h.map_humans_done = true;
    h.max_people = people;
    h.density = 1.0;
    h.eye = None;
    h.center = player;
    for id in 1..=n {
        let at = DVec3::new(id as f64 * 100.0, 0.0, 0.0);
        let mut stop = h.build_pax_stop(&world, None, id, at, 0.0, "Station");
        stop.spots = (0..10)
            .map(|k| WaitSpot {
                pos: at + DVec3::Y * k as f64,
                face: 0.0,
                height: 0.0,
            })
            .collect();
        stop.taken = vec![false; 10];
        h.stops.insert(id, stop);
    }
    (h, world)
}

fn waiting(h: &PeopleSim) -> Vec<usize> {
    let mut ids: Vec<i64> = h.stops.keys().copied().collect();
    ids.sort_unstable();
    ids.iter()
        .map(|id| {
            let here = |p: &&Person| matches!(&p.state, State::Pax(x) if x.stop == Some(*id));
            h.people.iter().filter(here).count()
        })
        .collect()
}

#[test]
fn a_bus_stations_stops_share_the_people_there_are() {
    let (mut h, world) = station("share-station", 4, 20, DVec3::new(250.0, 0.0, 0.0));
    h.stops_tick(0.1, &world);
    assert_eq!(waiting(&h), vec![5, 5, 5, 5], "none full, none empty");
    assert!(h.stops.values().all(|s| s.want == 10));
    // with people enough each has its ten, as before
    let (mut h, world) = station("share-enough", 4, 200, DVec3::new(250.0, 0.0, 0.0));
    h.stops_tick(0.1, &world);
    assert_eq!(waiting(&h), vec![10; 4]);
}

/// Driving into the station: the stop behind had everybody; those out of sight there make
/// room for the stops ahead, nobody in sight goes.
#[test]
fn a_stop_past_its_share_gives_people_to_the_stops_ahead() {
    let player = DVec3::new(-300.0, 0.0, 0.0);
    let (mut h, world) = station("share-ahead", 4, 10, player);
    h.stops_tick(0.1, &world);
    assert_eq!(waiting(&h), vec![10, 0, 0, 0], "only the first is in range");
    h.center = DVec3::new(400.0, 0.0, 0.0);
    h.stops_tick(0.1, &world);
    assert_eq!(waiting(&h).iter().sum::<usize>(), 10);
    assert_eq!(waiting(&h), vec![2, 2, 3, 3]);
    // seen, they stay where they are
    let (mut h, world) = station("share-seen", 4, 10, player);
    h.stops_tick(0.1, &world);
    h.center = DVec3::new(120.0, 0.0, 0.0);
    h.stops_tick(0.1, &world);
    assert_eq!(waiting(&h), vec![10, 0, 0, 0]);
}

/// A platform laid out as one row of a spline: every object has the row's id, and the index
/// knows where the first one stands. Each stop has the places of the objects at it.
#[test]
fn a_row_of_waiting_places_belongs_to_the_stops_along_it() {
    let mut world = Station::default();
    world
        .objects
        .place((0, 0), vec![(7, (DVec3::ZERO, [0.0; 3]))]);
    world.places = (0..40)
        .map(|k| {
            let origin = DVec3::new(2.0, k as f64 * 5.0, 0.0);
            WaitingPlace {
                object: 7,
                origin,
                pos: origin,
                face: 90.0,
                height: 0.0,
            }
        })
        .collect();
    let (mut h, _) = pax_stops::brt_tests::setup("share-row", None);
    for y in [40.0, 100.0, 150.0] {
        let stop = h.build_pax_stop(&world, None, 1, DVec3::new(0.0, y, 0.0), 0.0, "Platform");
        let along: Vec<f64> = stop.spots.iter().map(|s| s.pos.y - y).collect();
        assert_eq!(along, [-25.0, -20.0, -15.0, -10.0, -5.0, 0.0, 5.0], "{y}");
    }
}

/// The stops short of people get another one each frame once their clocks have run.
fn refill(h: &mut PeopleSim, world: &Station) {
    for _ in 0..10 {
        for s in h.stops.values_mut() {
            s.clock_ms = 15_001.0;
        }
        h.stops_tick(0.1, world);
    }
}

/// On a LAN the people of a stop another player is near are theirs: a stop gives away only
/// people no player is near.
#[test]
fn a_stop_another_player_is_at_keeps_its_people() {
    let (mut h, world) = station("share-lan", 4, 10, DVec3::new(-300.0, 0.0, 0.0));
    h.stops_tick(0.1, &world);
    h.center = DVec3::new(400.0, 0.0, 0.0);
    h.lan_centers = vec![DVec3::new(100.0, 20.0, 0.0)];
    h.stops_tick(0.1, &world);
    assert_eq!(waiting(&h), vec![10, 0, 0, 0]);
    // they drive off, and the people left there are shared out
    h.lan_centers = vec![DVec3::new(-400.0, 0.0, 0.0)];
    refill(&mut h, &world);
    assert_eq!(waiting(&h), vec![2, 2, 3, 3]);
}
