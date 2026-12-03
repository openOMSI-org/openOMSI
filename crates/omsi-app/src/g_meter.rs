//! The ride comfort meter (setting `g_meter`): a circle at the bottom of the screen with a
//! dot in it that stays in the middle while the bus runs smoothly and moves the way the
//! passengers are pulled when it does not - down when the bus pulls away hard, up when it
//! brakes hard, left in a left bend taken fast, right in a right one. The faint inner ring
//! is what the passengers take without minding; past it the dot turns amber, at the rim red.
//!
//! The bus's own motion is read from its speed and heading a frame apart (no sensor of the
//! body's): along its way the change of its speed, across it its speed times its turning,
//! both eased over a fraction of a second so that a bump in the road does not flick it.

/// m/s² at the rim of the circle.
pub(crate) const FULL: f32 = 3.5;
/// m/s² of the inner ring: what a passenger standing holds without a grab rail.
pub(crate) const EASY: f32 = 1.5;
/// m/s² past which the dot is red.
pub(crate) const HARSH: f32 = 2.6;
/// Seconds the readings are eased over.
const EASE: f32 = 0.25;

#[derive(Debug, Default)]
pub(crate) struct GMeter {
    last: Option<(f32, f64)>,
    /// (across: right +, along: forward +), m/s², eased.
    pub acc: (f32, f32),
}

/// What the HUD draws: the dot's place in the circle (-1..1 each way, screen axes: right +,
/// down +) and how hard the pull is (0 smooth .. 1 at the rim).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GMeterView {
    pub dot: (f32, f32),
    pub level: f32,
}

impl GMeter {
    /// One frame of the bus: its speed along its way (m/s, + forward) and heading (degrees,
    /// clockwise from north).
    pub(crate) fn step(&mut self, dt: f32, speed: f32, heading: f64) {
        if !(dt > 0.0) || !speed.is_finite() || !heading.is_finite() {
            return;
        }
        if let Some((v0, h0)) = self.last {
            let mut dh = heading - h0;
            if dh > 180.0 {
                dh -= 360.0;
            } else if dh < -180.0 {
                dh += 360.0;
            }
            let along = (speed - v0) / dt;
            // (heading growing: the bus turns right, the pull is to the right; backwards the
            // same turn of the wheel turns it the other way, as the speed's sign says)
            let across = speed * (dh.to_radians() as f32) / dt;
            let k = (dt / EASE).min(1.0);
            let lim = FULL * 3.0;
            self.acc.0 += (across.clamp(-lim, lim) - self.acc.0) * k;
            self.acc.1 += (along.clamp(-lim, lim) - self.acc.1) * k;
        }
        self.last = Some((speed, heading));
    }

    /// Forget the last frame (a bus put down anew, a jump in time).
    pub(crate) fn reset(&mut self) {
        *self = GMeter::default();
    }

    pub(crate) fn view(&self) -> GMeterView {
        let (x, y) = (self.acc.0 / FULL, self.acc.1 / FULL);
        let len = (x * x + y * y).sqrt();
        // (kept inside the circle, the direction held)
        let (x, y) = if len > 1.0 {
            (x / len, y / len)
        } else {
            (x, y)
        };
        // forward pull (pulling away) goes down the screen, braking up
        GMeterView {
            dot: (x, y),
            level: len.min(1.0),
        }
    }
}

/// The dot's colour for a pull of `level` (0..1 of `FULL`): green, amber past the inner
/// ring, red past `HARSH`.
pub(crate) fn dot_color(level: f32) -> [u8; 4] {
    let a = level * FULL;
    if a < EASY {
        [52, 199, 89, 255]
    } else if a < HARSH {
        [255, 179, 64, 255]
    } else {
        [255, 69, 58, 255]
    }
}

impl crate::App {
    /// The meter's step (once a frame): the player's bus, or nothing to read.
    pub(crate) fn frame_g_meter(&mut self, dt: f32) {
        match self.player.as_ref() {
            Some(p) if self.settings.g_meter => {
                let v = &p.vehicle;
                self.session
                    .g_meter
                    .step(dt, v.physics.velocity_kmh() / 3.6, v.heading);
            }
            _ => self.session.g_meter.reset(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: &mut GMeter, secs: f32, speed: impl Fn(f32) -> f32, heading: impl Fn(f32) -> f64) {
        let dt = 1.0 / 60.0;
        let n = (secs / dt) as usize;
        for i in 0..n {
            let t = i as f32 * dt;
            m.step(dt, speed(t), heading(t));
        }
    }

    #[test]
    fn a_steady_run_keeps_the_dot_in_the_middle() {
        let mut m = GMeter::default();
        run(&mut m, 3.0, |_| 12.0, |_| 30.0);
        let v = m.view();
        assert!(v.dot.0.abs() < 0.01 && v.dot.1.abs() < 0.01);
        assert_eq!(dot_color(v.level), [52, 199, 89, 255]);
    }

    #[test]
    fn pulling_away_goes_down_braking_up() {
        let mut m = GMeter::default();
        // 2 m/s² for two seconds
        run(&mut m, 2.0, |t| 2.0 * t, |_| 0.0);
        let v = m.view();
        assert!(v.dot.1 > 0.5 && v.dot.0.abs() < 0.01, "{v:?}");
        let mut m = GMeter::default();
        // a hard stop: 4 m/s² from 15 m/s
        run(&mut m, 2.0, |t| (15.0 - 4.0 * t).max(0.0), |_| 0.0);
        let v = m.view();
        assert!(v.dot.1 < -0.9, "{v:?}");
        assert_eq!(dot_color(v.level), [255, 69, 58, 255]);
    }

    #[test]
    fn a_left_bend_goes_left_a_right_one_right() {
        // 10 m/s round a bend of 40 m: 2.5 m/s² across
        let rate = (10.0f64 / 40.0).to_degrees();
        let mut m = GMeter::default();
        run(&mut m, 2.0, |_| 10.0, |t| 90.0 - rate * t as f64);
        let left = m.view();
        assert!(left.dot.0 < -0.6 && left.dot.1.abs() < 0.05, "{left:?}");
        let mut m = GMeter::default();
        run(&mut m, 2.0, |_| 10.0, |t| 350.0 + rate * t as f64);
        let right = m.view();
        assert!(right.dot.0 > 0.6, "{right:?} (over north)");
    }

    #[test]
    fn the_dot_stays_inside_the_circle() {
        let mut m = GMeter::default();
        run(&mut m, 1.0, |t| 30.0 * t, |t| 40.0 * t as f64);
        let v = m.view();
        assert!((v.dot.0 * v.dot.0 + v.dot.1 * v.dot.1).sqrt() <= 1.0001);
        assert_eq!(v.level, 1.0);
    }
}
