//! Options > Controls: the ways to the keys and the controllers, and the controls profiles
//! of the launcher's Controls page, to change between them without leaving the game (#3449).

use super::{App, HEADING, opens, row};
use omsi_launcher_core::input_profiles;
use serde_json::Value;

const ABOUT: &str = "A profile keeps every key and every controller setting. Before each drive the launcher switches to the bus's own profile, or to the default one.";

pub(super) fn rows() -> Vec<(String, String)> {
    let mut out = vec![
        opens(
            "Keyboard",
            "Change driving, vehicle, game and camera key bindings",
            "keyboard",
        ),
        opens(
            "Game controllers",
            "Configure wheels, pedals, gamepads and force feedback",
            "controllers",
        ),
    ];
    out.extend(profile_rows(&input_profiles::list()));
    out
}

/// A switch for each profile, on for the one in use; nothing while there are none.
fn profile_rows(profiles: &Value) -> Vec<(String, String)> {
    let names: Vec<&str> = (profiles["profiles"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect();
    if names.is_empty() {
        return Vec::new();
    }
    let active = profiles["active"].as_str();
    std::iter::once(("Profile".to_string(), HEADING.to_string()))
        .chain(names.into_iter().map(|name| {
            let on = if active == Some(name) { "on" } else { "off" };
            (row(name, 's', on, ABOUT, None), format!("profile {name}"))
        }))
        .collect()
}

/// The profile `name` in use from now on: its files put in place as the launcher does, then
/// its keys and its controllers read by the game.
pub(super) fn use_profile(app: &mut App, name: &str) {
    if let Err(e) = input_profiles::switch_from_game(name) {
        app.service_msg = Some((format!("{e:#}"), 6.0));
        return;
    }
    app.cancel_key_capture();
    app.use_keyboard_cfg(super::keyboard_cfg(app));
    app.service_msg = Some(match crate::controllers::read_cfg_checked(&app.args.root) {
        Ok(devices) => {
            if let Some(c) = app.input.controllers.as_mut() {
                c.install_cfg(devices);
            }
            app.input.last_ctl_steer = None;
            let text = omsi_ui::i18n::tr("Profile {name} in use").replace("{name}", name);
            (text, 3.0)
        }
        Err(e) => (format!("Controller mappings were not reloaded ({e})"), 6.0),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_profile_in_use_is_the_one_switched_on() {
        let rows =
            profile_rows(&json!({ "active": "My wheel", "profiles": ["Default", "My wheel"] }));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].1, HEADING);
        assert!(rows[1].0.starts_with("Default\u{1f}s\u{1f}off\u{1f}"));
        assert!(rows[2].0.starts_with("My wheel\u{1f}s\u{1f}on\u{1f}"));
        assert_eq!(rows[2].1.split_once(' '), Some(("profile", "My wheel")));
    }

    #[test]
    fn without_profiles_there_is_nothing_to_choose() {
        assert!(profile_rows(&json!({ "active": null, "profiles": [] })).is_empty());
    }
}
