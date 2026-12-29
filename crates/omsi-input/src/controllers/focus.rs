//! How the controllers follow the game's window: let go with it in the foreground mode, and
//! kept through it in the background mode, where a force feedback wheel is taken again.

use super::*;
use std::time::Duration;

/// How long after the window left the front, with the controllers kept (background mode),
/// the force feedback wheels are taken again, besides the take at once. Nothing tells the game
/// when Windows turns a wheel's own centring spring back on: a tenth of a second on, so that
/// the wheel is hardly felt stiff while driving, and twice more for a spring that comes back
/// later.
const AWAY_RETAKES: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(500),
    Duration::from_millis(2500),
];

impl Devices {
    /// Release foreground wheel effects when the game loses focus.
    pub fn set_focus(&mut self, focused: bool) {
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        if !focused {
            self.calibration_wheel = None;
        }
        #[cfg(windows)]
        {
            self.focused = focused;
            if let Some(d) = self.di.as_mut() {
                d.set_focus(focused);
            }
        }
        #[cfg(not(windows))]
        let _ = focused;
    }

    /// See `DirectInput::set_feedback`.
    pub fn set_feedback(&mut self, on: bool) {
        #[cfg(windows)]
        if let Some(d) = self.di.as_mut() {
            d.set_feedback(on);
        }
        #[cfg(not(windows))]
        let _ = on;
    }

    /// Take the force feedback wheels again around a change of window while they are kept
    /// (background mode), see `DirectInput::take_again`. `change` names it for the log.
    pub fn take_again(&mut self, change: &str) {
        #[cfg(windows)]
        if let Some(d) = self.di.as_mut() {
            d.take_again(change);
        }
        #[cfg(not(windows))]
        let _ = change;
    }
}

impl Controllers {
    /// Settings: `ff_enabled`.
    pub fn set_feedback(&mut self, on: bool) {
        self.ff_enabled = on;
        self.devices.set_feedback(on);
    }

    /// The game's window came to the front (`front`) or left it; `kept` says whether the
    /// devices stay in use behind another window ("Keep driving in the background"). Kept,
    /// a force feedback wheel gets its own centring spring back with another window in
    /// front: the wheels are taken again at once when it leaves, shortly after that (`poll`,
    /// `AWAY_RETAKES`) and at once when it returns.
    pub fn window_focus(&mut self, front: bool, kept: bool) {
        #[cfg(target_os = "android")]
        if !front {
            crate::android_pads::let_go();
        }
        #[cfg(target_os = "ios")]
        if !front {
            self.devices.system.let_go();
        }
        self.set_focus(front || kept);
        if front {
            self.focus_returned();
        } else {
            self.focus_left_at(Instant::now());
        }
    }

    pub fn set_focus(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        self.devices.set_focus(focused);
        if !focused {
            self.steer = None;
            self.held.release_momentary(&mut self.actions);
            self.raw_buttons.clear();
            self.raw_button_guids.clear();
            self.ff_source_logged = None;
        }
    }

    /// The game's window is in front again. In foreground mode `set_focus` already let the
    /// devices go and took them again; in background mode they were kept through the
    /// absence, while a force feedback wheel got its own centring spring back - take the
    /// wheels again here. True when they were asked to.
    pub(super) fn focus_returned(&mut self) -> bool {
        self.away = None;
        if !self.background || !self.focused {
            return false;
        }
        self.devices.take_again("regained");
        true
    }

    /// The game's window left the front. With the controllers kept, the wheels are taken
    /// again at once, without waiting for a frame, and the delays of `AWAY_RETAKES` start.
    /// True when they were asked to.
    pub(super) fn focus_left_at(&mut self, now: Instant) -> bool {
        self.away = (self.background && self.focused).then_some((now, 0));
        if self.away.is_none() {
            return false;
        }
        self.devices.take_again("lost");
        true
    }

    /// Whether the wheels are to be taken again at `now`, with the window away: once for
    /// each of `AWAY_RETAKES` (those a long frame passed together count as one).
    pub(super) fn away_retake_due(&mut self, now: Instant) -> bool {
        let Some((left, done)) = self.away else {
            return false;
        };
        if !self.background || !self.focused {
            self.away = None;
            return false;
        }
        let gone = now.saturating_duration_since(left);
        let passed = AWAY_RETAKES.iter().filter(|after| gone >= **after).count();
        if passed <= done {
            return false;
        }
        self.away = (passed < AWAY_RETAKES.len()).then_some((left, passed));
        true
    }
}
