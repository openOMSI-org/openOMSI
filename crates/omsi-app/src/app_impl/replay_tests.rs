use super::*;

pub(crate) fn app_with_a_recording() -> App {
    let mut app = crate::assemble_app(
        <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    let vehicle = crate::schedule::tests::script_test_vehicle("{end}\n", "hits\n", "");
    let p = crate::spawn::test_player(vehicle, Vec::new());
    for t in [0.0, 10.0] {
        app.cam.replay.recorder.take(t, p.uid, &p.vehicle, None);
    }
    app.player = Some(p);
    app
}

#[test]
fn the_keys_that_started_it_are_let_go() {
    let mut app = app_with_a_recording();
    for k in [KeyCode::ControlLeft, KeyCode::ShiftLeft, KeyCode::KeyR] {
        app.input.keys.insert(k);
    }
    app.start_replay();
    for k in [KeyCode::KeyR, KeyCode::ShiftLeft, KeyCode::ControlLeft] {
        assert!(app.replay_key(k, false, false));
    }
    assert!(app.input.keys.is_empty());
    assert!(!app.replay_key(KeyCode::F1, true, false));
}

#[test]
fn its_line_counts_and_goes_with_it() {
    let mut app = app_with_a_recording();
    app.start_replay();
    app.frame_replay();
    assert!(app.paused && app.menus.notices[0].text.contains("0:10"));
    app.replay_key(KeyCode::Space, true, false);
    app.replay_key(KeyCode::ArrowRight, true, false);
    app.frame_replay();
    assert_eq!(app.menus.notices.len(), 1);
    assert!(app.menus.notices[0].text.contains("0:05"));
    app.replay_key(KeyCode::Escape, true, false);
    assert!(!app.paused && app.menus.notices.is_empty());
}

#[test]
fn playback_controls_toggle_and_end_the_replay() {
    let mut app = app_with_a_recording();
    assert_eq!(app.replay_playing(), None);
    app.show_replay(None, false);
    app.frame_replay();
    assert_eq!(app.replay_playing(), Some(false));
    app.toggle_replay_playing();
    assert_eq!(app.replay_playing(), Some(true));
    app.end_replay();
    assert_eq!(app.replay_playing(), None);
    assert!(!app.paused && app.menus.notices.is_empty());
}
