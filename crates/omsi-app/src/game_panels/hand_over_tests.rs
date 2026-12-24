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
