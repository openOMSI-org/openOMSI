use super::*;
use crate::collision::{CollisionWorld, Obb};
use std::path::Path;
use std::sync::Arc;

/// Ground at `pavement` everywhere, seen (as `WorldData::walk_height_near`) only up to a step
/// over whoever asks; `None`: nothing loaded.
#[derive(Default)]
struct Pavement {
    pavement: Option<f64>,
    collision: Arc<CollisionWorld>,
    parked: Arc<Vec<Obb>>,
    objects: crate::world_data::ObjectPlaces,
}

impl World for Pavement {
    fn root(&self) -> &Path {
        Path::new("/nonexistent")
    }
    fn map_dir(&self) -> &Path {
        self.root()
    }
    fn walk_height(&self, _: f64, _: f64) -> Option<f64> {
        self.pavement
    }
    fn walk_height_near(&self, _: f64, _: f64, near: f64) -> Option<f64> {
        self.pavement.filter(|z| *z < near + 0.5)
    }
    fn has_ground(&self, _: f64, _: f64) -> bool {
        self.pavement.is_some()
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
    fn collision(&self) -> &Arc<CollisionWorld> {
        &self.collision
    }
    fn parked_boxes(&self) -> &Arc<Vec<Obb>> {
        &self.parked
    }
    fn tiles_generation(&self) -> u64 {
        0
    }
}

#[test]
fn a_waiting_place_is_lifted_onto_the_pavement_but_never_lowered() {
    let at = |pavement| {
        raised_by_ground(
            &Pavement {
                pavement,
                ..Default::default()
            },
            10.0,
            0.0,
            0.0,
        )
    };
    assert_eq!(
        at(Some(10.235)),
        10.235,
        "the pavement 23.5 cm above the place"
    );
    assert_eq!(at(Some(9.85)), 10.0, "the road below the place");
    assert_eq!(at(Some(10.8)), 10.0, "a face more than a step above");
    assert_eq!(at(None), 10.0, "nothing loaded");
}

/// #5403: a footbridge without a floor of its own, over a road in a cutting. Its people go
/// over it at the height of their path and do not come down onto the road.
#[test]
fn a_stroller_crosses_a_bridge_without_a_floor_at_the_height_of_the_path() {
    let deck = 2.5;
    let mut net = Network::default();
    net.lanes.push(crate::traffic::LaneBuilder::polyline(
        vec![DVec3::new(0.0, 0.0, deck), DVec3::new(0.0, 40.0, deck)],
        LaneKind::Sidewalk,
        2.5,
    ));
    let world = Pavement {
        pavement: Some(0.0),
        ..Default::default()
    };
    let mut sim = PeopleSim::new(Path::new("/nonexistent"), 40);
    let dir = std::env::temp_dir().join(format!("omsi-bridge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    sim.types
        .push(Arc::new(HumanType::load(&dir.join("person.hum")).unwrap()));
    std::fs::remove_dir_all(&dir).unwrap();
    let leg = Leg {
        lane: 0,
        a: 0.0,
        b: 40.0,
    };
    let walk = PedWalk::new(vec![leg], true, 0.0);
    let i = sim
        .spawn(&world, DVec3::new(0.0, 0.0, deck), 0.0, State::Strolling(walk))
        .unwrap();
    let want = Want {
        vel: DVec2::Y,
        ..Want::stand(None, Activity::Stand)
    };
    for step in 1..=300 {
        let mut w = Walker::new(DVec2::new(0.0, step as f64 * 0.1), 0.25, 0);
        w.vel = DVec2::Y;
        sim.apply(i, &w, &want, 0.1, &world, Some(&net), &[], &HashMap::new());
        sim.populate(&world, DVec3::ZERO);
        assert_eq!(sim.people[i].position.z, deck, "after {step} steps");
    }
}
