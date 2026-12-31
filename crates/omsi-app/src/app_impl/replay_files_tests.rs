use super::*;

#[test]
fn a_replay_of_another_map_or_bus_is_not_shown() {
    let mut app = super::super::replay::tests::app_with_a_recording();
    app.args.map = "maps/M/global.cfg".into();
    let bus = file_of(&app.player.as_ref().unwrap().vehicle);
    let head = |map: &str, bus: &str| file::Header {
        map: map.into(),
        bus: bus.into(),
        ..Default::default()
    };
    let lacks = |map, bus| app.replay_lacks(&head(map, bus));
    assert_eq!(lacks("maps\\m\\global.cfg", &bus), None);
    assert_eq!(lacks("maps/None/global.cfg", &bus), Some(Lacks::Map));
    let other = "Vehicles/None/None.bus";
    assert_eq!(lacks("maps/M/global.cfg", other), Some(Lacks::Bus));
}

#[test]
fn empty_row_tells_when_the_replay_shortcut_is_unbound() {
    crate::with_test_language("ENG", || {
        assert_eq!(empty_row(false), "No saved replays yet");
        assert!(empty_row(true).contains("App shortcuts"));
    });
}

#[test]
fn a_saved_replay_plays_and_leaves_the_drives_own_recording() {
    let mut app = super::super::replay::tests::app_with_a_recording();
    let p = app.player.as_ref().unwrap();
    let mut file = Vec::new();
    let vars = file::var_names(&p.vehicle);
    let recorder = &app.cam.replay.recorder;
    recorder
        .write(&Default::default(), &vars, &mut file)
        .unwrap();
    let saved = Recorder::read(&file[..], &vars, &p.vehicle.state.vars).unwrap();
    app.cam.replay.recorder.clear();
    app.show_replay(Some((saved, Vec::new())), true);
    app.frame_replay();
    assert!(app.paused && app.menus.notices[0].text.contains("0:10"));
    app.replay_key(KeyCode::Escape, true, false);
    assert!(!app.paused && app.cam.replay.showing.is_none());
}
