//! Configurable chords for the shortcuts the application owns (as opposed to the keys of
//! `keyboard.cfg`, which the vehicle and the game actions already bind for themselves).
//!
//! The settings file keeps only overrides, as `id=chord;id=off`. An unknown or unreadable
//! chord falls back to the default, and two shortcuts cannot own the same chord: the first
//! one in [`SHORTCUTS`] keeps it, which is a safe fallback rather than two actions firing at
//! once. A player's own choice wins over a default that would otherwise take the chord.

use crate::keys;
use omsi_content::input::{KEY_ALT, KEY_CTRL, KEY_SHIFT};

/// One built-in shortcut, with the chord it had before these were configurable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// The stable id used in `settings.cfg`.
    pub id: &'static str,
    /// The name shown on the Controls page.
    pub label: &'static str,
    /// The old, hardcoded chord, as [`Chord::parse`] reads it.
    pub default: &'static str,
}

/// The shortcuts in the order in which conflicts are settled.
#[rustfmt::skip]
pub const SHORTCUTS: &[Shortcut] = &[
    Shortcut { id: "mouse_steering", label: "Steering with the mouse", default: "O" },
    Shortcut { id: "change_switch", label: "Change switch", default: "J" },
    Shortcut { id: "camera_prev", label: "Previous interior camera", default: "Ctrl+Left" },
    Shortcut { id: "camera_next", label: "Next interior camera", default: "Ctrl+Right" },
    Shortcut { id: "screenshot", label: "Screenshot", default: "Ctrl+Shift+P" },
    Shortcut { id: "photo", label: "Photo mode", default: "Ctrl+F12" },
    Shortcut { id: "screenshot_alt", label: "Screenshot (second key)", default: "F12" },
    Shortcut { id: "skip_stop", label: "Skip the next stop", default: "Ctrl+Shift+H" },
    Shortcut { id: "trolley", label: "Trolley poles", default: "Ctrl+R" },
    Shortcut { id: "editor", label: "Object editor", default: "Ctrl+Shift+E" },
    Shortcut { id: "pause", label: "Pause", default: "P" },
    Shortcut { id: "quicksave", label: "Quicksave", default: "Alt+S" },
    Shortcut { id: "cruise", label: "Cruise control", default: "Num0" },
    Shortcut { id: "flashlight", label: "Flashlight", default: "Alt+F" },
    Shortcut { id: "info_bar", label: "Information bar", default: "Shift+Y" },
    Shortcut { id: "timetable", label: "Timetable window", default: "Insert" },
    // (#3115) the bus's timetable camera alone, without the window: no key at first
    Shortcut { id: "timetable_camera", label: "Timetable camera", default: "" },
    // (#1266) the passenger compartment to 20 °C at once: no key at first
    Shortcut { id: "cabin_temperature", label: "Passenger compartment to 20 °C", default: "" },
    // (#1920) the driver raises a hand to the drivers coming the other way: no key at first
    Shortcut { id: "wave", label: "Wave to other drivers", default: "" },
    // (#902) the last minutes of the drive again, recorded only while it has a key
    Shortcut { id: "replay", label: "Replay", default: "" },
    // (#1027) the bus drives its trip by itself: no key at first
    Shortcut { id: "autopilot", label: "Autopilot", default: "" },
    // (#5334) the driving exercise driven last again from its start
    Shortcut { id: "exercise_again", label: "Repeat the driving exercise", default: "Ctrl+Shift+R" },
    // (#5338) the answers to a passenger's question, from the left
    Shortcut { id: "answer_1", label: "Answer a passenger: first answer", default: "Ctrl+1" },
    Shortcut { id: "answer_2", label: "Answer a passenger: second answer", default: "Ctrl+2" },
    Shortcut { id: "answer_3", label: "Answer a passenger: third answer", default: "Ctrl+3" },
    Shortcut { id: "speak", label: "Speak to the passengers", default: "Alt+T" },
    Shortcut { id: "speak_voice", label: "Speak to the passengers by voice (hold)", default: "Alt+V" },
    Shortcut { id: "devtools", label: "Developer tools", default: "Ctrl+Shift+D" },
    Shortcut { id: "mirror_toggle", label: "Mirror panels", default: "Ctrl+M" },
    Shortcut { id: "mirror_edit", label: "Mirror panel editor", default: "Ctrl+Shift+M" },
    Shortcut { id: "fullscreen", label: "Toggle fullscreen", default: "Alt+Enter" },
    Shortcut { id: "tutorial_hide", label: "Hide the tutorial", default: "Ctrl+T" },
    Shortcut { id: "indicator_left", label: "Left indicator", default: "Z" },
    Shortcut { id: "indicator_hazard", label: "Hazard lights", default: "X" },
    Shortcut { id: "indicator_right", label: "Right indicator", default: "C" },
    Shortcut { id: "saloon_lights", label: "All saloon lights", default: "I" },
    Shortcut { id: "view_driver", label: "Driver's view", default: "F1" },
    Shortcut { id: "view_passenger", label: "Passenger view", default: "F2" },
    Shortcut { id: "view_outside", label: "Outside view", default: "F3" },
    Shortcut { id: "view_free", label: "Free camera", default: "F4" },
    Shortcut { id: "view_cinematic", label: "Cinematic camera", default: "Ctrl+F3" },
    Shortcut { id: "service", label: "Put the bus into service", default: "Shift+U" },
    Shortcut { id: "pantograph", label: "Pantograph", default: "Shift+P" },
    Shortcut { id: "radio_next", label: "Next radio station", default: "Shift+R" },
    Shortcut { id: "map", label: "City map", default: "Shift+M" },
    Shortcut { id: "navigator_cycle", label: "Cycle the navigator", default: "Shift+N" },
    Shortcut { id: "where_am_i", label: "Where am I?", default: "Ctrl+F11" },
    Shortcut { id: "career_summary", label: "Save the personnel file", default: "F9" },
    Shortcut { id: "door_1", label: "Door 1", default: "Shift+1" },
    Shortcut { id: "door_2", label: "Door 2", default: "Shift+2" },
    Shortcut { id: "door_3", label: "Door 3", default: "Shift+3" },
    Shortcut { id: "door_4", label: "Door 4", default: "Shift+4" },
    Shortcut { id: "door_5", label: "Door 5", default: "Shift+5" },
    Shortcut { id: "door_6", label: "Door 6", default: "Shift+6" },
    Shortcut { id: "door_7", label: "Door 7", default: "Shift+7" },
    Shortcut { id: "door_8", label: "Door 8", default: "Shift+8" },
    Shortcut { id: "door_9", label: "Door 9", default: "Shift+9" },
    // (#3719: a coin or note of the map's money by its value, whatever the bus's cash desk
    // script hands out; unbound until the player gives them keys)
    Shortcut { id: "give_change_0001", label: "Give change: 0.01", default: "" },
    Shortcut { id: "give_change_0002", label: "Give change: 0.02", default: "" },
    Shortcut { id: "give_change_0005", label: "Give change: 0.05", default: "" },
    Shortcut { id: "give_change_0010", label: "Give change: 0.10", default: "" },
    Shortcut { id: "give_change_0020", label: "Give change: 0.20", default: "" },
    Shortcut { id: "give_change_0050", label: "Give change: 0.50", default: "" },
    Shortcut { id: "give_change_0100", label: "Give change: 1.00", default: "" },
    Shortcut { id: "give_change_0200", label: "Give change: 2.00", default: "" },
    Shortcut { id: "give_change_0500", label: "Give change: 5.00", default: "" },
    Shortcut { id: "give_change_1000", label: "Give change: 10.00", default: "" },
    Shortcut { id: "give_change_2000", label: "Give change: 20.00", default: "" },
    Shortcut { id: "give_change_5000", label: "Give change: 50.00", default: "" },
];

/// The value a `give_change_<cents>` shortcut hands out (`give_change_0050`: 0.50).
pub fn change_value(id: &str) -> Option<f32> {
    let cents = id.strip_prefix("give_change_")?;
    (cents.len() == 4).then_some(())?;
    Some(cents.parse::<u32>().ok()? as f32 / 100.0)
}

/// The value handed out by a `give_change_<cents>` the player wrote by name into the bus's
/// keys and gave this chord (#5092: the launcher adds such an entry for any name).
pub fn change_bound(keys: &[omsi_content::KeyBinding], scan: i32, chord: i32) -> Option<f32> {
    keys.iter()
        .filter(|b| b.scan_code == scan && b.chord() == chord)
        .find_map(|b| change_value(&b.action))
}

/// A key and its Shift / Ctrl / Alt bits, as the game's input layer knows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    /// DirectInput scan code of the key itself, never a modifier.
    pub scan: i32,
    /// Only [`KEY_SHIFT`], [`KEY_CTRL`] and [`KEY_ALT`] are kept.
    pub modifier: i32,
}

impl Chord {
    /// Drop a `KEY_HOLD` bit (the keyboard.cfg one) and anything else we do not compare.
    pub fn new(scan: i32, modifier: i32) -> Self {
        Self {
            scan,
            modifier: modifier & (KEY_SHIFT | KEY_CTRL | KEY_ALT),
        }
    }

    /// The chord as the Controls page shows it.
    pub fn display(self) -> String {
        keys::key_name(self.scan as i64, self.modifier as i64)
    }

    /// `Ctrl+Shift+P`, `Num0`, `Insert`; `off` is handled by [`Bindings::set`].
    pub fn parse(text: &str) -> Option<Self> {
        // `;` separates the settings entries, so no key name can contain it.
        if text.contains(';') {
            return None;
        }
        let mut modifier = 0;
        let mut scan = None;
        for part in text.split('+') {
            let part = part.trim();
            match part.to_ascii_lowercase().as_str() {
                "shift" => modifier |= KEY_SHIFT,
                "ctrl" | "control" => modifier |= KEY_CTRL,
                "alt" => modifier |= KEY_ALT,
                "" => return None,
                key => {
                    if scan.is_some() {
                        return None;
                    }
                    let s = keys::scan_code(key)?;
                    // A modifier is a chord's bit, not the key it is bound to.
                    if keys::is_modifier_scan(s) {
                        return None;
                    }
                    scan = Some(s);
                }
            }
        }
        scan.map(|s| Self::new(s, modifier))
    }
}

/// The effective chords after the overrides in `settings.cfg` and conflict handling.
#[derive(Clone, Debug, PartialEq)]
struct Resolved {
    /// `None` means the shortcut is unbound (explicitly, or after losing a conflict).
    values: Vec<Option<Chord>>,
}

/// The shortcuts as the settings file has them. Clone this into `Settings`, not the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Bindings {
    text: String,
    resolved: Resolved,
}

impl Default for Bindings {
    fn default() -> Self {
        Self::parse("")
    }
}

impl Bindings {
    /// The overrides in the settings file (`id=chord;id=off`), resolved for use.
    pub fn parse(text: &str) -> Self {
        let overrides = Self::entries(text);
        let mut values = vec![None; SHORTCUTS.len()];
        let mut used: Vec<Chord> = Vec::new();
        // A player's choice takes a chord before a built-in default does. Among choices the
        // order in the settings file decides, among defaults the order of SHORTCUTS; a
        // later loser is left unbound.
        for (index, chord) in &overrides {
            let Some(chord) = *chord else {
                continue;
            };
            if used.contains(&chord) {
                continue;
            }
            used.push(chord);
            values[*index] = Some(chord);
        }
        for (i, def) in SHORTCUTS.iter().enumerate() {
            if overrides.iter().any(|(index, _)| *index == i) {
                continue;
            }
            let Some(chord) = Chord::parse(def.default) else {
                continue;
            };
            if used.contains(&chord) {
                continue;
            }
            used.push(chord);
            values[i] = Some(chord);
        }
        Self {
            text: text.to_string(),
            resolved: Resolved { values },
        }
    }

    /// The line the settings file holds, empty when everything is as it was.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the player has set this shortcut themselves (even back to its default).
    pub fn changed(&self, id: &str) -> bool {
        let Some(i) = SHORTCUTS.iter().position(|s| s.id == id) else {
            return false;
        };
        Self::entries(&self.text)
            .iter()
            .any(|(index, _)| *index == i)
    }

    /// The chord this id answers to now, if any.
    pub fn chord(&self, id: &str) -> Option<Chord> {
        let i = SHORTCUTS.iter().position(|s| s.id == id)?;
        self.resolved.values[i]
    }

    /// Whether a key press is this shortcut.
    pub fn matches(&self, id: &str, scan: i32, modifier: i32) -> bool {
        self.chord(id) == Some(Chord::new(scan, modifier))
    }

    /// Bind a shortcut; `None` switches it off until it is reset.
    pub fn set(&mut self, id: &str, chord: Option<Chord>) {
        let Some(i) = SHORTCUTS.iter().position(|s| s.id == id) else {
            return;
        };
        let mut entries = Self::entries(&self.text);
        entries.retain(|(index, _)| *index != i);
        entries.push((i, chord));
        entries.sort_by_key(|(index, _)| *index);
        *self = Self::parse(&Self::render(&entries));
    }

    /// [`Self::set`], with the chord taken from any other shortcut the player had given it to.
    /// False, and nothing changed, when the settings file cannot hold the chord.
    pub fn take(&mut self, id: &str, chord: Option<Chord>) -> bool {
        if let Some(c) = chord {
            if Chord::parse(&c.display()) != Some(c) {
                return false;
            }
            for other in SHORTCUTS.iter().filter(|s| s.id != id) {
                if self.changed(other.id) && self.chord(other.id) == Some(c) {
                    self.set(other.id, None);
                }
            }
        }
        self.set(id, chord);
        true
    }

    /// One shortcut back to its old chord.
    pub fn clear(&mut self, id: &str) {
        let Some(i) = SHORTCUTS.iter().position(|s| s.id == id) else {
            return;
        };
        let mut entries = Self::entries(&self.text);
        entries.retain(|(index, _)| *index != i);
        entries.sort_by_key(|(index, _)| *index);
        *self = Self::parse(&Self::render(&entries));
    }

    /// Every shortcut back to its old chord.
    pub fn clear_all(&mut self) {
        *self = Self::default();
    }

    /// `(index, chord)` pairs in text order; `None` is an `off` entry. Unknown and broken
    /// ones are dropped, and a later line for the same shortcut replaces an earlier one.
    fn entries(text: &str) -> Vec<(usize, Option<Chord>)> {
        let mut out: Vec<(usize, Option<Chord>)> = Vec::new();
        for entry in text.split(';') {
            let Some((id, value)) = entry.trim().split_once('=') else {
                continue;
            };
            let Some(i) = SHORTCUTS
                .iter()
                .position(|s| s.id.eq_ignore_ascii_case(id.trim()))
            else {
                continue;
            };
            let chord = if value.trim().eq_ignore_ascii_case("off") {
                None
            } else {
                match Chord::parse(value) {
                    Some(chord) => Some(chord),
                    None => continue,
                }
            };
            out.retain(|(index, _)| *index != i);
            out.push((i, chord));
        }
        out
    }

    fn render(entries: &[(usize, Option<Chord>)]) -> String {
        entries
            .iter()
            .filter_map(|(i, chord)| {
                SHORTCUTS.get(*i).map(|def| {
                    format!(
                        "{}={}",
                        def.id,
                        chord.map_or_else(|| "off".into(), Chord::display)
                    )
                })
            })
            .collect::<Vec<_>>()
            .join(";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_content::input::chord;

    #[test]
    fn defaults_are_the_old_hardcoded_keys() {
        let b = Bindings::default();
        let scan = |name: &str| keys::scan_code(name).unwrap();
        assert!(b.matches("screenshot", scan("P"), chord(true, true, false)));
        assert!(b.matches("pause", scan("P"), 0));
        assert!(!b.matches("pause", scan("P"), chord(true, true, false)));
        assert!(b.matches("door_3", scan("3"), chord(true, false, false)));
        assert!(b.matches("where_am_i", scan("F11"), chord(false, true, false)));
        assert!(!b.matches("where_am_i", scan("F11"), 0));
        assert!(b.chord("mirror_aim").is_none());
        assert!(b.chord("get_up").is_none());
        assert!(b.chord("give_change_0050").is_none());
    }

    #[test]
    fn a_change_shortcut_names_its_value() {
        assert_eq!(change_value("give_change_0050"), Some(0.5));
        assert_eq!(change_value("give_change_2000"), Some(20.0));
        assert_eq!(change_value("give_change_50"), None);
        assert_eq!(change_value("change_switch"), None);
        let ids: Vec<_> = SHORTCUTS
            .iter()
            .filter_map(|s| change_value(s.id))
            .collect();
        assert_eq!(ids.len(), 12);
    }

    #[test]
    fn a_change_named_in_the_buss_keys_is_handed_out_too() {
        let key = |action: &str, scan_code, modifier| omsi_content::KeyBinding {
            action: action.into(),
            scan_code,
            modifier,
        };
        let keys = [key("horn", 35, 1), key("give_change_0050", 35, KEY_CTRL)];
        assert_eq!(change_bound(&keys, 35, KEY_CTRL), Some(0.5));
        assert_eq!(change_bound(&keys, 35, 0), None);
        assert_eq!(change_bound(&keys, 36, KEY_CTRL), None);
    }

    #[test]
    fn modifiers_and_the_separator_cannot_be_bound() {
        for name in ["ShiftLeft", "ControlRight", "Alt", "SuperLeft", ";"] {
            assert!(Chord::parse(name).is_none(), "{name} must not be bound");
        }
        let b = Bindings::parse("pause=;");
        assert!(b.matches("pause", keys::scan_code("P").unwrap(), 0));
    }

    #[test]
    fn bad_and_conflicting_overrides_fall_back_safely() {
        let scan = |name: &str| keys::scan_code(name).unwrap();
        // An unreadable chord keeps the default; `off` really switches the key off.
        let b = Bindings::parse("pause=nonsense;quicksave=off");
        assert!(b.matches("pause", scan("P"), 0));
        assert!(b.chord("quicksave").is_none());
        // A player's choice wins over a default; a second choice on it loses.
        let b = Bindings::parse("pause=Ctrl+Q;editor=Ctrl+Q");
        assert!(b.matches("pause", scan("Q"), chord(false, true, false)));
        assert!(b.chord("editor").is_none());
    }

    #[test]
    fn cinematic_camera_gives_way_to_a_players_ctrl_f3() {
        let scan = |name: &str| keys::scan_code(name).unwrap();
        let ctrl = chord(false, true, false);
        assert!(Bindings::parse("").matches("view_cinematic", scan("F3"), ctrl));
        let b = Bindings::parse("pause=Ctrl+F3");
        assert!(b.matches("pause", scan("F3"), ctrl));
        assert!(b.chord("view_cinematic").is_none());
        let b = Bindings::parse("view_cinematic=Ctrl+F7");
        assert!(b.matches("view_cinematic", scan("F7"), ctrl));
        assert!(!b.matches("view_cinematic", scan("F3"), ctrl));
    }

    #[test]
    fn a_taken_chord_leaves_the_shortcut_that_had_it() {
        let f10 = Chord::parse("F10");
        let mut b = Bindings::default();
        assert!(b.take("timetable", f10));
        assert!(b.take("give_change_0050", f10));
        assert_eq!(b.chord("give_change_0050"), f10);
        assert_eq!(b.chord("timetable"), None);
        let before = b.clone();
        assert!(!b.take("wave", Some(Chord::new(39, 0))), "';' separates");
        assert!(!b.take("wave", Some(Chord::new(42, 0))), "a lone Shift");
        assert_eq!(b, before);
    }

    #[test]
    fn set_clear_and_text_round_trip() {
        let mut b = Bindings::default();
        let q = Chord::new(keys::scan_code("Q").unwrap(), KEY_CTRL);
        b.set("screenshot", Some(q));
        assert_eq!(b.text(), "screenshot=Ctrl+Q");
        assert_eq!(Bindings::parse(b.text()), b);
        b.clear("screenshot");
        assert_eq!(b.text(), "");
        assert!(b.matches(
            "screenshot",
            keys::scan_code("P").unwrap(),
            chord(true, true, false)
        ));
    }
}
