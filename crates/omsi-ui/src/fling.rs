//! A list a finger let go of while it moved runs on and slows down.

use std::time::Instant;

/// Lines per second below which it stands still.
const STILL: f32 = 0.5;
/// How long a finger may rest before it lifts and the list still runs on (s).
const REST: f32 = 0.06;

#[derive(Default)]
pub struct Fling {
    speed: f32,
    last: Option<Instant>,
    running: bool,
}

impl Fling {
    /// The finger came down: whatever runs stops under it.
    pub fn hold(&mut self) {
        *self = Fling::default();
    }

    /// The finger moved the list by `lines`.
    pub fn drag(&mut self, lines: f32, now: Instant) {
        if let Some(last) = self.last {
            let dt = (now - last).as_secs_f32();
            let speed = lines / dt.max(0.004);
            let k = (dt / 0.03).clamp(0.2, 1.0);
            self.speed += (speed - self.speed) * k;
        }
        self.last = Some(now);
    }

    pub fn let_go(&mut self, now: Instant) {
        let moving = |t: Instant| (now - t).as_secs_f32() < REST;
        self.running = self.last.is_some_and(moving);
    }

    /// The lines it runs on in this frame.
    pub fn step(&mut self, dt: f32) -> f32 {
        if !self.running {
            return 0.0;
        }
        let lines = self.speed * dt;
        self.speed *= (-dt / 0.3).exp();
        self.running = self.speed.abs() > STILL;
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn dragged(rest_ms: u64) -> Fling {
        let start = Instant::now();
        let mut f = Fling::default();
        for k in 0..6 {
            f.drag(0.5, start + Duration::from_millis(k * 16));
        }
        f.let_go(start + Duration::from_millis(80 + rest_ms));
        f
    }

    #[test]
    fn a_list_let_go_in_motion_runs_on_and_comes_to_rest() {
        let mut f = dragged(5);
        let first = f.step(0.016);
        assert!((0.2..0.8).contains(&first), "{first}");
        let rest: f32 = (0..400).map(|_| f.step(0.016)).sum();
        assert!((4.0..15.0).contains(&rest), "{rest}");
        assert_eq!(f.step(0.016), 0.0);
    }

    #[test]
    fn a_finger_that_rested_or_comes_down_again_stops_it() {
        assert_eq!(dragged(200).step(0.016), 0.0);
        let mut f = dragged(5);
        f.hold();
        assert_eq!(f.step(0.016), 0.0);
    }
}
