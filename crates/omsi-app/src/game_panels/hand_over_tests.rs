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
    crate::with_test_language("ENG", || {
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
    });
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

/// No passengers and not a step on foot yet: nobody is loaded, and the driver still stays in
/// the bus given away.
#[test]
fn without_passengers_the_driver_stays_aboard() {
    let dir = std::env::temp_dir().join(format!("omsi-give-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cabin.cfg"), "").unwrap();
    std::fs::write(dir.join("paths.cfg"), "[pathpnt]\n0\n4\n0.4\n").unwrap();
    let mut v = crate::schedule::tests::script_test_vehicle("", "", "");
    let def = &mut std::sync::Arc::make_mut(&mut v.ty).def;
    def.path = dir.join("bus.bus");
    def.passenger_cabin = Some("cabin.cfg".into());
    def.paths = Some("paths.cfg".into());

    let mut a = app();
    a.player = Some(crate::spawn::test_player(v, vec![]));
    assert!(a.session.humans.is_none());
    let (at, heading, inside) = stands(&mut a).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(inside.is_some());

    a.player = None;
    a.start_on_foot(at, heading);
    let f = a.session.on_foot.as_mut().unwrap();
    f.inside = inside.map(|l| (BusId::Ai(5), l));
    let aboard = |a: &mut crate::App| {
        crate::on_foot::tick(&mut crate::on_foot::OnFootCx::of(&mut a.parts()), 0.1);
        a.session.on_foot.as_ref().unwrap().bus_aboard()
    };
    assert_eq!(aboard(&mut a), Some(5), "the people have not looked yet");
    a.session.humans.as_mut().unwrap().time = 1.0;
    assert_eq!(aboard(&mut a), None, "they have, and the bus is gone");
}

/// Another player's figure is in the bus of player `owner`.
fn with_rider(a: &mut crate::App, owner: u32) -> omsi_net::LanSession {
    use omsi_net::{Aboard, LanSession, Pose, Walker};
    let mut host = LanSession::host(0, "host", Default::default(), true).unwrap();
    let port = host.local_addr().unwrap().port();
    let to = vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))];
    let mut rider = LanSession::join_addr(to, None, "rider", Default::default()).unwrap();
    let pose = Pose {
        walker: Some(Walker {
            aboard: Some(Aboard {
                owner,
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    for _ in 0..200 {
        host.tick(0.06, &Pose::default());
        rider.tick(0.06, &pose);
        if host.peers().any(|p| p.pose.walker.is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(host.peers().any(|p| p.pose.walker.is_some()));
    a.net.lan = Some(host);
    rider
}

#[test]
fn a_bus_another_player_rides_in_is_not_given_away() {
    crate::with_test_language("ENG", || {
        let mut a = app();
        let _rider = with_rider(&mut a, 7);
        assert!(!carries_a_player(&a), "in a third player's bus");
        let _rider = with_rider(&mut a, 1);
        assert!(carries_a_player(&a));
        a.menus.game_panels.give = Some(Offer::Trip);
        click(&mut a, "yes");
        let (why, _) = a.service_msg.clone().unwrap();
        assert!(why.starts_with("Another player is riding"), "{why}");
    });
}

#[test]
fn the_autopilot_is_offered_for_a_trip_alone() {
    crate::with_test_language("ENG", || {
        let has = |offer| {
            let mut out = Vec::new();
            texts(&panel(offer, Palette::OPENOMSI).children, &mut out);
            out.contains(&"Autopilot".to_string())
        };
        assert!(has(Offer::Trip));
        assert!(
            !has(Offer::ServiceTrip { duty: true }) && !has(Offer::ServiceTrip { duty: false })
        );
        // without a trip it says what it needs, and stays off
        let mut a = app();
        a.menus.game_panels.give = Some(Offer::Trip);
        click(&mut a, "autopilot");
        assert!(a.input.autopilot.is_none() && a.service_msg.is_some());
    });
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
            take_control::panel("x", None, pal),
            remove_car::panel("x", None, pal),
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

#[test]
fn ai_swap_helpers_guard_against_missing_traffic_and_lan_clients() {
    let mut a = app();
    assert!(!has_switchable_ai_bus(&a));
    assert!(ai_wheel_floor(&mut a, 7).is_none());
    assert!(!click_driver(&mut a));
    let mut lan = omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap();
    lan.role = omsi_net::Role::Client;
    a.net.lan = Some(lan);
    assert!(!has_switchable_ai_bus(&a));
    assert!(ai_wheel_floor(&mut a, 7).is_none());
    assert!(!click_driver(&mut a));
}
