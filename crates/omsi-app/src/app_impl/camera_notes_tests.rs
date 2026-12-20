//! The interior camera keys with the camera cards on and off (`notes_camera`): the camera,
//! or the driving end, changes either way, and only the card stays away.

use std::sync::Arc;

/// An app in the player's bus with `driver` and `pax` cameras, a train car with a cab of its
/// own coupled behind it (`cab_car`), and the camera cards on or off.
fn app(notes_camera: bool, driver: usize, pax: usize, cab_car: bool) -> crate::App {
    let mut app = crate::assemble_app(
        <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    app.settings.notes_camera = notes_camera;
    let mut vehicle = crate::schedule::tests::script_test_vehicle("", "", "");
    let mut ty = (*vehicle.ty).clone();
    ty.def.cameras_driver = vec![Default::default(); driver];
    ty.def.cameras_pax = vec![Default::default(); pax];
    vehicle.ty = Arc::new(ty);
    if cab_car {
        let car = cab_car_type(&vehicle.ty, notes_camera);
        vehicle.attach_trailer_ex(Arc::new(car), false);
    }
    app.player = Some(crate::spawn::test_player(vehicle, vec![]));
    app.service_msg = None;
    app
}

/// A train car that is a cab: a driver's seat (`[drivpos]`) by its standard driver's camera.
fn cab_car_type(lead: &omsi_sim::VehicleType, notes_camera: bool) -> omsi_sim::VehicleType {
    // (a folder of its own: the cabins are kept by path, and tests run side by side)
    let dir = std::env::temp_dir().join(format!(
        "openomsi-camera-notes-{}-{notes_camera}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cab.cab"), "[drivpos]\n0\n3\n1.5\n1.2\n0\n").unwrap();
    let mut ty = lead.clone();
    ty.def.path = dir.join("cab_car.bus");
    ty.def.passenger_cabin = Some("cab.cab".into());
    ty.def.cameras_driver = vec![omsi_vehicle::Camera {
        pos: [0.0, 3.0, 1.5],
        ..Default::default()
    }];
    ty.def.cameras_pax = vec![];
    ty
}

/// The interior camera key pressed in `view`: the camera choice of that view before and after,
/// and whether a card came with it.
fn press(
    app: &mut crate::App,
    view: &str,
    pick: fn(&crate::player::Player) -> usize,
) -> (usize, usize, bool) {
    app.view = view.into();
    let before = pick(app.player.as_ref().unwrap());
    app.game_action("view_interiorcam_plus");
    (
        before,
        pick(app.player.as_ref().unwrap()),
        app.service_msg.is_some(),
    )
}

#[test]
fn the_driver_camera_changes_with_the_card_or_without() {
    for notes in [true, false] {
        let mut app = app(notes, 3, 0, false);
        let (before, after, card) = press(&mut app, "driver", |p| p.cam_choice.0);
        assert_eq!(
            after,
            (before + 1) % 3,
            "the camera changes (notes {notes})"
        );
        assert_eq!(card, notes, "the card only with the notes on");
    }
}

#[test]
fn the_passenger_camera_changes_with_the_card_or_without() {
    for notes in [true, false] {
        let mut app = app(notes, 1, 3, false);
        let (before, after, card) = press(&mut app, "pax", |p| p.cam_choice.1);
        assert_eq!(
            after,
            (before + 1) % 3,
            "the camera changes (notes {notes})"
        );
        assert_eq!(card, notes, "the card only with the notes on");
    }
}

#[test]
fn the_driving_end_changes_with_the_card_or_without() {
    for notes in [true, false] {
        let mut app = app(notes, 1, 0, true);
        assert_eq!(
            app.player.as_ref().unwrap().vehicle.driving_ends(),
            vec![None, Some(0)],
            "the train has two driving ends"
        );
        app.view = "outside".into();
        app.game_action("view_interiorcam_plus");
        assert_eq!(
            app.player.as_ref().unwrap().vehicle.active_cab,
            Some(0),
            "the driver goes to the car's cab (notes {notes})"
        );
        assert_eq!(
            app.service_msg.is_some(),
            notes,
            "the card only with the notes on"
        );
    }
}
