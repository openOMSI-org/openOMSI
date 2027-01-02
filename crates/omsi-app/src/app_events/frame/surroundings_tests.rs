use super::*;

/// A bus whose wheels stand on `surfaces` (cycled if there are more wheels than ids). The
/// player's gate reads the rigid body's `RigidWheel::surface`, so the fixture gives it real ones.
fn vehicle(surfaces: &[u8]) -> omsi_sim::VehicleInstance {
    let ty = std::sync::Arc::new(omsi_sim::VehicleType {
        def: omsi_vehicle::Vehicle {
            axles: vec![omsi_vehicle::Axle::default()],
            ..Default::default()
        },
        model: Default::default(),
        model_dir: Default::default(),
        program: Default::default(),
        meshes: Vec::new(),
        lod_meshes: Vec::new(),
        paint_schemes: Vec::new(),
        texchanges: Vec::new(),
        wheel_meshes: Vec::new(),
        suspension_axles: Vec::new(),
        missing_packs: Vec::new(),
        mesh_bounds: Vec::new(),
        mesh_boxes: Vec::new(),
    });
    let mut v =
        omsi_sim::VehicleInstance::new(ty.clone(), omsi_sim::VehicleHost::new(Default::default()));
    let mut body = omsi_sim::rigid::RigidBody::from_definition(&ty.def, &[]);
    for (w, surface) in body.wheels.iter_mut().zip(surfaces.iter().copied().cycle()) {
        w.surface = surface;
    }
    v.rigid = Some(body);
    v
}

/// A traffic car or a LAN player's copy: no rigid body, only its axles (`physics.wheels`).
fn axle_only_vehicle() -> omsi_sim::VehicleInstance {
    let mut v = vehicle(&[0]);
    v.rigid = None;
    v
}

#[test]
fn a_vehicle_without_a_rigid_body_is_looked_under_at_its_axles() {
    let v = axle_only_vehicle();
    assert!(!v.physics.wheels.is_empty());
    let looked = std::cell::Cell::new(0);
    let dirt = |_: DVec3| {
        looked.set(looked.get() + 1);
        Some(4)
    };
    assert!(
        has_dusty_tyre_at(&v, dirt),
        "a traffic or LAN vehicle on dry dirt starts the dust work"
    );
    assert!(looked.get() > 0);
    assert!(
        !has_dusty_tyre_at(&v, |_| Some(0)),
        "asphalt raises no dust"
    );
    assert!(
        !has_dusty_tyre_at(&v, |_| None),
        "no ground under it, no dust"
    );
    // and through the gate itself, at full spray quality only
    let under = |v: &omsi_sim::VehicleInstance| has_dusty_tyre_at(v, |_| Some(4));
    let none: [&omsi_sim::VehicleInstance; 0] = [];
    assert!(any_dusty_tyre_in(None, [&v], none, 2, &under));
    assert!(any_dusty_tyre_in(None, none, [&v], 2, &under));
    assert!(!any_dusty_tyre_in(None, [&v], [&v], 1, &under));
}

#[test]
fn dusty_tyre_ids_are_dirt_grass_and_gravel() {
    for surface in [3, 4, 5] {
        assert!(
            has_dusty_tyre(&vehicle(&[surface, 0])),
            "surface {surface} should be dusty"
        );
    }
    for surface in [0, 1, 2, 6, 7, 12] {
        assert!(
            !has_dusty_tyre(&vehicle(&[surface, 0])),
            "surface {surface} should not be dusty"
        );
    }
    let mut no_body = vehicle(&[3, 0]);
    no_body.rigid = None;
    assert!(
        !has_dusty_tyre(&no_body),
        "a bus without wheels is not dusty"
    );
}

#[test]
fn player_wheels_open_the_gate_at_any_rain_quality() {
    let dusty = vehicle(&[3, 0]);
    let paved = vehicle(&[0, 0]);
    let none: [&omsi_sim::VehicleInstance; 0] = [];
    let under = |v: &omsi_sim::VehicleInstance| has_dusty_tyre(v);

    assert!(
        !any_dusty_tyre_in(None, none, none, 2, &under),
        "no vehicles"
    );
    assert!(!any_dusty_tyre_in(Some(&paved), none, none, 2, &under));
    assert!(any_dusty_tyre_in(Some(&dusty), none, none, 2, &under));
    assert!(any_dusty_tyre_in(Some(&dusty), none, none, 1, &under));
    assert!(
        !any_dusty_tyre_in(Some(&dusty), none, none, 0, &under),
        "quality 0: no wheel spray at all"
    );
}

#[test]
fn traffic_and_remote_wheels_open_the_gate_only_at_full_quality() {
    let dusty = vehicle(&[0, 5]);
    let paved = vehicle(&[0, 0]);
    let none: [&omsi_sim::VehicleInstance; 0] = [];
    let under = |v: &omsi_sim::VehicleInstance| has_dusty_tyre(v);

    for quality in [0, 1] {
        assert!(
            !any_dusty_tyre_in(None, [&dusty], [&dusty], quality, &under),
            "AI and remote wheels need full quality, not {quality}"
        );
    }
    assert!(any_dusty_tyre_in(None, [&dusty], none, 2, &under));
    assert!(!any_dusty_tyre_in(None, [&paved], none, 2, &under));
    assert!(any_dusty_tyre_in(None, none, [&dusty], 2, &under));
    assert!(!any_dusty_tyre_in(None, none, [&paved], 2, &under));
}

#[test]
fn dry_paved_roads_early_out_of_the_spray_pass() {
    let paved = vehicle(&[0, 0]);
    let dusty = vehicle(&[3, 0]);
    let none: [&omsi_sim::VehicleInstance; 0] = [];
    let under = |v: &omsi_sim::VehicleInstance| has_dusty_tyre(v);
    let paved_dust = any_dusty_tyre_in(Some(&paved), none, none, 2, &under);
    let dirt_dust = any_dusty_tyre_in(Some(&dusty), none, none, 2, &under);

    assert!(!paved_dust);
    assert!(!spray_due(0.0, paved_dust, false), "nothing to throw");
    assert!(
        spray_due(0.0, dirt_dust, false),
        "dry dirt still needs the spray pass"
    );
    assert!(spray_due(0.01, false, false), "wet roads still need it");
    assert!(spray_due(0.0, false, true), "old sprites still fade out");
}

/// A snow transition with the pass still running for the rain or the sprites in the air:
/// the pass goes on, but throws no new dust (#1620).
#[test]
fn snow_stops_new_dust_even_while_the_spray_pass_runs() {
    let dusty = || true;
    assert_eq!(
        spray_work(true, true, 0.3, false, dusty),
        Some(false),
        "wet"
    );
    assert_eq!(
        spray_work(true, true, 0.0, true, dusty),
        Some(false),
        "fading"
    );
    assert_eq!(
        spray_work(true, true, 0.0, false, dusty),
        None,
        "nothing to do"
    );
    assert_eq!(spray_work(true, false, 0.0, true, dusty), Some(true));
    assert_eq!(
        spray_work(true, false, 0.0, false, dusty),
        Some(true),
        "dry dirt"
    );
    assert_eq!(
        spray_work(false, false, 0.3, false, dusty),
        Some(false),
        "dust off"
    );
}

/// The offscreen run starts dust off a completely dry dirt road (no wetness, no sprites
/// yet) and stops new dust in a snow transition like the window (#1620).
#[test]
fn offscreen_spray_follows_the_window_dust_policy() {
    let dusty = || true;
    let work = |snowy, wetness, active| offscreen_spray_work(true, snowy, wetness, active, dusty);
    assert_eq!(work(false, 0.0, false), Some(true), "dry start");
    assert_eq!(
        offscreen_spray_work(true, false, 0.0, false, || false),
        None,
        "dry paved road"
    );
    assert_eq!(work(true, 0.3, false), Some(false), "snow, wet");
    assert_eq!(work(true, 0.0, true), Some(false), "snow, fading");
    assert_eq!(work(true, 0.0, false), None, "snow, nothing to do");
}

#[test]
fn leaves_alone_do_not_bring_the_wet_roads_work() {
    let job = |dust, only_leaves| {
        Some(steps::SprayJob {
            dust,
            only_leaves,
            snowy: false,
        })
    };
    assert_eq!(steps::SprayJob::of(None, false, false), None);
    assert_eq!(steps::SprayJob::of(None, true, false), job(false, true));
    assert_eq!(
        steps::SprayJob::of(Some(true), true, false),
        job(true, false)
    );
}
