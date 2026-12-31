//! Clickable playback buttons while a replay is shown (`app_impl::replay`), so touch and
//! gamepad players can hold, resume or end it without a keyboard.

use super::{button, card, grow_row};
use omsi_plugin::ui::{Anchor, Panel};
use omsi_ui::theme::Palette;
use omsi_ui::tr;

pub(super) fn panel(playing: bool, pal: Palette) -> Panel {
    let toggle = if playing {
        button("toggle", &tr("Pause"), Some("pause"))
    } else {
        button("toggle", &tr("Resume"), Some("play_arrow"))
    };
    let end = button("end", &tr("Close"), Some("close"));
    card(
        Anchor::Bottom,
        0.0,
        24.0,
        300.0,
        230,
        pal,
        vec![grow_row(vec![toggle, end])],
    )
}

pub(super) fn click(app: &mut crate::App, id: &str) {
    match id {
        "toggle" => app.toggle_replay_playing(),
        "end" => app.end_replay(),
        _ => {}
    }
}
