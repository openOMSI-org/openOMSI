//! What the launcher's Controls page has besides the keys themselves, for the game's own
//! (#3449): a key another action has already is said before it is taken, and the whole
//! assignment can go back to OMSI 2's.

use super::{App, button};
use crate::stock_keys::STOCK_KEYS;
use omsi_content::{KeyBinding, KeyboardCfg};
use std::time::{Duration, Instant};

/// How long "Reset to defaults" waits for the second press.
const RESET_WAIT: Duration = Duration::from_secs(6);

/// What the key page waits for besides a key (`Menus::key_ask`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum KeyAsk {
    /// This key and combination, taken already, pressed once more.
    Clash(i32, i32),
    /// "Reset to defaults" chosen once more, before then.
    Reset(Instant),
}

fn tr(text: &str) -> String {
    omsi_ui::i18n::tr(text).into_owned()
}

pub(super) fn reset_row() -> (String, String) {
    button(
        &tr("Reset to defaults"),
        &tr("Reset"),
        &tr(
            "Every key goes back to OMSI 2's own keyboard.cfg. Keys you added for a bus's own triggers are removed.",
        ),
        "key_reset",
    )
}

/// The other actions of `list` on this key with this combination (but for `index`, the one
/// it is wanted for).
fn taken_by(list: &[KeyBinding], index: usize, scan: i32, chord: i32) -> Vec<&str> {
    let Some(own) = list.get(index) else {
        return Vec::new();
    };
    list.iter()
        .filter(|b| b.scan_code == scan && b.chord() == chord && b.action != own.action)
        .map(|b| b.action.as_str())
        .collect()
}

/// Whether the key pressed for entry `index` has to be pressed once more: another action has
/// it, and that has only now been said.
pub(super) fn asks_first(
    app: &mut App,
    list: &[KeyBinding],
    index: usize,
    scan: Option<i32>,
    chord: i32,
) -> bool {
    let asked = app.menus.key_ask.take();
    let Some(scan) = scan else { return false };
    let taken = taken_by(list, index, scan, chord);
    if taken.is_empty() || asked == Some(KeyAsk::Clash(scan, chord)) {
        return false;
    }
    let names = crate::describe::names(&app.args.root, &app.settings.language);
    let actions: Vec<_> = taken.iter().map(|a| names.control(a)).collect();
    let used =
        tr("This key is already used by: {actions}").replace("{actions}", &actions.join(", "));
    let what = tr("Press it once more to use it anyway, or press another key.");
    app.menus.key_ask = Some(KeyAsk::Clash(scan, chord));
    app.service_msg = Some((format!("{used}. {what}"), 8.0));
    true
}

/// The assignment OMSI 2 comes with, as the launcher's reset writes it.
fn stock() -> KeyboardCfg {
    let split = (STOCK_KEYS.iter())
        .position(|(action, ..)| *action == "throttle")
        .unwrap_or(STOCK_KEYS.len());
    let list = |keys: &[(&str, i32, i32)]| {
        keys.iter()
            .map(|&(action, scan_code, modifier)| KeyBinding {
                action: action.to_string(),
                scan_code,
                modifier,
            })
            .collect()
    };
    KeyboardCfg {
        game: list(&STOCK_KEYS[..split]),
        vehicles: list(&STOCK_KEYS[split..]),
    }
}

/// "Reset to defaults" chosen: asked for once more, then done. The driving keys' layout
/// stays as it is set.
pub(super) fn reset(app: &mut App) {
    let sure =
        matches!(app.menus.key_ask.take(), Some(KeyAsk::Reset(until)) if Instant::now() < until);
    app.menus.key_capture = None;
    if !sure {
        app.menus.key_ask = Some(KeyAsk::Reset(Instant::now() + RESET_WAIT));
        app.service_msg = Some((tr("Choose it once more to reset every key."), 6.0));
        return;
    }
    let cfg = stock();
    app.service_msg = Some(match super::write_keyboard_cfg(app, &cfg) {
        Ok(()) => {
            app.use_keyboard_cfg(cfg);
            (tr("Every key is back to its default."), 4.0)
        }
        Err(e) => (format!("Key binding was not saved ({e})"), 5.0),
    });
    app.refresh_list();
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_content::input::{KEY_CTRL, KEY_HOLD, KEY_SHIFT};

    fn key(action: &str, scan_code: i32, modifier: i32) -> KeyBinding {
        KeyBinding {
            action: action.into(),
            scan_code,
            modifier,
        }
    }

    #[test]
    fn a_key_is_taken_by_another_action_with_the_same_combination() {
        let list = [
            key("horn", 35, 0),
            key("wiper", 17, KEY_HOLD),
            key("lights", 17, KEY_SHIFT),
            key("horn", 17, 0),
            key("unbound", 0, 0),
        ];
        assert_eq!(
            taken_by(&list, 0, 17, 0),
            ["wiper"],
            "not its own second key"
        );
        assert_eq!(taken_by(&list, 0, 17, KEY_SHIFT), ["lights"]);
        assert!(taken_by(&list, 0, 17, KEY_CTRL).is_empty());
        assert!(taken_by(&list, 1, 35, KEY_SHIFT).is_empty());
        assert!(taken_by(&list, 9, 17, 0).is_empty(), "no such entry");
    }

    #[test]
    fn the_reset_brings_every_stock_key_in_its_own_section() {
        let cfg = stock();
        assert_eq!(cfg.game.len() + cfg.vehicles.len(), STOCK_KEYS.len());
        assert_eq!(cfg.vehicles[0].action, "throttle");
        assert!(cfg.game.iter().any(|b| b.action == "exit"));
        assert!(!cfg.vehicles.iter().any(|b| b.action == "exit"));
    }
}
