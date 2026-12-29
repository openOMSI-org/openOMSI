use super::*;
use omsi_plugin::ui::Anchor;
use omsi_ui::i18n::{tr, tr_fill};

pub(crate) use omsi_multiplayer_ui::{report::CONTACT, rules::OnlineRules};

pub(crate) fn accepted(rules: &mut OnlineRules) -> bool {
    *rules
        .accepted
        .get_or_insert_with(|| scripted() || marker().is_some_and(|p| p.exists()))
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
            &[("{address}", &CONTACT)],
        ),
    ]
}

pub(super) fn frame(app: &mut crate::App) {
    if app.net.lan.is_none() {
        app.menus.game_panels.online_rules.session_over();
        return;
    }
    if accepted(&mut app.menus.game_panels.online_rules) {
        app.net.remotes.chat.locked = false;
        app.menus.game_panels.online_rules.shown = false;
        return;
    }
    let room = overlay_offer::room_for_it(app);
    // (the card must not freeze the wheel of a bus that the mouse steers)
    let mouse = !app.vr_active() && (!app.input.mouse_drive || overlay_offer::standing(app));
    let wanted = app.settings.chat || app.settings.voice_enabled;
    let chat = &mut app.net.remotes.chat;
    let rules = &mut app.menus.game_panels.online_rules;
    chat.locked = true;
    let asked = std::mem::take(&mut chat.asked);
    rules.asked |= asked;
    rules.step(wanted, room, mouse);
    if asked && !mouse {
        let first = "Accept the rules of online chat first: game menu, Player list";
        app.service_msg = Some((tr(first).into_owned(), 5.0));
    }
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
    app.menus.game_panels.online_rules.accept();
    app.net.remotes.chat.locked = false;
    let Some(path) = marker() else { return };
    if let Err(e) = std::fs::write(&path, "The rules of online chat were accepted.\n") {
        log::warn!("the accepted rules could not be saved: {e}");
    }
}

/// Escape: as "Not now".
pub(super) fn close(app: &mut crate::App) -> bool {
    app.menus.game_panels.online_rules.put_off()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_is_filled_in() {
        assert!(lines()[1].ends_with(&format!(" {CONTACT}")));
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
        let mut bus = crate::schedule::tests::script_test_vehicle("", "", "");
        bus.physics.speed = 10.0;
        app.player = Some(crate::spawn::test_player(bus, vec![]));
        app.input.mouse_drive = true;
        app.net.remotes.chat.open();
        frame(&mut app);
        assert!(!app.menus.game_panels.any() && app.service_msg.is_some());
        app.player.as_mut().unwrap().vehicle.physics.speed = 0.0;
        frame(&mut app);
        assert!(app.menus.game_panels.any(), "once the bus stands");
        app.menus.game_panels.online_rules.accepted = Some(true);
        frame(&mut app);
        app.net.remotes.chat.open();
        assert!(app.net.remotes.chat.typing.is_some() && !app.menus.game_panels.any());
    }
}
