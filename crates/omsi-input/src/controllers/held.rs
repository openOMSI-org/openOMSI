use super::{DeviceCfg, find_device_cfg_for, latch_release, names_match};
use crate::actions::is_game_action;

struct Held {
    device: String,
    guid: Option<String>,
    button: usize,
    actions: Vec<String>,
    latching: bool,
    continuous: bool,
    fresh: bool,
    out: bool,
    /// A latching switch put in while the menu was open: its press is still to come, when
    /// the menu closes (`resume`).
    pending: bool,
    /// A latching switch in since before the game started, let go of while the menu was
    /// open: its press never reached the bus, only its way back is to come (`resume`).
    initial: bool,
}

/// Button-down actions remember their original mapping until release. Editing a binding
/// must release that action, rather than sending an unrelated new action's key-up.
#[derive(Default)]
pub(super) struct HeldButtons {
    held: Vec<Held>,
    /// The buttons seen moving in this game, worked or not: (device, its GUID, button).
    moved: Vec<(String, Option<String>, usize)>,
}

/// The same device instance: by GUID where both have one, else by name.
fn same_device(a_guid: Option<&str>, a_name: &str, guid: Option<&str>, name: &str) -> bool {
    match (a_guid, guid) {
        (Some(ag), Some(g)) => ag.eq_ignore_ascii_case(g),
        (None, None) => names_match(a_name, name),
        _ => false,
    }
}

fn same_held_device(h: &Held, guid: Option<&str>, name: &str) -> bool {
    same_device(h.guid.as_deref(), &h.device, guid, name)
}

impl HeldButtons {
    /// `button` moved where it works nothing (a device or the controllers off, a menu
    /// open): its next move is no first one.
    pub(super) fn saw(&mut self, guid: Option<&str>, name: &str, button: usize) {
        if !self.seen(guid, name, button) {
            self.moved
                .push((name.to_string(), guid.map(str::to_string), button));
        }
    }

    fn seen(&self, guid: Option<&str>, name: &str, button: usize) -> bool {
        self.moved
            .iter()
            .any(|(n, g, b)| *b == button && same_device(g.as_deref(), n, guid, name))
    }

    /// A latching switch let go of without a press before: it was in before the game
    /// started (no device tells a button already down then, or the game takes no press
    /// from it: `dinput::state_change_events`), with the bus it works as it was left -
    /// a situation saved with the battery on and its switch in. Its way back works as
    /// when it went in during the game. Doing nothing, the bus stayed on with the switch
    /// out and from then on the switch worked the wrong way round (#3861).
    fn first_out(
        &self,
        cfg: &[DeviceCfg],
        guid: Option<&str>,
        name: &str,
        button: usize,
    ) -> Option<Vec<String>> {
        if self.seen(guid, name, button) {
            return None;
        }
        let d = find_device_cfg_for(cfg, guid, name)?;
        let bound = d.actions_of(button);
        (!bound.is_empty() && d.latching.contains(&button)).then_some(bound)
    }

    pub(super) fn event(
        &mut self,
        cfg: &[DeviceCfg],
        guid: Option<&str>,
        name: &str,
        button: usize,
        down: bool,
        actions: &mut Vec<(String, bool)>,
    ) {
        if !down
            && !self
                .held
                .iter()
                .any(|h| same_held_device(h, guid, name) && h.button == button)
        {
            if let Some(bound) = self.first_out(cfg, guid, name, button) {
                for a in &bound {
                    let back = latch_release(a);
                    actions.push((back.clone(), true));
                    actions.push((back, false));
                }
            }
        }
        self.saw(guid, name, button);
        if down {
            if self
                .held
                .iter()
                .any(|h| same_held_device(h, guid, name) && h.button == button)
            {
                return;
            }
            let Some(d) = find_device_cfg_for(cfg, guid, name) else {
                return;
            };
            let bound = d.actions_of(button);
            if bound.is_empty() {
                return;
            }
            actions.extend(bound.iter().map(|a| (a.clone(), true)));
            self.held.push(Held {
                device: name.to_string(),
                guid: guid.map(str::to_string),
                button,
                actions: bound,
                latching: d.latching.contains(&button),
                continuous: d.continuous(button),
                fresh: true,
                out: false,
                pending: false,
                initial: false,
            });
        } else if let Some(i) = self
            .held
            .iter()
            .position(|h| same_held_device(h, guid, name) && h.button == button)
        {
            let h = self.held.remove(i);
            if !h.initial {
                actions.extend(h.actions.iter().map(|a| (a.clone(), false)));
            }
            if h.latching {
                for a in &h.actions {
                    let back = latch_release(a);
                    actions.push((back.clone(), true));
                    actions.push((back, false));
                }
            }
        }
    }

    pub(super) fn release(&mut self, actions: &mut Vec<(String, bool)>) {
        for h in self.held.drain(..) {
            // Do not toggle a latching switch just because its configuration changed.
            // (a pending one never sent its press: there is nothing to let go of)
            if !h.pending && !h.initial {
                actions.extend(h.actions.into_iter().map(|a| (a, false)));
            }
        }
    }

    /// Let go of the buttons held down, but not of the latching switches: a switch stays
    /// where it is while the pause menu is open or the window is in the background, and
    /// when it comes out later its release still reaches the bus. Let go of with the rest,
    /// the switch went out in the game at ESC or alt-tab and only came back once it was
    /// switched off and on again by hand (#1876).
    pub(super) fn release_momentary(&mut self, actions: &mut Vec<(String, bool)>) {
        self.held.retain(|h| {
            if !h.latching {
                actions.extend(h.actions.iter().map(|a| (a.clone(), false)));
            }
            h.latching
        });
    }

    /// A button moved while the menu is open. A latching switch keeps the bus's state
    /// with its own, so either way it moves counts once the menu closes: one switched out
    /// goes out then, and one switched in goes in then. Only the first was kept: a switch
    /// put in during the pause was forgotten, stood in while what it works stayed off,
    /// and from then on worked the wrong way round (#3861).
    pub(super) fn while_editing(
        &mut self,
        cfg: &[DeviceCfg],
        guid: Option<&str>,
        name: &str,
        button: usize,
        down: bool,
        live: bool,
    ) {
        if let Some(i) = self
            .held
            .iter()
            .position(|h| same_held_device(h, guid, name) && h.button == button)
        {
            if self.held[i].pending && !down {
                // in and out again within the pause: nothing happened
                self.held.remove(i);
            } else {
                self.held[i].out = !down;
            }
            return;
        }
        if !down && live {
            // (in since before the game started, out during the pause: its way back
            // comes when the menu closes)
            if let Some(bound) = self.first_out(cfg, guid, name, button) {
                self.held.push(Held {
                    device: name.to_string(),
                    guid: guid.map(str::to_string),
                    button,
                    actions: bound,
                    latching: true,
                    continuous: false,
                    fresh: true,
                    out: true,
                    pending: false,
                    initial: true,
                });
            }
        }
        if !down || !live {
            return;
        }
        let Some(d) = find_device_cfg_for(cfg, guid, name) else {
            return;
        };
        let bound = d.actions_of(button);
        if bound.is_empty() || !d.latching.contains(&button) {
            return;
        }
        self.held.push(Held {
            device: name.to_string(),
            guid: guid.map(str::to_string),
            button,
            actions: bound,
            latching: true,
            continuous: d.continuous(button),
            fresh: true,
            out: false,
            pending: true,
            initial: false,
        });
    }

    pub(super) fn resume(&mut self, cfg: &[DeviceCfg], actions: &mut Vec<(String, bool)>) {
        for h in self.held.iter_mut().filter(|h| h.pending) {
            h.pending = false;
            h.fresh = true;
            actions.extend(h.actions.iter().map(|a| (a.clone(), true)));
        }
        let out: Vec<(String, Option<String>, usize)> = self
            .held
            .iter()
            .filter(|h| h.out)
            .map(|h| (h.device.clone(), h.guid.clone(), h.button))
            .collect();
        for (name, guid, button) in out {
            self.event(cfg, guid.as_deref(), &name, button, false, actions);
        }
    }

    pub(super) fn repeating(&mut self) -> Vec<String> {
        let mut due = Vec::new();
        for h in self
            .held
            .iter_mut()
            .filter(|h| h.continuous && !h.out && !h.pending)
        {
            if !std::mem::take(&mut h.fresh) {
                due.extend(h.actions.iter().filter(|a| !is_game_action(a)).cloned());
            }
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wheel() -> Vec<DeviceCfg> {
        let mut d = DeviceCfg {
            name: "Wheel".into(),
            ..Default::default()
        };
        d.buttons = vec![
            ("bus_doorfront0".into(), "0".into()),
            ("retarder_up".into(), "1".into()),
            ("gear_up".into(), "1".into()),
        ];
        d.more = vec![
            (0, "bus_doorfront1".into()),
            (0, "bus_doorrear0".into()),
            (2, "sim_pause".into()),
        ];
        vec![d]
    }

    #[test]
    fn one_button_works_every_action_it_is_given() {
        let (cfg, mut held, mut actions) = (wheel(), HeldButtons::default(), Vec::new());
        held.event(&cfg, None, "Wheel", 0, true, &mut actions);
        held.event(&cfg, None, "Wheel", 0, false, &mut actions);
        let names: Vec<(&str, bool)> = actions.iter().map(|(a, d)| (a.as_str(), *d)).collect();
        assert_eq!(
            names,
            [
                ("bus_doorfront0", true),
                ("bus_doorfront1", true),
                ("bus_doorrear0", true),
                ("bus_doorfront0", false),
                ("bus_doorfront1", false),
                ("bus_doorrear0", false)
            ]
        );
    }

    #[test]
    fn a_continuous_button_fires_again_every_frame_it_is_held() {
        let (cfg, mut held, mut actions) = (wheel(), HeldButtons::default(), Vec::new());
        held.event(&cfg, None, "Wheel", 1, true, &mut actions);
        held.event(&cfg, None, "Wheel", 0, true, &mut actions);
        assert!(held.repeating().is_empty());
        assert_eq!(held.repeating(), ["retarder_up"]);
        assert_eq!(held.repeating(), ["retarder_up"]);
        held.event(&cfg, None, "Wheel", 1, false, &mut actions);
        assert!(held.repeating().is_empty());
    }

    #[test]
    fn the_gears_repeat_but_the_game_switches_do_not() {
        let (cfg, mut held, mut actions) = (wheel(), HeldButtons::default(), Vec::new());
        held.event(&cfg, None, "Wheel", 2, true, &mut actions);
        assert_eq!(
            actions,
            [
                ("gear_up".to_string(), true),
                ("sim_pause".to_string(), true)
            ]
        );
        assert!(held.repeating().is_empty());
        assert_eq!(held.repeating(), ["gear_up"]);
    }

    #[test]
    fn a_latching_switch_switched_off_in_the_menu_goes_out_when_it_closes() {
        let mut cfg = wheel();
        cfg[0].latching = vec![1];
        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        held.event(&cfg, None, "Wheel", 1, true, &mut actions);
        held.repeating();
        held.release_momentary(&mut actions);
        held.while_editing(&cfg, None, "Wheel", 1, false, true);
        assert!(held.repeating().is_empty());
        actions.clear();
        held.resume(&cfg, &mut actions);
        assert_eq!(actions.first(), Some(&("retarder_up".to_string(), false)));
        assert!(held.repeating().is_empty());
        held.event(&cfg, None, "Wheel", 1, true, &mut actions);
        held.repeating();
        assert_eq!(held.repeating(), ["retarder_up"]);
    }

    /// #3861: a latching switch put in while the menu is open goes in when it closes, so
    /// the bus follows it and its next way out switches back.
    #[test]
    fn a_latching_switch_switched_on_in_the_menu_goes_in_when_it_closes() {
        let mut cfg = wheel();
        cfg[0].latching = vec![0];
        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        held.while_editing(&cfg, None, "Wheel", 0, true, true);
        assert!(actions.is_empty());
        assert!(held.repeating().is_empty());
        held.resume(&cfg, &mut actions);
        let names: Vec<(&str, bool)> = actions.iter().map(|(a, d)| (a.as_str(), *d)).collect();
        assert_eq!(
            names,
            [
                ("bus_doorfront0", true),
                ("bus_doorfront1", true),
                ("bus_doorrear0", true)
            ]
        );
        actions.clear();
        held.event(&cfg, None, "Wheel", 0, false, &mut actions);
        // let go, then the latch's way back: each action once more
        assert_eq!(actions.len(), 3 + 3 * 2);
        assert_eq!(actions[0], ("bus_doorfront0".to_string(), false));
        assert_eq!(actions[3], ("bus_doorfront0".to_string(), true));
        assert_eq!(actions[4], ("bus_doorfront0".to_string(), false));
    }

    /// In and out again during the pause, or a button that is no latch: nothing at all.
    #[test]
    fn a_switch_moved_and_back_in_the_menu_or_a_plain_button_does_nothing() {
        let mut cfg = wheel();
        cfg[0].latching = vec![0];
        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        held.while_editing(&cfg, None, "Wheel", 0, true, true);
        held.while_editing(&cfg, None, "Wheel", 0, false, true);
        held.while_editing(&cfg, None, "Wheel", 2, true, true);
        held.resume(&cfg, &mut actions);
        held.release(&mut actions);
        assert!(actions.is_empty());
    }

    /// A latch put in during the menu on a device that is switched off (or with the
    /// controllers off) works nothing when the menu closes.
    #[test]
    fn a_latch_put_in_on_a_device_that_is_off_does_nothing() {
        let mut cfg = wheel();
        cfg[0].latching = vec![0];
        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        held.while_editing(&cfg, None, "Wheel", 0, true, false);
        held.resume(&cfg, &mut actions);
        assert!(actions.is_empty());
    }

    #[test]
    fn identical_button_boxes_track_held_state_independently_by_guid() {
        let mut a = DeviceCfg {
            name: "Side Panel".into(),
            guid: Some("aaaaaaaa-0000-0000-0000-000000000001".into()),
            ..Default::default()
        };
        a.buttons.push(("horn".into(), "0".into()));
        let mut b = DeviceCfg {
            name: "Side Panel".into(),
            guid: Some("bbbbbbbb-0000-0000-0000-000000000002".into()),
            ..Default::default()
        };
        b.buttons.push(("door_1".into(), "0".into()));
        let cfg = [a, b];

        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        held.event(
            &cfg,
            Some("aaaaaaaa-0000-0000-0000-000000000001"),
            "Side Panel",
            0,
            true,
            &mut actions,
        );
        held.event(
            &cfg,
            Some("bbbbbbbb-0000-0000-0000-000000000002"),
            "Side Panel",
            0,
            true,
            &mut actions,
        );
        held.event(
            &cfg,
            Some("aaaaaaaa-0000-0000-0000-000000000001"),
            "Side Panel",
            0,
            false,
            &mut actions,
        );
        assert_eq!(
            actions,
            [
                ("horn".to_string(), true),
                ("door_1".to_string(), true),
                ("horn".to_string(), false),
            ]
        );
    }

    #[test]
    fn held_buttons_keep_each_same_named_devices_repeat_and_release_by_guid() {
        let mut a = DeviceCfg {
            name: "Side Panel".into(),
            guid: Some("aaaaaaaa-0000-0000-0000-000000000001".into()),
            ..Default::default()
        };
        a.buttons.push(("retarder_up".into(), "1".into()));
        let mut b = DeviceCfg {
            name: "Side Panel".into(),
            guid: Some("bbbbbbbb-0000-0000-0000-000000000002".into()),
            ..Default::default()
        };
        b.buttons.push(("gear_up".into(), "1".into()));
        let cfg = [a, b];

        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        let (ga, gb) = (
            Some("aaaaaaaa-0000-0000-0000-000000000001"),
            Some("bbbbbbbb-0000-0000-0000-000000000002"),
        );
        held.event(&cfg, ga, "Side Panel", 0, true, &mut actions);
        held.event(&cfg, gb, "Side Panel", 0, true, &mut actions);
        assert_eq!(
            actions,
            [
                ("retarder_up".to_string(), true),
                ("gear_up".to_string(), true)
            ]
        );
        assert!(held.repeating().is_empty());
        assert_eq!(held.repeating(), ["retarder_up", "gear_up"]);

        held.event(&cfg, ga, "Side Panel", 0, false, &mut actions);
        assert_eq!(actions.last(), Some(&("retarder_up".to_string(), false)));
        assert_eq!(held.repeating(), ["gear_up"]);
        held.event(&cfg, gb, "Side Panel", 0, false, &mut actions);
        assert_eq!(actions.last(), Some(&("gear_up".to_string(), false)));
        assert!(held.repeating().is_empty());
    }

    fn pairs(actions: &[(String, bool)]) -> Vec<(&str, bool)> {
        actions.iter().map(|(a, d)| (a.as_str(), *d)).collect()
    }

    /// #3861: a latch in since before the game started (a situation saved with the bus on
    /// and its switch in) switches back when it is let go, and goes in as usual after.
    #[test]
    fn a_latch_in_since_the_start_switches_back_when_let_go() {
        let mut cfg = wheel();
        cfg[0].latching = vec![0];
        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        held.event(&cfg, None, "Wheel", 0, false, &mut actions);
        // its way back only: no key-up of a press the bus never had
        assert_eq!(
            pairs(&actions),
            [
                ("bus_doorfront0", true),
                ("bus_doorfront0", false),
                ("bus_doorfront1", true),
                ("bus_doorfront1", false),
                ("bus_doorrear0", true),
                ("bus_doorrear0", false)
            ]
        );
        actions.clear();
        held.event(&cfg, None, "Wheel", 0, true, &mut actions);
        assert_eq!(actions.len(), 3);
        assert!(actions.iter().all(|(_, down)| *down));
    }

    /// The same latch let go of while the menu is open switches back when it closes.
    #[test]
    fn a_latch_in_since_the_start_let_go_in_the_menu_switches_back_when_it_closes() {
        let mut cfg = wheel();
        cfg[0].latching = vec![0];
        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        held.while_editing(&cfg, None, "Wheel", 0, false, true);
        held.saw(None, "Wheel", 0);
        assert!(actions.is_empty());
        held.resume(&cfg, &mut actions);
        assert_eq!(actions.len(), 6);
        assert_eq!(actions[0], ("bus_doorfront0".to_string(), true));
        assert_eq!(actions[1], ("bus_doorfront0".to_string(), false));
        actions.clear();
        // (and nothing more of it once it is through)
        held.resume(&cfg, &mut actions);
        held.release(&mut actions);
        assert!(actions.is_empty());
    }

    /// A release with no press before is no first one when the press came where it worked
    /// nothing (a device switched off): that latch stays out of the bus as before. Nor does
    /// a plain button do anything.
    #[test]
    fn a_release_after_a_press_seen_elsewhere_or_of_a_plain_button_does_nothing() {
        let mut cfg = wheel();
        cfg[0].latching = vec![0];
        let (mut held, mut actions) = (HeldButtons::default(), Vec::new());
        held.saw(None, "Wheel", 0);
        held.event(&cfg, None, "Wheel", 0, false, &mut actions);
        held.event(&cfg, None, "Wheel", 1, false, &mut actions);
        assert!(actions.is_empty());
    }
}
