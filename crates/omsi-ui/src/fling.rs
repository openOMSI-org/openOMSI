//! A list a finger let go of while it moved runs on and slows down.

use std::collections::VecDeque;
use std::time::Instant;

/// Lines per second below which it stands still.
const STILL: f32 = 0.5;
/// How long before the finger's last movement its speed is taken from (s).
const SPAN: f32 = 0.05;

#[derive(Default)]
pub struct Fling {
    speed: f32,
    /// When the finger came down and moved, and by how many lines.
    moves: VecDeque<(Instant, f32)>,
}

impl Fling {
    /// The finger came down: whatever runs stops under it.
    pub fn hold(&mut self, now: Instant) {
        self.speed = 0.0;
        self.moves.clear();
        self.moves.push_back((now, 0.0));
    }

    /// The finger moved the list by `lines`.
    pub fn drag(&mut self, lines: f32, now: Instant) {
        self.moves.push_back((now, lines));
        if self.moves.len() > 64 {
            self.moves.pop_front();
        }
    }

    pub fn let_go(&mut self, now: Instant) {
        let moves = std::mem::take(&mut self.moves);
        let Some(&(last, _)) = moves.back() else {
            return;
        };
        // (a slow frame hands over all its movements at once: at least one frame back)
        let before = |t: Instant| (last - t).as_secs_f32() >= SPAN;
        let from = moves.iter().rposition(|m| before(m.0)).unwrap_or(0);
        let span = (last - moves[from].0).as_secs_f32();
        let rested = (now - last).as_secs_f32() > span.clamp(SPAN, 0.2) * 1.3;
        if !rested && span > 0.0 {
            let lines: f32 = moves.iter().skip(from + 1).map(|m| m.1).sum();
            self.speed = lines / span.max(0.016);
        }
    }

    /// The lines it runs on in this frame.
    pub fn step(&mut self, dt: f32) -> f32 {
        let lines = self.speed * dt;
        self.speed *= (-dt / 0.3).exp();
        if self.speed.abs() < STILL {
            self.speed = 0.0;
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// 30 lines a second for 100 ms, handed over `frame_ms` apart.
    fn dragged(frame_ms: u64, rest_ms: u64) -> Fling {
        let start = Instant::now();
        let mut f = Fling::default();
        f.hold(start);
        for ms in (10..=100).step_by(10) {
            let seen = u64::div_ceil(ms, frame_ms) * frame_ms;
            f.drag(0.3, start + Duration::from_millis(seen));
        }
        let up = u64::div_ceil(100, frame_ms) * frame_ms + rest_ms;
        f.let_go(start + Duration::from_millis(up));
        f
    }

    #[test]
    fn a_list_let_go_in_motion_runs_on_and_comes_to_rest() {
        for (frame, rest) in [(10, 5), (16, 16), (50, 50), (100, 100)] {
            let mut f = dragged(frame, rest);
            let first = f.step(0.016);
            assert!((0.3..0.7).contains(&first), "{frame} ms: {first}");
            let on: f32 = (0..400).map(|_| f.step(0.016)).sum();
            assert!((5.0..15.0).contains(&on), "{frame} ms: {on}");
            assert_eq!(f.step(0.016), 0.0);
        }
    }

    #[test]
    fn a_finger_that_rested_or_comes_down_again_stops_it() {
        assert_eq!(dragged(10, 200).step(0.016), 0.0);
        let mut f = dragged(10, 5);
        f.hold(Instant::now());
        assert_eq!(f.step(0.016), 0.0);
    }
}
