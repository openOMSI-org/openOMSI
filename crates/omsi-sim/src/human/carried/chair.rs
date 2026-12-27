//! How somebody drives their wheelchair: both hands push the rims forward, the body going
//! with the push, and come back over them for the next; round a corner each wheel is pushed
//! at its own pace, on the spot one forward and one back. Standing for a while, the hands go
//! to the lap.

use super::{RIM_R, RIM_X, WHEEL_Y, WHEEL_Z};
use crate::human::smoothstep;
use glam::Vec3;
use std::f32::consts::PI;

/// The way over the ground from one push to the next (m), and the share of it pushed.
const STROKE: f32 = 0.95;
const PUSHED: f32 = 0.42;
/// Where on the rim a push begins and ends (degrees from its top, forward).
const FROM: f32 = -28.0;
const TO: f32 = 42.0;
/// Where they rest on it (degrees).
const REST: f32 = 8.0;
/// How long the hands stay on the rims once the chair stands (s).
const STAYS: f32 = 1.6;

/// The rider's arms and body between two frames.
#[derive(Default)]
pub(in crate::human) struct Drive {
    /// Where each hand is in its stroke (0 … 1, pushing up to `PUSHED`) and how fast its
    /// wheel rolls (m/s, smoothed).
    stroke: [f32; 2],
    wheel: [f32; 2],
    /// Which way the chair faced last (degrees), how long it has stood (s), and how far the
    /// hands are on the rims (0 the lap … 1).
    faced: Option<f64>,
    stood: f32,
    hands: f32,
    /// How far they are pushing rather than resting on the rims (0 … 1).
    pushes: f32,
}

impl Drive {
    /// `dt` seconds on: rolling at `speed` (m/s), facing `heading` (degrees, clockwise).
    pub(in crate::human) fn roll(&mut self, speed: f32, heading: f64, dt: f32) {
        let dt = dt.clamp(1e-3, 0.25);
        let turned = match self.faced.replace(heading) {
            Some(was) => (heading - was + 540.0).rem_euclid(360.0) - 180.0,
            None => {
                self.hands = 1.0;
                0.0
            }
        } as f32;
        let turn = (turned.to_radians() / dt).clamp(-2.5, 2.5) * RIM_X;
        let k = 1.0 - (-dt / 0.15).exp();
        for (wheel, side) in self.wheel.iter_mut().zip([1.0, -1.0]) {
            *wheel += (speed + turn * side - *wheel) * k;
        }
        for (at, wheel) in self.stroke.iter_mut().zip(self.wheel) {
            *at = (*at + wheel * dt / STROKE).rem_euclid(1.0);
        }
        // (straight on, both hands push together)
        let apart = (self.stroke[1] - self.stroke[0] + 1.5).rem_euclid(1.0) - 0.5;
        let straight = 1.0 - (turn.abs() / 0.1).min(1.0);
        let catch = apart * 0.5 * (1.0 - (-dt / 0.5).exp()) * straight * self.rolls();
        self.stroke[0] = (self.stroke[0] + catch).rem_euclid(1.0);
        self.stroke[1] = (self.stroke[1] - catch).rem_euclid(1.0);
        if self.pushes <= 0.0 {
            // (setting off, the first push goes on from where the hands rest)
            self.stroke = [PUSHED * (REST - FROM) / (TO - FROM); 2];
        }
        let step = dt / 0.4;
        self.pushes += (self.rolls() - self.pushes).clamp(-step, step);
        if self.rolls() > 0.2 {
            self.stood = 0.0;
        } else {
            self.stood += dt;
        }
        let (to, takes) = if self.stood < STAYS {
            (1.0, 0.35)
        } else {
            (0.0, 0.9)
        };
        let step = dt / takes;
        self.hands += (to - self.hands).clamp(-step, step);
    }

    /// How much the chair is under way (0 … 1).
    fn rolls(&self) -> f32 {
        let fast = self.wheel[0].abs().max(self.wheel[1].abs());
        smoothstep(0.05, 0.35, fast)
    }

    /// How far the hands are on the rims.
    pub(in crate::human) fn hands(&self) -> f32 {
        smoothstep(0.0, 1.0, self.hands)
    }

    /// How far the body bends into the push (radians).
    pub(in crate::human) fn bow(&self) -> f32 {
        let push = |at: f32| {
            // (down with the push, up again while the hands come back)
            let up = 1.0 - smoothstep(PUSHED, 0.95, at);
            smoothstep(0.0, PUSHED * 0.9, at) * up
        };
        let both = (push(self.stroke[0]) + push(self.stroke[1])) * 0.5;
        (8.0 * self.hands() + 13.0 * both * self.pushes).to_radians()
    }

    /// Where the wrist of `side` (0 left, 1 right) goes for its hand to be on its rim, from
    /// the floor under the middle of the seat.
    pub(in crate::human) fn wrist(&self, side: usize) -> Vec3 {
        let out = if side == 0 { -1.0 } else { 1.0 };
        let at = self.stroke[side];
        // pushing, the hand stays on its spot of the rim; coming back it swings out and over
        let (along, off) = if at < PUSHED {
            (at / PUSHED, 0.0)
        } else {
            let back = (at - PUSHED) / (1.0 - PUSHED);
            (1.0 - smoothstep(0.0, 1.0, back), (PI * back).sin())
        };
        let off = off * self.pushes;
        let deg = REST + (FROM + (TO - FROM) * along - REST) * self.pushes;
        let a = deg.to_radians();
        let r = RIM_R + 0.035 * off;
        // (the arm comes down from inside, the wrist over the hand)
        Vec3::new(
            out * (RIM_X - 0.02 + 0.06 * off),
            WHEEL_Y + a.sin() * r - 0.02,
            WHEEL_Z + a.cos() * r + 0.105,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn rolled(speed: f32, turn: f64, secs: f32) -> Drive {
        let mut d = Drive::default();
        for i in 0..(secs / DT) as usize {
            d.roll(speed, turn * (i as f64 * DT as f64), DT);
        }
        d
    }

    /// While it is pushed the rim goes with the ground: the hand slips neither way by much.
    #[test]
    fn the_hand_goes_with_the_rim() {
        let mut d = rolled(0.9, 0.0, 4.0);
        let mut last: Option<Vec3> = None;
        let (mut hand, mut ground) = (0.0, 0.0);
        for i in 0..240 {
            d.roll(0.9, 0.0, DT);
            let now = d.wrist(1);
            if let (Some(was), true) = (last, (0.02..PUSHED - 0.02).contains(&d.stroke[1])) {
                assert!(now.y > was.y, "{i}: back while pushing");
                hand += (now - was).length();
                ground += 0.9 * DT * RIM_R / WHEEL_Z;
            }
            last = Some(now);
        }
        assert!((hand / ground - 1.0).abs() < 0.2, "{hand} over {ground}");
    }

    /// No hand jumps, starting, turning on the spot and stopping; standing, they go to the
    /// lap; and both push together after a bend.
    #[test]
    fn the_hands_move_softly_and_rest() {
        let mut d = Drive::default();
        let (mut heading, mut last): (f64, Option<[Vec3; 2]>) = (0.0, None);
        for i in 0..60 * 16 {
            let t = i as f32 * DT;
            let speed = if (1.0..8.0).contains(&t) { 0.8 } else { 0.0 };
            if (4.0..6.0).contains(&t) || (8.0..9.0).contains(&t) {
                heading += 45.0 * DT as f64;
            }
            d.roll(speed, heading, DT);
            let now = [d.wrist(0), d.wrist(1)];
            if let Some(was) = last {
                for s in 0..2 {
                    let v = (now[s] - was[s]).length() / DT;
                    assert!(v < 2.2, "{t} s, hand {s}: {v} m/s");
                }
            }
            if (7.5..7.9).contains(&t) {
                assert!((now[0].y - now[1].y).abs() < 0.12, "{t}: {now:?}");
            }
            last = Some(now);
        }
        assert_eq!(d.hands(), 0.0);
        assert!(d.bow().abs() < 1e-4);
    }

    /// On the spot, clockwise: the left wheel forward, the right one back.
    #[test]
    fn turning_on_the_spot_drives_the_wheels_apart() {
        let d = rolled(0.0, 60.0, 1.0);
        assert!(d.wheel[0] > 0.2 && d.wheel[1] < -0.2, "{:?}", d.wheel);
        assert!(d.hands() > 0.9);
    }
}
