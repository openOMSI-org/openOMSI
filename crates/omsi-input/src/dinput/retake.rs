//! Taking the force feedback wheels again while they are kept through a change of window.

use super::*;

/// What taking a force feedback device again does to it: a trait, so that the order of the
/// steps, and what a refusal leaves out, are tested without a wheel.
trait TakeAgain {
    /// Unacquired, its own centring switched off, acquired; false when Windows refuses.
    fn take(&mut self) -> bool;
    /// The steering force, stopped by taking the device, is started again.
    fn start_force(&mut self);
    /// The effect holds a calibration pulse instead of the steering force.
    fn holds_pulse(&self) -> bool;
    /// The shaking stopped with it: its next amplitude starts it anew.
    fn reset_vibration(&mut self);
}

/// Start the steering force again on a device that was just taken. A calibration pulse is
/// left stopped: it would push the wheel a second time and spoil the measurement.
fn restart_steering_force(device: &mut impl TakeAgain) {
    if !device.holds_pulse() {
        device.start_force();
    }
}

/// Take `device` again for its forces; false when it has to be reopened instead.
fn take_device_again(device: &mut impl TakeAgain) -> bool {
    if !device.take() {
        return false;
    }
    restart_steering_force(device);
    device.reset_vibration();
    true
}

impl Device {
    /// For `poll`, once a failed read has taken the device again.
    pub(super) fn restart_force(&mut self) {
        restart_steering_force(self);
    }
}

impl TakeAgain for Device {
    fn take(&mut self) -> bool {
        reacquire(&self.dev, true)
    }

    fn start_force(&mut self) {
        self.ff_error_logged = false;
        if let Some(e) = self.ff.as_ref() {
            let _ = unsafe { e.Start(1, 0) };
        }
    }

    fn holds_pulse(&self) -> bool {
        self.pulsed
    }

    fn reset_vibration(&mut self) {
        self.vib_last = (0, 0);
    }
}

impl DirectInput {
    /// A change of window while the devices are kept (background mode: `set_focus` sees no
    /// change, so nothing is let go or taken again). With another window in front, Windows
    /// gives a force feedback wheel its own centring spring back, and the effect playing does
    /// not notice: a G29 stayed stiff until the game was restarted, where in foreground mode
    /// the return took it again and it was light. Take the force feedback devices again the
    /// same way: centring off, the steering force started again, the shaking started anew
    /// with its next amplitude. Asked for as the window leaves the front, shortly after
    /// that and when it returns; `change` ("lost" or "regained") names which for the log.
    pub fn take_again(&mut self, change: &str) {
        if !self.ff || !self.background || !self.focused {
            return;
        }
        let mut taken = 0;
        let mut reopen = Vec::new();
        for d in self.devices.iter_mut().filter(|d| d.ff.is_some()) {
            if !take_device_again(d) {
                log::warn!(
                    "{}: DirectInput could not take the device again after the window {change} focus; reopening it",
                    d.name
                );
                reopen.push((d.guid, d.name.clone()));
                continue;
            }
            taken += 1;
        }
        if taken > 0 {
            log::info!(
                "game controllers: window {change} focus; {taken} force feedback device(s) taken again, centring off"
            );
        }
        self.reopen_devices(reopen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for a wheel: what was done to it, in order.
    #[derive(Default)]
    struct FakeWheel {
        refuses: bool,
        pulsed: bool,
        done: Vec<&'static str>,
    }

    impl TakeAgain for FakeWheel {
        fn take(&mut self) -> bool {
            self.done.push("take");
            !self.refuses
        }

        fn start_force(&mut self) {
            self.done.push("force");
        }

        fn holds_pulse(&self) -> bool {
            self.pulsed
        }

        fn reset_vibration(&mut self) {
            self.done.push("vibration");
        }
    }

    #[test]
    fn the_steering_force_is_started_again_after_a_failed_read() {
        let mut wheel = FakeWheel::default();
        restart_steering_force(&mut wheel);
        assert_eq!(wheel.done, ["force"]);
    }

    #[test]
    fn a_calibration_pulse_is_not_started_again() {
        let mut wheel = FakeWheel {
            pulsed: true,
            ..Default::default()
        };
        restart_steering_force(&mut wheel);
        assert!(wheel.done.is_empty());
        assert!(take_device_again(&mut wheel));
        assert_eq!(wheel.done, ["take", "vibration"]);
    }

    #[test]
    fn a_wheel_taken_again_has_its_force_and_shaking_started_anew() {
        let mut wheel = FakeWheel::default();
        assert!(take_device_again(&mut wheel));
        assert_eq!(wheel.done, ["take", "force", "vibration"]);
    }

    #[test]
    fn a_wheel_that_cannot_be_taken_is_left_for_reopening() {
        let mut wheel = FakeWheel {
            refuses: true,
            ..Default::default()
        };
        assert!(!take_device_again(&mut wheel));
        assert_eq!(wheel.done, ["take"]);
    }
}
