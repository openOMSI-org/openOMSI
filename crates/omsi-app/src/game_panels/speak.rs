//! The driver speaks to the passengers: a line of text, or the microphone, that those aboard
//! hear, remember and may answer (`omsi_sim::people::talk`).

use super::{button, card, grow_row, input, note, title};
use omsi_ai_voice::Hearing;
use omsi_plugin::api::Value;
use omsi_plugin::ui::{Anchor, Panel};
use omsi_ui::theme::Palette;
use omsi_ui::tr;

const LONGEST: usize = 200;

pub(crate) fn open(app: &mut crate::App) {
    if crate::ai::listens(app) {
        app.menus.game_panels.speak = Some(String::new());
        app.menus.game_panels.speak_opens = true;
    } else {
        let off = tr("Nobody can answer: the AI is off").into_owned();
        app.service_msg = Some((off, 3.0));
    }
}

pub(crate) fn panel(text: &str, hearing: Option<Hearing>, pal: Palette) -> Panel {
    let mut buttons = vec![button("say", &tr("Say"), Some("campaign"))];
    buttons.extend(hearing.map(|h| {
        let name = match h {
            Hearing::Nothing => "Microphone",
            Hearing::Listening => "Done",
            Hearing::Understanding => "One moment ...",
        };
        button("talk", &tr(name), Some("record_voice_over"))
    }));
    buttons.push(button("close", &tr("Close"), Some("close")));
    let rows = vec![
        title(&tr("Speak to the passengers")),
        input("text", text, "", LONGEST),
        grow_row(buttons),
    ];
    card(Anchor::Bottom, 0.0, 120.0, 420.0, 236, pal, rows)
}

/// Which keys answer a passenger who speaks to the driver.
pub(crate) fn hint(app: &crate::App, pal: Palette) -> Option<Panel> {
    let spoken_to = (app.session.humans.as_ref()).is_some_and(|h| h.driver_is_spoken_to());
    let free = !crate::platform::MOBILE && !app.menus.game_panels.any();
    if !spoken_to || !free || !crate::ai::listens(app) {
        return None;
    }
    let line = |id: &str, text: &str| {
        let key = app.settings.shortcuts.chord(id)?.display();
        Some(note(&tr(text).replace("{}", &key), pal))
    };
    let voice = crate::ai::hearing(app).and(line("speak_voice", "Hold {} to answer by voice"));
    let writing = line("speak", "{} to answer in writing");
    let rows: Vec<_> = writing.into_iter().chain(voice).collect();
    (!rows.is_empty()).then(|| card(Anchor::BottomRight, 24.0, 24.0, 230.0, 190, pal, rows))
}

pub(crate) fn change(app: &mut crate::App, id: &str, value: &Value) {
    if let (Some(text), "text", Value::Str(s)) = (&mut app.menus.game_panels.speak, id, value) {
        *text = s.chars().take(LONGEST).collect();
    }
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    if el == "talk" {
        return crate::ai::listen(app, false);
    }
    if !matches!(el, "say" | "text" | "close") {
        return;
    }
    let Some(text) = app.menus.game_panels.speak.take() else {
        return;
    };
    if el != "close" && !text.trim().is_empty() {
        say(app, &text);
    }
}

pub(crate) fn say(app: &mut crate::App, text: &str) {
    let heard = (app.session.humans.as_mut()).is_some_and(|h| h.driver_says(text));
    if !heard {
        let nobody = tr("Nobody aboard can hear you").into_owned();
        app.service_msg = Some((nobody, 3.0));
    }
}

#[cfg(test)]
#[path = "speak_tests.rs"]
mod tests;
