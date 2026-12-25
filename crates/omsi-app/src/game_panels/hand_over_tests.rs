use super::*;

fn app() -> crate::App {
    let args = <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]);
    crate::assemble_app(args, Default::default())
}

fn texts(e: &[omsi_plugin::ui::Element], out: &mut Vec<String>) {
    use omsi_plugin::ui::Kind;
    for e in e {
        match &e.kind {
            Kind::Text { text, .. } | Kind::Button { text, .. } => out.push(text.clone()),
            Kind::Row { children, .. } => texts(children, out),
            _ => {}
        }
    }
}

#[test]
fn without_a_bus_there_is_nothing_to_give() {
    let mut a = app();
    assert_eq!(line(&a), None);
    ask(&mut a);
    assert!(!a.menus.game_panels.any());
    assert!(a.game_menu_items().iter().all(|l| l.0 != "ai"));
    let state = crate::game_panels::quick_menu::TileState::of(&a);
    assert!(state.off.contains(&"ai") && !state.lit.contains(&"ai"));
}

#[test]
fn each_question_says_what_becomes_of_the_bus() {
    let of = |offer| {
        let mut out = Vec::new();
        texts(&panel(offer, Palette::OPENOMSI).children, &mut out);
        out
    };
    let trip = of(Offer::Trip);
    assert!(trip.contains(&"Yes".to_string()) && trip.contains(&"Cancel".to_string()));
    let (off_route, free) = (
        of(Offer::ServiceTrip { duty: true }),
        of(Offer::ServiceTrip { duty: false }),
    );
    assert!(trip != off_route && off_route != free && trip != free);
}

#[test]
fn a_question_with_no_bus_left_is_answered_without_harm() {
    let mut a = app();
    a.menus.game_panels.give = Some(Offer::Trip);
    click(&mut a, "no");
    assert!(a.menus.game_panels.give.is_none() && a.service_msg.is_none());
    a.menus.game_panels.give = Some(Offer::Trip);
    click(&mut a, "yes");
    assert!(a.service_msg.is_some(), "it says why nothing happened");
}

#[test]
fn the_autopilot_is_offered_for_a_trip_alone() {
    let has = |offer| {
        let mut out = Vec::new();
        texts(&panel(offer, Palette::OPENOMSI).children, &mut out);
        out.contains(&"Autopilot".to_string())
    };
    assert!(has(Offer::Trip));
    assert!(!has(Offer::ServiceTrip { duty: true }) && !has(Offer::ServiceTrip { duty: false }));
    // without a trip it says what it needs, and stays off
    let mut a = app();
    a.menus.game_panels.give = Some(Offer::Trip);
    click(&mut a, "autopilot");
    assert!(a.input.autopilot.is_none() && a.service_msg.is_some());
}

/// The small questions are asked in the language of the game, buttons and all.
#[test]
fn the_questions_speak_the_games_language() {
    use crate::game_panels::{move_here, remove_car, take_control, view_editor};
    let pal = Palette::OPENOMSI;
    let values = view_editor::ViewValues {
        seat: [0.0; 3],
        pitch: 0.0,
        yaw: 0.0,
        fov: None,
        mirrors: vec![[0.0, 0.0]],
    };
    crate::with_test_language("DEU", || {
        let panels = [
            panel(Offer::Trip, pal),
            take_control::panel("x", pal),
            remove_car::panel("x", pal),
            move_here::panel(Default::default(), pal),
            view_editor::ViewEditor::default().panel_of(&values, pal),
        ];
        for (i, p) in panels.iter().enumerate() {
            let mut out = Vec::new();
            texts(&p.children, &mut out);
            for english in [
                "Give the bus to the AI?",
                "Yes",
                "Cancel",
                "Take control of this bus?",
                "Remove",
                "Take this vehicle off the road?",
                "Move here",
                "Move the vehicle here?",
                "View editor",
                "Eye left / right",
                "Look up / down",
                "Reset",
                "Close",
            ] {
                assert!(!out.iter().any(|t| t == english), "panel {i}: {english}");
            }
        }
    });
}
