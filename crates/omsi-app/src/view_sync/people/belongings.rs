//! What people carry and move with, as drawn (`omsi_sim::people::Carry`): bags in a hand,
//! a backpack on the back, a suitcase pulled along, a cane, a rollator, a pram, a wheelchair.
//! Each piece is a model of the props folder (`<piece>.glb`, already in the piece's frame,
//! see `build`), else made here from a few tubes, boxes and rings - one mesh per piece for
//! everybody, one instance per person, kept for the next person when somebody goes. The body is bent to
//! what it holds (`omsi_sim::human::hold`) whichever animation poses it, and every piece is
//! placed from the bones of the pose.

use glam::{Affine3A, Mat4, Quat, Vec2, Vec3};
use hashbrown::HashMap;
use omsi_geometry::MeshData;
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::{Activity, HumanType, SLOTS, hold};
use omsi_sim::people::Carry;
use omsi_sim::people::belongings::WHEELCHAIR_SEAT;
use omsi_sim::view_events::PersonFrame;
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Piece {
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

const PIECES: usize = 9;

/// The pieces of `carry` and the hand of each (0 left, 1 right): one hand or the other by
/// the person, both for two shopping bags.
fn pieces(carry: Carry, id: u32) -> [Option<(Piece, usize)>; 2] {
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

fn mix(id: u32, salt: u64) -> u64 {
    let h = (id as u64 ^ salt.wrapping_mul(0xD6E8_FEB8_6659_FD93)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^ (h >> 31)
}

/// One person's pieces as drawn.
#[derive(Default)]
pub(crate) struct Worn {
    /// What the instances below were taken for.
    carry: Carry,
    /// The pieces' instances.
    inst: [Option<(Piece, usize)>; 2],
    /// Where each piece goes in the person's model frame, and whether it is drawn, as the
    /// last pose had it.
    local: [Mat4; 2],
    show: [bool; 2],
    /// Visibility as last given to the renderer.
    shown: [bool; 2],
    /// Pushing a wheelchair: where the hands are in their stroke (0 … 1).
    stroke: f32,
}

/// Where the back of a figure is: its depth behind the spine (m, negative) and the height of
/// the shoulder blades, by type (`Arc` address).
pub(super) type Backs = HashMap<usize, (f32, f32)>;

/// The back of `ty` in its rest pose: the rearmost point of its mesh across the shoulder
/// blades, near the middle.
pub(super) fn back_of(ty: &HumanType) -> (f32, f32) {
    let r = &ty.rig;
    let z = r.waist.z * 0.3 + r.neck.z * 0.7;
    let back = ty
        .meshes
        .iter()
        .flat_map(|m| m.data.positions.iter())
        .filter(|v| v.x.abs() < 0.1 && (v.z - z).abs() < 0.08)
        .map(|v| v.y)
        .fold(f32::INFINITY, f32::min);
    (if back.is_finite() { back.clamp(-0.3, 0.0) } else { -0.12 }, z)
}

/// Whether drawing person `p` needs the back of their figure.
pub(super) fn needs_back(p: &PersonFrame) -> bool {
    p.carry == Carry::Backpack
}

/// Whether the wheelchair user sits in it now (not on a seat of a bus or a bench).
pub(super) fn in_wheelchair(p: &PersonFrame) -> bool {
    p.carry == Carry::Wheelchair && !matches!(p.facts.activity, Activity::Sit)
}

/// A frame of the floor: x to the right of `fwd`, y along it, z up, at `at`.
fn floor_frame(fwd: Vec3, at: Vec3) -> Mat4 {
    let right = fwd.cross(Vec3::Z);
    Mat4::from_cols(right.extend(0.0), fwd.extend(0.0), Vec3::Z.extend(0.0), at.extend(1.0))
}

/// A frame with z along `up` and y as near `toward` as it can be.
fn upright_frame(up: Vec3, toward: Vec3, at: Vec3) -> Mat4 {
    let z = up.normalize_or(Vec3::Z);
    let y = (toward - z * toward.dot(z)).normalize_or(z.any_orthonormal_vector());
    Mat4::from_cols(y.cross(z).extend(0.0), y.extend(0.0), z.extend(0.0), at.extend(1.0))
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

/// Bend the body to what person `p` carries and work out where each piece goes, in the
/// person's model frame (`worn`). `dt`: seconds since their last pose.
pub(super) fn pose(
    p: &PersonFrame,
    ty: &HumanType,
    bones: &mut [Affine3A; SLOTS],
    worn: &mut Worn,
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
    let speed = p.vel.length() as f32;
    let walking = ((speed - 0.15) / 0.5).clamp(0.0, 1.0);
    if p.carry == Carry::Wheelchair && !seated {
        let hips = hold::hips_at(rig, bones);
        hold::lift(bones, WHEELCHAIR_SEAT + 0.09 - hips.z);
    }
    // the body's frame on the floor, from the torso: where it faces now
    let fwd = {
        let f = hold::torso(bones).transform_vector3(Vec3::Y);
        Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y)
    };
    let right = fwd.cross(Vec3::Z);
    let to_body = |v: Vec3| Vec3::new(v.dot(right), v.dot(fwd), v.z);
    let to_model = |v: Vec3| right * v.x + fwd * v.y + Vec3::Z * v.z;
    let sh = [0, 1].map(|s| to_body(hold::shoulder_at(rig, bones, s)));
    for (k, piece) in list.iter().enumerate() {
        let Some((piece, side)) = *piece else { continue };
        let out = if side == 0 { -1.0 } else { 1.0 };
        let s = sh[side];
        let local = match piece {
            Piece::Handbag | Piece::ShoppingBag | Piece::Briefcase => {
                // the arm hangs with the weight, swinging as the pose swings it
                let wr = to_body(hold::wrist_at(rig, bones, side));
                let lean = if piece == Piece::ShoppingBag { 0.07 } else { 0.04 };
                let target = Vec3::new(
                    s.x + out * lean,
                    wr.y.clamp(s.y - 0.16, s.y + 0.16),
                    s.z - reach * 0.97,
                );
                hold::hold_hand(rig, bones, side, to_model(target), 1.0);
                floor_frame(fwd, hold::wrist_at(rig, bones, side) - Vec3::Z * 0.07)
            }
            Piece::Backpack => {
                let (back, z) = backs.get(&(ty as *const HumanType as usize)).copied().unwrap_or((-0.12, rig.neck.z - 0.2));
                Mat4::from(hold::torso(bones)) * Mat4::from_translation(Vec3::new(0.0, back, z))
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
                // pulled behind, tilted onto its wheels; standing, upright beside them
                let target = Vec3::new(s.x + out * 0.1, s.y - 0.1, s.z - reach * 0.95)
                    .lerp(Vec3::new(s.x + out * 0.18, s.y + 0.02, s.z - reach * 0.9), 1.0 - walking);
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
                // the hands on the push rims, pushing as the chair rolls (a stroke a metre)
                worn.stroke = (worn.stroke + speed * dt / 0.9).fract();
                let swing = (worn.stroke * 2.0 * PI).sin();
                let a = (35.0 + 30.0 * swing * walking).to_radians();
                let chair = Vec3::new(hips.x, hips.y + 0.1, 0.0);
                for sd in 0..2 {
                    let x = if sd == 0 { -RIM_X - 0.03 } else { RIM_X + 0.03 };
                    let c = chair + Vec3::new(x, WHEEL_Y, WHEEL_Z);
                    let rim = c + Vec3::new(0.0, a.sin(), a.cos()) * RIM_R;
                    hold::hold_hand(rig, bones, sd, to_model(rim), 1.0);
                }
                floor_frame(fwd, to_model(chair))
            }
        };
        if piece_on_floor(piece) && seated {
            continue;
        }
        if local.is_finite() {
            worn.local[k] = local;
            worn.show[k] = true;
        }
    }
}

fn piece_on_floor(p: Piece) -> bool {
    matches!(p, Piece::Suitcase | Piece::Rollator | Piece::Pram | Piece::Wheelchair)
}

/// Length of a cane, from the grip to the tip (m).
const CANE: f32 = 0.88;
/// Height of a suitcase's handle above the floor, pulled out (m).
const SUITCASE: f32 = 0.96;
const ROLLATOR_GRIP: f32 = 0.86;
const ROLLATOR_HALF: f32 = 0.24;
const PRAM_BAR: f32 = 1.0;
const PRAM_HALF: f32 = 0.25;
/// A wheelchair's rear wheels (behind the seat's middle, their axle's height), push rims.
const WHEEL_Y: f32 = -0.12;
const WHEEL_Z: f32 = 0.3;
const RIM_X: f32 = 0.335;
const RIM_R: f32 = 0.26;

/// The pieces' meshes and materials, made when first needed, and the instances of people
/// gone, kept for the next.
#[derive(Default)]
pub(crate) struct Kit {
    /// Each piece's mesh, and its own sets of materials (one a colour) when it comes from a
    /// model file.
    meshes: [Option<(MeshId, Option<Vec<Vec<MaterialId>>>)>; PIECES],
    /// The colours of bags and fabrics, then the dark trims, the metal and the tyres.
    colours: Vec<MaterialId>,
    trims: Vec<MaterialId>,
    spare: [Vec<usize>; PIECES],
    /// Where the backs of the figures are (see `back_of`).
    pub(super) backs: Backs,
}

const COLOURS: [[f32; 3]; 8] = [
    [0.07, 0.07, 0.08],
    [0.30, 0.17, 0.09],
    [0.52, 0.11, 0.11],
    [0.11, 0.17, 0.34],
    [0.68, 0.60, 0.46],
    [0.19, 0.31, 0.21],
    [0.42, 0.43, 0.46],
    [0.78, 0.76, 0.70],
];

impl Kit {
    fn materials(&mut self, renderer: &Renderer, scene: &mut Scene) {
        if !self.colours.is_empty() {
            return;
        }
        let plain = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        for c in COLOURS {
            self.colours.push(renderer.add_material(scene, None, AlphaMode::Opaque, plain(c), false));
        }
        for c in [[0.05, 0.05, 0.06], [0.6, 0.61, 0.64], [0.025, 0.025, 0.025]] {
            self.trims.push(renderer.add_material(scene, None, AlphaMode::Opaque, plain(c), false));
        }
    }

    /// An instance of `piece` for person `id`: one of somebody gone, else a new one.
    fn take(&mut self, renderer: &Renderer, scene: &mut Scene, piece: Piece, id: u32) -> usize {
        if let Some(inst) = self.spare[piece as usize].pop() {
            return inst;
        }
        self.materials(renderer, scene);
        let (mesh, own) = self.meshes[piece as usize]
            .get_or_insert_with(|| match load_model(renderer, scene, piece) {
                Some((mesh, mats)) => (mesh, Some(mats)),
                None => (renderer.add_mesh(scene, &build(piece)), None),
            })
            .clone();
        let pick = |n: usize| (mix(id, piece as u64 + 11) % n as u64) as usize;
        let mats = own.map(|sets| sets[pick(sets.len())].clone()).unwrap_or_else(|| {
            let colour = self.colours[pick(COLOURS.len())];
            std::iter::once(colour).chain(self.trims.iter().copied()).collect()
        });
        let inst = renderer.add_instance(scene, mesh, glam::DVec3::ZERO, Mat4::IDENTITY, mats);
        let radius = if piece_on_floor(piece) { 0.9 } else { 0.4 };
        renderer.set_object_culling(scene, inst, radius, 1.0, false);
        inst
    }

    /// Somebody has gone: their pieces hidden (`hidden`) and kept for the next person.
    pub(super) fn give_back(&mut self, worn: &mut Worn, hidden: &mut Vec<usize>) {
        for (piece, inst) in worn.inst.iter_mut().filter_map(Option::take) {
            hidden.push(inst);
            self.spare[piece as usize].push(inst);
        }
        worn.carry = Carry::None;
        worn.shown = [false; 2];
    }

    /// Draw person `p`'s pieces where the pose put them, the body drawn at `at` turned by
    /// `xf`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn place(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        p: &PersonFrame,
        worn: &mut Worn,
        at: glam::DVec3,
        xf: Mat4,
        interior: f32,
        hidden: &mut Vec<usize>,
    ) {
        if worn.carry != p.carry {
            self.give_back(worn, hidden);
            worn.carry = p.carry;
        }
        if p.carry == Carry::None {
            return;
        }
        let list = pieces(p.carry, p.id);
        let away = p.hidden == Some(true);
        for k in 0..2 {
            let Some((piece, _)) = list[k] else { continue };
            let show = worn.show[k] && !away;
            if worn.inst[k].is_none() {
                if !show {
                    continue;
                }
                let inst = self.take(renderer, scene, piece, p.id);
                hidden.retain(|h| *h != inst);
                worn.inst[k] = Some((piece, inst));
                worn.shown[k] = false;
            }
            let Some((_, inst)) = worn.inst[k] else { continue };
            if show {
                renderer.set_transform(scene, inst, at, xf * worn.local[k]);
                renderer.set_interior(scene, inst, interior);
            }
            if show != worn.shown[k] {
                renderer.set_params(scene, inst, &[], show, &[]);
                worn.shown[k] = show;
            }
        }
    }
}

/// The folder of the pieces' models: `OMSI_PROPS_DIR`, else `props` in the user's folder.
fn props_dir() -> Option<std::path::PathBuf> {
    omsi_cfg::flags::OMSI_PROPS_DIR
        .var()
        .map(std::path::PathBuf::from)
        .or_else(|| omsi_cfg::folders::user_dir().map(|d| d.join("props")))
        .filter(|d| d.is_dir())
}

/// `piece`'s model from the props folder, with a set of materials for each of its colours
/// (`props.json`: the materials tinted, the colours): none there, the piece is made.
fn load_model(renderer: &Renderer, scene: &mut Scene, piece: Piece) -> Option<(MeshId, Vec<Vec<MaterialId>>)> {
    let dir = props_dir()?;
    let name = format!("{piece:?}").to_ascii_lowercase();
    let path = dir.join(format!("{name}.glb"));
    let bytes = std::fs::read(&path).ok()?;
    let model = match omsi_o3d::parse_mesh(&bytes, &path) {
        Ok(m) => m,
        Err(e) => {
            log::warn!("props: {}: {e}", path.display());
            return None;
        }
    };
    let texs: Vec<_> = model
        .materials
        .iter()
        .map(|m| {
            (!m.texture.is_empty())
                .then(|| omsi_texture::gpu::load_gpu(&dir.join(&m.texture)).ok())
                .flatten()
                .map(|(img, _)| renderer.add_texture_data(scene, &img))
        })
        .collect();
    let base: Vec<MaterialId> = model
        .materials
        .iter()
        .zip(&texs)
        .map(|(m, t)| renderer.add_material(scene, *t, AlphaMode::Opaque, m.diffuse, false))
        .collect();
    let (tint, colours) = palette(&dir, &name);
    let mut sets: Vec<Vec<MaterialId>> = colours
        .iter()
        .map(|c| {
            let mut set = base.clone();
            for &k in tint.iter().filter(|&&k| k < base.len()) {
                set[k] = renderer.add_material(scene, texs[k], AlphaMode::Opaque, [c[0], c[1], c[2], 1.0], false);
            }
            set
        })
        .collect();
    if sets.is_empty() {
        sets.push(base);
    }
    Some((renderer.add_mesh(scene, &omsi_geometry::mesh_from_o3d(&model)), sets))
}

/// The materials of `name` that take a colour and its colours, from `props.json`.
fn palette(dir: &std::path::Path, name: &str) -> (Vec<usize>, Vec<[f32; 3]>) {
    let json: Option<serde_json::Value> = std::fs::read_to_string(dir.join("props.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let Some(entry) = json.as_ref().and_then(|j| j.get(name)) else { return (Vec::new(), Vec::new()) };
    let tint = entry["tint"].as_array().into_iter().flatten().filter_map(|v| v.as_u64()).map(|v| v as usize).collect();
    let colours = entry["colours"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let c: Vec<f32> = c.as_array()?.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect();
            (c.len() == 3).then(|| [c[0], c[1], c[2]])
        })
        .collect();
    (tint, colours)
}

/// Generated geometry: tubes, boxes and rings, in up to four material slots (0 the piece's
/// colour, 1 dark trims, 2 metal, 3 tyres).
#[derive(Default)]
struct Shape {
    pos: Vec<Vec3>,
    nrm: Vec<Vec3>,
    idx: [Vec<u32>; 4],
}

const MAIN: usize = 0;
const DARK: usize = 1;
const METAL: usize = 2;
const TYRE: usize = 3;

impl Shape {
    fn vertex(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.pos.push(p);
        self.nrm.push(n);
        (self.pos.len() - 1) as u32
    }

    fn tri(&mut self, slot: usize, a: u32, b: u32, c: u32) {
        self.idx[slot].extend([a, b, c]);
    }

    /// A box of half sizes `half` about `c`, turned by `rot`.
    fn cuboid(&mut self, slot: usize, c: Vec3, half: Vec3, rot: Quat) {
        for axis in 0..3 {
            for sign in [-1.0f32, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = sign;
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let corner = |a: f32, b: f32| {
                    let mut q = n * half;
                    q[u] = a * half[u];
                    q[v] = b * half[v];
                    c + rot * q
                };
                let nn = rot * n;
                let k = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .map(|(a, b)| self.vertex(corner(a, b), nn));
                self.tri(slot, k[0], k[1], k[2]);
                self.tri(slot, k[0], k[2], k[3]);
            }
        }
    }

    /// A round tube of radius `r` from `a` to `b` (open ends: too thin to see into).
    fn tube(&mut self, slot: usize, a: Vec3, b: Vec3, r: f32) {
        const SIDES: usize = 6;
        let axis = (b - a).normalize_or(Vec3::Z);
        let (u, v) = axis.any_orthonormal_pair();
        let base = self.pos.len() as u32;
        for k in 0..SIDES {
            let t = k as f32 / SIDES as f32 * 2.0 * PI;
            let n = u * t.cos() + v * t.sin();
            self.vertex(a + n * r, n);
            self.vertex(b + n * r, n);
        }
        for k in 0..SIDES as u32 {
            let j = (k + 1) % SIDES as u32;
            self.tri(slot, base + 2 * k, base + 2 * j, base + 2 * j + 1);
            self.tri(slot, base + 2 * k, base + 2 * j + 1, base + 2 * k + 1);
        }
    }

    /// A ring (a wheel's tyre, a push rim) about `axis` through `c`.
    fn ring(&mut self, slot: usize, c: Vec3, axis: Vec3, big: f32, small: f32, seg: usize) {
        const SIDES: usize = 5;
        let axis = axis.normalize_or(Vec3::X);
        let (u, v) = axis.any_orthonormal_pair();
        let base = self.pos.len() as u32;
        for i in 0..seg {
            let a = i as f32 / seg as f32 * 2.0 * PI;
            let out = u * a.cos() + v * a.sin();
            for k in 0..SIDES {
                let b = k as f32 / SIDES as f32 * 2.0 * PI;
                let n = out * b.cos() + axis * b.sin();
                self.vertex(c + out * big + n * small, n);
            }
        }
        let at = |i: usize, k: usize| base + ((i % seg) * SIDES + k % SIDES) as u32;
        for i in 0..seg {
            for k in 0..SIDES {
                let (a, b, c2, d) = (at(i, k), at(i + 1, k), at(i + 1, k + 1), at(i, k + 1));
                self.tri(slot, a, b, c2);
                self.tri(slot, a, c2, d);
            }
        }
    }

    /// The spokes of a wheel: `n` tubes from its hub to its rim.
    fn spokes(&mut self, c: Vec3, axis: Vec3, r: f32, n: usize) {
        let (u, v) = axis.normalize_or(Vec3::X).any_orthonormal_pair();
        for k in 0..n {
            let a = k as f32 / n as f32 * PI;
            let d = u * a.cos() + v * a.sin();
            self.tube(METAL, c - d * r, c + d * r, 0.004);
        }
    }

    /// A curved sheet (a pram's hood): the arc of radius `r` about the x axis through `c`
    /// from angle `a0` to `a1` (0 forward, π/2 up), `half` wide.
    fn hood(&mut self, slot: usize, c: Vec3, r: f32, half: f32, a0: f32, a1: f32) {
        const SEG: usize = 8;
        let base = self.pos.len() as u32;
        for i in 0..=SEG {
            let a = a0 + (a1 - a0) * i as f32 / SEG as f32;
            let n = Vec3::new(0.0, a.cos(), a.sin());
            self.vertex(c + n * r - Vec3::X * half, n);
            self.vertex(c + n * r + Vec3::X * half, n);
        }
        for i in 0..SEG as u32 {
            let k = base + 2 * i;
            self.tri(slot, k, k + 2, k + 3);
            self.tri(slot, k, k + 3, k + 1);
        }
    }

    fn finish(self) -> MeshData {
        let mut ranges = Vec::new();
        let mut indices = Vec::new();
        for (slot, list) in self.idx.iter().enumerate() {
            if !list.is_empty() {
                ranges.push((indices.len() as u32, list.len() as u32, slot as u32));
                indices.extend(list);
            }
        }
        MeshData {
            uvs: vec![Vec2::ZERO; self.pos.len()],
            positions: self.pos,
            normals: self.nrm,
            ranges,
            indices,
            one_sided: false,
        }
    }
}

/// Mirrored on x: the same for the left (x < 0) and the right.
fn both(f: &mut impl FnMut(f32)) {
    f(-1.0);
    f(1.0);
}

/// The mesh of a piece, in its own frame (x right, y forward, z up; see `pose` for where
/// its origin is).
fn build(piece: Piece) -> MeshData {
    let mut s = Shape::default();
    let q0 = Quat::IDENTITY;
    let v = Vec3::new;
    match piece {
        // (hanging from the grip, the origin; long side along the way walked)
        Piece::Handbag => {
            s.cuboid(MAIN, v(0.0, 0.0, -0.27), v(0.06, 0.15, 0.11), q0);
            s.cuboid(DARK, v(0.0, 0.0, -0.165), v(0.063, 0.152, 0.012), q0);
            s.cuboid(METAL, v(0.064, 0.0, -0.2), v(0.004, 0.022, 0.014), q0);
            both(&mut |x| s.tube(DARK, v(0.0, 0.09 * x, -0.16), v(0.0, 0.025 * x, 0.0), 0.008));
            s.tube(DARK, v(0.0, -0.025, 0.0), v(0.0, 0.025, 0.0), 0.008);
        }
        Piece::ShoppingBag => {
            s.cuboid(MAIN, v(0.0, 0.0, -0.33), v(0.08, 0.19, 0.2), q0);
            s.cuboid(DARK, v(0.0, 0.0, -0.33), v(0.082, 0.1, 0.08), q0);
            both(&mut |x| s.tube(DARK, v(0.0, 0.1 * x, -0.13), v(0.0, 0.02 * x, 0.0), 0.006));
        }
        Piece::Briefcase => {
            s.cuboid(MAIN, v(0.0, 0.0, -0.21), v(0.05, 0.21, 0.15), q0);
            both(&mut |x| s.cuboid(METAL, v(0.0, 0.12 * x, -0.055), v(0.052, 0.015, 0.008), q0));
            both(&mut |x| s.tube(DARK, v(0.0, 0.06 * x, -0.06), v(0.0, 0.05 * x, -0.005), 0.009));
            s.tube(DARK, v(0.0, -0.05, -0.005), v(0.0, 0.05, -0.005), 0.011);
        }
        // (the origin on the back between the shoulder blades, the body in front: +y)
        Piece::Backpack => {
            s.cuboid(MAIN, v(0.0, -0.09, -0.08), v(0.15, 0.085, 0.22), q0);
            s.cuboid(MAIN, v(0.0, -0.065, 0.14), v(0.145, 0.06, 0.02), q0);
            s.cuboid(DARK, v(0.0, -0.19, -0.16), v(0.11, 0.025, 0.1), q0);
            s.tube(DARK, v(-0.04, -0.06, 0.17), v(0.04, -0.06, 0.17), 0.008);
            both(&mut |x| {
                s.cuboid(DARK, v(0.08 * x, 0.0, 0.15), v(0.025, 0.04, 0.008), q0);
                s.cuboid(DARK, v(0.09 * x, -0.005, -0.12), v(0.02, 0.008, 0.1), q0);
            });
        }
        // (on its wheels at the origin, the handle up z to `SUITCASE`, the case behind it: -y)
        Piece::Suitcase => {
            s.cuboid(MAIN, v(0.0, -0.13, 0.32), v(0.2, 0.115, 0.27), q0);
            s.cuboid(DARK, v(0.0, -0.13, 0.32), v(0.203, 0.118, 0.012), q0);
            s.cuboid(DARK, v(0.0, -0.13, 0.6), v(0.06, 0.02, 0.012), q0);
            both(&mut |x| {
                s.tube(METAL, v(0.11 * x, -0.015, 0.58), v(0.11 * x, -0.015, SUITCASE), 0.008);
                s.ring(TYRE, v(0.17 * x, -0.03, 0.035), Vec3::X, 0.025, 0.012, 10);
            });
            s.tube(DARK, v(-0.12, -0.015, SUITCASE), v(0.12, -0.015, SUITCASE), 0.014);
        }
        // (the grip at the origin, the shaft down -z, the crook forward)
        Piece::Cane => {
            s.tube(DARK, v(0.0, 0.0, 0.0), v(0.0, 0.0, -CANE + 0.03), 0.011);
            s.tube(DARK, v(0.0, -0.03, 0.01), v(0.0, 0.1, 0.01), 0.013);
            s.tube(TYRE, v(0.0, 0.0, -CANE + 0.03), v(0.0, 0.0, -CANE), 0.016);
        }
        // (the floor under the middle of the grips at the origin, the frame in front)
        Piece::Rollator => {
            let (h, x0) = (ROLLATOR_GRIP, ROLLATOR_HALF);
            both(&mut |x| {
                s.tube(DARK, v(x0 * x, -0.06, h), v(x0 * x, 0.07, h), 0.017);
                s.tube(METAL, v(x0 * x, 0.0, h), v(0.26 * x, -0.06, 0.1), 0.012);
                s.tube(METAL, v(x0 * x, 0.03, h - 0.06), v(0.25 * x, 0.52, 0.1), 0.012);
                s.ring(TYRE, v(0.27 * x, -0.06, 0.095), Vec3::X, 0.075, 0.02, 14);
                s.ring(TYRE, v(0.26 * x, 0.52, 0.095), Vec3::X, 0.075, 0.02, 14);
                s.tube(DARK, v(x0 * x, 0.06, h), v(x0 * x, 0.1, h - 0.1), 0.005);
            });
            s.tube(METAL, v(-0.24, 0.24, 0.52), v(0.24, 0.24, 0.52), 0.01);
            s.cuboid(MAIN, v(0.0, 0.24, 0.56), v(0.2, 0.12, 0.012), q0);
            s.cuboid(DARK, v(0.0, 0.3, 0.42), v(0.17, 0.09, 0.07), q0);
        }
        // (the floor under the middle of the push bar at the origin, the pram in front)
        Piece::Pram => {
            let h = PRAM_BAR;
            s.tube(DARK, v(-PRAM_HALF, 0.0, h), v(PRAM_HALF, 0.0, h), 0.02);
            both(&mut |x| {
                s.tube(METAL, v(0.23 * x, 0.0, h), v(0.25 * x, 0.18, 0.14), 0.012);
                s.tube(METAL, v(0.23 * x, 0.06, h - 0.2), v(0.22 * x, 0.7, 0.11), 0.012);
                s.tube(METAL, v(0.24 * x, 0.15, 0.3), v(0.22 * x, 0.6, 0.3), 0.009);
                s.ring(TYRE, v(0.27 * x, 0.18, 0.14), Vec3::X, 0.12, 0.025, 16);
                s.ring(TYRE, v(0.24 * x, 0.7, 0.11), Vec3::X, 0.09, 0.022, 14);
                s.spokes(v(0.27 * x, 0.18, 0.14), Vec3::X, 0.12, 3);
            });
            s.cuboid(MAIN, v(0.0, 0.45, 0.62), v(0.21, 0.27, 0.12), q0);
            s.cuboid(DARK, v(0.0, 0.45, 0.745), v(0.212, 0.272, 0.01), q0);
            s.hood(MAIN, v(0.0, 0.3, 0.74), 0.18, 0.215, PI * 0.5, PI);
            s.cuboid(DARK, v(0.0, 0.42, 0.28), v(0.18, 0.2, 0.05), q0);
        }
        // (the floor under the middle of the seat at the origin, facing +y)
        Piece::Wheelchair => {
            let seat = WHEELCHAIR_SEAT;
            s.cuboid(MAIN, v(0.0, 0.02, seat - 0.03), v(0.22, 0.21, 0.03), q0);
            s.cuboid(MAIN, v(0.0, -0.22, seat + 0.22), v(0.22, 0.015, 0.2), Quat::from_rotation_x(-0.08));
            s.cuboid(DARK, v(0.0, 0.42, 0.14), v(0.17, 0.08, 0.01), q0);
            s.tube(METAL, v(-0.31, WHEEL_Y, WHEEL_Z), v(0.31, WHEEL_Y, WHEEL_Z), 0.012);
            both(&mut |x| {
                s.tube(METAL, v(0.23 * x, -0.22, seat - 0.04), v(0.23 * x, -0.25, seat + 0.45), 0.012);
                s.tube(METAL, v(0.23 * x, -0.25, seat + 0.45), v(0.23 * x, -0.35, seat + 0.45), 0.012);
                s.tube(DARK, v(0.23 * x, -0.3, seat + 0.45), v(0.23 * x, -0.36, seat + 0.45), 0.017);
                s.tube(METAL, v(0.23 * x, -0.22, seat - 0.04), v(0.23 * x, 0.24, seat - 0.04), 0.012);
                s.tube(METAL, v(0.21 * x, 0.24, seat - 0.04), v(0.19 * x, 0.42, 0.15), 0.011);
                s.tube(METAL, v(0.25 * x, -0.12, seat - 0.04), v(0.25 * x, -0.12, seat + 0.17), 0.01);
                s.cuboid(DARK, v(0.25 * x, 0.0, seat + 0.18), v(0.025, 0.13, 0.015), q0);
                s.tube(METAL, v(0.2 * x, 0.3, seat - 0.04), v(0.2 * x, 0.32, 0.07), 0.01);
                s.ring(TYRE, v(0.2 * x, 0.32, 0.065), Vec3::X, 0.05, 0.016, 10);
                let wheel = v(0.3 * x, WHEEL_Y, WHEEL_Z);
                s.ring(TYRE, wheel, Vec3::X, WHEEL_Z - 0.02, 0.02, 24);
                s.ring(METAL, v(RIM_X * x, WHEEL_Y, WHEEL_Z), Vec3::X, RIM_R, 0.009, 20);
                s.spokes(wheel, Vec3::X, WHEEL_Z - 0.03, 6);
            });
        }
    }
    s.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_piece_has_a_mesh_with_its_slots() {
        for piece in [
            Piece::Handbag,
            Piece::ShoppingBag,
            Piece::Briefcase,
            Piece::Backpack,
            Piece::Suitcase,
            Piece::Cane,
            Piece::Rollator,
            Piece::Pram,
            Piece::Wheelchair,
        ] {
            let m = build(piece);
            assert!(!m.indices.is_empty(), "{piece:?}");
            assert_eq!(m.positions.len(), m.normals.len());
            assert_eq!(m.positions.len(), m.uvs.len());
            assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
            assert!(m.ranges.iter().all(|r| r.2 < 4));
            assert!(m.normals.iter().all(|n| (n.length() - 1.0).abs() < 1e-3));
            // (a handful of draws a person: none of them heavy)
            assert!(m.indices.len() / 3 < 2500, "{piece:?}: {} triangles", m.indices.len() / 3);
        }
    }

    #[test]
    fn wheels_stand_on_the_floor() {
        for piece in [Piece::Suitcase, Piece::Rollator, Piece::Pram, Piece::Wheelchair] {
            let low = build(piece).positions.iter().map(|p| p.z).fold(f32::INFINITY, f32::min);
            assert!(low.abs() < 0.012, "{piece:?}: lowest point {low}");
        }
    }

    #[test]
    fn two_shopping_bags_take_both_hands() {
        let [a, b] = pieces(Carry::ShoppingBags, 5);
        assert_eq!(a, Some((Piece::ShoppingBag, 0)));
        assert_eq!(b, Some((Piece::ShoppingBag, 1)));
        assert_eq!(pieces(Carry::None, 5), [None, None]);
    }

    #[test]
    fn the_handle_reaches_the_hand() {
        let sh = [Vec3::new(-0.18, 0.0, 1.43), Vec3::new(0.18, 0.0, 1.43)];
        let reach = 0.6;
        let (mid, y, z) = push_grips(sh, reach, PRAM_BAR, 0.19);
        assert!(mid.abs() < 1e-6 && (z - PRAM_BAR).abs() < 1e-6);
        let d = Vec3::new(0.19, y, z).distance(sh[1]);
        assert!(d <= reach + 1e-4 && d > reach * 0.9, "{d}");
    }
}
