//! The bays of a bus station share their waiting places: each bay with a bus due still gets
//! somebody waiting (`take_spot`).

use super::*;

fn bay(h: &mut PeopleSim, id: i64, spots: &[DVec3]) {
    let world = crate::world_data::WorldData::default();
    let mut stop = h.build_pax_stop(&world, None, id, DVec3::ZERO, 0.0, "Terminal");
    stop.spots = spots
        .iter()
        .map(|p| WaitSpot {
            pos: *p,
            face: 0.0,
            height: 0.0,
        })
        .collect();
    stop.taken = vec![false; spots.len()];
    h.stops.insert(id, stop);
}

#[test]
fn a_bay_whose_places_a_neighbour_took_still_gets_one_person() {
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    let places = [DVec3::new(2.0, 0.0, 0.0), DVec3::new(4.0, 0.0, 0.0)];
    bay(&mut h, 1, &places);
    bay(&mut h, 2, &places);
    assert!(h.take_spot_with(1, |_, q| Some(q)).is_some());
    assert!(h.take_spot_with(1, |_, q| Some(q)).is_some());
    assert!(h.take_spot_with(1, |_, q| Some(q)).is_none(), "its own places are all taken");
    // the bay next to it shares both places, yet its line's bus has somebody waiting
    assert!(h.take_spot_with(2, |_, q| Some(q)).is_some());
    // but only one: nobody else stands in one another
    assert!(h.take_spot_with(2, |_, q| Some(q)).is_none());
}

#[test]
fn a_free_place_is_still_preferred_to_a_shared_one() {
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    bay(&mut h, 1, &[DVec3::new(2.0, 0.0, 0.0)]);
    bay(
        &mut h,
        2,
        &[DVec3::new(2.0, 0.0, 0.0), DVec3::new(9.0, 0.0, 0.0)],
    );
    assert_eq!(h.take_spot_with(1, |_, q| Some(q)), Some(0));
    assert_eq!(h.take_spot_with(2, |_, q| Some(q)), Some(1), "the place nobody stands at");
}

#[test]
fn a_shared_place_is_taken_beside_the_one_somebody_stands_at() {
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    let places = [DVec3::new(2.0, 0.0, 0.0)];
    bay(&mut h, 1, &places);
    bay(&mut h, 2, &places);
    bay(&mut h, 3, &places);
    let k1 = h.take_spot_with(1, |_, q| Some(q)).unwrap();
    let k2 = h.take_spot_with(2, |_, q| Some(q)).expect("the second bay gets somebody");
    let a = h.stops[&1].spots[k1].pos;
    let b = h.stops[&2].spots[k2].pos;
    assert!(
        (a - b).truncate().length() >= 0.4,
        "nobody stands in one another: {a:?} {b:?}"
    );
    // the third bay too, off both
    let k3 = h.take_spot_with(3, |_, q| Some(q)).expect("the third bay gets somebody");
    let c = h.stops[&3].spots[k3].pos;
    assert!((c - a).truncate().length() >= 0.4 && (c - b).truncate().length() >= 0.4);
}


#[test]
fn shared_fallback_offset_is_restored_when_place_is_freed() {
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    let base = DVec3::new(2.0, 0.0, 0.0);
    bay(&mut h, 1, &[base]);
    bay(&mut h, 2, &[base]);

    let _neighbor = h.take_spot_with(1, |_, q| Some(q)).unwrap();
    let k = h.take_spot_with(2, |_, q| Some(q)).expect("the other bay gets a fallback place");
    let first_assignment = h.stops[&2].spots[k].pos;
    assert!((first_assignment - base).truncate().length() >= 0.4);

    h.free_spot(2, k);
    assert_eq!(h.stops[&2].spots[k].pos, base);

    let k = h.take_spot_with(2, |_, q| Some(q)).expect("the next passenger can reuse the fallback");
    assert_eq!(h.stops[&2].spots[k].pos, first_assignment);
    h.free_spot(2, k);
    assert_eq!(h.stops[&2].spots[k].pos, base);
}


#[test]
fn fallback_declines_unverified_platform_edges_and_shelter_walls() {
    let base = DVec3::new(2.0, 0.0, 0.0);
    let candidate = DVec3::new(2.5, 0.0, 0.0);

    // Beyond the platform there is no loaded ground, or only ground at a different level.
    assert!(verified_fallback_position(base, candidate, None, |_| false).is_none());
    assert!(verified_fallback_position(base, candidate, Some(-1.0), |_| false).is_none());

    // A wall or shelter obstruction at head/body height rejects the point even if the
    // ground probe succeeds.
    assert!(verified_fallback_position(base, candidate, Some(0.0), |_| true).is_none());

    assert_eq!(
        verified_fallback_position(base, candidate, Some(0.0), |_| false),
        Some(candidate)
    );
}

#[test]
fn fallback_height_tolerance_rejects_a_kerb_and_keeps_the_ground_height() {
    let base = DVec3::new(2.0, 0.0, 0.0);
    let candidate = DVec3::new(2.5, 0.0, 0.0);
    // a kerb or a lower road beside the platform is not walkable ground for this place
    assert!(verified_fallback_position(base, candidate, Some(0.3), |_| false).is_none());
    assert!(verified_fallback_position(base, candidate, Some(-0.3), |_| false).is_none());
    // a small step is accepted, and the point takes the probed ground height
    let p = verified_fallback_position(base, candidate, Some(0.1), |_| false).unwrap();
    assert_eq!(p, DVec3::new(2.5, 0.0, 0.1));
    // non-finite input never places anybody
    assert!(verified_fallback_position(base, candidate, Some(f64::NAN), |_| false).is_none());
}

#[test]
fn a_fallback_blocked_in_every_direction_leaves_the_bay_empty() {
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    let base = DVec3::new(2.0, 0.0, 0.0);
    bay(&mut h, 1, &[base]);
    bay(&mut h, 2, &[base]);
    assert!(h.take_spot_with(1, |_, q| Some(q)).is_some());
    assert!(h.take_spot_with(2, |_, _| None).is_none());
    // nothing was moved or reserved by the declined placement
    assert_eq!(h.stops[&2].spots[0].pos, base);
    assert!(!h.stops[&2].taken[0]);
}
