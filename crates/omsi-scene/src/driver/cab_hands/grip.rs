//! How a hand closes on what it holds: each joint of each finger bends until the finger's skin
//! touches it. Everything is in the hand's own frame, the same for both hands (the right one is
//! its mirror image): x out of the palm, y along the fingers, z to the thumb's side, from the
//! middle of the wrist's far end.

use glam::{Affine3A, Mat3, Quat, Vec3};

/// The bones of `assets/hands/hand.glb`, in the order they are used here.
pub(super) const BONES: [&str; 17] = [
    "Hand", "Forearm", "Thumb0", "Thumb1", "Thumb2", "Index0", "Index1", "Index2", "Middle0",
    "Middle1", "Middle2", "Ring0", "Ring1", "Ring2", "Little0", "Little1", "Little2",
];
pub(super) const FOREARM: usize = 1;
const THUMB: usize = 2;
const FIRST_FINGER: usize = 5;

/// Where a bar lies across the palm, and how far the palm's skin is out there (m).
const ACROSS: Vec3 = Vec3::new(0.003, 0.088, -0.006);
/// Half the thickness of the thumb and the four fingers (m).
const HALF: [f32; 5] = [0.0085, 0.0078, 0.008, 0.0074, 0.0062];
/// How far each finger joint bends from the model's hand at rest (degrees).
const BENDS: [(f32, f32); 3] = [(-22.0, 75.0), (-12.0, 85.0), (-12.0, 50.0)];
/// The bends of a hand that holds nothing.
const LOOSE: [f32; 3] = [-6.0, 14.0, 10.0];

/// How much closer together the fingers are than the model's spread ones (of their angle to the
/// hand's length).
const TOGETHER: f32 = 0.65;

/// What the hand is at, in the hand's frame.
#[derive(Clone, Copy, Debug)]
pub(super) enum Held {
    /// A steering wheel's rim: its middle, its axis, its radius and its tube's.
    Rim {
        centre: Vec3,
        axis: Vec3,
        radius: f32,
        tube: f32,
    },
    /// A gear lever's knob.
    Knob { at: Vec3, radius: f32 },
}

impl Held {
    /// The point of its core nearest to `p`, and which way the core runs there.
    fn core(&self, p: Vec3) -> (Vec3, Vec3) {
        match *self {
            Held::Rim {
                centre,
                axis,
                radius,
                ..
            } => {
                let d = p - centre;
                let out = (d - axis * axis.dot(d)).normalize_or(axis.any_orthonormal_vector());
                (centre + out * radius, axis.cross(out))
            }
            Held::Knob { at, .. } => (at, Vec3::Y),
        }
    }

    /// The same hold, but for a movement no finger would show.
    pub(super) fn same(&self, other: &Held) -> bool {
        const NEAR: f32 = 1e-4;
        match (*self, *other) {
            (
                Held::Rim {
                    centre,
                    axis,
                    radius,
                    tube,
                },
                Held::Rim {
                    centre: c,
                    axis: a,
                    radius: r,
                    tube: t,
                },
            ) => {
                centre.abs_diff_eq(c, NEAR) && axis.abs_diff_eq(a, NEAR) && radius == r && tube == t
            }
            (Held::Knob { at, radius }, Held::Knob { at: a, radius: r }) => {
                at.abs_diff_eq(a, NEAR) && radius == r
            }
            _ => false,
        }
    }

    fn thick(&self) -> f32 {
        match *self {
            Held::Rim { tube, .. } => tube,
            Held::Knob { radius, .. } => radius,
        }
    }

    fn gap(&self, p: Vec3) -> f32 {
        (p - self.core(p).0).length() - self.thick()
    }
}

/// The wrist joint, and where the middle of a bar of radius `tube` lies in the hand.
pub(super) fn wrist() -> Vec3 {
    Vec3::new(0.0, -0.0272, 0.0)
}

pub(super) fn bar_at(tube: f32) -> Vec3 {
    ACROSS + Vec3::X * tube
}

/// The hand's skeleton at rest: per finger (the thumb first) its three joints and its tip.
#[derive(Clone, Debug)]
pub(super) struct Skeleton {
    chains: [[Vec3; 4]; 5],
}

/// The bends of the fingers (radians; index to little) and where the thumb's tip goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bend {
    fingers: [[f32; 3]; 4],
    thumb: Vec3,
}

impl Bend {
    pub(super) fn towards(&mut self, to: &Bend, k: f32) {
        for (a, b) in self
            .fingers
            .iter_mut()
            .flatten()
            .zip(to.fingers.iter().flatten())
        {
            *a += (b - *a) * k;
        }
        self.thumb = self.thumb.lerp(to.thumb, k);
    }
}

fn about(pivot: Vec3, q: Quat) -> Affine3A {
    Affine3A::from_translation(pivot) * Affine3A::from_quat(q) * Affine3A::from_translation(-pivot)
}

impl Skeleton {
    /// From the joints (in the order of [`BONES`]) and the tips of the thumb and the fingers.
    pub(super) fn new(joints: &[Vec3; 17], tips: [Vec3; 5]) -> Skeleton {
        Skeleton {
            chains: std::array::from_fn(|f| {
                let j = THUMB + f * 3;
                [joints[j], joints[j + 1], joints[j + 2], tips[f]]
            }),
        }
    }

    /// The axis a finger bends about, towards the palm.
    fn hinge(c: &[Vec3; 4]) -> Vec3 {
        (c[2] - c[0]).cross(Vec3::X).normalize_or(-Vec3::Z)
    }

    /// A finger laid beside the next one, before it bends.
    fn gather(c: &[Vec3; 4]) -> Affine3A {
        let d = c[2] - c[0];
        about(c[0], Quat::from_rotation_x(-d.z.atan2(d.y) * TOGETHER))
    }

    /// The fingers closed on `held`.
    pub(super) fn close(&self, held: &Held) -> Bend {
        let fingers = std::array::from_fn(|f| {
            let c = &self.chains[f + 1];
            let (hinge, half) = (Self::hinge(c), HALF[f + 1]);
            let mut pose = Self::gather(c);
            std::array::from_fn(|k| {
                let (from, to) = (c[k], c[k + 1]);
                let clear = |deg: f32| {
                    let b = pose * about(from, Quat::from_axis_angle(hinge, deg.to_radians()));
                    [0.45, 0.7, 1.0]
                        .iter()
                        .map(|&s| held.gap(b.transform_point3(from.lerp(to, s))) - half)
                        .fold(f32::MAX, f32::min)
                };
                let (least, most) = BENDS[k];
                let (mut free, mut hit) = (least, None);
                let mut a = least;
                while a < most {
                    a = (a + 6.0).min(most);
                    if clear(a) < 0.0 {
                        hit = Some(a);
                        break;
                    }
                    free = a;
                }
                if let Some(mut h) = hit {
                    for _ in 0..5 {
                        let m = (free + h) * 0.5;
                        if clear(m) < 0.0 { h = m } else { free = m }
                    }
                }
                let bend = free.to_radians();
                pose = pose * about(from, Quat::from_axis_angle(hinge, bend));
                bend
            })
        });
        // the thumb along the near side, its pad on it
        let bar = bar_at(held.thick());
        let (core, run) = held.core(bar + Vec3::new(0.0, 0.006, 0.058));
        let side = Vec3::new(0.75, -0.65, 0.1);
        let side = (side - run * run.dot(side)).normalize_or(Vec3::X);
        Bend {
            fingers,
            thumb: core + side * (held.thick() + HALF[0]),
        }
    }

    /// A hand that holds nothing.
    pub(super) fn loose(&self) -> Bend {
        Bend {
            fingers: [LOOSE.map(f32::to_radians); 4],
            thumb: self.chains[0][3] + Vec3::new(0.012, 0.0, -0.004),
        }
    }

    /// The bones for `closed` with each digit (the thumb first) `open` so far (0..1), and each
    /// finger lifted by `lift` (radians). The forearm's is left alone.
    pub(super) fn bones(&self, closed: &Bend, open: [f32; 5], lift: [f32; 4]) -> [Affine3A; 17] {
        let loose = self.loose();
        let mut out = [Affine3A::IDENTITY; 17];
        for f in 0..4 {
            let c = &self.chains[f + 1];
            let hinge = Self::hinge(c);
            let mut pose = Self::gather(c);
            for k in 0..3 {
                let (a, b) = (closed.fingers[f][k], loose.fingers[f][k]);
                let bend = a + (b - a) * open[f + 1] - if k == 0 { lift[f] } else { 0.0 };
                pose = pose * about(c[k], Quat::from_axis_angle(hinge, bend));
                out[FIRST_FINGER + f * 3 + k] = pose;
            }
        }
        let to = closed.thumb.lerp(loose.thumb, open[0]);
        let mut chain = self.chains[0];
        let mut turns = [Quat::IDENTITY; 3];
        for _ in 0..6 {
            for k in [2, 1, 0] {
                let (a, b) = (chain[3] - chain[k], to - chain[k]);
                let share = [0.75, 0.6, 0.35][k];
                let q = Quat::from_rotation_arc(a.normalize_or(Vec3::Y), b.normalize_or(Vec3::Y));
                let q = Quat::IDENTITY.slerp(q, share);
                for j in k + 1..4 {
                    chain[j] = chain[k] + q * (chain[j] - chain[k]);
                }
                for t in &mut turns[k..] {
                    *t = (q * *t).normalize();
                }
            }
        }
        for k in 0..3 {
            out[THUMB + k] = Affine3A::from_translation(chain[k])
                * Affine3A::from_quat(turns[k])
                * Affine3A::from_translation(-self.chains[0][k]);
        }
        out
    }
}

/// The hand's frame in the frame of `dir` (wrist to knuckles) and `palm` (out of the palm), as
/// columns; the right hand's is a mirror image.
pub(super) fn frame(side: usize, dir: Vec3, palm: Vec3) -> Mat3 {
    let thumb = if side == 0 {
        palm.cross(dir)
    } else {
        dir.cross(palm)
    };
    Mat3::from_cols(palm, dir, thumb)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rim(tube: f32, tilt: f32) -> Held {
        let along = Vec3::new(0.0, tilt.sin(), tilt.cos());
        let to_centre = Vec3::new(0.3, -0.95, 0.0);
        let to_centre = (to_centre - along * along.dot(to_centre)).normalize();
        Held::Rim {
            centre: bar_at(tube) + to_centre * 0.22,
            axis: along.cross(to_centre).normalize(),
            radius: 0.22,
            tube,
        }
    }

    /// Whatever the rim's thickness and the way it lies, no finger goes into it and each one
    /// touches it.
    #[test]
    fn the_fingers_touch_the_rim_and_stay_out_of_it() {
        let skeleton = super::super::model().skeleton.clone();
        for tube in [0.011, 0.015, 0.02, 0.026] {
            for tilt in [-0.35f32, 0.0, 0.35] {
                let held = rim(tube, tilt);
                let bend = skeleton.close(&held);
                let bones = skeleton.bones(&bend, [0.0; 5], [0.0; 4]);
                for f in 0..4 {
                    let c = &skeleton.chains[f + 1];
                    let mut nearest = f32::MAX;
                    for k in 0..3 {
                        let b = bones[FIRST_FINGER + f * 3 + k];
                        for s in [0.45, 0.7, 1.0] {
                            let p = b.transform_point3(c[k].lerp(c[k + 1], s));
                            nearest = nearest.min(held.gap(p) - HALF[f + 1]);
                        }
                    }
                    assert!(
                        (-0.003..0.004).contains(&nearest),
                        "tube {tube} tilt {tilt} finger {f}: {nearest}"
                    );
                }
                let tip = bones[THUMB + 2].transform_point3(skeleton.chains[0][3]);
                let off = held.gap(tip) - HALF[0];
                assert!(off.abs() < 0.006, "tube {tube} tilt {tilt} thumb: {off}");
            }
        }
    }

    #[test]
    fn a_hold_is_the_same_until_the_hand_moves_on_it() {
        let (held, knob) = (rim(0.015, 0.0), |x| Held::Knob {
            at: Vec3::X * x,
            radius: 0.02,
        });
        assert!(held.same(&rim(0.015, 0.00005)) && !held.same(&rim(0.015, 0.01)));
        assert!(!held.same(&rim(0.016, 0.0)) && !held.same(&knob(0.0)));
        assert!(knob(0.0).same(&knob(0.00005)) && !knob(0.0).same(&knob(0.001)));
    }

    #[test]
    fn the_right_hand_is_the_left_ones_mirror_image() {
        let (dir, palm) = (Vec3::Y, -Vec3::Z);
        assert!((frame(0, dir, palm).determinant() - 1.0).abs() < 1e-5);
        assert!((frame(1, dir, palm).determinant() + 1.0).abs() < 1e-5);
        // palms down, the thumbs point at each other
        assert!(frame(0, dir, palm).z_axis.x > 0.9 && frame(1, dir, palm).z_axis.x < -0.9);
    }
}
