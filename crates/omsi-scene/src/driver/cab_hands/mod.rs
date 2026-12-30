//! The driver's hands as the driver sees them (`hands_in_cab`): a model of their own with every
//! finger joint, closed on what they hold (`grip`), in sleeves up to the shoulders (`sleeve`).
//! The passengers' figures have one stiff bone a hand, which does for the views from outside.
//! The skin and the cloth take their colours from the figure at the wheel.

use super::character;
use glam::{Affine3A, Mat3, Mat4, Vec2, Vec3};
use grip::{Bend, Held, Skeleton};
use omsi_geometry::MeshData;
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene, TextureId};
use omsi_sim::human::{HumanType, is_hand};
use omsi_texture::{Image, TextureData};
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, LazyLock};

mod grip;
mod sleeve;

pub(super) use sleeve::FORE;

/// Time constants (s) of the fingers on what they hold.
const FINGER_EASE: f32 = 0.05;
/// How often the fingers of a resting hand move (s), for how long, and how far (radians).
const DRUM_EVERY: f32 = 13.0;
const DRUM_TIME: f32 = 1.1;
const DRUM: f32 = 0.2;
/// Less than this (m) is not worth drawing the hands again.
const STILL: f32 = 2e-5;

struct Model {
    /// The left hand; the right one is its mirror image.
    mesh: MeshData,
    /// Per vertex its bones and their weights.
    skin: Vec<([u8; 4], [f32; 4])>,
    skeleton: Skeleton,
    picture: Image,
    /// The skin's mean colour in the picture (sRGB, 0..1).
    tone: Vec3,
}

fn model() -> &'static Model {
    static MODEL: LazyLock<Model> =
        LazyLock::new(|| read().expect("the hands in the game itself (assets/hands) are readable"));
    &MODEL
}

fn read() -> anyhow::Result<Model> {
    const HAND: &[u8] = include_bytes!("../../../../../assets/hands/hand.glb");
    const SKIN: &[u8] = include_bytes!("../../../../../assets/hands/skin.jpg");
    let m = omsi_o3d::parse_mesh(HAND, Path::new("hand.glb"))?;
    let mesh = omsi_geometry::mesh_from_o3d(&m);
    let mut joints = [Vec3::ZERO; grip::BONES.len()];
    for j in &m.joints {
        if let Some(k) = grip::BONES.iter().position(|b| *b == j.name) {
            joints[k] = Vec3::new(j.position.x, j.position.z, j.position.y);
        }
    }
    let mut skin = vec![([0u8; 4], [0.0f32; 4]); mesh.positions.len()];
    let mut used = vec![0usize; skin.len()];
    let mut tips = [Vec3::ZERO; 5];
    for b in &m.bones {
        let Some(k) = grip::BONES.iter().position(|n| *n == b.name) else {
            continue;
        };
        for w in &b.weights {
            let v = w.vertex as usize;
            if used[v] < 4 {
                skin[v].0[used[v]] = k as u8;
                skin[v].1[used[v]] = w.weight;
                used[v] += 1;
            }
        }
        // the last bone of a finger ends in the middle of its tip
        if k > grip::FOREARM && (k - 2) % 3 == 2 {
            let way = (joints[k] - joints[k - 1]).normalize_or(Vec3::Y);
            let far = |v: &u32| (mesh.positions[*v as usize] - joints[k]).dot(way);
            let own: Vec<u32> = b
                .weights
                .iter()
                .filter(|w| w.weight > 0.6)
                .map(|w| w.vertex)
                .collect();
            let long = own.iter().map(far).fold(0.0, f32::max);
            let end: Vec<Vec3> = own
                .iter()
                .filter(|v| (long - 0.014..long - 0.002).contains(&far(v)))
                .map(|v| mesh.positions[*v as usize])
                .collect();
            tips[(k - 2) / 3] = end.iter().sum::<Vec3>() / end.len().max(1) as f32;
        }
    }
    let picture = omsi_texture::decode_bytes(SKIN, Path::new("skin.jpg"))?;
    let tone = mesh
        .uvs
        .iter()
        .map(|uv| texel(&picture.rgba, picture.width, picture.height, *uv))
        .sum::<Vec3>()
        / mesh.uvs.len().max(1) as f32;
    Ok(Model {
        skeleton: Skeleton::new(&joints, tips),
        mesh,
        skin,
        picture,
        tone,
    })
}

fn texel(rgba: &[u8], w: u32, h: u32, uv: Vec2) -> Vec3 {
    let at = |v: f32, n: u32| ((v.rem_euclid(1.0) * n as f32) as u32).min(n.max(1) - 1) as usize;
    let i = (at(uv.y, h) * w as usize + at(uv.x, w)) * 4;
    rgba.get(i..i + 3).map_or(Vec3::ZERO, |c| {
        Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32) / 255.0
    })
}

/// The colours of a driver's skin and sleeves (sRGB, 0..1), and whether the forearms are bare
/// (no `cloth`: the whole arms are).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    skin: Vec3,
    cloth: Option<Vec3>,
    bare: bool,
}

const PLAIN_SKIN: Vec3 = Vec3::new(0.78, 0.58, 0.47);
const PLAIN_CLOTH: Vec3 = Vec3::new(0.16, 0.2, 0.3);

/// Whether a colour can be somebody's skin.
fn skin_like(c: Vec3) -> bool {
    c.x > 0.12 && c.x > c.y * 1.08 && c.y > c.z * 1.02 && c.x < c.z * 3.2
}

/// The middle colour of `c` by brightness, averaged with its neighbours.
fn middle(mut c: Vec<Vec3>) -> Option<Vec3> {
    if c.len() < 8 {
        return None;
    }
    c.sort_by(|a, b| a.element_sum().total_cmp(&b.element_sum()));
    let m = &c[c.len() * 2 / 5..c.len() * 3 / 5 + 1];
    Some(m.iter().sum::<Vec3>() / m.len() as f32)
}

/// Whether `c` is the skin `skin`, in the light or in a crease.
fn is_skin(c: Vec3, skin: Vec3) -> bool {
    let share = |c: Vec3| c / c.element_sum().max(0.05);
    c.distance(skin) < 0.3 && share(c).distance(share(skin)) < 0.07
}

/// How the figure `ty` is coloured: its hands' skin (its face's where the hands show none), and
/// its arms' cloth.
fn look_of(root: &Path, ty: &HumanType) -> Look {
    let dirs = ty.texture_dirs(root);
    let dirs: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
    let (mut hands, mut face) = (Vec::new(), Vec::new());
    let (mut arms, mut fore) = (Vec::new(), Vec::new());
    for m in &ty.meshes {
        let pictures: Vec<Option<(Vec<u8>, u32, u32)>> = m
            .materials
            .iter()
            .map(|mat| {
                let path = omsi_texture::find_texture(&mat.texture, &dirs)?;
                match character::picture(&path) {
                    Some(t) => Some(small(&t)),
                    None => omsi_texture::gpu::load_gpu_fast(&path)
                        .ok()
                        .map(|(t, _)| small(&t)),
                }
            })
            .collect();
        for &(first, count, slot) in &m.data.ranges {
            let Some(Some((rgba, w, h))) = pictures.get(slot as usize) else {
                continue;
            };
            for &v in &m.data.indices[first as usize..(first + count) as usize] {
                let (Some(inf), Some(uv)) = (m.skin.get(v as usize), m.data.uvs.get(v as usize))
                else {
                    continue;
                };
                let c = texel(rgba, *w, *h, *uv);
                let on = |slot: usize| {
                    (0..inf.n as usize).any(|k| inf.slot[k] as usize == slot && inf.weight[k] > 0.5)
                };
                if is_hand(inf, 0) || is_hand(inf, 1) {
                    hands.push(c);
                } else if on(super::cab_fold::HEAD_SLOT) {
                    face.push(c);
                } else if super::UPPER_ARM_SLOT.iter().any(|&s| on(s)) {
                    arms.push(c);
                } else if super::FOREARM_SLOT.iter().any(|&s| on(s)) {
                    fore.push(c);
                }
            }
        }
    }
    let skin = |c: Vec<Vec3>| middle(c.into_iter().filter(|c| skin_like(*c)).collect());
    let skin = skin(hands).or_else(|| skin(face)).unwrap_or(PLAIN_SKIN);
    look_from(skin, arms, fore)
}

/// The look of somebody whose upper arms and forearms have the colours `arms` and `fore`.
fn look_from(skin: Vec3, arms: Vec<Vec3>, fore: Vec<Vec3>) -> Look {
    let skins = fore.iter().filter(|c| is_skin(**c, skin)).count();
    let bare = fore.len() >= 8 && skins * 2 > fore.len();
    let cloth = |c: Vec<Vec3>| middle(c.into_iter().filter(|c| !is_skin(*c, skin)).collect());
    let cloth = if bare {
        cloth(arms)
    } else {
        Some(cloth(fore).or_else(|| cloth(arms)).unwrap_or(PLAIN_CLOTH))
    };
    Look { skin, cloth, bare }
}

/// A picture's pixels, from a level small enough to sample.
fn small(t: &TextureData) -> (Vec<u8>, u32, u32) {
    let k = (0..t.levels.len())
        .find(|k| t.width >> k <= 256)
        .unwrap_or(t.levels.len().saturating_sub(1));
    let (w, h) = ((t.width >> k).max(1), (t.height >> k).max(1));
    let level = t.levels.get(k).map_or(&[][..], |l| l.as_slice());
    (t.format.decode_level(level, w, h, t.has_alpha), w, h)
}

/// The skin's picture in the tone `skin`.
fn toned(skin: Vec3) -> Image {
    let m = model();
    let by = skin / m.tone.max(Vec3::splat(0.05));
    let mut out = m.picture.clone();
    for c in out.rgba.chunks_exact_mut(4) {
        for k in 0..3 {
            c[k] = (c[k] as f32 * by[k]).min(255.0) as u8;
        }
    }
    out
}

/// The colour of the hand's wrist in the skin tone `skin`: a bare arm goes on with it.
fn wrist_tone(skin: Vec3) -> Vec3 {
    let m = model();
    let end: Vec<Vec3> = (m.mesh.positions.iter().zip(&m.mesh.uvs))
        .filter(|(p, _)| p.y < grip::wrist().y - 0.005)
        .map(|(_, uv)| texel(&m.picture.rgba, m.picture.width, m.picture.height, *uv))
        .collect();
    middle(end).unwrap_or(m.tone) * skin / m.tone.max(Vec3::splat(0.05))
}

/// What a hand is at (person frame).
#[derive(Clone, Copy, Debug)]
pub(super) enum Hold {
    Rim {
        centre: Vec3,
        axis: Vec3,
        radius: f32,
        tube: f32,
    },
    Knob(Vec3),
}

/// The size of a gear lever's knob (radius, m).
const KNOB: f32 = 0.022;

/// Where a hand is and how it lies (person frame, see [`super::Targets`]).
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// The middle of what it holds, or would hold there.
    pub at: Vec3,
    pub dir: Vec3,
    pub palm: Vec3,
    /// How far each finger is open, the thumb first (0..1).
    pub open: [f32; 5],
    pub hold: Hold,
    pub elbow: Vec3,
    pub shoulder: Vec3,
}

/// Where the wrist of a hand is that holds a bar of radius `tube` at `at`.
pub(super) fn wrist_of(side: usize, at: Vec3, dir: Vec3, palm: Vec3, tube: f32) -> Vec3 {
    at + grip::frame(side, dir, palm) * (grip::wrist() - grip::bar_at(tube))
}

/// The pictures of somebody's hands and arms.
pub(super) struct Paint {
    skin: TextureData,
    arms: TextureData,
    bare: bool,
}

impl Paint {
    fn new(root: &Path, ty: &HumanType) -> Paint {
        let look = look_of(root, ty);
        log::debug!("driver: hands of their own, {look:?}");
        let arms = if look.bare {
            sleeve::skin(wrist_tone(look.skin), look.cloth)
        } else {
            sleeve::cloth(look.cloth.unwrap_or(PLAIN_CLOTH))
        };
        Paint {
            skin: TextureData::from_image(toned(look.skin)),
            arms: TextureData::from_image(arms),
            bare: look.bare,
        }
    }

    /// Made by a worker: reading the model and the figure's pictures takes a frame or two.
    pub fn begin(root: &Path, ty: &Arc<HumanType>) -> Receiver<Paint> {
        let (tell, told) = std::sync::mpsc::channel();
        let (root, ty) = (root.to_path_buf(), ty.clone());
        crate::threads::background_pool().spawn(move || {
            let _ = tell.send(Paint::new(&root, &ty));
        });
        told
    }
}

pub(super) struct CabHands {
    /// Per side the hand and the sleeve, with their instances.
    hands: [(MeshId, usize); 2],
    sleeves: [(MeshId, usize); 2],
    bare: bool,
    own: (Vec<TextureId>, Vec<MaterialId>),
    bends: [Option<Bend>; 2],
    /// What each hand was last closed on, and how its fingers lie there.
    closed: [Option<(Held, Bend)>; 2],
    /// Time since the wheel last moved (s).
    rest: f32,
    shown: bool,
    /// The bones and the arm (elbow, shoulder) each side was last drawn with.
    drawn: [Option<([Affine3A; 17], [Vec3; 2])>; 2],
    scratch: (Vec<Vec3>, Vec<Vec3>),
}

impl CabHands {
    pub(super) fn new(
        renderer: &Renderer,
        scene: &mut Scene,
        at: glam::DVec3,
        paint: &Paint,
    ) -> CabHands {
        let mut own = (Vec::new(), Vec::new());
        let mut add_paint = |scene: &mut Scene, picture: &TextureData| {
            let t = renderer.add_texture_data(scene, picture);
            let m = renderer.add_material(scene, Some(t), AlphaMode::Opaque, [1.0; 4], false);
            own.0.push(t);
            own.1.push(m);
            m
        };
        let skin = add_paint(scene, &paint.skin);
        let cloth = add_paint(scene, &paint.arms);
        let add = |scene: &mut Scene, data: &MeshData, material: MaterialId| {
            let mesh = renderer.add_mesh(scene, data);
            let inst = renderer.add_instance(scene, mesh, at, Mat4::IDENTITY, vec![material]);
            renderer.set_params(scene, inst, &[], false, &[]);
            renderer.set_window_only(scene, inst, true);
            (mesh, inst)
        };
        let left = &model().mesh;
        let mut right = left.clone();
        for t in right.indices.chunks_exact_mut(3) {
            t.swap(1, 2);
        }
        let plain = sleeve::mesh();
        CabHands {
            hands: [add(scene, left, skin), add(scene, &right, skin)],
            sleeves: [(); 2].map(|_| add(scene, &plain, cloth)),
            bare: paint.bare,
            own,
            bends: [None; 2],
            closed: [None; 2],
            rest: 0.0,
            shown: false,
            drawn: [None; 2],
            scratch: Default::default(),
        }
    }

    pub(super) fn instances(&self) -> impl Iterator<Item = usize> + '_ {
        self.hands.iter().chain(&self.sleeves).map(|m| m.1)
    }

    pub(super) fn show(&mut self, renderer: &Renderer, scene: &mut Scene, on: bool) {
        if self.shown == on {
            return;
        }
        self.shown = on;
        if !on {
            self.bends = [None; 2];
        }
        for (_, inst) in self.hands.iter().chain(&self.sleeves) {
            renderer.set_params(scene, *inst, &[], on, &[]);
        }
    }

    /// Close the hands on what they hold and draw them there. `moving`: the wheel turns.
    pub(super) fn pose(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        places: &[Place; 2],
        moving: bool,
        dt: f32,
    ) {
        self.rest = if moving { 0.0 } else { self.rest + dt };
        let m = model();
        for (side, p) in places.iter().enumerate() {
            let frame = grip::frame(side, p.dir, p.palm);
            let tube = match p.hold {
                Hold::Rim { tube, .. } => tube,
                Hold::Knob(_) => KNOB,
            };
            let origin = p.at - frame * grip::bar_at(tube);
            // (orthonormal, a mirror image or not: the transpose is the way back)
            let back = frame.transpose();
            let held = match p.hold {
                Hold::Rim {
                    centre,
                    axis,
                    radius,
                    tube,
                } => Held::Rim {
                    centre: back * (centre - origin),
                    axis: back * axis,
                    radius,
                    tube,
                },
                Hold::Knob(at) => Held::Knob {
                    at: back * (at - origin),
                    radius: KNOB,
                },
            };
            let to = match self.closed[side] {
                Some((was, bend)) if was.same(&held) => bend,
                _ => self.closed[side].insert((held, m.skeleton.close(&held))).1,
            };
            let bend = match (&mut self.bends[side], dt > 0.0) {
                (Some(b), true) => {
                    b.towards(&to, 1.0 - (-dt / FINGER_EASE).exp());
                    *b
                }
                (b, _) => *b.insert(to),
            };
            let mut bones = m.skeleton.bones(&bend, p.open, drum(self.rest, side));
            let hand = Affine3A::from_mat3_translation(frame, origin);
            for b in &mut bones {
                *b = hand * *b;
            }
            let wrist = hand.transform_point3(grip::wrist());
            let along = (wrist - p.elbow).normalize_or(p.dir);
            let thumb = (frame.z_axis - along * along.dot(frame.z_axis))
                .normalize_or(along.any_orthonormal_vector());
            let flat = if side == 0 {
                along.cross(thumb)
            } else {
                thumb.cross(along)
            };
            bones[grip::FOREARM] =
                Affine3A::from_mat3_translation(Mat3::from_cols(flat, along, thumb), wrist)
                    * Affine3A::from_translation(-grip::wrist());

            let arm = [p.elbow, p.shoulder];
            let still = self.drawn[side].as_ref().is_some_and(|(b, a)| {
                b.iter().zip(&bones).all(|(a, b)| a.abs_diff_eq(*b, STILL))
                    && a.iter().zip(&arm).all(|(a, b)| a.abs_diff_eq(*b, STILL))
            });
            if still {
                continue;
            }
            self.drawn[side] = Some((bones, arm));
            let (pos, nrm) = &mut self.scratch;
            pos.clear();
            nrm.clear();
            for ((v, n), (slots, weights)) in
                m.mesh.positions.iter().zip(&m.mesh.normals).zip(&m.skin)
            {
                let (mut at, mut way) = (Vec3::ZERO, Vec3::ZERO);
                for (slot, w) in slots.iter().zip(weights).filter(|s| *s.1 > 0.0) {
                    let b = &bones[*slot as usize];
                    at += b.transform_point3(*v) * *w;
                    way += b.transform_vector3(*n) * *w;
                }
                pos.push(at);
                nrm.push(way.normalize_or_zero());
            }
            renderer.update_mesh(scene, self.hands[side].0, pos, nrm, &m.mesh.uvs);
            let arm = sleeve::Arm {
                wrist,
                elbow: p.elbow,
                shoulder: p.shoulder,
                thumb,
            };
            sleeve::drape(&arm, self.bare, pos, nrm);
            renderer.update_mesh(scene, self.sleeves[side].0, pos, nrm, sleeve::uvs());
        }
    }

    pub(super) fn release(self, renderer: &Renderer, scene: &mut Scene) {
        for (mesh, inst) in self.hands.into_iter().chain(self.sleeves) {
            renderer.set_window_only(scene, inst, false);
            renderer.remove_instance(scene, inst);
            renderer.free_mesh(scene, mesh);
        }
        for m in self.own.1 {
            renderer.free_material(scene, m);
        }
        for t in self.own.0 {
            renderer.free_texture(scene, t);
        }
    }
}

/// How far each finger is off what it holds, `rest` seconds after the wheel last moved: now and
/// then one of the hands drums on it once, from the little finger to the index.
fn drum(rest: f32, side: usize) -> [f32; 4] {
    let round = (rest / DRUM_EVERY) as u32;
    if round == 0 || (round % 2) as usize == side {
        return [0.0; 4];
    }
    let t = rest - round as f32 * DRUM_EVERY;
    std::array::from_fn(|f| {
        let t = (t - (3 - f) as f32 * 0.13) / (DRUM_TIME - 0.4);
        DRUM * (t.clamp(0.0, 1.0) * std::f32::consts::PI).sin().powi(2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_has_every_bone_and_whole_weights() {
        let m = model();
        assert!(m.mesh.positions.len() > 1000);
        for (_, w) in &m.skin {
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 0.01);
        }
        assert!(skin_like(m.tone), "{:?}", m.tone);
    }

    #[test]
    fn a_wrist_is_behind_the_bar_on_both_sides() {
        for side in 0..2 {
            let w = wrist_of(side, Vec3::ZERO, Vec3::Y, -Vec3::Z, 0.015);
            assert!(w.y < -0.1 && w.z > 0.01, "{w:?}");
        }
    }

    #[test]
    fn resting_fingers_drum_now_and_then_and_one_hand_at_a_time() {
        let mut most = [0.0f32; 2];
        for k in 0..6000 {
            let d = [0, 1].map(|s| drum(k as f32 * 0.01, s).into_iter().fold(0.0, f32::max));
            assert!(d[0] == 0.0 || d[1] == 0.0);
            most = [most[0].max(d[0]), most[1].max(d[1])];
        }
        assert!(most.iter().all(|m| *m > 0.1));
        assert_eq!(drum(5.0, 0), [0.0; 4]);
    }

    #[test]
    fn skin_is_told_from_a_uniform() {
        for c in [
            [0.85, 0.65, 0.55],
            [0.45, 0.3, 0.22],
            [0.95, 0.8, 0.72],
            [0.17, 0.11, 0.08],
        ] {
            assert!(skin_like(Vec3::from(c)), "{c:?}");
        }
        for c in [
            [0.1, 0.13, 0.25],
            [0.5, 0.5, 0.5],
            [0.95, 0.95, 0.95],
            [0.8, 0.7, 0.1],
        ] {
            assert!(!skin_like(Vec3::from(c)), "{c:?}");
        }
    }

    #[test]
    fn arms_are_bare_where_the_forearms_are_the_hands_skin() {
        let (dark, light) = (Vec3::new(0.4, 0.25, 0.21), Vec3::new(0.8, 0.6, 0.5));
        let (navy, brown) = (Vec3::new(0.1, 0.13, 0.25), Vec3::new(0.3, 0.2, 0.12));
        for skin in [dark, light] {
            let shirt = look_from(skin, vec![navy; 20], vec![skin * 0.9; 20]);
            assert!(shirt.bare && shirt.cloth.is_some_and(|c| c.distance(navy) < 0.01));
            let vest = look_from(skin, vec![skin; 20], vec![skin; 20]);
            assert!(vest.bare && vest.cloth.is_none());
            let jacket = look_from(skin, vec![navy; 20], vec![navy; 20]);
            assert!(!jacket.bare && jacket.cloth.is_some());
        }
        assert!(!look_from(light, vec![brown; 20], vec![brown; 20]).bare);
    }
}
