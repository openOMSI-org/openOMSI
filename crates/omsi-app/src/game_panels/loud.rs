//! What to do about a loud passenger (#5341, `omsi_sim::people::loud`): the card, opened when
//! one gets loud and again from the pause menu, and what comes of it.

use super::{button, card, grow_row, note, title};
use omsi_plugin::ui::{Anchor, Panel};
use omsi_sim::people::loud::{News, Step};
use omsi_ui::theme::Palette;
use omsi_ui::tr;

/// Somebody is loud and can be spoken to.
pub(crate) fn waiting(app: &crate::App) -> bool {
    (app.session.humans.as_ref()).is_some_and(|h| h.loud.open())
}

/// Once a frame: what has happened is told, and the card opened or shut.
pub(crate) fn step(app: &mut crate::App) {
    let Some(h) = app.session.humans.as_mut() else {
        return;
    };
    let news = h.loud.take_news();
    let open = h.loud.open();
    let card = &mut app.menus.game_panels.loud;
    *card = open && (*card || matches!(news, Some(News::Loud | News::Refused)));
    let text = match news {
        None => return,
        Some(News::Loud) => tr("A passenger is being loud and bothers the others"),
        Some(News::CalmedDown) => tr("The loud passenger has calmed down"),
        Some(News::WillLeave) => tr("The loud passenger gets off at the next stop"),
        Some(News::Refused) => tr("The loud passenger refuses"),
        Some(News::PoliceComing) => tr("The police are coming: stop and wait"),
        Some(News::PoliceHere) => tr("The police are here: open the doors"),
        Some(News::TakenOff) => tr("The police have taken the loud passenger off the bus"),
        Some(News::Gone) => tr("The loud passenger has got off"),
    };
    app.service_msg = Some((text.into_owned(), 6.0));
}

pub(crate) fn panel(pal: Palette) -> Panel {
    let rows = vec![
        title(&tr("Loud passenger")),
        note(&tr("A passenger is being loud and bothers the others"), pal),
        grow_row(vec![
            button("quiet", &tr("Ask to be quiet"), None),
            button("leave", &tr("Ask to leave"), None),
        ]),
        grow_row(vec![
            button("police", &tr("Call the police"), None),
            button("no", &tr("Close"), Some("close")),
        ]),
    ];
    card(Anchor::Bottom, 0.0, 120.0, 420.0, 236, pal, rows)
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    app.menus.game_panels.loud = false;
    let step = match el {
        "quiet" => Step::Quiet,
        "leave" => Step::Leave,
        "police" => Step::Police,
        _ => return,
    };
    if let Some(h) = app.session.humans.as_mut() {
        let time = h.time;
        h.loud.act(step, time);
    }
}
