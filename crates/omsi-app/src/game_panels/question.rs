//! A passenger's question in the doorway (#5338, `omsi_sim::people::questions`): a card with
//! the question and its answers, each a click or a key.

use super::{button, card, grow_row, note, title};
use omsi_plugin::ui::{Anchor, Panel};
use omsi_sim::people::questions::{Ask, Question};
use omsi_ui::i18n::tr_fill;
use omsi_ui::theme::Palette;
use omsi_ui::tr;

/// The question open now, if any (closed once the bus pulls away).
pub(crate) fn open(app: &crate::App) -> Option<Question> {
    if !super::overlay_offer::standing(app) {
        return None;
    }
    let h = app.session.humans.as_ref()?;
    h.questions.open(h.time).cloned()
}

/// Put an open question away once the bus pulls away, so it does not keep the mouse.
pub(crate) fn close_if_moving(app: &mut crate::App) {
    if super::overlay_offer::standing(app) {
        return;
    }
    if let Some(h) = app.session.humans.as_mut() {
        h.questions.dismiss();
    }
}

pub(crate) fn panel(q: &Question, pal: Palette) -> Panel {
    let stop = [("{stop}", &q.stop as &dyn std::fmt::Display)];
    let (asked, answers) = match q.ask {
        Ask::Stops => (
            tr_fill("Does this bus stop at {stop}?", &stop),
            vec![tr("Yes").into_owned(), tr("No").into_owned()],
        ),
        Ask::Direction => (
            tr_fill("Is this the right direction for {stop}?", &stop),
            vec![tr("Yes").into_owned(), tr("No").into_owned()],
        ),
        Ask::When(minutes) => (
            tr_fill("When do we get to {stop}?", &stop),
            minutes
                .iter()
                .map(|m| tr_fill("In {minutes} min", &[("{minutes}", m)]))
                .collect(),
        ),
    };
    let buttons = answers.iter().zip(["0", "1", "2"]);
    let rows = vec![
        note(&tr("A passenger asks"), pal),
        title(&asked),
        grow_row(buttons.map(|(t, id)| button(id, t, None)).collect()),
    ];
    card(Anchor::Bottom, 0.0, 120.0, 420.0, 236, pal, rows)
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    if let Ok(k) = el.parse() {
        answer(app, k);
    }
}

/// The driver gives answer `k` (from 0), when a question is waiting for one.
pub(crate) fn answer(app: &mut crate::App, k: usize) {
    let Some(h) = app.session.humans.as_mut() else {
        return;
    };
    if h.questions.open(h.time).is_none() || !h.questions.answer(k) {
        return;
    }
    let text = match h.questions.take_judged() {
        Some(true) => tr("The passenger thanks you"),
        _ => tr("That was wrong: the passenger is annoyed"),
    };
    app.service_msg = Some((text.into_owned(), 4.0));
}
