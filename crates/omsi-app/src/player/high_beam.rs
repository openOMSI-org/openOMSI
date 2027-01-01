use super::*;

const NAME: &str = "kw_fernlicht_toggle";

impl Player {
    /// Whether the bus's high beam is on (`lights_fern`; the Citaro C2 has its own variable).
    pub(crate) fn high_beam_is_on(&self) -> bool {
        ["lights_fern", "C2_Fernlicht"]
            .iter()
            .any(|n| self.vehicle.var(n).is_some_and(|v| v > 0.5))
    }

    pub(crate) fn headlights_are_on(&self) -> bool {
        ["lights_fern", "lights_abbl", "lights_main"]
            .iter()
            .any(|n| self.vehicle.var(n).is_some_and(|v| v > 0.5))
    }

    /// The momentary full-beam flash (#2184): a tap waits for its frame; `_off` or a second press ends it.
    pub(crate) fn high_beam_flash(&mut self, pressed: bool) {
        if pressed {
            // A plain-toggle bus would turn the high beam off instead of flashing it.
            if self.high_beam_is_on() {
                self.high_beam_flash_skipped = true;
                return;
            }
            self.high_beam_flash_skipped = false;
            self.action(NAME, true);
            self.pending_trigger_frames.insert(NAME.into());
        } else if self.high_beam_flash_skipped {
            self.high_beam_flash_skipped = false;
        } else if self.take_momentary_frame_marker(NAME) {
            self.queued_trigger_releases
                .push(QueuedTriggerRelease::HighBeamFlash);
        } else {
            // a bus with `_off` uses its lever logic; a plain toggle is pressed again
            let lever = self.vehicle.has_trigger(&format!("{NAME}_off"));
            self.action(NAME, !lever);
            if lever {
                self.queued_trigger_releases
                    .push(QueuedTriggerRelease::HighBeamLatched);
            }
        }
    }

    /// With the headlights on, the lever of many buses stays at full beam when it is let go.
    pub(crate) fn unlatch_high_beam(&mut self) {
        if self.high_beam_is_on() {
            self.action(NAME, true);
        }
    }
}
