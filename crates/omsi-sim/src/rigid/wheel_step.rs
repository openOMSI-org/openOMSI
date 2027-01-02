use super::*;

// The scripts' clock: how far a sliding wheel drops, and when anti-lock brakes answer, hangs on it.
const WHEEL_STEP: f32 = 1.0 / crate::tick::RATE_HZ as f32;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WheelStep {
    last_slide: f32,
    last_load: Option<f32>,
    pull: Option<f32>,
    uncut: bool,
}

impl Contact {
    fn omsi_wheel(&self) -> Option<usize> {
        self.wheel.filter(|_| self.slide_across.is_none())
    }
}

impl RigidBody {
    pub(super) fn step_wheels(&mut self, contacts: &[Contact], outer: Vec3, rot: Quat, h: f32) {
        if self.realistic {
            self.wheels_due = 0.0;
            self.wheels
                .iter_mut()
                .for_each(|wheel| wheel.step = WheelStep::default());
            return;
        }
        // The substeps add up to a tick only within rounding.
        if self.wheels_due < 0.5 * h {
            self.wheels_due += WHEEL_STEP;
            let push = rot.inverse().mul_vec3(outer).truncate().length();
            for contact in contacts {
                if let Some(wheel) = contact.omsi_wheel() {
                    self.wheels[wheel].step_as_omsi(contact, push, self.stood, WHEEL_STEP);
                }
            }
        }
        self.wheels_due -= h;
    }

    pub(super) fn settled(&self, contact: &Contact) -> bool {
        contact.omsi_wheel().is_some_and(|wheel| {
            let step = &self.wheels[wheel].step;
            step.uncut || step.pull.is_some()
        })
    }
}

impl RigidWheel {
    pub(super) fn step_as_omsi(&mut self, c: &Contact, push: f32, body_stands: bool, dt: f32) {
        let road = c.v_long / self.radius.max(0.05);
        let turned_at = self.spin;
        let slide_before = self.step.last_slide;
        let grip = c.mu * self.step.last_load.replace(c.grip).unwrap_or(c.grip);
        // Below it the tyre holds like static friction, or a braked bus would never come to rest.
        let stands = c.v_long.abs() <= STANDING;
        let holds_on = omsi_cfg::flags::OMSI_NO_WHEEL_SLIP.is_set();
        (self.step.pull, self.step.uncut) = (None, false);
        if stands && self.spin.abs() * self.radius <= STANDING && c.drive.abs() <= c.brake.max(grip)
        {
            self.slipping = false;
        }
        if !self.slipping {
            let with_the_road = sign(turned_at) == sign(road);
            let asked = if stands {
                (c.drive.abs() - c.brake).max(0.0)
            } else if with_the_road {
                (c.drive - sign(turned_at) * c.brake).abs()
            } else {
                // Nothing on the level: there it grips and its whole brake passes, as in Omsi.exe.
                push.min((c.brake - c.drive.abs()).max(0.0))
            };
            self.step.last_slide = 0.0;
            self.locked = !with_the_road && c.brake > c.drive.abs();
            if asked <= grip || body_stands || holds_on {
                (self.locked, self.spin) = (false, road);
                // The whole brake of a standing wheel kept a bus sliding off on ice at a crawl.
                self.step.uncut = asked <= grip && !stands && !holds_on;
                return;
            }
            self.slipping = true;
        }
        // In the step it lets go this pushes a braked bus on, as in Omsi.exe (PHYSICS_MODES.md, 6).
        let pull = sign(turned_at - road) * grip;
        self.step.pull = Some(pull);
        if self.locked && (c.drive - pull).abs() > c.brake {
            self.locked = false;
        }
        let mut turns = 0.0;
        if !self.locked {
            turns =
                turned_at + dt * self.inertia_inv * (c.drive - sign(turned_at) * c.brake - pull);
        }
        self.step.last_slide = turns - road;
        // Omsi.exe locks it here even without a brake.
        if turned_at != 0.0 && sign(turns) != sign(turned_at) {
            self.locked = true;
            turns = 0.0;
        }
        if slide_before != 0.0 && sign(self.step.last_slide) != sign(slide_before) {
            (self.slipping, self.locked) = (false, false);
            turns = road;
        }
        self.spin = turns;
    }

    pub(super) fn passes_on_sliding(&self, c: &Contact) -> Option<f32> {
        if c.omsi_wheel().is_some() {
            return self.step.pull;
        }
        self.slipping
            .then(|| c.sliding_pull(self.spin * self.radius - c.v_long, c.mu * c.grip))
    }

    pub(super) fn turn(&mut self, c: &Contact, f_long_wanted: f32, h: f32) {
        if c.omsi_wheel().is_some() {
            self.turn_on(h);
        } else {
            self.advance_spin(c, f_long_wanted, c.mu, h);
        }
    }

    pub(super) fn turn_in_the_air(&mut self, drive: f32, brake: f32, h: f32) {
        let before = self.spin;
        self.spin += h * self.inertia_inv * (drive - sign(self.spin) * brake);
        if before != 0.0 && sign(before) != sign(self.spin) && brake > 0.0 {
            self.spin = 0.0;
        }
        self.slipping = !omsi_cfg::flags::OMSI_NO_WHEEL_SLIP.is_set();
        self.step = WheelStep {
            last_load: Some(0.0),
            pull: Some(0.0),
            ..WheelStep::default()
        };
        self.turn_on(h);
    }

    pub(super) fn turn_on(&mut self, h: f32) {
        self.rpm = self.spin * 60.0 / std::f32::consts::TAU;
        self.rotation_deg = (self.rotation_deg + self.spin.to_degrees() * h).rem_euclid(360.0);
        self.turned += self.spin * h;
    }
}
