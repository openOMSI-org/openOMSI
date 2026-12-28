//! Hands that close on what they hold. OMSI's people have one stiff bone a hand: the fingers
//! (the four together, three joints) and the thumb get bones of their own, split off by where
//! they are in the mesh, and bend until they touch the thing that is held.

use super::rig::move_weight;
use super::*;
use glam::Mat3;

/// Where the knuckles and the two joints beyond them are (of the hand's length).
const JOINTS: [f32; 3] = [0.5, 0.745, 0.885];
/// How far each joint bends from the rest hand (degrees), and how far with nothing to touch.
const BENDS: [(f32, f32); 3] = [(-25.0, 80.0), (-20.0, 95.0), (-15.0, 65.0)];
const LOOSE: [f32; 3] = [20.0, 30.0, 20.0];

/// A hand of the rest pose, measured from the mesh. Its frame: x along the fingers, y out of
/// the palm, z to the thumb's side, from the wrist (m).
#[derive(Debug, Clone, Copy)]
pub struct Hand {
    axes: Mat3,
    /// The knuckles, the two finger joints and the fingertips, along and out of the palm.
    joints: [Vec2; 4],
    /// Half the fingers' thickness.
    half: f32,
    /// How far the palm's skin is out.
    palm: f32,
    thumb: [Vec3; 2],
    /// A hand modelled as a fist, or not found, stays as it is.
    bends: bool,
}

/// How a hand holds a thing: where its middle is and which way it lies across the palm (in
/// the plane of the bending fingers), and the fingers around it.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Hold {
    pub at: Vec2,
    pub along: Vec2,
    bend: [f32; 3],
    thumb: Vec3,
}

fn on_hand(inf: &Influence, side: usize) -> f32 {
    let ours = |s: usize| s == HAND[side] || s == THUMB[side] || FINGERS[side].contains(&s);
    (0..inf.n as usize)
        .filter(|&k| ours(inf.slot[k] as usize))
        .map(|k| inf.weight[k])
        .sum()
}

/// Whether a vertex belongs to the hand of `side`, its fingers included.
pub fn is_hand(inf: &Influence, side: usize) -> bool {
    on_hand(inf, side) > 0.5
}

/// The value `share` of the way up the sorted `v`.
fn quantile(v: &mut [f32], share: f32) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(((v.len().max(1) - 1) as f32 * share) as usize)
        .copied()
}

impl Hand {
    pub(super) fn measure(
        elbow: Vec3,
        wrist: Vec3,
        scale: f32,
        side: usize,
        meshes: &[HumanMesh],
    ) -> Hand {
        let x = (wrist - elbow).normalize_or(Vec3::X * SIDE[side]);
        let y = (-Vec3::Z + x * x.z).normalize_or(-Vec3::Z);
        let axes = Mat3::from_cols(x, y, x.cross(y) * SIDE[side]);
        let to_hand = axes.transpose();
        let points: Vec<Vec3> = meshes
            .iter()
            .flat_map(|m| m.data.positions.iter().zip(&m.skin))
            .filter(|(_, inf)| is_hand(inf, side))
            .map(|(p, _)| to_hand * (*p - wrist))
            .collect();
        let long = points.iter().map(|p| p.x).fold(0.0, f32::max);
        let nominal = Hand {
            axes,
            joints: [JOINTS[0], JOINTS[1], JOINTS[2], 1.0]
                .map(|j| Vec2::new(j * 0.19, 0.0) * scale),
            half: 0.009 * scale,
            palm: 0.014 * scale,
            thumb: [Vec3::new(0.03, 0.0, 0.025), Vec3::new(0.1, 0.02, 0.07)].map(|v| v * scale),
            bends: false,
        };
        let straight = (0.12 * scale..0.26 * scale).contains(&long);
        if points.len() < 40 || !straight {
            // (a fist: what it holds goes through its middle)
            let far: Vec<&Vec3> = points.iter().filter(|p| p.x > long * 0.5).collect();
            if far.len() < 8 {
                return nominal;
            }
            let middle = far.iter().copied().sum::<Vec3>() / far.len() as f32;
            let knuckles = Vec2::new(middle.x, middle.y - nominal.palm);
            let mut fist = nominal;
            fist.joints = nominal.joints.map(|j| j - nominal.joints[0] + knuckles);
            fist.palm = middle.y - 0.012 * scale;
            return fist;
        }
        let tip = points
            .iter()
            .filter(|p| (0.2..0.75).contains(&(p.x / long)))
            .max_by(|a, b| a.z.total_cmp(&b.z))
            .copied()
            .unwrap_or(nominal.thumb[1]);
        let heights = |from: f32, to: f32| -> Vec<f32> {
            let near = points
                .iter()
                .filter(|p| (from..to).contains(&(p.x / long)) && p.z < tip.z * 0.55);
            near.map(|p| p.y).collect()
        };
        let root = Vec3::new(
            long * 0.17,
            quantile(&mut heights(0.08, 0.3), 0.5).unwrap_or(0.0),
            tip.z * 0.4,
        );
        let mut half = 0.0;
        let joints = [JOINTS[0], JOINTS[1], JOINTS[2], 0.97].map(|j| {
            let mut h = heights(j - 0.05, j + 0.05);
            let (low, high) = (quantile(&mut h, 0.15), quantile(&mut h, 0.85));
            let (low, high) = (low.unwrap_or(0.0), high.unwrap_or(0.0));
            half += (high - low) / 8.0;
            Vec2::new(j * long, (low + high) * 0.5)
        });
        Hand {
            axes,
            joints,
            half: half.clamp(0.006 * scale, 0.01 * scale),
            palm: quantile(&mut heights(0.3, 0.52), 0.9).unwrap_or(nominal.palm),
            thumb: [root, tip],
            bends: true,
        }
    }

    /// The fingers bent one joint after the other until they touch one of `round` (circles: a
    /// middle and a radius).
    fn close(&self, round: &[(Vec2, f32)]) -> [f32; 3] {
        let mut at = self.joints[0];
        let mut turned = 0.0f32;
        std::array::from_fn(|k| {
            let bone = self.joints[k + 1] - self.joints[k];
            let touches = round.iter().filter_map(|(c, r)| {
                let to = *c - at;
                let far = to.length().max(1e-4);
                let (off, long) = ((r + self.half).min(far), bone.length());
                let way = to.to_angle();
                let way = if way < -PI * 0.5 { way + 2.0 * PI } else { way };
                // (along its side, or with its end where that is nearer)
                let beside = if far * far - off * off < long * long {
                    (off / far).asin()
                } else if far - long < off {
                    let c = (far * far + long * long - off * off) / (2.0 * far * long);
                    c.clamp(-1.0, 1.0).acos()
                } else {
                    return None;
                };
                Some(way - beside - bone.to_angle())
            });
            let (least, most) = BENDS[k];
            let bend = touches
                .min_by(f32::total_cmp)
                .map_or(LOOSE[k].to_radians(), |t| t - turned)
                .clamp(least.to_radians(), most.to_radians());
            turned += bend;
            at += Vec2::from_angle(turned).rotate(bone);
            bend
        })
    }

    /// Round a bar or a cup of `radius` across the palm.
    pub fn bar(&self, radius: f32) -> Hold {
        let at = Vec2::new(self.joints[0].x, self.palm + radius);
        let root = self.thumb[0].truncate();
        let to = at - root;
        let far = to.length().max(1e-4);
        // (the thumb goes round the other side, a little towards the index finger's)
        let way = to.to_angle() + ((radius + self.half) / far).min(1.0).asin();
        Hold {
            at,
            along: Vec2::X,
            bend: self.close(&[(at, radius)]),
            thumb: Vec3::new(way.cos(), way.sin(), 0.5),
        }
    }

    /// Something flat, `wide` across the palm and `thick`, its back on the fingers. Its near
    /// edge is `near` from the wrist (of the hand's length), or where the fingers can bend
    /// round the far one.
    pub fn slab(&self, wide: f32, thick: f32, near: Option<f32>) -> Hold {
        let long = self.joints[3].x;
        let bend = self.joints[1] + Vec2::Y * self.half;
        let from = near.map_or(bend.x - self.half - wide, |n| n * long);
        let mut edge = Vec2::new(from, self.palm);
        if !self.bends {
            // (on a fist, not through it)
            edge.y += 8.0 * self.half;
        }
        let mut along = (bend - edge).normalize_or(Vec2::X);
        // (over the knuckles, not through them)
        let knuckles = self.joints[0] + Vec2::Y * self.half;
        let under = (knuckles - edge).dot(along.perp()).max(0.0);
        edge.y += under;
        along = (bend + Vec2::Y * under * 0.5 - edge).normalize_or(along);
        let up = along.perp();
        let r = thick * 0.5;
        let steps = (wide.min(long) / 0.01) as usize + 1;
        let round: Vec<_> = (0..=steps)
            .map(|k| {
                let x = r + (wide - thick) * k as f32 / steps as f32;
                (edge + along * x + up * r, r)
            })
            .collect();
        let over = edge + along * 0.018 + up * (thick + self.half);
        let thumb = self.thumb[1].z.max(self.thumb[0].z + 0.02);
        Hold {
            at: edge + along * (wide * 0.5) + up * r,
            along,
            bend: self.close(&round),
            thumb: over.extend(thumb) - self.thumb[0],
        }
    }

    /// The hand's own directions in the pose `bones`: along the fingers, out of the palm, to
    /// the thumb's side.
    pub fn axes(&self, bones: &[Affine3A; SLOTS], side: usize) -> [Vec3; 3] {
        let m = bones[HAND[side]].matrix3 * Mat3A::from(self.axes);
        [m.x_axis, m.y_axis, m.z_axis].map(|v| Vec3::from(v).normalize_or(Vec3::Z))
    }
}

impl Hold {
    /// From the wrist to the middle of the thing, the fingers along `fingers` and the palm
    /// facing `palm`.
    pub fn reach(&self, fingers: Vec3, palm: Vec3) -> Vec3 {
        fingers * self.at.x + palm * self.at.y
    }
}

/// The fingers and thumbs stiff on their hands, as OMSI has them.
pub fn open_hands(bones: &mut [Affine3A; SLOTS]) {
    for side in 0..2 {
        for slot in FINGERS[side].into_iter().chain([THUMB[side]]) {
            bones[slot] = bones[HAND[side]];
        }
    }
}

/// The hand of `side` closed as `hold` has it (`amount` 0 open … 1), wherever it is now.
pub fn close_hand(rig: &Rig, bones: &mut [Affine3A; SLOTS], side: usize, hold: &Hold, amount: f32) {
    let hand = &rig.hands[side];
    let amount = amount.clamp(0.0, 1.0);
    if !hand.bends || !amount.is_finite() {
        return;
    }
    let point = |v: Vec3| rig.wrist[side] + hand.axes * v;
    let axis = hand.axes.x_axis.cross(hand.axes.y_axis);
    let mut bone = bones[HAND[side]];
    for (k, slot) in FINGERS[side].into_iter().enumerate() {
        let turn = Quat::from_axis_angle(axis, hold.bend[k] * amount);
        bone = bone * about(point(hand.joints[k].extend(0.0)), turn);
        bones[slot] = bone;
    }
    let [root, tip] = hand.thumb;
    let way = |v: Vec3| (hand.axes * v).normalize_or(Vec3::X);
    let turn = Quat::from_rotation_arc(way(tip - root), way(hold.thumb));
    bones[THUMB[side]] = bones[HAND[side]] * about(point(root), Quat::IDENTITY.slerp(turn, amount));
}

/// Give the fingers and the thumbs their share of the hands' vertices.
pub(super) fn split_hands(m: &mut HumanMesh, rig: &Rig) {
    for side in 0..2 {
        let hand = &rig.hands[side];
        if !hand.bends {
            continue;
        }
        let long = hand.joints[3].x;
        let [root, tip] = hand.thumb;
        let thumb = tip - root;
        for (v, inf) in m.data.positions.iter().zip(m.skin.iter_mut()) {
            if on_hand(inf, side) <= 0.0 {
                continue;
            }
            let p = hand.axes.transpose() * (*v - rig.wrist[side]);
            let t = (p - root).dot(thumb) / thumb.length_squared();
            let off = (p - root - thumb * t.clamp(0.0, 1.0)).length() / long;
            let share = smoothstep(0.05, 0.5, t) * (1.0 - smoothstep(0.085, 0.14, off));
            move_weight(inf, HAND[side], THUMB[side], share);
            let mut from = HAND[side];
            for (k, slot) in FINGERS[side].into_iter().enumerate() {
                let at = hand.joints[k].x;
                let blend = long * if k == 0 { 0.07 } else { 0.04 };
                move_weight(inf, from, slot, smoothstep(at - blend, at + blend, p.x));
                from = slot;
            }
        }
    }
}

#[cfg(test)]
#[path = "fingers_tests.rs"]
mod tests;
