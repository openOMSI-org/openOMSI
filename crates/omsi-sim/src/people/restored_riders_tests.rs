//! #4406: the riders a saved game puts back in the player's bus go where the trip's people
//! go - as likely as people get off at each stop left - rather than riding 1..20 km and
//! staying aboard where everybody gets off.

use super::*;

/// A world whose stops have the exit weights given by object id (0.5 for any other).
#[derive(Default)]
struct StopWeights {
    weights: HashMap<i64, f32>,
    collision: Arc<crate::collision::CollisionWorld>,
    parked: Arc<Vec<crate::collision::Obb>>,
    objects: crate::world_data::ObjectPlaces,
}

impl World for StopWeights {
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
    fn stop_exit_weight(&self, id: i64) -> f32 {
        self.weights.get(&id).copied().unwrap_or(0.5)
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

/// The 100 into Scunthorpe as in the report: two stops on the way, the bus station's
/// stand where everybody gets off, then its departure stand where nobody does; and a stop
/// passed without stopping.
fn trip() -> Arc<DutyTrip> {
    Arc::new(DutyTrip {
        name: "100".into(),
        departure: 0.0,
        terminus: "Scunthorpe Bus Station".into(),
        public: true,
        stops: vec![
            (1, "Ashby".into(), true),
            (2, "Brumby".into(), true),
            (5, "Frodingham".into(), false),
            (3, "Scunthorpe Bus Station Arrivals".into(), true),
            (4, "Scunthorpe Bus Station".into(), true),
        ],
        previous_terminus: None,
        previous_end: None,
        next_trip: None,
    })
}

fn world() -> StopWeights {
    StopWeights {
        weights: HashMap::from([(1, 0.5), (2, 0.5), (5, 1.0), (3, 1.0), (4, 0.0)]),
        ..Default::default()
    }
}

fn sim(next: usize, done: bool) -> PeopleSim {
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.duty = Some((trip(), next, done));
    h
}

/// Due at the bus station's stand: every rider gets off there, none rides on to the
/// departure stand nobody leaves the bus at.
#[test]
fn riders_restored_before_the_alighting_stand_get_off_there() {
    let (mut h, w) = (sim(3, false), world());
    for _ in 0..200 {
        assert_eq!(
            h.restored_dest(&w).as_deref(),
            Some("Scunthorpe Bus Station Arrivals")
        );
    }
}

/// Further back on the trip: the stops left, as likely as their weights say - not the
/// stops already passed, not one the trip passes without stopping, not the departure stand.
#[test]
fn riders_restored_on_the_way_go_to_the_stops_left_by_their_weights() {
    let (mut h, w) = (sim(1, false), world());
    let mut seen: HashMap<String, usize> = HashMap::new();
    for _ in 0..3000 {
        *seen.entry(h.restored_dest(&w).unwrap()).or_default() += 1;
    }
    assert_eq!(seen.len(), 2, "{seen:?}");
    let (brumby, arrivals) = (seen["Brumby"], seen["Scunthorpe Bus Station Arrivals"]);
    // (0.5 against 1.0: a third and two thirds)
    assert!((800..1200).contains(&brumby), "{seen:?}");
    assert_eq!(brumby + arrivals, 3000);
}

/// No duty, a trip at its end, or nowhere ahead anybody gets off: no destination (the
/// rider rides on as before, and the last stop empties the bus).
#[test]
fn without_a_stop_ahead_to_get_off_at_there_is_no_destination() {
    let w = world();
    let mut free = PeopleSim::new(Path::new("/nonexistent"), 200);
    assert_eq!(free.restored_dest(&w), None);
    assert_eq!(sim(1, true).restored_dest(&w), None);
    assert_eq!(sim(4, false).restored_dest(&w), None);
    assert_eq!(sim(9, false).restored_dest(&w), None);
}
