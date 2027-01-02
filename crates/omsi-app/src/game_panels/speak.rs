//! The driver speaks to the passengers: a line of text that those aboard hear, remember and may
//! answer (`omsi_sim::people::talk`).

use super::{button, card, grow_row, input, title};
use omsi_plugin::api::Value;
use omsi_plugin::ui::{Anchor, Panel};
use omsi_ui::theme::Palette;
use omsi_ui::tr;

const LONGEST: usize = 200;

pub(crate) fn panel(text: &str, pal: Palette) -> Panel {
    let rows = vec![
        title(&tr("Speak to the passengers")),
        input("text", text, "", LONGEST),
        grow_row(vec![
            button("say", &tr("Say"), Some("campaign")),
            button("close", &tr("Close"), Some("close")),
        ]),
    ];
    card(Anchor::Bottom, 0.0, 120.0, 420.0, 236, pal, rows)
}

pub(crate) fn change(app: &mut crate::App, id: &str, value: &Value) {
    if let (Some(text), "text", Value::Str(s)) = (&mut app.menus.game_panels.speak, id, value) {
        *text = s.chars().take(LONGEST).collect();
    }
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    if !matches!(el, "say" | "text" | "close") {
        return;
    }
    let Some(text) = app.menus.game_panels.speak.take() else {
        return;
    };
    if el == "close" || text.trim().is_empty() {
        return;
    }
    let heard = (app.session.humans.as_mut()).is_some_and(|h| h.driver_says(&text));
    if !heard {
        let nobody = tr("Nobody aboard can hear you").into_owned();
        app.service_msg = Some((nobody, 3.0));
    }
}

#[cfg(test)]
mod tests {
    use crate::App;
    use crate::game_panels::GAME;
    use clap::Parser;
    use winit::keyboard::KeyCode;

    fn app() -> App {
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.menus.game_panels.speak = Some(String::new());
        app.frame_game_panels(0.02, [0.0; 4]);
        (app.menus.game_panels.ui).click(GAME, "speak", Some("text"));
        app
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
}
