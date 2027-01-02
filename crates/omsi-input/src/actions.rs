//! The game's own actions a controller button or key can send, by name.

/// Global actions a controller button should send to the game instead of to the bus script.
pub fn is_game_action(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("view_")
        || name.starts_with("radio_")
        || is_vr_action(&name)
        || matches!(
            name.as_str(),
            "sim_pause"
                | "open_menu"
                | "open_menue"
                | "screenshot"
                | "photo_mode"
                | "flashlight"
                | "wave"
                | "timetable"
                | "timetable_camera"
                | "cabin_temperature"
                | "answer_1"
                | "answer_2"
                | "answer_3"
                | "speak"
                | "headlight_flash"
                | "cruise_control"
                | "autopilot"
                | "clean_screen"
                | "get_up"
                | "quicksave"
                | "toggel_mouse_ctrl"
                | "toggel_ctrler"
                | "voice_radio"
                | "voice_nearby"
                | "pax_door_request"
                | "head_tracking_recenter"
        )
}

/// The game's own door actions for a controller button (or a key of `keyboard.cfg`) that
/// work on every bus: `door_<n>` is the n-th door front to back, as Shift+n on the
/// keyboard, and `doors_all` every door at once (#916).
pub fn door_action(name: &str) -> Option<usize> {
    let n = name.to_ascii_lowercase();
    if n == "doors_all" {
        return Some(0);
    }
    n.strip_prefix("door_")
        .and_then(|d| d.parse::<usize>().ok())
        .filter(|d| (1..=9).contains(d))
}

/// The door release on any bus, `doors_release` (see `Player::door_release`).
pub fn is_door_release(name: &str) -> bool {
    name.eq_ignore_ascii_case("doors_release")
}

/// Whether a bus whose scripts are `program` does something with a vehicle key bound to
/// `name`, as `Player::action` handles it: the game's own indicator, door, ticket and change
/// keys, a gate of an H-pattern gearbox, a trigger of the scripts, one of the stock names an
/// action stands for (`aliases`, `ACTION_ALIASES`) or a toggle the scripts take as up and
/// down steps. (The engine's axes - throttle, brake, steering - are the caller's to add.)
/// keyboard.cfg keeps the keys of every bus ever installed: a key only another add-on uses
/// must not take a game shortcut such as Ctrl+Shift+M from this bus (#2577), while one this
/// bus answers - Ctrl+Left on `blinker_left_set` - must.
pub fn bus_uses_action(
    program: &omsi_script::Program,
    name: &str,
    aliases: &[(&str, &[&str])],
) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(
        n.as_str(),
        "blinker_left_toggle"
            | "blinker_right_toggle"
            | "clear_window_snow"
            | "ticket_give"
            | "change_give"
            | "change_take"
    ) || door_action(&n).is_some()
        || is_door_release(&n)
        || crate::shortcuts::change_value(&n).is_some()
        || crate::hpattern::resolve(program, name).is_some()
        || program.trigger(name).is_some()
        || aliases
            .iter()
            .find(|(a, _)| a.eq_ignore_ascii_case(name))
            .is_some_and(|(_, al)| al.iter().any(|a| program.trigger(a).is_some()))
        || n.strip_suffix("_toggle").is_some_and(|b| {
            program.trigger(&format!("{b}_up")).is_some()
                && program.trigger(&format!("{b}_down")).is_some()
        })
}

/// A `keyboard.cfg` action of the VR headset (`vr_recenter`, `vr_position_navigator`, ...).
pub fn is_vr_action(action: &str) -> bool {
    action
        .get(..3)
        .is_some_and(|p| p.eq_ignore_ascii_case("vr_"))
}

/// Whether a [game] key of `keys` takes the chord (`scan` with the modifier bits `chord`): the
/// headset's keys only while a headset runs (`vr`), as their actions do nothing without one.
/// Everybody's list has `vr_position_navigator` on Ctrl+Shift+M (`with_vr_defaults`), and
/// outside VR it held the mirror editor's shortcut dead since 0.2.46 (#2577).
pub fn game_chord_bound(
    keys: &[omsi_content::KeyBinding],
    scan: i32,
    chord: i32,
    vr: bool,
) -> bool {
    keys.iter()
        .any(|b| b.scan_code == scan && b.matches(chord) && (vr || !is_vr_action(&b.action)))
}

/// The actions of the [game] entries `on_key` (the entries that take one key), each once and
/// in the file's order. A key given several of them does all of them, as a key of the bus
/// and a controller's button do: only the first one used to fire (#1686).
pub fn key_actions<'a>(
    on_key: impl IntoIterator<Item = &'a omsi_content::KeyBinding>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in on_key {
        if !b.action.is_empty() && !out.iter().any(|a| a.eq_ignore_ascii_case(&b.action)) {
            out.push(b.action.clone());
        }
    }
    out
}

/// True when `code` + modifiers triggers pause (configured `sim_pause`, or plain `P` if unconfigured and free).
pub fn is_pause_key(
    game_keys: &[omsi_content::KeyBinding],
    code: winit::keyboard::KeyCode,
    shift: bool,
    ctrl: bool,
    alt: bool,
    own_keys: &std::collections::HashSet<i32>,
) -> bool {
    let Some(scan) = crate::keys::dik_code(code) else {
        return false;
    };
    let own_mod = crate::keys::own_modifier_bit(code);
    let chord = omsi_content::input::chord(shift, ctrl, alt) & !own_mod;
    if game_keys
        .iter()
        .any(|b| b.action.eq_ignore_ascii_case("sim_pause"))
    {
        return game_keys.iter().any(|b| {
            b.action.eq_ignore_ascii_case("sim_pause")
                && b.scan_code != 0
                && (b.scan_code == scan || crate::keys::both_code(code) == Some(b.scan_code))
                && (b.matches(chord) || (own_mod != 0 && b.matches(chord | own_mod)))
        });
    }
    chord == 0 && is_pause_fallback(game_keys, code, own_keys)
}

/// True when `code` can fall back to built-in Num0 cruise control. The launcher adds an
/// unbound `cruise_control` entry for the player to edit; only one with a key of its own wins
/// over the fallback (#4344).
pub fn is_cruise_fallback(
    game_keys: &[omsi_content::KeyBinding],
    code: winit::keyboard::KeyCode,
) -> bool {
    code == winit::keyboard::KeyCode::Numpad0
        && !game_keys
            .iter()
            .any(|b| b.action.eq_ignore_ascii_case("cruise_control") && b.scan_code != 0)
}

/// True when `code` can fall back to built-in `P` pause (no `sim_pause` entry in `game_keys`).
pub fn is_pause_fallback(
    game_keys: &[omsi_content::KeyBinding],
    code: winit::keyboard::KeyCode,
    own_keys: &std::collections::HashSet<i32>,
) -> bool {
    code == winit::keyboard::KeyCode::KeyP
        && !game_keys
            .iter()
            .any(|b| b.action.eq_ignore_ascii_case("sim_pause"))
        && crate::keys::dik_code(code).is_some_and(|scan| !own_keys.contains(&scan))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the default lists, the only [game] key on Ctrl+Shift+M is the headset's: outside
    /// VR the mirror editor has the chord, in VR the key (#2577).
    #[test]
    fn the_mirror_editor_chord_is_only_a_vr_key() {
        let keys = omsi_content::KeyboardCfg::default()
            .with_game_defaults()
            .with_vr_defaults()
            .game;
        let scan = crate::keys::dik_code(winit::keyboard::KeyCode::KeyM).unwrap();
        let chord = omsi_content::input::chord(true, true, false);
        assert!(!game_chord_bound(&keys, scan, chord, false));
        assert!(game_chord_bound(&keys, scan, chord, true));
    }

    /// A controller button on head tracking's recentre goes to the game, not to the bus.
    #[test]
    fn the_head_tracking_recentre_is_a_game_action() {
        assert!(is_game_action("head_tracking_recenter"));
        assert!(is_game_action("Head_Tracking_Recenter"));
    }

    #[test]
    fn a_wheel_button_works_the_headset() {
        for a in [
            "vr_recenter",
            "VR_Toggle_Navigator",
            "vr_position_navigator",
        ] {
            assert!(is_game_action(a), "{a}");
        }
    }

    #[test]
    fn shortcuts_without_a_key_of_omsi_are_actions_for_a_button() {
        for a in [
            "wave",
            "timetable",
            "timetable_camera",
            "cabin_temperature",
            "answer_1",
            "answer_3",
            "speak",
        ] {
            assert!(is_game_action(a), "{a}");
        }
        assert!(
            !is_game_action("give_change_0050"),
            "the bus's: Player::action"
        );
    }

    /// The momentary full-beam flash is a game action, not a bus key (#2184).
    #[test]
    fn the_headlight_flash_is_a_game_action() {
        assert!(is_game_action("headlight_flash"));
        assert!(is_game_action("Headlight_Flash"));
    }

    /// The game's own vehicle keys count for any bus; a script's trigger, an alias and a
    /// toggle by steps only where the scripts have them (#2577).
    #[test]
    fn a_key_counts_where_the_bus_uses_it() {
        let src = "{trigger:kw_m_enginestart}\n{end}\n{trigger:lights_up}\n{end}\n{trigger:lights_down}\n{end}\n{trigger:bremse_halte_on}\n{end}\n";
        let file =
            std::env::temp_dir().join(format!("omsi-input-actions-{}.osc", std::process::id()));
        std::fs::write(&file, src).unwrap();
        let program = omsi_script::compile(&omsi_script::CompileInput {
            scripts: vec![file.clone()],
            ..Default::default()
        });
        std::fs::remove_file(&file).ok();
        let aliases: &[(&str, &[&str])] = &[
            ("haltestellenbremse", &["bremse_halte_on"]),
            ("unused_alias", &["no_such_trigger"]),
        ];
        for used in [
            "blinker_left_toggle",
            "door_2",
            "doors_all",
            "ticket_give",
            "kw_m_enginestart",
            "haltestellenbremse",
            "lights_toggle",
        ] {
            assert!(bus_uses_action(&program, used, aliases), "{used}");
        }
        for unused in [
            "mirror_editor_of_another_bus",
            "unused_alias",
            "wipers_toggle",
        ] {
            assert!(!bus_uses_action(&program, unused, aliases), "{unused}");
        }
    }

    /// The door actions that work on every bus (#916).
    #[test]
    fn door_actions_name_a_door_or_all_of_them() {
        assert_eq!(door_action("door_1"), Some(1));
        assert_eq!(door_action("Door_3"), Some(3));
        assert_eq!(door_action("doors_all"), Some(0));
        assert_eq!(door_action("door_0"), None);
        assert_eq!(door_action("bus_doorfront0"), None);
        assert_eq!(door_action("door_x"), None);
    }

    #[test]
    fn pause_key_respects_rebound_cleared_and_vehicle_keys() {
        use winit::keyboard::KeyCode;
        let kb = |c, m| omsi_content::KeyBinding {
            action: "sim_pause".into(),
            scan_code: crate::keys::dik_code(c).unwrap(),
            modifier: m,
        };
        let none = std::collections::HashSet::new();
        assert!(is_pause_key(&[], KeyCode::KeyP, false, false, false, &none));
        assert!(!is_pause_key(&[], KeyCode::KeyP, true, false, false, &none));
        let rebound = vec![kb(KeyCode::F6, 0)];
        assert!(!is_pause_key(
            &rebound,
            KeyCode::KeyP,
            false,
            false,
            false,
            &none
        ));
        assert!(is_pause_key(
            &rebound,
            KeyCode::F6,
            false,
            false,
            false,
            &none
        ));
        let unbound = vec![omsi_content::KeyBinding {
            action: "sim_pause".into(),
            scan_code: 0,
            modifier: 0,
        }];
        assert!(!is_pause_key(
            &unbound,
            KeyCode::KeyP,
            false,
            false,
            false,
            &none
        ));
        let p_scan = crate::keys::dik_code(KeyCode::KeyP).unwrap();
        let own = [p_scan].into_iter().collect();
        assert!(!is_pause_key(&[], KeyCode::KeyP, false, false, false, &own));
        assert!(is_pause_fallback(&[], KeyCode::KeyP, &none));
        assert!(!is_pause_fallback(
            &[kb(KeyCode::KeyP, 0)],
            KeyCode::KeyP,
            &none
        ));
        assert!(!is_pause_fallback(&rebound, KeyCode::KeyP, &none));
        assert!(!is_pause_fallback(&unbound, KeyCode::KeyP, &none));
        assert!(!is_pause_fallback(&[], KeyCode::KeyP, &own));
    }

    /// Num0 works until the player gives cruise control a key of its own; then only that key
    /// toggles it (#4344). The unbound entry the launcher adds for editing is not such a key.
    #[test]
    fn the_cruise_control_fallback_yields_to_a_players_key() {
        let unbound = vec![omsi_content::KeyBinding {
            action: "cruise_control".into(),
            scan_code: 0,
            modifier: 0,
        }];
        assert!(is_cruise_fallback(&[], winit::keyboard::KeyCode::Numpad0));
        assert!(is_cruise_fallback(
            &unbound,
            winit::keyboard::KeyCode::Numpad0
        ));
        assert!(!is_cruise_fallback(&[], winit::keyboard::KeyCode::KeyC));
        let bound = vec![omsi_content::KeyBinding {
            action: "CRUISE_CONTROL".into(),
            scan_code: 44,
            modifier: 0,
        }];
        assert!(!is_cruise_fallback(
            &bound,
            winit::keyboard::KeyCode::Numpad0
        ));
        assert!(!is_cruise_fallback(&bound, winit::keyboard::KeyCode::KeyC));
    }

    /// Two [game] actions on one key both fire, in the file's order; one entered twice (or
    /// in another case), and an entry with no action, count once and not at all (#1686).
    #[test]
    fn a_key_with_several_game_actions_does_them_all() {
        let entry = |action: &str| omsi_content::KeyBinding {
            action: action.into(),
            scan_code: 30,
            modifier: 0,
        };
        let on_key = [
            entry("view_reset_all_directions"),
            entry(""),
            entry("radio_power"),
            entry("View_Reset_All_Directions"),
        ];
        assert_eq!(
            key_actions(&on_key),
            ["view_reset_all_directions", "radio_power"]
        );
        assert!(key_actions(&[]).is_empty());
    }
}
