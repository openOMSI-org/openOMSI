//! LAN play (see omsi-app's `lan_world`): a client runs the host's light clocks instead of
//! its own simulation.

use super::*;

impl TrafficSim {
    pub fn is_mirror(&self) -> bool {
        self.mirror
    }

    /// A client's frame: interpolate the host's light clocks, without re-evaluating its
    /// stop and jump points from the client's incomplete traffic requests. A program the host
    /// says nothing of runs here, asked by the players: it used to stand at its first stop
    /// point for good, a red light nobody could turn.
    pub fn mirror_tick(&mut self, dt: f32, player: Option<PlayerBox>) {
        omsi_cfg::add_seconds(&mut self.time, &mut self.time_rest, dt);
        self.day_time += dt as f64 * self.time_scale;
        self.last_dt = dt;
        let day_time = self.day_time;
        for c in self.lights.iter_mut() {
            c.told = c.told.map(|age| age + dt);
        }
        if self.lights.iter().any(runs_by_itself) {
            // (the host's cars are on no lane here: only the players can ask)
            let cars = std::mem::take(&mut self.cars);
            self.request_lights(player);
            self.cars = cars;
        }
        for c in self.lights.iter_mut() {
            if runs_by_itself(c) {
                c.select_time_program(day_time);
                c.start(day_time);
                c.advance(dt);
            } else {
                mirror_light_tick(c, dt, day_time);
            }
        }
        self.log_lights();
    }
}
