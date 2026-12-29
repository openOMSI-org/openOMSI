//! Taking the force feedback wheels again while they are kept through a change of window.

use super::*;

/// What taking a force feedback device again does to it: a trait, so that the order of the
/// steps, and what a refusal leaves out, are tested without a wheel.
trait TakeAgain {
    /// Unacquired, its own centring switched off, acquired; false when Windows refuses.
    fn take(&mut self) -> bool;
    /// The steering force, stopped by taking the device, is started again.
    fn start_force(&mut self);
    /// How long ago the effect was given a calibration pulse; None while it holds the
    /// steering force.
    fn pulse_age(&self) -> Option<Duration>;
    /// The endless steering force in place of a pulse that has run out, with no push until
    /// the next `set_force`; false when the device refuses.
    fn restore_steering_force(&mut self) -> bool;
    /// The shaking stopped with it: its next amplitude starts it anew.
    fn reset_vibration(&mut self);
}

/// Start the steering force again on a device that was just taken. A calibration pulse still
/// running is left alone: started again it would push the wheel a second time and spoil the
/// measurement. One that has run out gives way to the steering force first, so that the wheel
/// is not left without it.
fn restart_steering_force(device: &mut impl TakeAgain) {
    if let Some(age) = device.pulse_age() {
        let running = age < Duration::from_millis(u64::from(crate::ffb_calibration::PULSE_MS));
        if running || !device.restore_steering_force() {
            return;
        }
    }
    device.start_force();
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

    fn pulse_age(&self) -> Option<Duration> {
        self.pulsed.map(|given| given.elapsed())
    }

    fn restore_steering_force(&mut self) -> bool {
        let Some(e) = self.ff.as_ref() else {
            return false;
        };
        let mut constant = DICONSTANTFORCE { lMagnitude: 0 };
        let mut axes = [self.ff_axis];
        let mut direction = [0i32];
        let mut effect = DIEFFECT {
            dwSize: std::mem::size_of::<DIEFFECT>() as u32,
            dwFlags: DIEFF_CARTESIAN | DIEFF_OBJECTOFFSETS,
            dwDuration: u32::MAX, // (endless, as the effect was made)
            cAxes: 1,
            rgdwAxes: axes.as_mut_ptr(),
            rglDirection: direction.as_mut_ptr(),
            cbTypeSpecificParams: std::mem::size_of::<DICONSTANTFORCE>() as u32,
            lpvTypeSpecificParams: &mut constant as *mut _ as *mut core::ffi::c_void,
            ..Default::default()
        };
        // (some drivers only allow a duration change while the effect is stopped)
        let restored = unsafe {
            e.Stop()
                .and_then(|_| e.SetParameters(&mut effect, DIEP_DURATION | DIEP_TYPESPECIFICPARAMS))
        };
        match restored {
            Ok(()) => {
                self.pulsed = None;
                true
            }
            Err(error) => {
                log::warn!(
                    "{}: the steering force could not be put back after the calibration pulse ({error})",
                    self.name
                );
                false
            }
        }
    }

    fn reset_vibration(&mut self) {
        self.vib_last = (0, 0);
    }
}

impl DirectInput {
    /// With force feedback off the wheels are only read, shared with other programs: held for
    /// forces, a wheel's driver treats the game as one with force feedback and leaves out the
    /// spring its owner chose for the others (Logitech G HUB, #1778).
    pub fn set_feedback(&mut self, on: bool) {
        if self.ff == on {
            return;
        }
        self.ff = on;
        log::info!(
            "game controllers: force feedback {}",
            if on {
                "on"
            } else {
                "off, the wheels are let go"
            }
        );
        self.reopen_wheels();
    }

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
        refuses_restore: bool,
        pulse: Option<Duration>,
        done: Vec<&'static str>,
    }

    /// How long a calibration pulse runs.
    const PULSE: Duration = Duration::from_millis(crate::ffb_calibration::PULSE_MS as u64);

    impl TakeAgain for FakeWheel {
        fn take(&mut self) -> bool {
            self.done.push("take");
            !self.refuses
        }

        fn start_force(&mut self) {
            self.done.push("force");
        }

        fn pulse_age(&self) -> Option<Duration> {
            self.pulse
        }

        fn restore_steering_force(&mut self) -> bool {
            self.done.push("restore");
            if !self.refuses_restore {
                self.pulse = None;
            }
            !self.refuses_restore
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
    fn a_running_calibration_pulse_is_not_started_again() {
        let mut wheel = FakeWheel {
            pulse: Some(Duration::ZERO),
            ..Default::default()
        };
        restart_steering_force(&mut wheel);
        assert!(wheel.done.is_empty());
        assert!(take_device_again(&mut wheel));
        assert_eq!(wheel.done, ["take", "vibration"]);
    }

    #[test]
    fn a_finished_calibration_pulse_gives_way_to_the_steering_force() {
        let mut wheel = FakeWheel {
            pulse: Some(PULSE),
            ..Default::default()
        };
        assert!(take_device_again(&mut wheel));
        assert_eq!(wheel.done, ["take", "restore", "force", "vibration"]);
        // (once: from then on it is the steering force like any other)
        restart_steering_force(&mut wheel);
        assert_eq!(wheel.done[4..], ["force"]);
    }

    #[test]
    fn a_pulse_that_cannot_be_replaced_is_not_played_again() {
        let mut wheel = FakeWheel {
            pulse: Some(PULSE),
            refuses_restore: true,
            ..Default::default()
        };
        restart_steering_force(&mut wheel);
        assert_eq!(wheel.done, ["restore"]);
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
