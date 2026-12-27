//! The driver's wave to another driver (#1920): a hand off the rim, held up open and moved to
//! and fro, and back to the rim.

use super::{DriverFigure, frame_quat, smooth};
use glam::Vec3;

/// The hand's way up and down, and how long it is held up (s).
const RAISE: f32 = 0.4;
const HELD: f32 = 1.4;
const LENGTH: f32 = RAISE + HELD + RAISE;
/// How far the hand turns to either side (radians) and how often a second.
const SWING: f32 = 0.35;
const BEAT: f32 = 1.8;
/// Where the wrist is held, from the shoulder: ahead, out to the hand's side and up. Bent
/// arms: the driver does not lean out for it.
const AHEAD: f32 = 0.33;
const OUT: f32 = 0.10;
const UP: f32 = 0.12;

/// A wave under way: the seconds since it began (before zero: about to), None without one.
#[derive(Clone, Copy, Default)]
pub(super) struct Wave(Option<f32>);

impl Wave {
    /// Wave in `delay` seconds. One already under way goes on as it is.
    pub fn start(&mut self, delay: f32) {
        if self.0.is_none() {
            self.0 = Some(-delay.max(0.0));
        }
    }

    pub fn advance(&mut self, dt: f32) {
        self.0 = self.0.map(|t| t + dt.max(0.0)).filter(|t| *t < LENGTH);
    }

    /// How far the hand is off the rim and up (0..1, eased).
    pub fn raised(&self) -> f32 {
        let t = self.0.unwrap_or(0.0);
        smooth((t / RAISE).min((LENGTH - t) / RAISE).clamp(0.0, 1.0))
    }

    /// The hand's turn to the side now (radians).
    fn swing(&self) -> f32 {
        let t = (self.0.unwrap_or(0.0) - RAISE).max(0.0);
        SWING * (t * BEAT * std::f32::consts::TAU).sin() * self.raised()
    }

    /// Hand `k` (0 left, 1 right) on its way from the rim, held there at `at` in the frame
    /// `dir` (wrist to knuckles) and `palm`, to the wave and back. `shoulder` and `fwd` as the
    /// driver sits.
    pub fn carry(
        &self,
        k: usize,
        shoulder: Vec3,
        fwd: Vec3,
        (at, dir, palm): (Vec3, Vec3, Vec3),
    ) -> (Vec3, Vec3, Vec3) {
        let e = self.raised();
        if e <= 0.0 {
            return (at, dir, palm);
        }
        let out = fwd.cross(Vec3::Z) * if k == 1 { 1.0 } else { -1.0 };
        let (sin, cos) = self.swing().sin_cos();
        // the fingers up, the palm to the windscreen
        let up = Vec3::Z * cos + out * sin;
        let held = shoulder + fwd * AHEAD + out * (OUT + 0.12 * sin) + Vec3::Z * UP;
        let turned = frame_quat(dir, palm)
            .slerp(frame_quat(up, fwd), e)
            .normalize();
        (at.lerp(held, e), turned * Vec3::X, turned * Vec3::Y)
    }
}

impl DriverFigure {
    /// Wave to another driver in `delay` seconds.
    pub fn wave(&mut self, delay: f32) {
        self.wave.start(delay);
    }

    /// The hand the driver waves with: not the one that works the gear lever.
    pub(super) fn waving_hand(&self) -> usize {
        match &self.shifter {
            Some(sh) => 1 - sh.hand,
            None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIM: (Vec3, Vec3, Vec3) = (Vec3::new(-0.2, 0.45, 0.9), Vec3::Y, Vec3::NEG_Z);
    const SHOULDER: Vec3 = Vec3::new(-0.14, 0.0, 1.05);

    fn hand(w: &Wave) -> (Vec3, Vec3, Vec3) {
        w.carry(0, SHOULDER, Vec3::Y, RIM)
    }

    #[test]
    fn the_hand_leaves_the_rim_and_comes_back_without_a_jump() {
        let mut w = Wave::default();
        assert_eq!(hand(&w), RIM);
        w.start(0.0);
        let (mut last, mut highest) = (RIM.0, 0.0f32);
        for _ in 0..200 {
            w.advance(1.0 / 60.0);
            let (at, dir, palm) = hand(&w);
            assert!((at - last).length() < 0.05, "a jump from {last} to {at}");
            assert!(dir.is_normalized() && palm.is_normalized());
            assert!((at - SHOULDER).length() < 0.6, "out of reach: {at}");
            highest = highest.max(at.z);
            last = at;
        }
        assert!(highest > SHOULDER.z, "the hand came up over the shoulder");
        assert_eq!(hand(&w), RIM, "and back to the rim");
    }

    #[test]
    fn held_up_the_palm_faces_ahead_and_the_fingers_up() {
        let mut w = Wave::default();
        w.start(0.0);
        w.advance(RAISE + 0.01);
        let (_, dir, palm) = hand(&w);
        assert!(dir.z > 0.9, "{dir}");
        assert!(palm.y > 0.9, "{palm}");
    }

    #[test]
    fn a_wave_to_come_leaves_the_hand_on_the_rim() {
        let mut w = Wave::default();
        w.start(0.5);
        w.advance(0.4);
        assert_eq!(hand(&w), RIM);
        w.start(0.0);
        w.advance(0.3);
        assert!(w.raised() > 0.0, "begun when it was due");
    }
}
