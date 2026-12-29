//! How the floor of a bus accelerates as its riders feel it, from its speed and heading.
use super::*;

/// Over how long the speed is compared (s): the bus drives in steps of its own, so between two
/// pictures its speed changes by none of them or by several, and the riders shook (#5399).
const OVER: f64 = 0.1;
/// How quickly the change comes through (s).
const EASE: f64 = 0.25;
/// The most that is believed (m/s²).
const MOST: f64 = 6.0;

/// One bus's floor.
#[derive(Debug, Clone, Copy)]
pub struct FloorFeel {
    speed: f64,
    heading: f64,
    /// Since `speed` and `heading` were taken (s).
    since: f64,
    measured: DVec2,
    accel: DVec2,
}

impl FloorFeel {
    pub fn new(speed: f64, heading: f64) -> FloorFeel {
        FloorFeel {
            speed,
            heading,
            since: 0.0,
            measured: DVec2::ZERO,
            accel: DVec2::ZERO,
        }
    }

    /// `dt` s later the bus drives at `speed` (m/s) and faces `heading` (degrees): the
    /// floor's acceleration to the right and forwards (m/s²).
    pub fn step(&mut self, speed: f64, heading: f64, dt: f64) -> DVec2 {
        self.since += dt;
        if self.since >= OVER {
            let yaw_rate = crowd::angle_diff(self.heading, heading).to_radians() / self.since;
            let raw = DVec2::new(speed * yaw_rate, (speed - self.speed) / self.since);
            self.measured = raw.clamp(DVec2::splat(-MOST), DVec2::splat(MOST));
            (self.speed, self.heading, self.since) = (speed, heading, 0.0);
        }
        self.accel += (self.measured - self.accel) * (1.0 - (-dt / EASE).exp());
        self.accel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bus that brakes evenly in steps of 1/50 s, seen 144 times a second: an even pull,
    /// however many of its steps fall between two pictures.
    #[test]
    fn even_braking_feels_even_whatever_the_frame_rate() {
        let dt = 1.0 / 144.0;
        let mut f = FloorFeel::new(15.0, 0.0);
        for i in 1..(5.0 / dt) as usize {
            let t = i as f64 * dt;
            let speed = 15.0 - 2.0 * (t * 50.0).floor() / 50.0;
            let a = f.step(speed, 0.0, dt);
            if t > 2.0 {
                assert!((a.y + 2.0).abs() < 0.3 && a.x == 0.0, "{t:.2} s: {a:?}");
            }
        }
    }

    /// A bend to the right pulls the floor to the right.
    #[test]
    fn a_bend_accelerates_the_floor_sideways() {
        let mut f = FloorFeel::new(10.0, 355.0);
        let mut a = DVec2::ZERO;
        for i in 1..180 {
            a = f.step(10.0, (355.0 + i as f64 / 60.0 * 10.0) % 360.0, 1.0 / 60.0);
        }
        assert!((a.x - 10.0 * 10f64.to_radians()).abs() < 0.05, "{a:?}");
    }
}
