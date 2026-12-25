//! What a gamepad's buttons do before anybody set them up.

use super::*;

impl Analog {
    /// A gamepad's triggers: of several pads the one pressed further counts, as with the sticks,
    /// unless a device that was `set_up` has the pedal.
    pub(super) fn press_pedals(&mut self, set_up: [bool; 2], throttle: f32, brake: f32) {
        let pedals = [(&mut self.throttle, throttle), (&mut self.brake, brake)];
        for ((pedal, pressed), set_up) in pedals.into_iter().zip(set_up) {
            if !set_up {
                *pedal = Some(pedal.unwrap_or(0.0).max(pressed));
            }
        }
    }
}

#[test]
fn a_pad_lying_idle_does_not_take_the_other_ones_triggers() {
    let mut out = Analog::default();
    for (throttle, brake) in [(0.0, 0.0), (0.7, 0.2), (0.0, 0.0)] {
        out.press_pedals([false, false], throttle, brake);
    }
    assert_eq!((out.throttle, out.brake), (Some(0.7), Some(0.2)));
    out.press_pedals([true, false], 1.0, 0.5);
    assert_eq!((out.throttle, out.brake), (Some(0.7), Some(0.5)));
}

/// The button of a pad only DirectInput sees.
#[cfg(windows)]
fn direct_input_button(
    connected: &[Connected],
    name: &str,
    guid: Option<&str>,
    n: usize,
) -> Option<gilrs::Button> {
    let c = find_connected_for(connected, guid, name).filter(|c| c.gamepad)?;
    if direct_input_sony(c) {
        gamepad_profile::sony_direct_input_button(n, HAT_BUTTONS)
    } else if direct_input_xbox(c) {
        gamepad_profile::xbox_direct_input_button(n, HAT_BUTTONS)
    } else {
        None
    }
}

impl Controllers {
    /// Whether button `n` of the file, just pressed, is one of a pad's that a menu has now.
    pub(super) fn taken(&self, name: &str, guid: Option<&str>, n: usize) -> bool {
        if self.pad_taken.is_empty() {
            return false;
        }
        let known = |(at, _, _, number, down): &&(String, _, _, Option<usize>, bool)| {
            *down && *number == Some(n) && at == name
        };
        let button = self.devices.pad_buttons.iter().find(known).map(|b| b.2);
        #[cfg(windows)]
        let button =
            button.or_else(|| direct_input_button(&self.devices.connected(), name, guid, n));
        #[cfg(not(windows))]
        let _ = guid;
        button.is_some_and(|b| self.pad_taken.contains(&b))
    }

    /// The default buttons of a gamepad nobody set up buttons for (`gamepad_profile`): the
    /// buttons of the pads gilrs knows a layout of, and on Windows those of a DualShock or a
    /// DualSense, which DirectInput numbers.
    pub(super) fn preset_buttons(&mut self) {
        #[allow(unused_mut)]
        let mut events = std::mem::take(&mut self.devices.pad_buttons);
        if !self.enabled || !self.pad_presets || self.editing || !self.pad.there {
            self.pad_held.forget();
            if std::mem::take(&mut self.pad_horn) {
                self.actions.push(("horn".to_string(), false));
            }
        }
        if let Some(action) = self.pad_held.due(Instant::now()) {
            let toggle = [(action.to_string(), true), (action.to_string(), false)];
            self.actions.extend(toggle);
        }
        if !self.enabled {
            return;
        }
        // (the devices are listed only when a button moved: not every frame)
        #[cfg(windows)]
        let pressed = !events.is_empty() || !self.raw_buttons.is_empty();
        #[cfg(not(windows))]
        let pressed = !events.is_empty();
        if !pressed {
            return;
        }
        let connected = self.devices.connected();
        #[cfg(windows)]
        for ((name, n, down), guid) in self.raw_buttons.iter().zip(&self.raw_button_guids) {
            if let Some(b) = direct_input_button(&connected, name, guid.as_deref(), *n) {
                events.push((name.clone(), guid.clone(), b, Some(*n), *down));
            }
        }
        for (name, guid, button, number, down) in events {
            if self.off(&name)
                || !find_connected_for(&connected, guid.as_deref(), &name)
                    .is_some_and(|c| c.gamepad)
            {
                continue;
            }
            self.pad.press(button, down);
            if !self.pad_presets || self.editing {
                continue;
            }
            if down && self.pad_taken.contains(&button) {
                continue;
            }
            let Some(action) = gamepad_profile::default_action(button) else {
                continue;
            };
            let entry = find_device_cfg_for(&self.cfg, guid.as_deref(), &name);
            if !preset_applies(entry, number) {
                continue;
            }
            let tapped = self.pad_held.press(button, down, Instant::now());
            if gamepad_profile::either_or(button) {
                if tapped {
                    let tap = [(action.to_string(), true), (action.to_string(), false)];
                    self.actions.extend(tap);
                }
                continue;
            }
            if action == "horn" {
                self.pad_horn = down;
            }
            self.actions.push((action.to_string(), down));
        }
    }
}
