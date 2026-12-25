use super::*;

impl Player {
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
