use super::*;
use std::mem::ManuallyDrop;

#[test]
fn showroom_drop_does_not_wait_for_a_stalled_loader() {
    let mut showroom = Showroom::new();
    let (release, stalled) = channel();
    let (exited, finished) = channel();
    showroom.loaders.push(std::thread::spawn(move || {
        let _ = stalled.recv();
        exited.send(()).unwrap();
    }));
    let (dropped, done) = channel();
    let dropper = std::thread::spawn(move || {
        drop(showroom);
        dropped.send(()).unwrap();
    });
    let returned = done.recv_timeout(std::time::Duration::from_secs(2));
    release.send(()).unwrap();
    dropper.join().unwrap();
    finished
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    assert!(
        returned.is_ok(),
        "launcher drop must not wait for asset loading"
    );
}

#[test]
fn showroom_close_joins_a_loader_waiting_for_prefetch() {
    let mut showroom = Showroom::new();
    let (world_tx, world_rx) = channel();
    let (prefetch_tx, prefetch_rx) = channel::<scene::VehiclePrefetch>();
    showroom.opening = Some((world_rx, prefetch_tx));
    let owner = Arc::new(());
    let weak = Arc::downgrade(&owner);
    showroom.loaders.push(std::thread::spawn(move || {
        let _worlds = world_tx;
        let _owner = owner;
        assert!(prefetch_rx.recv().is_err());
    }));
    showroom.close();
    assert!(
        weak.upgrade().is_none(),
        "the loader must exit before explicit close returns"
    );
}

#[test]
fn showroom_at_rest_holds_no_loader_and_still_knows_what_is_wanted() {
    let mut showroom = Showroom::new();
    let look = Look {
        bus: "Vehicles/a/a.bus".into(),
        ..Default::default()
    };
    showroom.want(look.clone());
    let (world_tx, world_rx) = channel();
    let (prefetch_tx, prefetch_rx) = channel::<scene::VehiclePrefetch>();
    showroom.opening = Some((world_rx, prefetch_tx));
    let owner = Arc::new(());
    let weak = Arc::downgrade(&owner);
    showroom.loaders.push(std::thread::spawn(move || {
        let _worlds = world_tx;
        let _owner = owner;
        assert!(prefetch_rx.recv().is_err());
    }));
    showroom.rest();
    assert!(
        weak.upgrade().is_none(),
        "the loader must exit before the rest returns"
    );
    assert!(showroom.loaders.is_empty() && !showroom.has_picture());
    assert_eq!(showroom.wanted, Some(look));
}

#[test]
fn a_look_asked_for_again_is_no_other_look() {
    let mut showroom = std::mem::ManuallyDrop::new(Showroom::new());
    let look = Look {
        bus: "Vehicles/a/a.bus".into(),
        ..Look::default()
    };
    assert!(showroom.want(look.clone()));
    assert!(!showroom.want(look));
}

#[test]
fn after_an_end_beside_the_shaders_the_bus_waits_for_them() {
    let mut showroom = std::mem::ManuallyDrop::new(Showroom::new());
    showroom.want(Look {
        root: "/nowhere".into(),
        bus: "Vehicles/ahead/a.bus".into(),
        ..Look::default()
    });
    showroom.ahead = false;
    showroom.read_ahead(None);
    assert!(showroom.busy && showroom.loading.is_none());
    showroom.ahead = true;
    showroom.read_ahead(None);
    assert!(showroom.loading.is_some());
    clear_placing_mark();
}

#[test]
fn a_loader_stuck_reading_does_not_hold_the_rest_and_goes_at_the_wake() {
    let mut showroom = Showroom::new();
    let (release, stuck) = channel::<()>();
    showroom.loaders.push(std::thread::spawn(move || {
        let _ = stuck.recv();
    }));
    std::fs::create_dir_all(omsi_launcher_lib::data_dir()).unwrap();
    std::fs::write(placing_mark(), "Vehicles/a/a.bus").unwrap();
    let t0 = std::time::Instant::now();
    showroom.rest();
    assert!(t0.elapsed() < REST_WAIT + std::time::Duration::from_secs(1));
    assert_eq!(showroom.loaders.len(), 1);
    assert!(!placing_mark().exists());
    drop(release);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !showroom.loaders[0].is_finished() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    showroom.wake();
    assert!(showroom.loaders.is_empty());
}

#[test]
fn the_cove_rises_from_the_floor_to_its_wall() {
    let cove = Cove::of(12.0);
    assert!((cove.height_at(0.0) - cove.floor).abs() < 1e-3);
    assert!((cove.height_at(cove.flat) - cove.floor).abs() < 1e-3);
    assert!((cove.height_at(cove.flat + cove.round) - (cove.floor + cove.round)).abs() < 1e-3);
    assert!(cove.height_at(cove.flat + 50.0) > cove.floor);
}

#[test]
fn the_podium_holds_the_whole_bus() {
    for length in [8.0, 12.0, 18.75, 25.0] {
        let (r, h) = podium(length);
        assert!(r >= length * 0.5 + 1.0 && h > 0.0);
    }
    assert!(podium(4.0).0 >= 6.0);
}

#[test]
fn the_studio_weather_is_clear() {
    let w = studio_weather();
    assert_eq!(w.clouds.0, "-1");
    assert!(!w.snow && !w.snow_on_road);
    assert_eq!(w.precip[0], 0.0);
    assert!(w.fog.0 >= 10_000.0);
}

fn look(bus: &str) -> Look {
    Look {
        bus: bus.into(),
        ..Look::default()
    }
}

#[test]
fn uses_the_authored_standard_driver_camera_and_passenger_camera() {
    let mut def = omsi_vehicle::Vehicle::default();
    def.cameras_driver = vec![
        omsi_vehicle::Camera {
            yaw: 10.0,
            ..Default::default()
        },
        omsi_vehicle::Camera {
            yaw: 35.0,
            ..Default::default()
        },
    ];
    def.camera_std = 1;
    def.cameras_pax = vec![omsi_vehicle::Camera {
        yaw: 180.0,
        ..Default::default()
    }];
    assert_eq!(
        authored_camera(&def, PreviewView::Driver).unwrap().yaw,
        35.0
    );
    assert_eq!(
        authored_camera(&def, PreviewView::Passenger).unwrap().yaw,
        180.0
    );
    def.camera_std = 99;
    assert_eq!(
        authored_camera(&def, PreviewView::Driver).unwrap().yaw,
        10.0
    );
    assert!(authored_camera(&def, PreviewView::Outside).is_none());
    assert!(authored_camera(&omsi_vehicle::Vehicle::default(), PreviewView::Passenger).is_none());
}

#[test]
fn looking_and_zooming_inside_preserves_the_exterior_orbit() {
    let mut showroom = ManuallyDrop::new(Showroom::new());
    showroom.view = PreviewView::Passenger;
    let exterior = (showroom.yaw_to, showroom.pitch_to, showroom.zoom_to);
    showroom.orbit(100.0, 100.0);
    showroom.zoom_by(0.8);
    assert_eq!(
        (showroom.yaw_to, showroom.pitch_to, showroom.zoom_to),
        exterior
    );
    assert_eq!(showroom.inside_look, (35.0, -25.0));
    assert!((showroom.inside_zoom - 0.8).abs() < 1e-6);
}

#[test]
fn a_view_needs_a_bus_and_its_camera() {
    let mut showroom = ManuallyDrop::new(Showroom::new());
    assert!(!showroom.can_view(PreviewView::Outside));
    assert!(showroom.views().is_empty());
    showroom.set_view(PreviewView::Driver);
    assert_eq!(showroom.view, PreviewView::Outside);
    assert_eq!(
        PreviewView::from_name("passenger"),
        Some(PreviewView::Passenger)
    );
    assert_eq!(PreviewView::from_name("roof"), None);
}

#[test]
fn failure_ends_loading_and_hides_the_picture() {
    // Avoid Drop's installation-wide placing marker in these self-contained tests.
    let mut showroom = ManuallyDrop::new(Showroom::new());
    let selected = look("unavailable.bus");
    showroom.want(selected.clone());
    let (_tx, rx) = channel();
    showroom.loading = Some((selected.clone(), rx));
    let (_world_tx, world_rx) = channel();
    let (prefetch_tx, _prefetch_rx) = channel();
    showroom.opening = Some((world_rx, prefetch_tx));

    showroom.fail(selected.clone(), "Cannot load the bus".into());

    assert_eq!(showroom.failed.as_ref(), Some(&selected));
    assert_eq!(showroom.error.as_deref(), Some("Cannot load the bus"));
    assert!(showroom.loading.is_none());
    assert!(showroom.opening.is_none());
    assert!(!showroom.has_picture());
    assert!(showroom.picture().is_none());
}

#[test]
fn changed_selection_clears_failure_but_unchanged_selection_does_not_retry() {
    let mut showroom = ManuallyDrop::new(Showroom::new());
    let failed = look("unavailable.bus");
    showroom.want(failed.clone());
    showroom.fail(failed.clone(), "Cannot load the bus".into());

    showroom.want(failed.clone());
    assert_eq!(showroom.failed.as_ref(), Some(&failed));
    assert!(showroom.error.is_some());

    showroom.want(look("available.bus"));
    assert!(showroom.failed.is_none());
    assert!(showroom.error.is_none());

    showroom.want(failed.clone());
    assert_eq!(showroom.wanted.as_ref(), Some(&failed));
    assert!(showroom.failed.is_none());
    assert!(showroom.error.is_none());
}
