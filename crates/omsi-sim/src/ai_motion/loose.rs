//! An AI vehicle knocked off its route by a crash (OMSI 2's accident, manual 2.11): it hops,
//! slides and turns on its locked wheels and stays where it ends up until it is cleared.

use super::*;

/// m/s² (about 0.7 g on locked wheels) and deg/s².
const LOOSE_FRICTION: f64 = 7.0;
const LOOSE_YAW_FRICTION: f64 = 120.0;
/// m/s, deg/s, m: a bus at speed sends a car flying, but not out of the loaded world.
const LOOSE_MAX_SPEED: f64 = 25.0;
const LOOSE_MAX_YAW_RATE: f64 = 120.0;
const LOOSE_MAX_OFFSET: f64 = 60.0;
/// A blow of `HOP_FROM` m/s and more lifts the wheels off the road: m/s upwards per m/s.
const HOP_FROM: f32 = 2.0;
const HOP: f64 = 0.18;
const HOP_MAX: f64 = 2.2;
const HOP_BOUNCE: f64 = 0.3;
/// How the body rocks on its springs (rad/s per m/s).
const ROCK: f32 = 0.08;

impl AiBody {
    /// A plate of the body's length and width turns by 12 (r × n) Δv / (L² + W²) rad/s. Only
    /// a loose body turns: on its route the driver holds the heading.
    pub fn collision_spin(&mut self, lever: DVec2, direction: DVec2, delta_v: f32, width: f32) {
        if !self.loose || !lever.is_finite() || !direction.is_finite() || !delta_v.is_finite() {
            return;
        }
        let n = direction.normalize_or_zero();
        let length = (self.front_long - self.rear_long).abs().max(1.0) as f64 + 1.5;
        let width = width.max(1.0) as f64;
        // (counter-clockwise positive, while the heading turns clockwise)
        let omega = 12.0 * (lever.x * n.y - lever.y * n.x) * delta_v as f64
            / (length * length + width * width);
        self.impact_yaw_rate = (self.impact_yaw_rate - omega.to_degrees())
            .clamp(-LOOSE_MAX_YAW_RATE, LOOSE_MAX_YAW_RATE);
    }

    /// Off its route from here on, going on as fast as it drove (`speed`, m/s).
    pub fn knock_loose(&mut self, speed: f32) {
        if self.loose || self.kind != MotionKind::Road {
            return;
        }
        self.loose = true;
        self.last_speed = 0.0;
        self.impact_velocity += dir(self.heading) * speed as f64;
    }

    /// A blow that changed the speed by `delta_v` along `direction` throws a loose body up and
    /// rocks it: its roof lags behind its wheels.
    pub(super) fn hop_from(&mut self, direction: DVec2, delta_v: f32) {
        if !self.loose || delta_v < HOP_FROM {
            return;
        }
        self.hop_speed = self.hop_speed.max((HOP * delta_v as f64).min(HOP_MAX));
        let n = direction.normalize_or_zero();
        let fwd = dir(self.heading + self.impact_yaw);
        let rock = ROCK * delta_v.min(12.0);
        self.vpitch += rock * n.dot(fwd) as f32;
        self.vroll -= rock * n.dot(DVec2::new(fwd.y, -fwd.x)) as f32;
    }

    /// Move a loose body out of what it has slid into.
    pub fn push_out(&mut self, by: DVec2) {
        if self.loose && by.is_finite() {
            self.impact_offset += by;
        }
    }

    pub fn set_loose(&mut self, loose: bool) {
        if self.loose && !loose {
            self.hop = 0.0;
            self.hop_speed = 0.0;
            self.impact_offset = DVec2::ZERO;
            self.impact_velocity = DVec2::ZERO;
            self.impact_yaw = 0.0;
            self.impact_yaw_rate = 0.0;
        }
        self.loose = loose;
    }

    pub fn is_loose(&self) -> bool {
        self.loose
    }

    /// m/s on the ground: how fast a blow still moves the body off its way (the slide of a
    /// loose car, the recoil of one on its route), on top of its own driving.
    pub fn impact_velocity(&self) -> DVec2 {
        self.impact_velocity
    }

    pub(super) fn max_impact_speed(&self) -> f64 {
        if self.loose { LOOSE_MAX_SPEED } else { 12.0 }
    }

    /// The steps of `settle_collision` for a loose body: it slides and turns on its locked
    /// wheels until they hold it, and nothing draws it back to its route.
    pub(super) fn settle_loose(&mut self, steps: usize, step: f64) {
        for _ in 0..steps {
            if self.hop > 0.0 || self.hop_speed > 0.0 {
                self.hop_speed -= 9.81 * step;
                self.hop += self.hop_speed * step;
                if self.hop <= 0.0 {
                    let bounce = -HOP_BOUNCE * self.hop_speed;
                    (self.hop, self.hop_speed) = (0.0, if bounce > 0.3 { bounce } else { 0.0 });
                }
            }
            if self.hop > 0.0 {
                self.impact_offset += self.impact_velocity * step;
                self.impact_yaw = (self.impact_yaw + self.impact_yaw_rate * step).rem_euclid(360.0);
                continue;
            }
            let v = self.impact_velocity.length();
            let dv = (LOOSE_FRICTION * step).min(v);
            if v > 0.0 {
                self.impact_velocity -= self.impact_velocity / v * dv;
            }
            self.impact_offset += self.impact_velocity * step;
            let r = self.impact_yaw_rate;
            let dr = (LOOSE_YAW_FRICTION * step).min(r.abs());
            self.impact_yaw_rate = r - r.signum() * dr;
            self.impact_yaw = (self.impact_yaw + self.impact_yaw_rate * step).rem_euclid(360.0);
        }
        self.impact_offset = self.impact_offset.clamp_length_max(LOOSE_MAX_OFFSET);
        self.position.x += self.impact_offset.x;
        self.position.y += self.impact_offset.y;
        self.position.z += self.hop;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::golf;
    use super::*;

    #[test]
    fn a_loose_car_slides_off_its_path_and_stays_there() {
        let mut body = AiBody::new(&golf(), MotionKind::Road);
        body.place(&|_| DVec3::ZERO, None, None, 0.0);
        body.set_loose(true);
        let dv = body.collision_impulse(DVec2::new(1.0, 0.0), 10.0, 12_000.0, 1_000.0);
        assert!(dv > 9.0, "the car takes the bus's blow: {dv}");
        body.collision_spin(DVec2::new(0.0, 2.0), DVec2::new(1.0, 0.0), dv, 1.8);
        assert!(
            body.impact_yaw_rate > 0.0,
            "hit at the front from the left, it turns clockwise"
        );
        for _ in 0..300 {
            body.step(0.02, 0.0, &|_| DVec3::ZERO, None, None);
        }
        assert!(
            body.impact_velocity.length() < 1e-9,
            "stopped by its locked wheels"
        );
        let x = body.position.x;
        assert!(x > 5.0, "it slid off its path: {x:.2} m");
        assert!(
            body.impact_yaw > 10.0 && body.impact_yaw < 350.0,
            "turned {:.1} deg",
            body.impact_yaw
        );
        for _ in 0..100 {
            body.step(0.02, 0.0, &|_| DVec3::ZERO, None, None);
        }
        assert_eq!(body.position.x, x, "nothing draws a loose car back");
        body.set_loose(false);
        body.step(0.02, 0.0, &|_| DVec3::ZERO, None, None);
        assert!(
            body.position.x.abs() < 1e-6,
            "cleared, it stands on its way again"
        );
        assert_eq!(body.impact_yaw, 0.0);
    }

    #[test]
    fn a_car_on_its_route_does_not_spin() {
        let mut body = AiBody::new(&golf(), MotionKind::Road);
        body.place(&|_| DVec3::ZERO, None, None, 0.0);
        body.collision_spin(DVec2::new(0.0, 2.0), DVec2::new(1.0, 0.0), 5.0, 1.8);
        assert_eq!(body.impact_yaw_rate, 0.0);
    }

    #[test]
    fn a_struck_car_hops_and_lands_again() {
        let mut body = AiBody::new(&golf(), MotionKind::Road);
        body.place(&|_| DVec3::ZERO, None, None, 10.0);
        let ground = body.position.z;
        body.knock_loose(10.0);
        body.collision_impulse(DVec2::new(1.0, 0.0), 8.0, 1_300.0, 1_300.0);
        let mut top = 0.0f64;
        for _ in 0..150 {
            body.step(0.02, 0.0, &|_| DVec3::ZERO, None, None);
            top = top.max(body.position.z - ground);
        }
        assert!((0.02..0.3).contains(&top), "a small hop: {top:.2} m");
        assert!((body.position.z - ground).abs() < 0.02, "on its wheels");
        assert!(body.position.y > 4.0, "it kept its own way too");
        assert!(body.position.x > 1.0);
    }

    #[test]
    fn a_light_touch_does_not_lift_a_car() {
        let mut body = AiBody::new(&golf(), MotionKind::Road);
        body.place(&|_| DVec3::ZERO, None, None, 0.0);
        body.knock_loose(0.0);
        body.collision_impulse(DVec2::new(1.0, 0.0), 1.5, 1_300.0, 1_300.0);
        body.step(0.02, 0.0, &|_| DVec3::ZERO, None, None);
        assert_eq!(body.hop, 0.0);
    }
}
