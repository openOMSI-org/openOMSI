//! What people carry and move with, posed (`crate::people::Carry`): bags in a hand, a
//! backpack on the back, a suitcase pulled along, a cane, a rollator, a pram, a wheelchair.
//! The body is bent to what it holds (`hold`) whichever animation poses it, and every piece
//! is placed from the bones of the pose. `mesh` makes a piece when no model of it is found.

use super::{Activity, HAND, HumanType, MAIN, Pack, SLOTS, hold};
use crate::people::belongings::WHEELCHAIR_SEAT;
use crate::people::{Carry, Place};
use crate::view_events::PersonFrame;
use glam::{Affine3A, Mat4, Vec3};
use hashbrown::HashMap;
use std::f32::consts::PI;

#[cfg(test)]
mod carried_tests;
pub(super) mod chair;
pub mod mesh;
pub mod model;
pub mod phone;
pub mod things;
pub mod umbrella;
pub mod wheels;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Piece {
    Handbag,
    ShoppingBag,
    Briefcase,
    Backpack,
    Suitcase,
    Cane,
    Rollator,
    Pram,
    Wheelchair,
}

pub const PIECES: usize = 9;

impl Piece {
    /// Every piece, in the order of their discriminants.
    pub const ALL: [Piece; PIECES] = [
        Piece::Handbag,
        Piece::ShoppingBag,
        Piece::Briefcase,
        Piece::Backpack,
        Piece::Suitcase,
        Piece::Cane,
        Piece::Rollator,
        Piece::Pram,
        Piece::Wheelchair,
    ];

    /// The piece's name in the props folder: its base model is `<name>.glb`, a drop-in
    /// variant `<name>__<variant>.glb` (see `model`).
    pub fn name(self) -> &'static str {
        match self {
            Piece::Handbag => "handbag",
            Piece::ShoppingBag => "shoppingbag",
            Piece::Briefcase => "briefcase",
            Piece::Backpack => "backpack",
            Piece::Suitcase => "suitcase",
            Piece::Cane => "cane",
            Piece::Rollator => "rollator",
            Piece::Pram => "pram",
            Piece::Wheelchair => "wheelchair",
        }
    }

    /// The piece a props-folder name stands for, if it is one.
    pub fn from_name(name: &str) -> Option<Piece> {
        Piece::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// Which of `count` variants of `piece` person `id` gets: the same for the same id on
/// every computer (a LAN client draws the host's people with their own), as long as both
/// have the same models in the props folder. No variant (the made-up shape) or one: 0.
pub fn variant_index(id: u32, piece: Piece, count: usize) -> usize {
    if count <= 1 {
        return 0;
    }
    (mix(id, piece as u64 + 7919) % count as u64) as usize
}

/// The pieces of `carry` and the hand of each (0 left, 1 right): one hand or the other by
/// the person, both for two shopping bags.
pub fn pieces(carry: Carry, id: u32) -> [Option<(Piece, usize)>; 2] {
    // (mostly the right hand)
    let hand = if mix(id, 3) % 10 < 7 { 1 } else { 0 };
    let one = |p| [Some((p, hand)), None];
    match carry {
        Carry::None => [None, None],
        Carry::Handbag => one(Piece::Handbag),
        Carry::ShoppingBag => one(Piece::ShoppingBag),
        Carry::ShoppingBags => [Some((Piece::ShoppingBag, 0)), Some((Piece::ShoppingBag, 1))],
        Carry::Backpack => one(Piece::Backpack),
        Carry::Briefcase => one(Piece::Briefcase),
        Carry::Suitcase => one(Piece::Suitcase),
        Carry::Cane => one(Piece::Cane),
        Carry::Rollator => one(Piece::Rollator),
        Carry::Pram => one(Piece::Pram),
        Carry::Wheelchair => one(Piece::Wheelchair),
    }
}

pub fn mix(id: u32, salt: u64) -> u64 {
    let h =
        (id as u64 ^ salt.wrapping_mul(0xD6E8_FEB8_6659_FD93)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^ (h >> 31)
}

/// Where each piece goes in the person's model frame, and whether it is drawn, as the last
/// pose had it.
#[derive(Default)]
pub struct Pose {
    pub local: [Mat4; 2],
    pub show: [bool; 2],
    /// Pushing a wheelchair.
    drive: chair::Drive,
    /// Of a piece on wheels, as they go over the floor.
    pub rolled: wheels::Rolled,
    pub umbrella: umbrella::Held,
}

/// How `slot` has moved from the pose `stood` to `bones`.
fn moved(stood: &[Affine3A; SLOTS], bones: &[Affine3A; SLOTS], slot: usize) -> Mat4 {
    Mat4::from(bones[slot] * stood[slot].inverse())
}

impl Pose {
    /// `p` has fallen from the pose `stood`: the pieces go with the hand or the back that has
    /// them. A suitcase is let go of and stays standing.
    pub fn fall(&mut self, p: &PersonFrame, stood: &[Affine3A; SLOTS], bones: &[Affine3A; SLOTS]) {
        for (local, piece) in self.local.iter_mut().zip(pieces(p.carry, p.id)) {
            let slot = match piece {
                None | Some((Piece::Suitcase, _)) => continue,
                Some((Piece::Backpack, _)) => MAIN,
                Some((_, side)) => HAND[side],
            };
            *local = moved(stood, bones, slot) * *local;
        }
    }
}

/// Where the back of a figure is: its depth behind the spine (m, negative) and the height of
/// the shoulder blades, by type (`Arc` address).
pub type Backs = HashMap<usize, (f32, f32)>;

/// The back of `ty` in its rest pose: the rearmost point of its mesh across the shoulder
/// blades, near the middle.
pub fn back_of(ty: &HumanType) -> (f32, f32) {
    let r = &ty.rig;
    let z = r.waist.z * 0.3 + r.neck.z * 0.7;
    let back = ty
        .meshes
        .iter()
        .flat_map(|m| m.data.positions.iter())
        .filter(|v| v.x.abs() < 0.1 && (v.z - z).abs() < 0.08)
        .map(|v| v.y)
        .fold(f32::INFINITY, f32::min);
    (
        if back.is_finite() {
            back.clamp(-0.3, 0.0)
        } else {
            -0.12
        },
        z,
    )
}

/// Whether drawing person `p` needs the back of their figure.
pub fn needs_back(p: &PersonFrame) -> bool {
    p.carry == Carry::Backpack
}

/// Whether the wheelchair user sits in it now (not on a seat of a bus or a bench).
pub fn in_wheelchair(p: &PersonFrame) -> bool {
    p.carry == Carry::Wheelchair && !matches!(p.facts.activity, Activity::Sit)
}

/// The footrest for the feet of whoever sits in a wheelchair (see `PoseInput::footrest`):
/// where the ankle goes, the middle of the foot on it.
pub fn footrest() -> glam::Vec2 {
    glam::Vec2::new(CHAIR_AHEAD + FOOTREST_Y - 0.06, FOOTREST_Z)
}

/// A frame of the floor: x to the right of `fwd`, y along it, z up, at `at`.
fn floor_frame(fwd: Vec3, at: Vec3) -> Mat4 {
    let right = fwd.cross(Vec3::Z);
    Mat4::from_cols(
        right.extend(0.0),
        fwd.extend(0.0),
        Vec3::Z.extend(0.0),
        at.extend(1.0),
    )
}

/// A frame with z along `up` and y as near `toward` as it can be.
fn upright_frame(up: Vec3, toward: Vec3, at: Vec3) -> Mat4 {
    let z = up.normalize_or(Vec3::Z);
    let y = (toward - z * toward.dot(z)).normalize_or(z.any_orthonormal_vector());
    Mat4::from_cols(
        y.cross(z).extend(0.0),
        y.extend(0.0),
        z.extend(0.0),
        at.extend(1.0),
    )
}

/// The bar, the grips or the handle of something pushed in front, for the hands of a body
/// whose shoulders are at `sh`: as far forward as the arms reach down to `height` (m above
/// the floor), `half` either side of the middle. In the body's floor frame (x right, y
/// forward).
fn push_grips(sh: [Vec3; 2], reach: f32, height: f32, half: f32) -> (f32, f32, f32) {
    let mid = (sh[0].x + sh[1].x) * 0.5;
    let y = sh
        .iter()
        .zip([-half, half])
        .map(|(s, x)| {
            let (dx, dz) = (mid + x - s.x, s.z - height);
            s.y + (reach * reach - dx * dx - dz * dz).max(0.2 * 0.2).sqrt()
        })
        .fold(f32::INFINITY, f32::min);
    (mid, y, height)
}

/// Half the width of a bus saloon (m): the wall a piece must stay inside of, near
/// enough for every bus the game carries (the MAN EN92's door thresholds are at
/// x = 1.222). A piece at a corner place - a seat against the window, a standing
/// place against the wall - is shifted inwards by however much of it would cross.
const SALOON_HALF: f32 = 1.22;

const DOORWAY: f32 = 0.12;

/// How far a piece reaches sideways of its anchor (m), for keeping it in the saloon.
fn piece_radius(piece: Piece) -> f32 {
    match piece {
        Piece::Backpack => 0.28,
        Piece::Handbag | Piece::ShoppingBag => 0.24,
        Piece::Briefcase => 0.26,
        Piece::Cane => 0.12,
        Piece::Suitcase => 0.32,
        Piece::Rollator | Piece::Pram => 0.34,
        Piece::Wheelchair => 0.4,
    }
}

/// The shift (in the person's model frame) that keeps a piece anchored at `anchor`
/// (model frame) inside the saloon, for somebody at bus-frame place `at` facing
/// `heading` (degrees, 0 forwards): nothing while it fits, inwards by the excess
/// at a corner place. Nobody has a place within `DOORWAY` of the bus's side: whoever stands
/// there is in the doorway, or out of it on the lift's platform, and keeps their piece.
fn contain_delta(anchor: Vec3, at: Vec3, heading: f64, radius: f32) -> Vec3 {
    let (sin, cos) = (heading as f32).to_radians().sin_cos();
    let fwd = glam::Vec2::new(sin, cos);
    let right = glam::Vec2::new(cos, -sin);
    let bus_x = at.x + right.x * anchor.x + fwd.x * anchor.y;
    let excess = bus_x.abs() + radius - SALOON_HALF;
    if excess <= 0.0 || at.x.abs() > SALOON_HALF - DOORWAY {
        return Vec3::ZERO;
    }
    let shift = glam::Vec2::new(-bus_x.signum() * excess, 0.0);
    Vec3::new(shift.dot(right), shift.dot(fwd), 0.0)
}

/// Bend the body to what person `p` carries and work out where each piece goes, in the
/// person's model frame (`worn`). `dt`: seconds since their last pose.
pub fn pose(
    p: &PersonFrame,
    ty: &HumanType,
    bones: &mut [Affine3A; SLOTS],
    worn: &mut Pose,
    backs: &Backs,
    dt: f32,
) {
    worn.show = [false; 2];
    let list = pieces(p.carry, p.id);
    if list[0].is_none() {
        return;
    }
    let rig = &ty.rig;
    let reach = rig.upper_arm + rig.forearm;
    let seated = matches!(p.facts.activity, Activity::Sit);
    // inside a bus, and where in it: a corner place puts a backpack through the
    // window and a bag through the wall unless the piece is kept in the saloon
    let in_bus = match p.place {
        Place::Bus(_, at) => Some(at),
        Place::Ground => None,
    };
    let lap = seated && in_bus.is_some();
    let speed = p.vel.length() as f32;
    let walking = ((speed - 0.15) / 0.5).clamp(0.0, 1.0);
    let heading = match p.place {
        Place::Bus(..) => p.lheading,
        Place::Ground => p.heading,
    };
    if !seated {
        worn.rolled.roll(speed, heading, dt);
    }
    if p.carry == Carry::Wheelchair && !seated {
        let hips = hold::hips_at(rig, bones);
        hold::lift(bones, WHEELCHAIR_SEAT + CHAIR_HIPS - hips.z);
        worn.drive.roll(speed, heading, dt);
        hold::bow(rig, bones, worn.drive.bow(), worn.drive.hands());
    }
    // the body's frame on the floor, from the torso: where it faces now (a wheelchair stands
    // as the hips in it do, whichever way its rider turns to look)
    let fwd = if p.carry == Carry::Wheelchair {
        hold::hips_forward(bones)
    } else {
        let f = hold::torso(bones).transform_vector3(Vec3::Y);
        Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y)
    };
    let right = fwd.cross(Vec3::Z);
    let to_body = |v: Vec3| Vec3::new(v.dot(right), v.dot(fwd), v.z);
    let to_model = |v: Vec3| right * v.x + fwd * v.y + Vec3::Z * v.z;
    let sh = [0, 1].map(|s| to_body(hold::shoulder_at(rig, bones, s)));
    for (k, piece) in list.iter().enumerate() {
        let Some((piece, side)) = *piece else {
            continue;
        };
        let out = if side == 0 { -1.0 } else { 1.0 };
        let s = sh[side];
        let local = match piece {
            Piece::Handbag | Piece::ShoppingBag | Piece::Briefcase if lap => {
                // on the lap, held by its handle: hanging beside a corner seat it
                // would be through the wall
                let hips = to_body(hold::hips_at(rig, bones));
                let at = Vec3::new(0.0, hips.y + 0.3, hips.z + 0.38);
                hold::hold_hand(rig, bones, side, to_model(at), 1.0);
                floor_frame(fwd, to_model(at))
            }
            Piece::Handbag | Piece::ShoppingBag | Piece::Briefcase => {
                // the arm hangs with the weight, swinging as the pose swings it
                let wr = to_body(hold::wrist_at(rig, bones, side));
                let lean = if piece == Piece::ShoppingBag {
                    0.07
                } else {
                    0.04
                };
                let target = Vec3::new(
                    s.x + out * lean,
                    wr.y.clamp(s.y - 0.16, s.y + 0.16),
                    s.z - reach * 0.97,
                );
                hold::hold_hand(rig, bones, side, to_model(target), 1.0);
                floor_frame(fwd, hold::wrist_at(rig, bones, side) - Vec3::Z * 0.07)
            }
            Piece::Backpack if lap => {
                // on the lap, back panel to the belly: on the back of a corner
                // seat it is through the seat back and the window
                let hips = to_body(hold::hips_at(rig, bones));
                let at = Vec3::new(0.0, hips.y + 0.16, hips.z + 0.2);
                floor_frame(-fwd, to_model(at))
            }
            Piece::Backpack => {
                let (back, z) = backs
                    .get(&(ty as *const HumanType as usize))
                    .copied()
                    .unwrap_or((-0.12, rig.neck.z - 0.2));
                Mat4::from(hold::torso(bones)) * Mat4::from_translation(Vec3::new(0.0, back, z))
            }
            Piece::Cane if lap => {
                // upright between the knees, tip on the floor ahead of the seat
                let hips = to_body(hold::hips_at(rig, bones));
                let grip = Vec3::new(0.0, hips.y + 0.3, hips.z + 0.32);
                hold::hold_hand(rig, bones, side, to_model(grip), 1.0);
                let grip = hold::wrist_at(rig, bones, side) - Vec3::Z * 0.05;
                let c = (grip.z / CANE).clamp(0.0, 1.0);
                let down = -Vec3::Z * c + fwd * (1.0 - c * c).sqrt();
                upright_frame(-down, fwd, grip)
            }
            Piece::Cane => {
                // planted a little ahead and out, moved on with every other step
                let step = (p.anim.phase * PI).sin() * 0.1 * walking;
                let target = Vec3::new(s.x + out * 0.1, s.y + 0.14 + step, s.z - reach * 0.88);
                hold::hold_hand(rig, bones, side, to_model(target), 1.0);
                let grip = hold::wrist_at(rig, bones, side) - Vec3::Z * 0.05;
                let c = (grip.z / CANE).clamp(0.0, 1.0);
                let along = (fwd * 0.85 + right * out * 0.5).normalize();
                let down = -Vec3::Z * c + along * (1.0 - c * c).sqrt();
                upright_frame(-down, fwd, grip)
            }
            Piece::Suitcase => {
                // pulled behind, tilted onto its wheels; standing, upright beside them, the
                // hand up at its handle
                let up = (SUITCASE + 0.06).clamp(s.z - reach * 0.9, s.z - 0.2);
                let target = Vec3::new(s.x + out * 0.1, s.y - 0.1, s.z - reach * 0.95)
                    .lerp(Vec3::new(s.x + out * 0.18, s.y + 0.12, up), 1.0 - walking);
                hold::hold_hand(rig, bones, side, to_model(target), 1.0);
                let grip = hold::wrist_at(rig, bones, side) - Vec3::Z * 0.06;
                let toward = (fwd * walking - right * out * (1.0 - walking)).normalize_or(fwd);
                let c = (grip.z / SUITCASE).clamp(0.0, 1.0);
                let up = Vec3::Z * c + toward * (1.0 - c * c).sqrt();
                upright_frame(up, toward, grip - up * SUITCASE)
            }
            Piece::Rollator | Piece::Pram => {
                let (height, half) = match piece {
                    Piece::Rollator => (ROLLATOR_GRIP + 0.05, ROLLATOR_HALF),
                    _ => (PRAM_BAR + 0.05, 0.19),
                };
                let (mid, y, z) = push_grips(sh, reach * 0.93, height, half);
                for (sd, x) in [(0, -half), (1, half)] {
                    hold::hold_hand(rig, bones, sd, to_model(Vec3::new(mid + x, y, z)), 1.0);
                }
                floor_frame(fwd, to_model(Vec3::new(mid, y, 0.0)))
            }
            Piece::Wheelchair => {
                if seated {
                    continue;
                }
                let hips = to_body(hold::hips_at(rig, bones));
                // the hands on the push rims, pushing as the chair rolls (see `chair`)
                let chair = Vec3::new(hips.x, hips.y + CHAIR_AHEAD, 0.0);
                for sd in 0..2 {
                    let rim = to_model(chair + worn.drive.wrist(sd));
                    hold::hold_hand(rig, bones, sd, rim, worn.drive.hands());
                }
                floor_frame(fwd, to_model(chair))
            }
        };
        if piece_on_floor(piece) && seated {
            continue;
        }
        let local = match in_bus {
            Some(at) if speed < 0.15 => {
                let anchor = Vec3::new(local.w_axis.x, local.w_axis.y, local.w_axis.z);
                let delta = contain_delta(anchor, at, p.lheading, piece_radius(piece));
                if piece == Piece::Wheelchair {
                    // (whoever sits in it goes with it)
                    hold::shift(bones, delta);
                }
                Mat4::from_translation(delta) * local
            }
            _ => local,
        };
        if local.is_finite() {
            worn.local[k] = local;
            worn.show[k] = true;
        }
    }
}

/// The hands (left, right) that have a bag, a cane or something else (in the hand `other`:
/// an umbrella, a drink) in them, and where a backpack is: what the arms are free to do
/// besides.
pub fn hands(p: &PersonFrame, other: Option<usize>) -> ([bool; 2], Pack) {
    let mut busy = [false; 2];
    let mut pack = Pack::None;
    for (piece, side) in pieces(p.carry, p.id).into_iter().flatten() {
        match piece {
            Piece::Backpack if matches!(p.facts.activity, Activity::Sit) => {
                let aboard = matches!(p.place, Place::Bus(..));
                pack = if aboard { Pack::Lap } else { Pack::None };
            }
            Piece::Backpack => pack = Pack::Back,
            Piece::Rollator | Piece::Pram | Piece::Wheelchair => busy = [true; 2],
            _ => busy[side] = true,
        }
    }
    if let Some(side) = other {
        busy[side] = true;
    }
    (busy, pack)
}

/// Whether person `p` has a hand to raise at a bus. `umbrellas`: see `PeopleFrame`.
pub fn has_free_hand(p: &PersonFrame, umbrellas: Option<bool>) -> bool {
    let drink = umbrellas.and_then(|_| things::drink(p.id, p.carry));
    let umbrella = umbrellas == Some(true) && umbrella::owns(p.id, p.carry);
    let other = drink
        .map(|_| things::LEFT)
        .or_else(|| umbrella.then(|| umbrella::hand(p.id, p.carry)));
    hands(p, other).0 != [true; 2]
}

pub fn piece_on_floor(p: Piece) -> bool {
    matches!(
        p,
        Piece::Suitcase | Piece::Rollator | Piece::Pram | Piece::Wheelchair
    )
}

/// Length of a cane, from the grip to the tip (m).
pub(crate) const CANE: f32 = 0.88;
/// Height of a suitcase's handle above the floor, pulled out (m).
pub(crate) const SUITCASE: f32 = 0.96;
pub(crate) const ROLLATOR_GRIP: f32 = 0.86;
pub(crate) const ROLLATOR_HALF: f32 = 0.24;
pub(crate) const PRAM_BAR: f32 = 1.0;
pub(crate) const PRAM_HALF: f32 = 0.25;
/// A wheelchair's rear wheels (behind the seat's middle, their axle's height), push rims.
pub(crate) const WHEEL_Y: f32 = -0.12;
pub(crate) const WHEEL_Z: f32 = 0.3;
/// The hip joints of whoever sits in it over its seat, and how far its middle is in front of
/// them; its footrest: how far in front of the seat's middle, how high.
pub const CHAIR_HIPS: f32 = 0.09;
pub(crate) const CHAIR_AHEAD: f32 = 0.03;
pub(crate) const FOOTREST_Y: f32 = 0.42;
pub(crate) const FOOTREST_Z: f32 = 0.15;
pub(crate) const RIM_X: f32 = 0.335;
pub(crate) const RIM_R: f32 = 0.26;
