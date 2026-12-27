use super::*;

impl AiState {
    /// Speed along the lane and way, negative while backing up.
    pub fn signed_speed(&self) -> f32 {
        if self.reverse_target.is_some() {
            -self.speed
        } else {
            self.speed
        }
    }

    pub(super) fn drive_reverse(&mut self, net: &Network, dt: f32, target: f32) -> bool {
        if net.lanes.get(self.lane).is_none() {
            return false;
        }
        let target = target.clamp(0.0, 1.5);
        let v0 = self.speed.max(0.0);
        let rate = if target >= v0 {
            self.accel.min(0.8)
        } else {
            self.decel.max(1.0)
        };
        let delta = (target - v0).clamp(-rate * dt, rate * dt);
        let v1 = (v0 + delta).max(0.0);
        let mut ds = (v0 + v1) * 0.5 * dt;
        let body = self.body;
        let room = (self.s - self.rear - 0.5)
            .min(if body.known {
                BODY_MAX_LEAD + body.lead
            } else {
                f32::INFINITY
            })
            .max(0.0);
        if ds > room {
            ds = room;
        }
        // (the distance left: the last step ends on it, standing, never past it)
        let limit = self.reverse_limit.max(0.0);
        let at_limit = ds >= limit;
        if at_limit {
            ds = limit;
        }
        self.speed = if at_limit {
            0.0
        } else if ds < 1e-5 && room <= 0.0 {
            0.0
        } else if ds < (v0 + v1) * 0.5 * dt {
            v1.min(body.speed.abs())
        } else {
            v1
        };
        self.acc = if dt > 0.0 {
            (self.speed - v0) / dt
        } else {
            0.0
        };
        self.cmd = self.acc;
        self.s -= ds;
        self.odometer -= ds;
        self.held = false;
        self.start_timer = 0.0;
        self.accel_cap = None;
        self.emergency = false;
        self.emergency_began = false;
        let press = self.acc < BRAKE_LIGHT_ON && self.speed > 0.02;
        if self.braking {
            self.brake_lamp += dt;
            if !press && self.brake_lamp >= BRAKE_LIGHT_MIN {
                self.braking = false;
            }
        } else if press {
            self.braking = true;
            self.brake_lamp = 0.0;
        }
        true
    }
}
