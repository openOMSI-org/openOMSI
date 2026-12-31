use super::*;

/// Some buses come up again when the button is let go before their five seconds are over.
const HELD: f32 = 6.0;

impl Player {
    /// Press the kneeling button `trigger`: one that lowers the bus stays held for a while.
    pub(crate) fn press_kneel(&mut self, trigger: String) {
        self.action(&trigger, true);
        if omsi_sim::kneeling::lowers(&trigger) {
            self.kneel_held = Some((trigger, HELD));
        } else {
            self.action(&trigger, false);
        }
    }

    pub(crate) fn release_kneel(&mut self) {
        if let Some((trigger, _)) = self.kneel_held.take() {
            self.action(&trigger, false);
        }
    }

    /// The switches let go once a frame has seen them pressed.
    pub(super) fn let_go_after_frame(&mut self, dt: f32) {
        if let Some((_, left)) = self.kneel_held.as_mut() {
            *left -= dt;
            if *left <= 0.0 {
                self.release_kneel();
            }
        }
        // The frame has now seen any flag a key pressed this frame set, with a real Timegap.
        self.pending_trigger_frames.clear();
        for release in std::mem::take(&mut self.queued_trigger_releases) {
            match release {
                QueuedTriggerRelease::Action(name) => {
                    self.action(&name, false);
                }
                QueuedTriggerRelease::Door(names) => {
                    for name in names {
                        self.fire_queued_trigger_off(&name);
                    }
                }
                QueuedTriggerRelease::Engine(a) => self.fire_queued_trigger_off(a.name()),
                QueuedTriggerRelease::HighBeamFlash => self.high_beam_flash(false),
                QueuedTriggerRelease::HighBeamLatched => self.unlatch_high_beam(),
            };
        }
    }

    /// The wipers one step on, and off after the fastest: on some buses `kw_wipermode_up`
    /// stops there, and a gamepad or a finger has no other switch for them.
    pub(crate) fn next_wiper_step(&mut self) {
        const COUNTERS: [&str; 3] = [
            "cockpit_indicatorstalk_wiper_rot",
            "cockpit_wischer_drehschalter_mode",
            "wiper_mode_count",
        ];
        const LEVER: [&str; 4] = [
            "cockpit_wischerhebel",
            "wiper_intervall_sw",
            "wiper_einaus_sw",
            "wiper_schnell_sw",
        ];
        let v = &self.vehicle;
        let at_end = |v: &omsi_sim::VehicleInstance, n: &str| v.var(n) == Some(3.0);
        // (a bus that steps in its next frame has not moved yet, and is not at the end)
        let later = v.var("cp_wischersw_change").is_some();
        let counter = COUNTERS.into_iter().find(|n| !later && at_end(v, n));
        let lever = at_end(v, LEVER[0]) && v.var(LEVER[3]).is_some();
        self.wiper_tap();
        if let Some(n) = counter.filter(|n| at_end(&self.vehicle, n)) {
            self.vehicle.set_var(n, -1.0);
            self.wiper_tap();
        } else if lever && at_end(&self.vehicle, LEVER[0]) {
            for n in LEVER {
                self.vehicle.set_var(n, 0.0);
            }
        }
    }

    fn wiper_tap(&mut self) {
        self.action("kw_wipermode_up", true);
        self.action("kw_wipermode_up", false);
    }
}
