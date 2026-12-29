//! The hands of the driver's own view put where the figure's would be.

use super::cab_hands::{Hold, Place};
use super::*;

/// When a hand that moves along the rim takes hold of it again (of its way), and how long one
/// finger takes to open or close and waits for the one before it.
const TAKE_HOLD: f32 = 0.7;
const FINGER_TIME: f32 = 0.2;
const FINGER_LAG: f32 = 0.025;
/// The wheel turns faster than this (degrees/s): the hands are busy.
const MOVING: f32 = 4.0;

/// How far each finger is open (the thumb first) `t` (0..1) of the way to a new hold: they
/// open and close one after the other, not as one flap.
fn fingers_on_the_way(t: f32) -> [f32; 5] {
    std::array::from_fn(|f| {
        let lag = f as f32 * FINGER_LAG;
        let off = smooth((t - lag) / FINGER_TIME);
        let on = smooth((t - TAKE_HOLD - lag) / FINGER_TIME);
        off * (1.0 - on)
    })
}

/// The driver's own shoulders from the eyes (out to the side, ahead, up), and the arms' bones
/// (m): the figure leans over the wheel and its shoulders would be in the picture.
const SHOULDER: Vec3 = Vec3::new(0.2, -0.1, -0.27);
const ARM: [f32; 2] = [0.31, cab_hands::FORE];
/// Where the eyes are from the hips in a cab without a camera of its own (m).
const EYE_FROM_HIP: Vec3 = Vec3::new(0.0, 0.0, 0.68);

/// The shoulder and elbow of an arm from `shoulder` to `wrist` (person frame): the elbow down
/// and out, and the shoulder following what is too far for it.
fn arm(side: usize, shoulder: Vec3, wrist: Vec3) -> (Vec3, Vec3) {
    let out = if side == 1 { 1.0 } else { -1.0 };
    let way = (wrist - shoulder).normalize_or(Vec3::Y);
    let far = (wrist - shoulder).length();
    let d = far.clamp(0.2, (ARM[0] + ARM[1]) * 0.985);
    let shoulder = wrist - way * far.min(d);
    let along = (d * d + ARM[0] * ARM[0] - ARM[1] * ARM[1]) / (2.0 * d);
    let off = (ARM[0] * ARM[0] - along * along).max(0.0).sqrt();
    let pole = Vec3::new(0.55 * out, -0.1, -1.0);
    let pole = (pole - way * way.dot(pole)).normalize_or(-Vec3::Z);
    (shoulder, shoulder + way * along + pole * off)
}

impl DriverFigure {
    pub(super) fn show_own_hands(&mut self, renderer: &Renderer, scene: &mut Scene, on: bool) {
        if self.at_own_hands != on {
            self.at_own_hands = on;
            self.settled &= !self.original_pose;
            self.grip_fix = [Vec3::ZERO; 2];
        }
        if let Some(h) = &mut self.own_hands {
            h.show(renderer, scene, on);
        }
    }

    /// Put the hands of the driver's own view where `t` has them.
    pub(super) fn pose_own_hands(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        t: &Targets,
        dt: f32,
    ) {
        let (Some(w), Some(mut hands)) = (self.wheel.as_ref(), self.own_hands.take()) else {
            return;
        };
        let (_, centre, axis, _, _) = Self::wheel_frame(w, v);
        let rim = Hold::Rim {
            centre: self.to_person(centre),
            axis: self.turn_to_person(axis),
            radius: w.radius,
            tube: w.tube,
        };
        let h = self.heading.to_radians();
        let lever = self.lever_target(v, Vec3::new(h.sin(), h.cos(), 0.0));
        let waving = self.waving_hand();
        let eye = self.to_person(self.eye.unwrap_or(self.hip + EYE_FROM_HIP));
        let places = [0, 1].map(|k| {
            let mut open = self.hands[k]
                .mv
                .map_or([0.0; 5], |m| fingers_on_the_way(m.t));
            let shifting = (self.shift_open(k) / 0.45 * 1.6).min(1.0);
            let raised = if k == waving { self.wave.raised() } else { 0.0 };
            for o in &mut open {
                *o = o.max(shifting).max(raised);
            }
            let at = self.to_person(t.tubes[k]);
            let (dir, palm) = t.frames[k];
            let (dir, palm) = (self.turn_to_person(dir), self.turn_to_person(palm));
            let out = if k == 1 { 1.0 } else { -1.0 };
            let from = eye + SHOULDER * Vec3::new(out, 1.0, 1.0);
            let wrist = cab_hands::wrist_of(k, at, dir, palm, w.tube);
            let (shoulder, elbow) = arm(k, from, wrist);
            Place {
                at,
                dir,
                palm,
                open,
                hold: match lever {
                    Some((side, e, knob, _, _)) if side == k && e > 0.5 => {
                        Hold::Knob(self.to_person(knob))
                    }
                    _ => rim,
                },
                elbow,
                shoulder,
            }
        });
        // (the next frame's hands lie as these forearms come to them)
        self.keep_elbows(&places.map(|p| p.elbow));
        hands.pose(renderer, scene, &places, self.rate.abs() > MOVING, dt);
        self.own_hands = Some(hands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arm_keeps_its_length_and_its_elbow_hangs() {
        for wrist in [Vec3::new(-0.2, 0.4, 0.0), Vec3::new(-0.2, 0.9, 0.1)] {
            let (shoulder, elbow) = arm(0, Vec3::new(-0.2, 0.0, 0.2), wrist);
            assert!((shoulder.distance(elbow) - ARM[0]).abs() < 1e-3);
            assert!((elbow.distance(wrist) - ARM[1]).abs() < 1e-3);
            assert!(elbow.z < shoulder.z.max(wrist.z) && elbow.x <= -0.2);
        }
    }

    #[test]
    fn a_hand_on_its_way_opens_and_is_closed_at_both_ends() {
        assert_eq!(fingers_on_the_way(0.0), [0.0; 5]);
        assert!(fingers_on_the_way(0.5).iter().all(|o| *o > 0.99));
        assert!(fingers_on_the_way(1.0).iter().all(|o| *o < 0.01));
        let landing = fingers_on_the_way(0.8);
        assert!(landing.windows(2).all(|w| w[0] <= w[1]), "{landing:?}");
    }
}
