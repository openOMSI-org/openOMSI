//! The Controls → Keyboard → App shortcuts page (#930): one edited chord per built-in
//! shortcut, kept in the launcher's settings next to the other options.

use super::duty::remember_setting;
use super::{App, Move, button, row};
use omsi_input::keys;
use omsi_input::shortcuts::{Chord, SHORTCUTS};

/// The app's shortcuts use the same key-capture state as `keyboard.cfg`; their indices are
/// offset so no real binding can be mistaken for one.
const SHORTCUT_CAPTURE: usize = 1_000_000;

pub(super) fn page(app: &App) -> Vec<(String, String)> {
    let tr = |text: &str| omsi_ui::i18n::tr(text).into_owned();
    let mut out = vec![button(
        &tr("Reset all app shortcuts"),
        &tr("Reset"),
        &tr(
            "Put every app shortcut back on its original key (Left on a line resets just that one)",
        ),
        "shortcut_reset_all",
    )];
    for (i, def) in SHORTCUTS.iter().enumerate() {
        let key = if app.menus.key_capture == Some((true, SHORTCUT_CAPTURE + i)) {
            tr("press a key...")
        } else {
            app.settings
                .shortcuts
                .chord(def.id)
                .map_or_else(|| tr("(unbound)"), Chord::display)
        };
        out.push((
            row(
                &tr(def.label),
                'a',
                &key,
                &tr("Enter to change; Left resets; Delete clears; Esc cancels"),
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
    let tr = |text: &str| omsi_ui::i18n::tr(text).into_owned();
    app.menus.key_capture = None;
    let i = index - SHORTCUT_CAPTURE;
    let Some(def) = SHORTCUTS.get(i) else {
        app.service_msg = Some((tr("That shortcut no longer exists"), 3.0));
        app.refresh_list();
        return true;
    };
    // A bare modifier is a chord's bit, and `;` would split the settings entry.
    if scan.is_some_and(|s| keys::is_modifier_scan(s) || keys::scan_name(s).as_deref() == Some(";"))
    {
        app.service_msg = Some((tr("That key cannot be bound to a shortcut"), 3.0));
        app.refresh_list();
        return true;
    }
    let chord = scan.map(|scan| Chord::new(scan, chord));
    app.settings.shortcuts.set(def.id, chord);
    remember_setting("shortcuts", app.settings.shortcuts.text());
    let key = chord.map_or_else(|| tr("(unbound)"), Chord::display);
    let label = tr(def.label);
    app.service_msg = Some((format!("{label}: {key}"), 3.0));
    app.refresh_list();
    true
}

pub(super) fn begin_capture(app: &mut App, index: usize) {
    app.menus.key_capture = Some((true, SHORTCUT_CAPTURE + index));
    app.service_msg = Some((
        omsi_ui::i18n::tr_fill(
            "Press a key for this shortcut (Delete clears it, Esc cancels)",
            &[],
        ),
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
    let label = omsi_ui::i18n::tr(def.label);
    app.service_msg = Some((format!("{label}: {}", def.default), 3.0));
    app.refresh_list();
}

pub(super) fn reset_all(app: &mut App) {
    app.settings.shortcuts.clear_all();
    remember_setting("shortcuts", "");
    app.service_msg = Some((
        omsi_ui::i18n::tr_fill("App shortcuts back to their defaults", &[]),
        3.0,
    ));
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
