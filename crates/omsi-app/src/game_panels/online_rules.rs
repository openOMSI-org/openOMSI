use super::*;
use omsi_plugin::ui::Anchor;
use omsi_ui::i18n::{tr, tr_fill};

pub(crate) const CONTACT: &str = "contact@openomsi.org";

/// The rules of the chat and the voice chat, which wait until the player has accepted them.
#[derive(Default)]
pub(crate) struct OnlineRules {
    accepted: Option<bool>,
    /// The chat was opened or a talk key pressed: shown at once, also while driving.
    asked: bool,
    put_off: bool,
    pub(super) shown: bool,
}

impl OnlineRules {
    pub(crate) fn accepted(&mut self) -> bool {
        *self
            .accepted
            .get_or_insert_with(|| scripted() || marker().is_some_and(|p| p.exists()))
    }

    pub(crate) fn ask(&mut self) {
        self.asked = true;
    }

    fn step(&mut self, wanted: bool, room: bool) {
        self.shown = !self.accepted() && (self.asked || (wanted && room && !self.put_off));
    }
}

fn scripted() -> bool {
    overlay_offer::scripted() || omsi_cfg::flags::OMSI_VOICE_TEST_TONE.is_set()
}

fn marker() -> Option<std::path::PathBuf> {
    let settings = crate::settings::Settings::path()?;
    Some(settings.parent()?.join("online-rules-accepted"))
}

pub(crate) fn lines() -> [String; 2] {
    [
        tr("Be respectful. No insults, hate, threats, sexual content or spam, written or spoken.")
            .into_owned(),
        tr_fill(
            "Anyone can block or report a player who breaks the rules. Contact: {address}",
            &[("address", &CONTACT)],
        ),
    ]
}

pub(super) fn frame(app: &mut crate::App) {
    if app.net.lan.is_none() {
        let rules = &mut app.menus.game_panels.online_rules;
        (rules.asked, rules.put_off, rules.shown) = (false, false, false);
        return;
    }
    let room = overlay_offer::room_for_it(app);
    let wanted = app.settings.chat || app.settings.voice_enabled;
    let chat = &mut app.net.remotes.chat;
    let rules = &mut app.menus.game_panels.online_rules;
    chat.locked = !rules.accepted();
    rules.asked |= std::mem::take(&mut chat.asked);
    rules.step(wanted, room);
}

pub(super) fn panel(top: f32, pal: Palette) -> Panel {
    let [rules, contact] = lines();
    card(
        Anchor::Top,
        0.0,
        top,
        460.0,
        240,
        pal,
        vec![
            title(&tr("Rules of online chat")),
            text(&rules, 13.0, Weight::Regular),
            note(&contact, pal),
            grow_row(vec![
                button("accept", &tr("I accept"), Some("check")),
                button("no", &tr("Not now"), Some("close")),
            ]),
        ],
    )
}

pub(super) fn click(app: &mut crate::App, id: &str) {
    match id {
        "accept" => accept(app),
        "no" => {
            close(app);
        }
        _ => {}
    }
}

pub(crate) fn accept(app: &mut crate::App) {
    let rules = &mut app.menus.game_panels.online_rules;
    (rules.accepted, rules.shown) = (Some(true), false);
    app.net.remotes.chat.locked = false;
    let Some(path) = marker() else { return };
    if let Err(e) = std::fs::write(&path, "The rules of online chat were accepted.\n") {
        log::warn!("the accepted rules could not be saved: {e}");
    }
}

/// Escape: as "Not now".
pub(super) fn close(app: &mut crate::App) -> bool {
    let rules = &mut app.menus.game_panels.online_rules;
    (rules.asked, rules.put_off) = (false, true);
    std::mem::take(&mut rules.shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_wait_for_room_unless_the_chat_is_opened() {
        let mut r = OnlineRules {
            accepted: Some(false),
            ..Default::default()
        };
        let mut shown = |r: &mut OnlineRules, wanted, room| {
            r.step(wanted, room);
            r.shown
        };
        assert!(!shown(&mut r, true, false) && !shown(&mut r, false, true));
        assert!(shown(&mut r, true, true));
        r.put_off = true;
        assert!(!shown(&mut r, true, true));
        r.ask();
        assert!(shown(&mut r, true, false));
        r.accepted = Some(true);
        assert!(!shown(&mut r, true, true));
    }

    #[test]
    fn the_chat_stays_shut_until_they_are_accepted() {
        use clap::Parser;
        let args = crate::Args::parse_from(["openomsi"]);
        let mut app = crate::assemble_app(args, Default::default());
        app.net.lan =
            Some(omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap());
        app.menus.game_panels.online_rules.accepted = Some(false);
        frame(&mut app);
        app.net.remotes.chat.open();
        assert!(app.net.remotes.chat.typing.is_none());
        frame(&mut app);
        assert!(app.menus.game_panels.any());
        app.menus.game_panels.online_rules.accepted = Some(true);
        frame(&mut app);
        app.net.remotes.chat.open();
        assert!(app.net.remotes.chat.typing.is_some() && !app.menus.game_panels.any());
    }
}
