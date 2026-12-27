use super::*;
use crate::collision::{CollisionWorld, Obb};
use std::path::Path;
use std::sync::Arc;

/// Ground at `pavement` everywhere, seen (as `WorldData::walk_height_near`) only up to a step
/// over whoever asks; `None`: nothing loaded. With `cutting`, a valley 3 m deep along y, its
/// slopes 1 in 2, from y = 5 to y = 35.
#[derive(Default)]
struct Pavement {
    pavement: Option<f64>,
    cutting: bool,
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
    fn walk_height(&self, _: f64, y: f64) -> Option<f64> {
        let depth = ((y - 5.0).min(35.0 - y) * 0.5).clamp(0.0, 3.0);
        self.pavement
            .map(|z| if self.cutting { z - depth } else { z })
    }
    fn walk_height_near(&self, x: f64, y: f64, near: f64) -> Option<f64> {
        self.walk_height(x, y).filter(|z| *z < near + 0.5)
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

/// Somebody walks 40 m along a path at height `deck` in `world`: their height after each step
/// of 10 cm.
fn heights_over_a_bridge(world: &Pavement, deck: f64, name: &str) -> Vec<f64> {
    let mut net = Network::default();
    net.lanes.push(crate::traffic::LaneBuilder::polyline(
        vec![DVec3::new(0.0, 0.0, deck), DVec3::new(0.0, 45.0, deck)],
        LaneKind::Sidewalk,
        2.5,
    ));
    let mut sim = PeopleSim::new(Path::new("/nonexistent"), 40);
    let dir = std::env::temp_dir().join(format!("omsi-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    sim.types
        .push(Arc::new(HumanType::load(&dir.join("person.hum")).unwrap()));
    std::fs::remove_dir_all(&dir).unwrap();
    let leg = Leg {
        lane: 0,
        a: 0.0,
        b: 45.0,
    };
    let walk = State::Strolling(PedWalk::new(vec![leg], true, 0.0));
    let i = sim
        .spawn(world, DVec3::new(0.0, 0.0, deck), 0.0, walk)
        .unwrap();
    let want = Want {
        vel: DVec2::Y,
        ..Want::stand(None, Activity::Stand)
    };
    (1..=400)
        .map(|step| {
            let mut w = Walker::new(DVec2::new(0.0, step as f64 * 0.1), 0.25, 0);
            w.vel = DVec2::Y;
            sim.apply(i, &w, &want, 0.1, world, Some(&net), &[], &HashMap::new());
            sim.populate(world, DVec3::ZERO);
            sim.people[i].position.z
        })
        .collect()
}

/// #5403: a footbridge without a floor of its own, over a road in a cutting. Its people go
/// over it at the height of their path and do not come down onto the road.
#[test]
fn a_stroller_crosses_a_bridge_without_a_floor_at_the_height_of_the_path() {
    let world = Pavement {
        pavement: Some(0.0),
        ..Default::default()
    };
    for z in heights_over_a_bridge(&world, 2.5, "bridge") {
        assert_eq!(z, 2.5);
    }
}

#[test]
fn a_stroller_goes_onto_a_bridge_over_a_slope_without_a_jump() {
    let world = Pavement {
        pavement: Some(0.0),
        cutting: true,
        ..Default::default()
    };
    let heights = heights_over_a_bridge(&world, 0.0, "slope");
    for (k, z) in heights.windows(2).enumerate() {
        assert!((z[1] - z[0]).abs() < 0.21, "step {k}: {} to {}", z[0], z[1]);
    }
    let lowest = heights.iter().copied().fold(0.0, f64::min);
    assert!(lowest >= -walk::PATH_DROP, "{lowest}");
    assert!(heights[80..320].iter().all(|z| *z == 0.0), "{heights:?}");
}
