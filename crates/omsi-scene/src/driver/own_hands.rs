//! The hands of the driver's own view put where the figure's would be.

use super::cab_hands::{CabHands, Hold, Paint, Place};
use super::lap::Lap;
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// The shoulder `side` of a driver with the eyes at `eye`, looking along `fwd`.
pub(super) fn shoulder(side: usize, eye: Vec3, fwd: Vec3) -> Vec3 {
    let out = fwd.cross(Vec3::Z) * if side == 1 { 1.0 } else { -1.0 };
    eye + out * SHOULDER.x + fwd * SHOULDER.y + Vec3::Z * SHOULDER.z
}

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

static AT_ONCE: AtomicBool = AtomicBool::new(false);

/// The driver's own hands are waited for where they are first shown (offscreen pictures).
pub fn wait_for_hands() {
    AT_ONCE.store(true, Ordering::Relaxed);
}

impl DriverFigure {
    /// Whether the hands of the driver's own view are there; the first time a worker is asked for
    /// their pictures.
    pub(super) fn own_hands_ready(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
    ) -> bool {
        if self.own_hands.is_some() {
            return true;
        }
        let (root, ty) = (&self.root, &self.ty);
        let paint = (self.hands_paint).get_or_insert_with(|| Paint::begin(root, ty));
        let paint = if AT_ONCE.load(Ordering::Relaxed) {
            paint.recv().ok()
        } else {
            paint.try_recv().ok()
        };
        if let Some(paint) = paint {
            self.hands_paint = None;
            self.own_hands = Some(CabHands::new(renderer, scene, v.position(), &paint));
        }
        self.own_hands.is_some()
    }

    /// Show the hands of the driver's own view, and the lap with the body shown, or not. They
    /// are given back when switched off in the settings.
    pub(super) fn show_own_hands(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        on: bool,
    ) {
        let lap = on && self.show_body_in_cab;
        if !self.show_hands_in_cab
            && let Some(h) = self.own_hands.take()
        {
            h.release(renderer, scene);
        }
        // (made again for another seat's height)
        let height = self.hip.z - self.floor.z;
        let other_seat = self.lap.as_ref().is_some_and(|l| l.height != height);
        if (!self.show_hands_in_cab || !self.show_body_in_cab || other_seat)
            && let Some(l) = self.lap.take()
        {
            l.release(renderer, scene);
        }
        if lap && self.lap.is_none() {
            self.lap = Some(Lap::new(self, renderer, scene, v.position()));
        }
        if self.at_own_hands != on {
            self.at_own_hands = on;
            // (posed at once, not where they were when last seen)
            self.hands_owed = 1.0;
            // (its fists would shade the hands seen at the same place)
            for (_, inst) in &self.meshes {
                renderer.set_casts_shadow(scene, *inst, !on);
            }
        }
        if let Some(h) = &mut self.own_hands {
            h.show(renderer, scene, on);
        }
        if let Some(l) = &mut self.lap {
            l.show(renderer, scene, lap);
        }
    }

    pub(super) fn hide_own_hands(&mut self, renderer: &Renderer, scene: &mut Scene) {
        if let Some(h) = &mut self.own_hands {
            h.show(renderer, scene, false);
        }
        if let Some(l) = &mut self.lap {
            l.show(renderer, scene, false);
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
            let waved = if k == waving {
                self.wave.fingers()
            } else {
                [0.0; 5]
            };
            for (o, w) in open.iter_mut().zip(waved) {
                *o = o.max(shifting).max(w);
            }
            let at = self.to_person(t.tubes[k]);
            let (dir, palm) = t.frames[k];
            let (dir, palm) = (self.turn_to_person(dir), self.turn_to_person(palm));
            let from = shoulder(k, eye, Vec3::Y);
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
