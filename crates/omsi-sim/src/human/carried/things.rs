//! Small things people have with them besides a phone: something to drink, sipped at now and
//! then, a book or a newspaper instead of the phone, and headphones. Like an umbrella nothing
//! of it is the simulation's or goes over the network: who has what follows from the id.

use super::super::{HAND, HEAD, Hold, Pose as Body, about, smoothstep};
use super::mesh::Shape;
use super::{Activity, HumanType, Piece, SLOTS, hold, mix, phone, pieces};
use crate::people::Carry;
use crate::view_events::PersonFrame;
use glam::{Affine3A, Mat4, Quat, Vec3};
use hashbrown::HashMap;
use omsi_geometry::MeshData;
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Thing {
    /// A paper cup with a lid.
    Cup,
    Can,
    Bottle,
    /// An open paperback.
    Book,
    /// A newspaper, folded to a column's width.
    Paper,
    Headphones,
}

pub const THINGS: usize = 6;

impl Thing {
    /// Every thing, in the order of their discriminants.
    pub const ALL: [Thing; THINGS] = [
        Thing::Cup,
        Thing::Can,
        Thing::Bottle,
        Thing::Book,
        Thing::Paper,
        Thing::Headphones,
    ];

    /// The colours it comes in: those of its four material slots (linear).
    pub fn looks(self) -> &'static [[[f32; 3]; 4]] {
        const WHITE: [f32; 3] = [0.6, 0.6, 0.58];
        const BLACK: [f32; 3] = [0.014, 0.014, 0.016];
        const METAL: [f32; 3] = [0.38, 0.39, 0.41];
        const PAGE: [f32; 3] = [0.56, 0.52, 0.43];
        const INK: [f32; 3] = [0.17, 0.16, 0.14];
        match self {
            // the cup, its sleeve, the lid
            Thing::Cup => &[
                [WHITE, [0.27, 0.16, 0.08], WHITE, BLACK],
                [WHITE, [0.03, 0.14, 0.08], WHITE, BLACK],
                [[0.3, 0.18, 0.09], [0.05, 0.03, 0.02], BLACK, BLACK],
                [[0.35, 0.02, 0.02], WHITE, BLACK, BLACK],
            ],
            // the can, the band around it, its ends
            Thing::Can => &[
                [[0.45, 0.012, 0.018], WHITE, METAL, BLACK],
                [[0.012, 0.03, 0.2], METAL, METAL, BLACK],
                [[0.03, 0.25, 0.06], [0.55, 0.4, 0.03], METAL, BLACK],
                [METAL, [0.02, 0.1, 0.3], METAL, BLACK],
            ],
            // the bottle, its label, the ring at its neck
            Thing::Bottle => &[
                [
                    [0.33, 0.45, 0.5],
                    [0.03, 0.12, 0.38],
                    [0.03, 0.12, 0.4],
                    BLACK,
                ],
                [
                    [0.33, 0.45, 0.5],
                    [0.5, 0.5, 0.48],
                    [0.5, 0.05, 0.04],
                    BLACK,
                ],
                [[0.035, 0.015, 0.01], [0.45, 0.02, 0.02], WHITE, BLACK],
                [[0.5, 0.2, 0.02], [0.05, 0.25, 0.06], WHITE, BLACK],
            ],
            // the cover, the pages, their print
            Thing::Book => &[
                [[0.3, 0.02, 0.025], PAGE, INK, BLACK],
                [[0.02, 0.05, 0.16], PAGE, INK, BLACK],
                [BLACK, PAGE, INK, BLACK],
                [[0.5, 0.3, 0.03], PAGE, INK, BLACK],
                [[0.04, 0.17, 0.12], PAGE, INK, BLACK],
                [WHITE, PAGE, INK, BLACK],
            ],
            // the paper, its print, its title, its picture
            Thing::Paper => &[
                [[0.45, 0.44, 0.4], INK, BLACK, [0.09, 0.12, 0.15]],
                [
                    [0.45, 0.44, 0.4],
                    INK,
                    [0.42, 0.015, 0.02],
                    [0.16, 0.12, 0.08],
                ],
                [
                    [0.46, 0.33, 0.25],
                    INK,
                    [0.02, 0.05, 0.13],
                    [0.08, 0.1, 0.08],
                ],
            ],
            // the shells and the band, the cushions, the ring on the shells
            Thing::Headphones => &[
                [BLACK, BLACK, METAL, BLACK],
                [BLACK, BLACK, BLACK, BLACK],
                [WHITE, [0.35, 0.34, 0.32], METAL, BLACK],
                [[0.02, 0.05, 0.16], BLACK, METAL, BLACK],
                [[0.42, 0.02, 0.025], BLACK, BLACK, BLACK],
                [[0.4, 0.2, 0.21], [0.4, 0.3, 0.28], METAL, BLACK],
            ],
        }
    }

    /// Which of `looks` person `id` has.
    pub fn look(self, id: u32) -> usize {
        (mix(id, 6007 + self as u64) % self.looks().len() as u64) as usize
    }
}

/// What person `id` with `carry` drinks: one in ten of those whose left hand is free. (The
/// right one is for the phone, the money and the driver.)
pub fn drink(id: u32, carry: Carry) -> Option<Thing> {
    let free = match carry {
        Carry::None | Carry::Backpack => true,
        Carry::Handbag | Carry::ShoppingBag | Carry::Briefcase => {
            pieces(carry, id)[0].is_some_and(|(p, side)| p != Piece::Backpack && side == 1)
        }
        _ => false,
    };
    match mix(id, 6101) % 100 {
        _ if !free => None,
        0..=4 => Some(Thing::Cup),
        5..=6 => Some(Thing::Can),
        7..=9 => Some(Thing::Bottle),
        _ => None,
    }
}

/// What person `id` reads where others look at a phone.
pub fn reading(id: u32, child: bool) -> Option<Thing> {
    match mix(id, 6113) % 100 {
        0..=12 => Some(Thing::Book),
        13..=21 if !child => Some(Thing::Paper),
        _ => None,
    }
}

/// Whether person `id` wears headphones.
pub fn wears(id: u32) -> bool {
    mix(id, 6121) % 100 < 7
}

/// The book or newspaper in the hand of `body`, person `id`: None while it is away.
pub fn read(
    id: u32,
    ty: &HumanType,
    body: &Body,
    bones: &[Affine3A; SLOTS],
) -> Option<(Thing, Mat4, (Hold, f32))> {
    let [looks, calls] = body.phone();
    if looks < 0.3 || calls > looks {
        return None;
    }
    let thing = reading(id, ty.manner().child)?;
    // (from its foot, the fingers up behind it and the thumb in front; how high its middle is
    // over its foot, and how thick it is there)
    let (high, thick) = match thing {
        Thing::Paper => (0.12, 0.008),
        _ => (0.089, 0.012),
    };
    let grip = ty.rig.hands[1].slab(2.0 * high, thick, Some(NEAR));
    let at = phone::in_hand(ty, bones, &grip, PI * 0.5, 0.0)?;
    Some((thing, at, (grip, smoothstep(0.1, 0.7, looks))))
}

/// Where a head's face and ears are, by its mesh in the rest pose (model frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
    mouth: Vec3,
    /// The middle between the ears, and how far out they are with the hair over them.
    ears: Vec3,
    half: f32,
    /// The crown above them.
    top: f32,
}

/// Where the mouth of `ty` is with its head turned by `bones`, and which way it faces: an
/// average figure's where its `head` could not be measured.
pub fn mouth(head: Option<&Head>, ty: &HumanType, bones: &[Affine3A; SLOTS]) -> (Vec3, Vec3) {
    let average = || ty.rig.head_pivot + Vec3::new(0.0, 0.06, 0.036) * ty.rig.scale;
    let turned = &bones[HEAD];
    (
        turned.transform_point3(head.map_or_else(average, |h| h.mouth)),
        turned.transform_vector3(Vec3::Y).normalize_or_zero(),
    )
}

/// The heads of the figures that need them, by type (`Arc` address).
pub type Heads = HashMap<usize, Option<Head>>;

/// Whether person `p` drinks or wears something, which needs their head measured.
pub fn needs_head(p: &PersonFrame) -> bool {
    !p.puppet && (wears(p.id) || drink(p.id, p.carry).is_some())
}

/// How far the mouth is below the tip of the nose, on a grown-up of average height (m).
const MOUTH_BELOW_NOSE: f32 = 0.032;

/// The triangles of the face's middle, relative to the head's pivot.
struct Face(Vec<[Vec3; 3]>);

impl Face {
    /// `opaque`: without the surfaces with an alpha, which are hair, glasses or a visor.
    fn of(ty: &HumanType, opaque: bool) -> Face {
        let pivot = ty.rig.head_pivot;
        let mut face = Vec::new();
        for m in &ty.meshes {
            let on_head = |i: u32| m.skin.get(i as usize).is_some_and(is_on_head);
            for &(start, count, material) in &m.data.ranges {
                if opaque && m.alpha.get(material as usize).is_some_and(|a| *a != 0) {
                    continue;
                }
                let (start, count) = (start as usize, count as usize);
                let of_range = m.data.indices.get(start..start + count);
                for t in of_range.unwrap_or_default().chunks_exact(3) {
                    if !t.iter().any(|i| on_head(*i)) {
                        continue;
                    }
                    let corner = |k: usize| m.data.positions.get(t[k] as usize);
                    let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else {
                        continue;
                    };
                    let t = [*a - pivot, *b - pivot, *c - pivot];
                    let beside = |side: f32| t.iter().all(|v| v.x * side > 0.025);
                    if !beside(1.0) && !beside(-1.0) {
                        face.push(t);
                    }
                }
            }
        }
        Face(face)
    }

    /// How far forward the face is at `x`, `z`.
    fn front(&self, x: f32, z: f32) -> Option<f32> {
        let from = Vec3::new(x, 1.0, z);
        let hits = self.0.iter();
        hits.filter_map(|[a, b, c]| omsi_geometry::ray_triangle(from, -Vec3::Y, *a, *b, *c))
            .min_by(f32::total_cmp)
            .map(|d| 1.0 - d)
    }

    /// The tip of the nose: the highest bump of the profile that stands `out` from both cheeks.
    /// A fringe, the peak of a cap or a helmet reaches further forward, but is wide.
    fn nose(&self, scale: f32, out: f32) -> Option<Vec3> {
        const STEP: f32 = 0.0025;
        const NEAR: usize = 5;
        let z = |i: usize| (i as f32 * STEP - 0.02) * scale;
        let profile: Vec<Option<f32>> = (0..77).map(|i| self.front(MIDDLE, z(i))).collect();
        (NEAR..profile.len() - NEAR).rev().find_map(|i| {
            let y = profile[i]?;
            let near = profile[i - NEAR..=i + NEAR].iter().flatten();
            let narrow = |side: f32| {
                let cheek = self.front(side * 0.02 * scale, z(i));
                cheek.is_some_and(|c| y - c > out * scale)
            };
            let tip = near.fold(y, |a, b| a.max(*b)) <= y && narrow(1.0) && narrow(-1.0);
            tip.then_some(Vec3::new(0.0, y, z(i)))
        })
    }
}

/// Beside the seam of a mirrored face, which a ray can slip through (m).
const MIDDLE: f32 = 0.0005;

fn is_on_head(i: &super::super::Influence) -> bool {
    (0..i.n as usize).any(|k| i.slot[k] as usize == HEAD && i.weight[k] > 0.5)
}

/// The head of `ty`: None if its mesh has none that looks like one.
pub fn head_of(ty: &HumanType) -> Option<Head> {
    let pivot = ty.rig.head_pivot;
    let on_head = ty.meshes.iter().flat_map(|m| {
        let skinned = m.data.positions.iter().zip(&m.skin);
        skinned
            .filter(|(_, i)| is_on_head(i))
            .map(|(v, _)| *v - pivot)
    });
    let points: Vec<Vec3> = on_head.collect();
    let scale = ty.rig.scale;
    let faces = [Face::of(ty, true), Face::of(ty, false)];
    // (a small child's nose stands out less)
    let (face, nose) = [0.008, 0.005].iter().find_map(|out| {
        let found = |f| Face::nose(f, scale, *out).map(|n| (f, n));
        faces.iter().find_map(found)
    })?;
    let mouth_z = nose.z - MOUTH_BELOW_NOSE * scale;
    let mouth_y = face.front(MIDDLE, mouth_z).unwrap_or(nose.y - 0.02);
    let ears = Vec3::new(0.0, nose.y - 0.118, nose.z + 0.012);
    let most = |f: &dyn Fn(&Vec3) -> Option<f32>| points.iter().filter_map(f).fold(0.0, f32::max);
    let half = most(&|v| ((*v - ears).with_x(0.0).length() < 0.025).then_some(v.x.abs()));
    let crown =
        most(&|v| (v.x.abs() < 0.03 && (v.y - ears.y).abs() < 0.03).then_some(v.z - ears.z));
    let fits = (0.05..0.13).contains(&half) && (0.08..0.2).contains(&crown);
    fits.then_some(Head {
        mouth: pivot + Vec3::new(0.0, mouth_y, mouth_z),
        ears: pivot + ears,
        half,
        top: crown,
    })
}

/// The hand that has the drink.
pub(super) const LEFT: usize = 0;
/// How far from the wrist the foot of a book is (of the hand's length).
const NEAR: f32 = 0.42;
/// How far below its middle a cup or a can is held (m): the thumb's tip came out of the lid.
const LOW: f32 = 0.022;
/// A drink's radius in the hand, and its rim: how high above the hand and how wide (m).
fn shape_of(drink: Thing) -> (f32, f32, f32) {
    match drink {
        Thing::Can => (0.033, 0.06 + LOW, 0.026),
        Thing::Bottle => (0.032, 0.125, 0.012),
        _ => (0.036, 0.058 + LOW, 0.04),
    }
}
/// How long a hand takes to the mouth or back, and how long somebody drinks (s).
const RAISE: f32 = 0.9;
const DRINKS: f32 = 1.5;

/// The things of somebody, as the last pose had them (in the person's model frame).
#[derive(Default, Clone, Copy, Debug)]
pub struct Held {
    pub drink: Option<(Thing, Mat4)>,
    pub read: Option<(Thing, Mat4)>,
    /// The fingers of each hand round the drink and what is read, and how far closed.
    pub grips: [Option<(Hold, f32)>; 2],
    pub worn: Option<(Thing, Mat4)>,
    /// Until the next sip (s), then how long it has gone on; how often there was one.
    wait: f32,
    sip: Option<f32>,
    sips: u32,
}

impl Held {
    /// The hand that has a drink in it.
    pub fn in_hand(&self) -> Option<usize> {
        self.drink.map(|_| LEFT)
    }

    /// See `carried::Pose::fall`.
    pub fn fall(&mut self, stood: &[Affine3A; SLOTS], bones: &[Affine3A; SLOTS]) {
        let of = [
            (&mut self.drink, HAND[LEFT]),
            (&mut self.read, HAND[1]),
            (&mut self.worn, HEAD),
        ];
        for (thing, slot) in of {
            if let Some((_, at)) = thing {
                *at = super::moved(stood, bones, slot) * *at;
            }
        }
    }

    /// How far the drink is at the mouth (0 … 1) after another `dt` seconds. `may`: nothing
    /// else keeps them from it.
    fn sips(&mut self, id: u32, may: bool, dt: f32) -> f32 {
        if self.sips == 0 {
            (self.sips, self.wait) = (1, (mix(id, 6131) % 30) as f32 + 2.0);
        }
        match &mut self.sip {
            None => {
                self.wait -= dt;
                if self.wait <= 0.0 && may {
                    self.sip = Some(0.0);
                }
                0.0
            }
            Some(t) => {
                *t += dt;
                let t = *t;
                if t >= 2.0 * RAISE + DRINKS {
                    self.sip = None;
                    self.sips += 1;
                    self.wait = 14.0 + (mix(id, 6131 + self.sips as u64) % 32) as f32;
                }
                let up = (t / RAISE).min((2.0 * RAISE + DRINKS - t) / RAISE);
                let up = up.clamp(0.0, 1.0);
                up * up * (3.0 - 2.0 * up)
            }
        }
    }
}

/// Work out where the things of person `p` are, and bend the arm that has a drink in it:
/// after the pose, the bag and the umbrella. `carries`: people carry things in this game;
/// `dt`: seconds since their last pose.
pub fn pose(
    p: &PersonFrame,
    ty: &HumanType,
    bones: &mut [Affine3A; SLOTS],
    held: &mut Held,
    heads: &Heads,
    carries: bool,
    dt: f32,
) {
    (held.drink, held.worn) = (None, None);
    if p.puppet || p.hidden.is_some() || !carries {
        return;
    }
    let head = heads
        .get(&(ty as *const HumanType as usize))
        .copied()
        .flatten();
    if let Some(drink) = drink(p.id, p.carry) {
        // (a child has no coffee)
        let drink = match drink {
            Thing::Cup if ty.manner().child => Thing::Bottle,
            d => d,
        };
        let at = hold_drink(p, ty, bones, held, head, drink, dt);
        held.drink = at.is_finite().then_some((drink, at));
    }
    // (after a sip, which moves the head)
    if let Some(h) = head.filter(|_| wears(p.id)) {
        let size =
            Vec3::new(h.half / EAR, 1.0, h.top / CROWN).clamp(Vec3::splat(0.75), Vec3::splat(1.35));
        let at = Mat4::from(bones[HEAD]) * Mat4::from_translation(h.ears) * Mat4::from_scale(size);
        held.worn = at.is_finite().then_some((Thing::Headphones, at));
    }
}

/// The left hand in front of the body with `drink` in it, or at the mouth: where it is.
fn hold_drink(
    p: &PersonFrame,
    ty: &HumanType,
    bones: &mut [Affine3A; SLOTS],
    held: &mut Held,
    head: Option<Head>,
    drink: Thing,
    dt: f32,
) -> Mat4 {
    let rig = &ty.rig;
    let sc = rig.scale;
    let level = |v: Vec3| v.with_z(0.0).normalize_or(Vec3::Y);
    let fwd = level(hold::torso(bones).transform_vector3(Vec3::Y));
    let looks = level(bones[HEAD].transform_vector3(Vec3::Y));
    let may = head.is_some() && p.facts.reach.is_none() && fwd.dot(looks) > 0.92;
    let up = held.sips(p.id, may, dt);
    let (r, rim, wide) = shape_of(drink);
    // the hand's frame around the drink: the fingers forward and across the body, the more
    // the higher it is; tilted towards the face about the shoulders' line
    let tilt = smooth(up * 2.5 - 1.5);
    let steep = if drink == Thing::Bottle { 1.15 } else { 0.8 };
    let frame = |fwd: Vec3, yaw: f32, tilt: f32| {
        let right = fwd.cross(Vec3::Z);
        let back = Quat::from_axis_angle(right, tilt);
        let fingers = back * (fwd * yaw.cos() + right * yaw.sin());
        let palm = back * (right * yaw.cos() - fwd * yaw.sin());
        (fingers, palm, back * Vec3::Z)
    };
    // (from the wrist to the drink's middle)
    let grip = rig.hands[LEFT].bar(r);
    held.grips[LEFT] = Some((grip, 1.0));
    let to = |fingers: Vec3, palm: Vec3| grip.reach(fingers, palm);
    let shoulder = hold::shoulder_at(rig, bones, LEFT);
    let right = fwd.cross(Vec3::Z);
    let low = shoulder + (fwd * 0.23 + right * 0.02 - Vec3::Z * 0.3) * sc;
    // (sitting, a bottle would stand in the lap)
    let seated = matches!(p.facts.activity, Activity::Sit) as u8 as f32;
    let low = low + Vec3::Z * (0.05 * seated * sc);
    let mut wrist = low;
    let mut way = frame(fwd, 0.35, 0.0);
    if let (Some(h), true) = (head, up > 0.0) {
        // (the head goes back a little with it)
        let neck = bones[HEAD].transform_point3(rig.head_pivot);
        let nod = Quat::from_axis_angle(looks.cross(Vec3::Z), 0.17 * tilt);
        bones[HEAD] = about(neck, nod) * bones[HEAD];
        let mouth = bones[HEAD].transform_point3(h.mouth);
        let turned = fwd.lerp(looks, up).normalize_or(fwd);
        way = frame(turned, 0.35 + 0.5 * up, steep * tilt);
        let (fingers, palm, axis) = way;
        // the rim's near side at the lips
        let near = (-turned - axis * axis.dot(-turned)).normalize_or(-turned);
        let middle = mouth + turned * 0.004 - axis * rim - near * wide;
        let high = middle - to(fingers, palm);
        // (up in front of the body, not along it)
        wrist = low.lerp(high, up) + turned * (0.06 * (PI * up).sin());
    }
    hold::hold_hand(rig, bones, LEFT, wrist, 1.0);
    let (fingers, palm, axis) = way;
    hold::turn_hand(rig, bones, LEFT, fingers, palm);
    let at = hold::wrist_at(rig, bones, LEFT) + to(fingers, palm);
    super::upright_frame(axis, fwd, at)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Half the width between the ears and the crown's height above them that the headphones
/// are made for (m).
const EAR: f32 = 0.085;
const CROWN: f32 = 0.125;

/// A body turned about z: its outline from below, each a radius and a height, closed where
/// the radius is 0.
fn turned(s: &mut Shape, slot: usize, outline: &[(f32, f32)]) {
    const SIDES: u32 = 14;
    for w in outline.windows(2) {
        let ((r0, z0), (r1, z1)) = (w[0], w[1]);
        // (outwards from the outline's way)
        let (out, up) = (z1 - z0, r0 - r1);
        let mut ids = Vec::with_capacity(SIDES as usize);
        for k in 0..SIDES {
            let (y, x) = (k as f32 / SIDES as f32 * 2.0 * PI).sin_cos();
            let n = Vec3::new(x * out, y * out, up).normalize_or(Vec3::Z);
            ids.push([(r0, z0), (r1, z1)].map(|(r, z)| s.vertex(Vec3::new(x * r, y * r, z), n)));
        }
        for k in 0..SIDES as usize {
            let ([a, d], [b, c]) = (ids[k], ids[(k + 1) % SIDES as usize]);
            if r0 > 0.0 {
                s.tri(slot, a, b, c);
            }
            if r1 > 0.0 {
                s.tri(slot, a, c, d);
            }
        }
    }
}

/// A flat patch (print, a picture) from `a` to `b` on a page, `at` its frame.
fn patch(s: &mut Shape, slot: usize, at: &Affine3A, a: (f32, f32), b: (f32, f32)) {
    let n = at.transform_vector3(Vec3::Z);
    let v = [(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)]
        .map(|(x, y)| s.vertex(at.transform_point3(Vec3::new(x, y, 0.0)), n));
    s.tri(slot, v[0], v[1], v[2]);
    s.tri(slot, v[0], v[2], v[3]);
}

/// The mesh of `thing` (material slots: see `Thing::looks`). A drink: its middle in the hand
/// at the origin, upright; something to read: on the hand at the origin, its lines along x,
/// facing z; the headphones: the middle between the ears at the origin.
pub fn mesh(thing: Thing) -> MeshData {
    let mut s = Shape::default();
    let v = Vec3::new;
    match thing {
        Thing::Cup => {
            turned(&mut s, 0, &[(0.0, -0.052), (0.029, -0.052), (0.038, 0.048)]);
            turned(&mut s, 1, &[(0.0328, -0.03), (0.0368, 0.018)]);
            let lid = [
                (0.0385, 0.046),
                (0.0405, 0.05),
                (0.037, 0.058),
                (0.0, 0.056),
            ];
            turned(&mut s, 2, &lid);
            s.lift(LOW);
        }
        Thing::Can => {
            turned(&mut s, 0, &[(0.0, -0.058), (0.026, -0.058), (0.033, -0.05)]);
            turned(&mut s, 0, &[(0.033, -0.05), (0.033, 0.048)]);
            turned(&mut s, 1, &[(0.0333, -0.012), (0.0333, 0.016)]);
            turned(&mut s, 2, &[(0.033, 0.048), (0.027, 0.059), (0.025, 0.06)]);
            turned(&mut s, 2, &[(0.025, 0.056), (0.0, 0.056)]);
            s.lift(LOW);
        }
        Thing::Bottle => {
            let body = [
                (0.0, -0.085),
                (0.028, -0.085),
                (0.032, -0.078),
                (0.032, 0.05),
                (0.026, 0.078),
                (0.013, 0.1),
                (0.012, 0.125),
                (0.009, 0.125),
            ];
            turned(&mut s, 0, &body);
            turned(&mut s, 1, &[(0.0324, -0.03), (0.0324, 0.028)]);
            turned(&mut s, 2, &[(0.0145, 0.104), (0.0145, 0.108)]);
            turned(&mut s, 3, &[(0.009, 0.122), (0.0, 0.122)]);
        }
        Thing::Book => {
            // two halves, each risen from the spine
            for side in [-1.0f32, 1.0] {
                let turn = Affine3A::from_rotation_y(-side * 0.38);
                let q = Quat::from_mat3a(&turn.matrix3);
                let at = |x: f32, z: f32| turn.transform_point3(v(side * x, 0.0, z));
                s.cuboid(0, at(0.056, 0.0), v(0.056, 0.089, 0.0011), q);
                s.cuboid(1, at(0.054, 0.0045), v(0.053, 0.086, 0.0035), q);
                let page = turn * Affine3A::from_translation(v(side * 0.054, 0.0, 0.0084));
                for k in 0..17 {
                    let y = 0.07 - 0.0085 * k as f32;
                    // (now and then a paragraph ends)
                    let short = (k as i32 * 7 + side as i32 * 3).rem_euclid(5) == 0;
                    let to = if short { 0.012 } else { 0.042 };
                    patch(&mut s, 2, &page, (-0.042, y - 0.0015), (to, y + 0.0015));
                }
            }
        }
        Thing::Paper => {
            let c = v(0.0, 0.02, 0.0);
            s.cuboid(0, c, v(0.085, 0.14, 0.004), Quat::IDENTITY);
            // the title page, and the back, which everybody else sees
            for back in [false, true] {
                let turn = if back { PI } else { 0.0 };
                let page = Affine3A::from_translation(c)
                    * Affine3A::from_rotation_y(turn)
                    * Affine3A::from_translation(Vec3::Z * 0.0044);
                if back {
                    patch(&mut s, 3, &page, (-0.076, 0.02), (0.076, 0.13));
                } else {
                    patch(&mut s, 2, &page, (-0.076, 0.112), (0.05, 0.13));
                    patch(&mut s, 1, &page, (-0.076, 0.094), (0.076, 0.102));
                    patch(&mut s, 3, &page, (-0.076, 0.03), (0.022, 0.088));
                }
                // three columns, the third beside the picture
                for col in 0..3 {
                    let x = -0.076 + 0.0525 * col as f32;
                    let first = if col == 2 && !back { 0 } else { 8 };
                    for k in first..26 {
                        let y = 0.085 - 0.0083 * k as f32;
                        let short = (k * 5 + col * 3) % 7 == 0;
                        let to = if short { 0.026 } else { 0.047 };
                        patch(&mut s, 1, &page, (x, y - 0.0014), (x + to, y + 0.0014));
                    }
                }
            }
        }
        Thing::Headphones => {
            for side in [-1.0f32, 1.0] {
                // (turned about the ears' line, outwards)
                let mut cup = Shape::default();
                turned(
                    &mut cup,
                    1,
                    &[(0.026, -0.012), (0.036, -0.004), (0.036, 0.006)],
                );
                let shell = [(0.034, 0.005), (0.034, 0.017), (0.025, 0.026), (0.0, 0.027)];
                turned(&mut cup, 0, &shell);
                turned(&mut cup, 2, &[(0.0345, 0.009), (0.0345, 0.012)]);
                let out = Affine3A::from_translation(Vec3::X * side * EAR)
                    * Affine3A::from_rotation_y(side * PI * 0.5);
                s.add(cup, &out);
                s.tube(
                    0,
                    v(side * 0.102, 0.0, 0.03),
                    v(side * 0.1, 0.0, 0.055),
                    0.006,
                );
            }
            // the band over the head, wide and thin
            const STEPS: usize = 10;
            let point = |k: usize, grow: f32| {
                let a = (0.14 + 0.72 * k as f32 / STEPS as f32) * PI;
                let r = v(EAR + 0.016 + grow, 0.0, CROWN + 0.004 + grow);
                (v(a.cos(), 0.0, a.sin()) * r, v(a.cos(), 0.0, a.sin()))
            };
            for (grow, face) in [(0.0f32, -1.0f32), (0.008, 1.0)] {
                for y in [-1.0f32, 1.0] {
                    // (each half from the middle to its edge, which is drawn to the other)
                    let mut last: Option<[u32; 3]> = None;
                    for k in 0..=STEPS {
                        let (at, n) = point(k, grow);
                        let (edge, _) = point(k, 0.004);
                        let ids = [
                            s.vertex(at, n * face),
                            s.vertex(at + Vec3::Y * y * 0.012, n * face),
                            s.vertex(
                                edge + Vec3::Y * y * 0.015,
                                (n * face * 0.3 + Vec3::Y * y).normalize(),
                            ),
                        ];
                        if let Some(l) = last {
                            for i in 0..2 {
                                let q = [l[i], ids[i], ids[i + 1], l[i + 1]];
                                let q = match y * face > 0.0 {
                                    true => [q[3], q[2], q[1], q[0]],
                                    false => q,
                                };
                                s.tri(0, q[0], q[1], q[2]);
                                s.tri(0, q[0], q[2], q[3]);
                            }
                        }
                        last = Some(ids);
                    }
                }
            }
        }
    }
    s.finish()
}

#[cfg(test)]
#[path = "things_tests.rs"]
mod tests;
