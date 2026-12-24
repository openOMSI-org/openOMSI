//! #4135: a stop near a player stays near through a LAN player's place missing for a moment
//! and a player driving on the edge of the range, and goes far, with its waiting people,
//! once nobody has been near it for `FAR_AFTER`.

use super::*;

#[derive(Default)]
struct Flat {
    collision: Arc<crate::collision::CollisionWorld>,
    parked: Arc<Vec<crate::collision::Obb>>,
    objects: crate::world_data::ObjectPlaces,
}

impl World for Flat {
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
        (0.0, 0.0)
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

/// Stop 42 with one person waiting at it, and nobody put out there anew (no rate, no types).
fn waiting_at_stop(name: &str) -> PeopleSim {
    let (mut h, _) = pax_stops::brt_tests::setup(name, None);
    if let State::Pax(p) = &mut h.people[0].state {
        p.bus = None;
        p.inside = None;
        p.task = Task::WaitingForBus;
    }
    let s = h.stops.get_mut(&42).unwrap();
    s.enter_max = 0.0;
    s.enter_min = 0.0;
    h
}

fn still_waiting(h: &PeopleSim) -> bool {
    h.people
        .iter()
        .any(|p| matches!(&p.state, State::Pax(x) if x.stop == Some(42)))
}

#[test]
fn a_lan_player_missing_for_a_moment_keeps_the_stop_and_its_people() {
    let world = Flat::default();
    let mut h = waiting_at_stop("stop-range-lan");
    let stop = h.stops[&42].pos;
    // (a dedicated server: the LAN player is the only one around)
    h.players_only = true;
    h.lan_centers = vec![stop + DVec3::X * 100.0];
    h.stops_tick(0.5, &world);
    assert!(h.stops[&42].near);
    h.lan_centers.clear();
    for _ in 0..4 {
        h.stops_tick(0.5, &world);
        assert!(
            h.stops[&42].near,
            "2 s without the player's place: still near"
        );
    }
    assert!(still_waiting(&h), "the people waiting there stay");
    h.lan_centers = vec![stop + DVec3::X * 100.0];
    h.stops_tick(0.5, &world);
    assert!(h.stops[&42].near);
    assert_eq!(
        h.stops[&42].out_of_reach, 0.0,
        "back in reach: the count starts over"
    );
    assert!(still_waiting(&h));
}

#[test]
fn a_player_on_the_edge_of_the_range_does_not_flip_the_stop() {
    let world = Flat::default();
    let mut h = waiting_at_stop("stop-range-edge");
    let stop = h.stops[&42].pos;
    h.center = stop + DVec3::X * (STOP_RANGE - 5.0);
    h.stops_tick(0.5, &world);
    assert!(h.stops[&42].near);
    // back and forth across the range for 20 s, never further than its margin
    for k in 0..40 {
        let d = if k % 2 == 0 {
            STOP_RANGE + 10.0
        } else {
            STOP_RANGE - 5.0
        };
        h.center = stop + DVec3::X * d;
        h.stops_tick(0.5, &world);
        assert!(h.stops[&42].near, "{d} m away: still near");
    }
    assert!(still_waiting(&h));
}

#[test]
fn a_player_gone_takes_the_people_away_after_far_after() {
    let world = Flat::default();
    let mut h = waiting_at_stop("stop-range-gone");
    let stop = h.stops[&42].pos;
    h.center = stop;
    h.stops_tick(0.5, &world);
    assert!(h.stops[&42].near);
    h.center = stop + DVec3::X * 2000.0;
    // (0.5 s steps add up exactly: 2.5 s is short of `FAR_AFTER`, 3 s is not)
    assert_eq!(FAR_AFTER, 3.0);
    for _ in 0..5 {
        h.stops_tick(0.5, &world);
        assert!(h.stops[&42].near);
        assert!(still_waiting(&h));
    }
    h.stops_tick(0.5, &world);
    assert!(!h.stops[&42].near, "3 s with nobody in reach: far");
    assert!(!still_waiting(&h), "and its waiting people are gone");
    assert_eq!(h.stops[&42].out_of_reach, 0.0);
}

/// #4515: a joining player drives a bus this host has no content for (a stand-in box, not
/// among `remote_now`): the people handed over to it still count at the stop it stands at,
/// and the stop is told as served once it has left - only once.
#[test]
fn a_players_bus_without_a_model_here_stands_at_its_stop_all_the_same() {
    let world = Flat::default();
    let mut h = waiting_at_stop("stop-range-stand-in");
    let stop = h.stops[&42].pos;
    h.center = stop;
    let id = h.people[0].id;
    h.remote_at = vec![(7, stop + DVec3::X * 10.0, 0.0)];
    assert_eq!(h.hand_over(7, &[id]), vec![id]);
    assert!(h.remote_stops_left(7).is_empty());
    for _ in 0..10 {
        h.stops_tick(0.5, &world);
    }
    assert_eq!(h.handed.len(), 1, "their bus still stands there");
    h.remote_at = vec![(7, stop + DVec3::X * 80.0, 8.0)];
    assert_eq!(h.remote_stops_left(7), vec![42]);
    assert!(h.remote_stops_left(7).is_empty(), "told once");
    h.stops_tick(0.5, &world);
    assert!(h.handed.is_empty(), "it has left");
}

/// The player left the session: nobody waits for their bus's people any more.
#[test]
fn people_handed_to_a_player_who_left_stop_counting() {
    let world = Flat::default();
    let mut h = waiting_at_stop("stop-range-gone-player");
    let stop = h.stops[&42].pos;
    h.center = stop;
    let id = h.people[0].id;
    h.remote_at = vec![(7, stop, 0.0)];
    h.hand_over(7, &[id]);
    h.stops_tick(0.5, &world);
    assert_eq!(h.handed.len(), 1);
    h.remote_at.clear();
    h.stops_tick(0.5, &world);
    assert!(h.handed.is_empty());
}
