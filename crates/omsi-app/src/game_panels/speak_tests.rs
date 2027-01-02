use crate::App;
use clap::Parser;
use winit::keyboard::KeyCode;

fn app() -> App {
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.menus.game_panels.speak = Some(String::new());
    app.menus.game_panels.speak_opens = true;
    app.frame_game_panels(0.02, [0.0; 4]);
    app
}

#[test]
fn the_key_says_why_nobody_can_answer_while_the_ai_is_off() {
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    assert!(app.game_action("speak"));
    assert!(app.menus.game_panels.speak.is_none());
    let told = app.service_msg.take().map(|m| m.0);
    assert_eq!(told.as_deref(), Some("Nobody can answer: the AI is off"));
    crate::ai::listen(&mut app, true);
    assert!(app.service_msg.is_some() && crate::ai::hearing(&app).is_none());
}

#[test]
fn what_is_typed_is_said_also_when_enter_comes_in_the_same_frame() {
    let mut app = app();
    assert!(app.game_panel_key(KeyCode::KeyH, Some("H")));
    app.frame_game_panels(0.02, [0.0; 4]);
    assert_eq!(app.menus.game_panels.speak.as_deref(), Some("H"));

    let mut app = self::app();
    assert!(app.game_panel_key(KeyCode::KeyH, Some("H")));
    assert!(app.game_panel_key(KeyCode::Enter, None));
    app.frame_game_panels(0.02, [0.0; 4]);
    assert!(app.menus.game_panels.speak.is_none());
    let told = app.service_msg.map(|m| m.0);
    assert_eq!(told.as_deref(), Some("Nobody aboard can hear you"));
}

#[test]
fn nothing_typed_says_nothing() {
    let mut app = app();
    assert!(app.game_panel_key(KeyCode::Enter, None));
    app.frame_game_panels(0.02, [0.0; 4]);
    assert!(app.menus.game_panels.speak.is_none() && app.service_msg.is_none());
}
