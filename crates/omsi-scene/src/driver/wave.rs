//! The driver's wave to another driver (#1920): a hand off the rim, up in a bow with its fingers
//! loose, a word of greeting with it and the head, and back to the rim.

use super::{DriverFigure, frame_quat, smooth};
use glam::{Vec2, Vec3};

/// The hand's way up and back (s): it comes down slower than it went up.
const RAISE: f32 = 0.48;
const BACK: f32 = 0.62;
/// The hand turns this much later than it moves (s), and each finger opens after the one before.
const TURN_LAG: f32 = 0.07;
const FINGER_LAG: f32 = 0.03;
/// How often the hand goes to and fro a second, how far the forearm swings about the elbow and
/// the hand about the wrist with it (radians), and how much later the hand does (radians).
const BEAT: f32 = 1.75;
const SWING: f32 = 0.13;
const TIP: f32 = 0.24;
const TIP_LAG: f32 = 0.7;
const FOREARM: f32 = 0.27;
/// How far from the straight way up the hand's path bows: back, out and up (m).
const BOW: Vec3 = Vec3::new(-0.05, 0.05, 0.03);
/// How far each finger is open, held up: loose, not spread flat.
const LOOSE: [f32; 5] = [0.85, 0.88, 0.95, 0.9, 0.8];
/// How far the head dips with it (degrees).
const NOD: f32 = 9.0;

/// One of the ways a driver greets.
struct Way {
    /// How long the hand is up (s) and how much of the to and fro there is in it.
    held: f32,
    swing: f32,
    /// Where the wrist is held, from the shoulder: ahead, out to the hand's side and up.
    at: Vec3,
}

/// A wave, a hand just raised, and one lifted a little over the rim.
const WAYS: [Way; 3] = [
    Way {
        held: 1.15,
        swing: 1.0,
        at: Vec3::new(0.34, 0.12, 0.03),
    },
    Way {
        held: 0.75,
        swing: 0.25,
        at: Vec3::new(0.36, 0.1, 0.0),
    },
    Way {
        held: 0.55,
        swing: 0.45,
        at: Vec3::new(0.42, 0.07, -0.1),
    },
];

/// A wave under way.
#[derive(Clone, Copy, Default)]
pub(super) struct Wave {
    /// The seconds since it began (before zero: about to), None without one.
    t: Option<f32>,
    way: usize,
    /// Where the head turns to (degrees to the right).
    look: f32,
}

impl Wave {
    /// Wave in `delay` seconds. One already under way goes on as it is.
    pub fn start(&mut self, delay: f32, way: u32, look: f32) {
        if self.t.is_none() {
            *self = Wave {
                t: Some(-delay.max(0.0)),
                way: way as usize % WAYS.len(),
                look,
            };
        }
    }

    fn length(&self) -> f32 {
        RAISE + WAYS[self.way].held + BACK
    }

    pub fn advance(&mut self, dt: f32) {
        let length = self.length();
        self.t = (self.t.map(|t| t + dt.max(0.0))).filter(|t| *t < length);
    }

    /// Up and back again (0..1, eased), `lag` seconds behind the hand and there as soon as it.
    fn eased(&self, lag: f32) -> f32 {
        let t = self.t.unwrap_or(0.0);
        let up = (t - lag) / (RAISE - lag);
        smooth(up.min((self.length() - t) / BACK).clamp(0.0, 1.0))
    }

    /// How far the hand is off the rim and up (0..1, eased).
    pub fn raised(&self) -> f32 {
        self.eased(0.0)
    }

    /// How far each finger is open, the thumb first.
    pub fn fingers(&self) -> [f32; 5] {
        std::array::from_fn(|f| LOOSE[f] * self.eased(f as f32 * FINGER_LAG))
    }

    /// Where the head turns meanwhile: to the right and up (degrees).
    pub fn look(&self) -> Vec2 {
        let nod = smooth(1.0 - ((self.t.unwrap_or(0.0) - RAISE) / 0.4).abs());
        Vec2::new(self.look * self.raised(), -NOD * nod)
    }

    /// The forearm's and the hand's turn to the side now (radians).
    fn swing(&self) -> (f32, f32) {
        let way = &WAYS[self.way];
        let t = self.t.unwrap_or(0.0) - RAISE * 0.8;
        if t <= 0.0 {
            return (0.0, 0.0);
        }
        // (less and less of it)
        let dies = (1.0 - t / (way.held + RAISE * 0.2 + BACK * 0.5)).clamp(0.0, 1.0);
        let much = way.swing * smooth(t / 0.2) * dies.sqrt();
        let beat = t * BEAT * std::f32::consts::TAU;
        (
            SWING * much * beat.sin(),
            TIP * much * (beat - TIP_LAG).sin(),
        )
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
        let to = |v: Vec3| fwd * v.x + out * v.y + Vec3::Z * v.z;
        let (arm, hand) = self.swing();
        let held = shoulder + to(WAYS[self.way].at) + out * (FOREARM * arm.sin());
        // the fingers up and leaning a little ahead and out, the palm to whom it is for
        let (sin, cos) = (arm + hand + 0.1).sin_cos();
        let up = (Vec3::Z * cos + out * sin + fwd * 0.2).normalize();
        let (s, c) = self.look.to_radians().sin_cos();
        let ahead = fwd * c + fwd.cross(Vec3::Z) * s;
        let ahead = (ahead - up * up.dot(ahead)).normalize_or(fwd);
        let turned = frame_quat(dir, palm)
            .slerp(frame_quat(up, ahead), self.eased(TURN_LAG))
            .normalize();
        let bow = to(BOW) * (4.0 * e * (1.0 - e));
        (at.lerp(held, e) + bow, turned * Vec3::X, turned * Vec3::Y)
    }
}

impl DriverFigure {
    /// Wave to another driver in `delay` seconds, in one of the ways there are (`way`), the head
    /// turned `look` degrees to the right.
    pub fn wave(&mut self, delay: f32, way: u32, look: f32) {
        self.wave.start(delay, way, look);
    }

    pub fn waving(&self) -> bool {
        self.wave.raised() > 0.0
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
        for way in 0..WAYS.len() as u32 {
            let mut w = Wave::default();
            assert_eq!(hand(&w), RIM);
            w.start(0.0, way, -15.0);
            let (mut last, mut highest) = (RIM, 0.0f32);
            for _ in 0..200 {
                w.advance(1.0 / 60.0);
                let (at, dir, palm) = hand(&w);
                assert!((at - last.0).length() < 0.05, "a jump to {at}");
                assert!(dir.angle_between(last.1) < 0.2, "a jerk to {dir}");
                assert!(dir.is_normalized() && palm.is_normalized());
                assert!(dir.dot(palm).abs() < 1e-3);
                assert!((at - SHOULDER).length() < 0.6, "out of reach: {at}");
                highest = highest.max(at.z);
                last = (at, dir, palm);
            }
            assert!(highest > RIM.0.z + 0.04, "way {way} came up to {highest}");
            assert_eq!(hand(&w), RIM, "and back to the rim");
        }
    }

    #[test]
    fn held_up_the_palm_faces_ahead_and_the_fingers_up() {
        let mut w = Wave::default();
        w.start(0.0, 1, 0.0);
        w.advance(RAISE + 0.01);
        let (_, dir, palm) = hand(&w);
        assert!(dir.z > 0.9, "{dir}");
        assert!(palm.y > 0.9, "{palm}");
        assert!(w.fingers().iter().all(|o| (0.4..0.96).contains(o)));
        assert!(w.look().y < -5.0, "a nod with it");
    }

    #[test]
    fn a_wave_to_come_leaves_the_hand_on_the_rim() {
        let mut w = Wave::default();
        w.start(0.5, 0, 10.0);
        w.advance(0.4);
        assert_eq!(hand(&w), RIM);
        assert_eq!(w.fingers(), [0.0; 5]);
        w.start(0.0, 0, 0.0);
        w.advance(0.3);
        assert!(w.raised() > 0.0, "begun when it was due");
    }
}
