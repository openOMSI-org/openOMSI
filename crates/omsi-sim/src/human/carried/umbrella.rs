//! Umbrellas: in the rain about half the grown-ups who have a hand free put one up, fold it
//! under a roof and at the door of a bus, and carry it closed. Nothing of it is the
//! simulation's or goes over the network: who has one follows from the person's id, so
//! everybody sees the same. (Omsi.exe has the raised arm, `activity_arm_umbrella`, but only
//! its debug window ever sets it.)

use super::super::{HAND, HEAD, Hold};
use super::{Activity, HumanType, SLOTS, hold, mix, pieces};
use crate::people::{Carry, Place};
use crate::view_events::PersonFrame;
use glam::{Affine3A, Mat4, Vec3};
use omsi_geometry::MeshData;
use std::f32::consts::PI;

/// From the grip up to the canopy's crown, to the tip, and down to the end of the handle (m).
const CROWN: f32 = 0.69;
const TIP: f32 = 0.75;
const HANDLE: f32 = 0.11;
/// The open canopy: how far it reaches and how far its edge hangs below the crown (m).
const RADIUS: f32 = 0.47;
const DEPTH: f32 = 0.17;
/// How long it takes to open or fold, and to raise the arm with it or let it down (s).
const FOLD: f32 = 0.55;
const RAISE: f32 = 0.6;
/// The most it is tilted to get the canopy over the head (radians).
const TILT: f32 = 0.28;
/// How far ahead it leans while it opens and folds (radians).
const AHEAD: f32 = 0.6;

/// The canopy's cloth, a dark one most often (linear colours), and whether every other panel
/// is of the second colour.
pub const CLOTHS: [([f32; 3], Option<[f32; 3]>); 12] = [
    ([0.012, 0.012, 0.014], None),
    ([0.014, 0.014, 0.016], None),
    ([0.012, 0.012, 0.014], None),
    ([0.012, 0.02, 0.055], None),
    ([0.016, 0.028, 0.075], None),
    ([0.03, 0.055, 0.035], None),
    ([0.16, 0.012, 0.022], None),
    ([0.36, 0.022, 0.02], None),
    ([0.1, 0.1, 0.11], None),
    ([0.02, 0.09, 0.2], Some([0.62, 0.62, 0.6])),
    ([0.4, 0.025, 0.025], Some([0.62, 0.62, 0.6])),
    ([0.5, 0.3, 0.02], None),
];

/// Which of `CLOTHS` person `id` has.
pub fn cloth(id: u32) -> usize {
    (mix(id, 5003) % CLOTHS.len() as u64) as usize
}

/// Whether person `id` with `carry` owns an umbrella: half of those with a hand for it (and
/// no drink in it).
pub fn owns(id: u32, carry: Carry) -> bool {
    let free = matches!(
        carry,
        Carry::None | Carry::Handbag | Carry::ShoppingBag | Carry::Backpack | Carry::Briefcase
    );
    free && mix(id, 977) % 100 < 52 && super::things::drink(id, carry).is_none()
}

/// The hand it is held in: the one without the bag, else the left more often - the right is
/// for the phone, the money and the driver.
pub(super) fn hand(id: u32, carry: Carry) -> usize {
    match pieces(carry, id)[0] {
        Some((p, side)) if p != super::Piece::Backpack => 1 - side,
        _ => (mix(id, 1301) % 10 >= 6) as usize,
    }
}

/// Somebody's umbrella, as the last pose had it.
#[derive(Default, Clone, Copy, Debug)]
pub struct Held {
    /// Seen before (the first pose is not eased into).
    known: bool,
    child: bool,
    /// Has one with them now.
    has: bool,
    /// Folded … open, and hanging from the hand … held up (0 … 1).
    open: f32,
    up: f32,
    /// Shaft and handle, and the canopy (scaled as it folds), in the person's model frame.
    pub shaft: Mat4,
    pub canopy: Mat4,
    pub show: bool,
    grip: Hold,
}

impl Held {
    /// The hand that holds it up, if it is held up.
    pub fn raised(&self, p: &PersonFrame) -> Option<usize> {
        (self.show && self.up > 0.05).then(|| hand(p.id, p.carry))
    }

    /// The fingers of the hand of `side` round it, and how far closed.
    pub fn grip(&self, p: &PersonFrame, side: usize) -> Option<(Hold, f32)> {
        (self.in_hand(p) == Some(side)).then_some((self.grip, 1.0))
    }

    /// The hand it is in, if they have one with them (for the arms' ways of resting).
    pub fn in_hand(&self, p: &PersonFrame) -> Option<usize> {
        self.show.then(|| hand(p.id, p.carry))
    }

    /// See `carried::Pose::fall`.
    pub fn fall(&mut self, p: &PersonFrame, stood: &[Affine3A; SLOTS], bones: &[Affine3A; SLOTS]) {
        let by = super::moved(stood, bones, HAND[hand(p.id, p.carry)]);
        (self.shaft, self.canopy) = (by * self.shaft, by * self.canopy);
    }
}

/// What the weather asks of somebody.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Weather {
    /// It rains.
    pub rain: bool,
    /// They are under a roof, in a bus or about to get into one.
    pub covered: bool,
}

/// How far the canopy is scaled across and along for `open` (0 folded … 1): ribs of one
/// length swinging out from the shaft.
fn spread(open: f32) -> (f32, f32) {
    let wide = RADIUS.atan2(DEPTH);
    let a = 0.085 + (wide - 0.085) * open.clamp(0.0, 1.0);
    (a.sin() / wide.sin(), a.cos() / wide.cos())
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Bend the arm to the umbrella of person `p` and work out where it goes, after the pose
/// and the bag. `dt`: seconds since their last pose.
pub fn pose(
    p: &PersonFrame,
    ty: &HumanType,
    bones: &mut [Affine3A; SLOTS],
    held: &mut Held,
    weather: Weather,
    dt: f32,
) {
    held.show = false;
    let inside = matches!(p.place, Place::Bus(..));
    if p.puppet || p.hidden.is_some() || !owns(p.id, p.carry) {
        *held = Held::default();
        return;
    }
    if !held.known {
        held.child = ty.manner().child;
    }
    if held.child {
        held.known = true;
        return;
    }
    let Weather { rain, covered } = weather;
    // (whoever is aboard when it starts to rain has none in the hand; who came in with one
    // keeps it, and after the rain it is carried closed)
    if rain && (!held.known || !inside) {
        held.has = true;
    }
    let want = (rain && !covered && !inside) as u8 as f32;
    if !held.known {
        (held.known, held.open, held.up) = (true, want, want);
    }
    if !held.has {
        return;
    }
    let toward = |v: f32, to: f32, by: f32| v + (to - v).clamp(-by, by);
    // up first, then open; folded first, then down
    let raise = if want > 0.0 || held.open > 0.4 {
        1.0
    } else {
        0.0
    };
    held.up = toward(held.up, raise, dt / RAISE);
    let open = if held.up > 0.6 { want } else { 0.0 };
    held.open = toward(held.open, open, dt / FOLD);

    let rig = &ty.rig;
    let side = hand(p.id, p.carry);
    let out = if side == 0 { -1.0 } else { 1.0 };
    let f = hold::torso(bones).transform_vector3(Vec3::Y);
    let fwd = Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y);
    let right = fwd.cross(Vec3::Z);
    let sc = rig.scale;
    let up = smooth(held.up);
    let shoulder = hold::shoulder_at(rig, bones, side);
    let seated = matches!(p.facts.activity, Activity::Sit);
    // held up: the fist in front of the shoulder, the forearm steep
    let raised = shoulder + (fwd * 0.21 - right * out * 0.035 - Vec3::Z * 0.08) * sc;
    let hang = if seated {
        // closed, upright between the knees
        let hips = hold::hips_at(rig, bones);
        hips + (fwd * 0.28 + right * out * 0.03 + Vec3::Z * 0.2) * sc
    } else {
        // closed, hanging from the hand wherever the pose has it
        hold::wrist_at(rig, bones, side)
    };
    // (up past the front of the body, not through it)
    let round = (fwd * 0.12 + right * out * 0.05) * (PI * up).sin().max(0.0);
    let busy = side == 1 && p.facts.reach.is_some();
    if up > 0.0 || (seated && !busy) {
        hold::hold_hand(rig, bones, side, hang.lerp(raised, up) + round, 1.0);
    }
    // (held up, the thumb is towards the canopy and the palm inwards)
    let [fingers, palm, _] = rig.hands[side].axes(bones, side);
    let fingers = fingers.lerp((fwd - right * out * 0.35).normalize(), up);
    let palm = palm.lerp(-right * out - fwd * 0.35, up);
    hold::turn_hand(rig, bones, side, fingers, palm);
    let [fingers, palm, _] = rig.hands[side].axes(bones, side);
    held.grip = rig.hands[side].bar(0.013);
    let fist = hold::wrist_at(rig, bones, side) + held.grip.reach(fingers, palm);
    // the shaft from the fist towards a point over the head, tilted no more than looks right
    let head = bones[HEAD].transform_point3(rig.head_pivot);
    let over = Vec3::new(head.x, head.y, 0.0) - Vec3::new(fist.x, fist.y, 0.0) + fwd * 0.06;
    let tilt = (over.length() / CROWN).atan().min(TILT);
    let above = Vec3::Z * tilt.cos() + over.normalize_or(Vec3::ZERO) * tilt.sin();
    // (opened and folded in front of the face, not around the head)
    let ahead = Vec3::Z * AHEAD.cos() + fwd * AHEAD.sin();
    let top = ahead
        .lerp(above, smooth(held.open * 2.0 - 1.0))
        .normalize_or(Vec3::Z);
    // hanging down, the tip a little ahead and clear of the floor
    let clear = ((fist.z - 0.03) / TIP).clamp(-1.0, 0.94);
    let low = if seated {
        -Vec3::Z * clear + fwd * (1.0 - clear * clear).sqrt()
    } else {
        -Vec3::Z * clear
            + (fwd * 0.95 + right * out * 0.3).normalize() * (1.0 - clear * clear).sqrt()
    };
    // (swung up forward, away from the body)
    let a = low.angle_between(top) * up;
    let axis = low.cross(fwd).normalize_or(right);
    let along = if up >= 1.0 {
        top
    } else {
        let turned = glam::Quat::from_axis_angle(axis, a) * low;
        turned.lerp(top, smooth(up)).normalize_or(top)
    };
    let shaft = super::upright_frame(along, fwd, fist);
    let (wide, long) = spread(smooth(held.open));
    let canopy = shaft
        * Mat4::from_translation(Vec3::Z * CROWN)
        * Mat4::from_scale(Vec3::new(wide, wide, long));
    if shaft.is_finite() && canopy.is_finite() {
        (held.shaft, held.canopy, held.show) = (shaft, canopy, true);
    }
}

/// The shaft with its handle and tip (material slots: 0 the handle, 1 the metal), the grip at
/// the origin, the canopy up.
pub fn shaft_mesh() -> MeshData {
    let mut s = super::mesh::Shape::default();
    s.tube(1, Vec3::Z * 0.05, Vec3::Z * (TIP - 0.04), 0.0045);
    s.tube(0, Vec3::Z * (TIP - 0.05), Vec3::Z * TIP, 0.005);
    s.tube(0, Vec3::Z * -0.06, Vec3::Z * 0.07, 0.013);
    // the crook
    let r = 0.032;
    let mut last = Vec3::new(0.0, 0.0, -0.06);
    for k in 1..=6 {
        let a = PI * k as f32 / 6.0;
        let at = Vec3::new(0.0, r - r * a.cos(), -(HANDLE - r) - r * a.sin() + 0.019);
        s.tube(0, last, at, 0.011);
        last = at;
    }
    s.finish()
}

/// The canopy, its crown at the origin and its edge below it, open; the panels are in two
/// material slots by turns. Both faces are there: it is seen from below as well.
pub fn canopy_mesh() -> MeshData {
    const PANELS: usize = 8;
    const RINGS: usize = 5;
    const ACROSS: usize = 4;
    let mut s = super::mesh::Shape::default();
    // (a panel sags between its ribs, and its edge is drawn in between their ends)
    let at = |t: f32, u: f32| {
        let sag = (PI * u).sin();
        let r = RADIUS * t * (1.0 - 0.075 * sag * t);
        let z = -DEPTH * (0.35 * t + 0.65 * t * t) - 0.012 * sag * t;
        (r, z)
    };
    for k in 0..PANELS {
        let point = |i: usize, j: usize| {
            let (t, u) = (i as f32 / RINGS as f32, j as f32 / ACROSS as f32);
            let a = (k as f32 + u) / PANELS as f32 * 2.0 * PI;
            let (r, z) = at(t, u);
            Vec3::new(r * a.cos(), r * a.sin(), z)
        };
        for face in [1.0f32, -1.0] {
            let mut ids = [[0u32; ACROSS + 1]; RINGS + 1];
            for (i, row) in ids.iter_mut().enumerate() {
                for (j, id) in row.iter_mut().enumerate() {
                    let p = point(i, j);
                    let (i1, j1) = (i.max(1), j);
                    let du = point(i1, (j1 + 1).min(ACROSS)) - point(i1, j1.saturating_sub(1));
                    let dt = point((i1 + 1).min(RINGS), j1) - point(i1 - 1, j1);
                    let n = dt.cross(du).normalize_or(Vec3::Z);
                    let n = if n.z < 0.0 { -n } else { n } * face;
                    *id = s.vertex(p + n * 0.0012, n);
                }
            }
            for i in 0..RINGS {
                for j in 0..ACROSS {
                    let q = [ids[i][j], ids[i + 1][j], ids[i + 1][j + 1], ids[i][j + 1]];
                    let q = if face > 0.0 {
                        q
                    } else {
                        [q[3], q[2], q[1], q[0]]
                    };
                    s.tri(k % 2, q[0], q[1], q[2]);
                    s.tri(k % 2, q[0], q[2], q[3]);
                }
            }
        }
    }
    s.finish()
}

#[cfg(test)]
#[path = "umbrella_tests.rs"]
pub(super) mod tests;
