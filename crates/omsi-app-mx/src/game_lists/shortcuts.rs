//! The Controls → Keyboard → App shortcuts page (#930): one edited chord per built-in
//! shortcut, kept in the launcher's settings next to the other options.

use super::duty::remember_setting;
use super::{App, Move, button, row};
use omsi_input::shortcuts::{Chord, SHORTCUTS};

/// The app's shortcuts use the same key-capture state as `keyboard.cfg`; their indices are
/// offset so no real binding can be mistaken for one.
const SHORTCUT_CAPTURE: usize = 1_000_000;

pub(super) fn page(app: &App) -> Vec<(String, String)> {
    let mut out = vec![button(
        "Reset all app shortcuts",
        "Reset",
        "Put every app shortcut back on its original key (Left on a line resets just that one)",
        "shortcut_reset_all",
    )];
    for (i, def) in SHORTCUTS.iter().enumerate() {
        let key = if app.menus.key_capture == Some((true, SHORTCUT_CAPTURE + i)) {
            "press a key...".into()
        } else {
            app.settings
                .shortcuts
                .chord(def.id)
                .map_or_else(|| "(unbound)".into(), Chord::display)
        };
        out.push((
            row(
                def.label,
                'a',
                &key,
                "Enter to change; Left resets; Delete clears; Esc cancels",
                None,
            ),
            format!("shortcut bind {i}"),
        ));
    }
    out
}

/// Finish a shortcut capture; false when this is a `keyboard.cfg` capture instead.
pub(super) fn capture(app: &mut App, scan: Option<i32>, chord: i32, index: usize) -> bool {
    if index < SHORTCUT_CAPTURE {
        return false;
    }
    app.menus.key_capture = None;
    let i = index - SHORTCUT_CAPTURE;
    let Some(def) = SHORTCUTS.get(i) else {
        app.service_msg = Some(("That shortcut no longer exists".into(), 3.0));
        app.refresh_list();
        return true;
    };
    let chord = scan.map(|scan| Chord::new(scan, chord));
    app.settings.shortcuts.set(def.id, chord);
    remember_setting("shortcuts", app.settings.shortcuts.text());
    let key = chord.map_or_else(|| "(unbound)".into(), Chord::display);
    app.service_msg = Some((format!("{}: {key}", def.label), 3.0));
    app.refresh_list();
    true
}

pub(super) fn begin_capture(app: &mut App, index: usize) {
    app.menus.key_capture = Some((true, SHORTCUT_CAPTURE + index));
    app.service_msg = Some((
        "Press a key for this shortcut (Delete clears it, Esc cancels)".into(),
        5.0,
    ));
    app.refresh_list();
}

pub(super) fn reset(app: &mut App, index: usize) {
    let Some(def) = SHORTCUTS.get(index) else {
        return;
    };
    app.settings.shortcuts.clear(def.id);
    remember_setting("shortcuts", app.settings.shortcuts.text());
    app.service_msg = Some((format!("{}: {}", def.label, def.default), 3.0));
    app.refresh_list();
}

pub(super) fn reset_all(app: &mut App) {
    app.settings.shortcuts.clear_all();
    remember_setting("shortcuts", "");
    app.service_msg = Some(("App shortcuts back to their defaults".into(), 3.0));
    app.refresh_list();
}

/// Handle the two shortcut rows' actions; true when `verb` was one of them.
pub(super) fn run(app: &mut App, verb: &str, arg: &str, mv: Move) -> bool {
    match verb {
        "shortcut_reset_all" if matches!(mv, Move::Next) => {
            reset_all(app);
            true
        }
        "shortcut" => {
            let mut p = arg.split_whitespace();
            let what = p.next();
            let index = p.next().and_then(|n| n.parse::<usize>().ok());
            if let Some(index) = index {
                match (what, mv) {
                    (Some("bind"), Move::Next) => begin_capture(app, index),
                    (Some("bind") | Some("reset"), Move::Dec) => reset(app, index),
                    _ => {}
                }
            }
            true
        }
        _ => false,
    }
}
