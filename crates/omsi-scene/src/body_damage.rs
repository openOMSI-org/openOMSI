//! The blows a vehicle's body took, worked out mesh by mesh away from the drawing thread: the
//! dents first, then the panes that fell, then the cracks and scratches on what is left.

use crate::{VehicleRender, gpu_mesh_of};
use glam::Vec3;
use omsi_geometry::MeshData;
use omsi_geometry::damage::{self as shape, Dent, Glass, Scratch, Scuff};
use omsi_render::PreparedMesh;
use omsi_sim::VehicleType;
use omsi_sim::vehicle::{BodyMark, BrokenGlass};
use std::sync::Arc;

/// A scratch layer grown past this many vertices takes no more.
const MOST_SCRATCHED: usize = 120_000;

/// What a vehicle took that is not drawn yet.
#[derive(Debug, Clone, Copy)]
pub enum Blow {
    Glass(BrokenGlass),
    Mark(BodyMark),
}

/// A broken pane of a vehicle.
pub struct BrokenPane {
    pub glass: BrokenGlass,
    /// The instance of its cracks, and of its rim once it fell.
    pub overlay: Option<usize>,
    pub rim: Option<Arc<Rim>>,
    pub fallen: bool,
}

/// What a tempered pane that fell leaves in its frame, and how far the blows moved it.
#[derive(Clone)]
pub struct Rim {
    pub data: MeshData,
    pub moved: Vec<Vec3>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rub {
    Scratch(Scratch),
    Scuff(Scuff),
}

pub struct ScratchLayer {
    pub mesh: usize,
    pub instance: usize,
    pub data: Arc<MeshData>,
    pub rubs: Arc<Vec<Rub>>,
}

/// What the type says of a mesh.
#[derive(Default, Clone)]
pub struct MeshKind {
    /// Read from its file again (an AI vehicle's): its panes are told apart here.
    pub dropped: bool,
    /// Follows its bones (bellows): it takes no dent.
    pub skinned: bool,
    pub glass_slots: Vec<u32>,
}

impl MeshKind {
    pub fn of(ty: &VehicleType, mesh: usize) -> MeshKind {
        MeshKind {
            dropped: ty.mesh_dropped(mesh),
            skinned: !ty.meshes[mesh].skin.is_empty(),
            glass_slots: ty.glass_slots(mesh).unwrap_or_default(),
        }
    }
}

/// What one mesh takes, and how it was before.
#[derive(Default)]
pub struct MeshWork {
    pub mesh: usize,
    kind: MeshKind,
    /// Each with the number of its blow, which all the meshes it reaches share.
    dents: Vec<(usize, Dent)>,
    all_glass: bool,
    panes: Vec<BrokenGlass>,
    lost: Vec<(Vec3, Option<BrokenGlass>)>,
    rubs: Vec<Rub>,
    body: Option<(Arc<MeshData>, Arc<Vec<Vec3>>)>,
    /// The broken panes still in their frames, drawn already.
    whole: Vec<BrokenGlass>,
    rims: Vec<(BrokenGlass, Arc<Rim>)>,
    some_fell: bool,
    layer: Option<(Arc<MeshData>, Arc<Vec<Rub>>)>,
    wheel: Option<Arc<MeshData>>,
}

impl MeshWork {
    /// Whether the mesh is still the one this was worked out from (a plugin may have changed
    /// it meanwhile).
    pub fn fits(&self, render: &VehicleRender) -> bool {
        let now = render.damaged.iter().find(|d| d.0 == self.mesh);
        match (now, &self.body) {
            (None, None) => true,
            (Some((_, _, now)), Some((then, _))) => Arc::ptr_eq(now, then),
            _ => false,
        }
    }

    /// Take note of how the mesh is now.
    pub fn look_at(&mut self, render: &VehicleRender) {
        let mesh = self.mesh;
        let moved = render.bent.iter().find(|(m, _)| *m == mesh);
        let body = render.damaged.iter().find(|d| d.0 == mesh);
        self.body =
            body.map(|(_, _, data)| (data.clone(), moved.map(|m| m.1.clone()).unwrap_or_default()));
        let panes = || render.broken_panes.iter().filter(|p| p.glass.mesh == mesh);
        let falls = |glass| self.lost.iter().any(|l| l.1 == Some(glass));
        self.whole = (panes().filter(|p| !p.fallen).map(|p| p.glass))
            .filter(|g| !self.panes.contains(g))
            .collect();
        self.some_fell = panes().any(|p| p.fallen && !falls(p.glass));
        self.rims = panes()
            .filter_map(|p| Some((p.glass, p.rim.clone()?)))
            .collect();
        let layer = render.scratch_layers.iter().find(|l| l.mesh == mesh);
        self.layer = layer.map(|l| (l.data.clone(), l.rubs.clone()));
        let wheel = render.wheels.iter().find(|w| w.0 == mesh);
        self.wheel = wheel.map(|w| w.1.clone());
    }
}

/// What came out of a [`MeshWork`]; None: as it was.
#[derive(Default)]
pub struct Shaped {
    pub body: Option<(MeshData, Vec<Vec3>)>,
    pub panes: Vec<(BrokenGlass, PaneNow)>,
    pub layer: Option<(MeshData, Vec<Rub>)>,
    pub wheel: Option<Arc<MeshData>>,
}

pub enum PaneNow {
    Cracks(MeshData),
    Rim(Rim),
    /// It is the pane of an earlier blow, or none at all.
    Same,
    /// It fell after an earlier blow.
    Gone,
}

/// A [`MeshWork`] worked out, ready to draw: `panes` has a mesh for each of the shape's panes
/// that is drawn.
pub struct MeshDone {
    pub work: MeshWork,
    pub shaped: Shaped,
    pub body: Option<PreparedMesh>,
    pub panes: Vec<Option<PreparedMesh>>,
    pub layer: Option<PreparedMesh>,
}

/// What `render` has waiting, up to the next repair, by the mesh it is for.
pub fn next_work(
    render: &mut VehicleRender,
    kind: impl Fn(usize) -> Option<MeshKind>,
) -> Vec<MeshWork> {
    let mut works: Vec<MeshWork> = Vec::new();
    let (mut blow, mut last) = (0, None);
    while let Some(next) =
        (render.waiting).pop_front_if(|b| !matches!(b, Blow::Mark(BodyMark::Repaired)))
    {
        let mesh = match next {
            Blow::Glass(g) => g.mesh,
            Blow::Mark(BodyMark::Dent(d)) => d.mesh,
            Blow::Mark(BodyMark::Scratch(s)) => s.mesh,
            Blow::Mark(BodyMark::Scuff(s)) => s.mesh,
            Blow::Mark(BodyMark::PaneLost { mesh, .. }) => mesh,
            Blow::Mark(BodyMark::Repaired) => continue,
        };
        let k = match works.iter().position(|w| w.mesh == mesh) {
            Some(k) => k,
            None => {
                let Some(kind) = kind(mesh) else {
                    continue;
                };
                works.push(MeshWork {
                    mesh,
                    kind,
                    ..Default::default()
                });
                works.len() - 1
            }
        };
        let work = &mut works[k];
        match next {
            Blow::Glass(glass) => {
                render.broken_panes.push(BrokenPane {
                    glass,
                    overlay: None,
                    rim: None,
                    fallen: false,
                });
                work.panes.push(glass);
            }
            Blow::Mark(BodyMark::Dent(_)) if work.kind.skinned => {}
            Blow::Mark(BodyMark::Dent(d)) => {
                if last != Some(d.dent.seed) {
                    blow += 1;
                    last = Some(d.dent.seed);
                }
                work.all_glass = d.glass;
                work.dents.push((blow, d.dent));
            }
            Blow::Mark(BodyMark::Scratch(s)) => work.rubs.push(Rub::Scratch(s.scratch)),
            Blow::Mark(BodyMark::Scuff(s)) => work.rubs.push(Rub::Scuff(s.scuff)),
            Blow::Mark(BodyMark::PaneLost { point, .. }) => {
                // its cracks: of this mesh's broken panes, those where it was hit
                let pane = (render.broken_panes.iter_mut())
                    .filter(|p| p.glass.mesh == mesh)
                    .min_by(|a, b| {
                        let far = |p: &BrokenPane| p.glass.point.distance_squared(point);
                        far(a).total_cmp(&far(b))
                    });
                match pane {
                    Some(pane) if pane.fallen => {}
                    Some(pane) => {
                        pane.fallen = true;
                        work.lost.push((point, Some(pane.glass)));
                    }
                    None => work.lost.push((point, None)),
                }
            }
            Blow::Mark(BodyMark::Repaired) => {}
        }
    }
    for work in &mut works {
        work.look_at(render);
    }
    works
}

/// A mesh being worked on.
struct Shaping<'a> {
    work: &'a MeshWork,
    body: Arc<MeshData>,
    moved: Arc<Vec<Vec3>>,
    rims: Vec<(BrokenGlass, Rim)>,
    cut: Option<shape::Cut>,
    bent: bool,
    out: Shaped,
}

/// Work out all of `works`, the meshes one blow reaches together. `model`: a mesh as the type
/// has it.
pub fn shape_all(
    works: &[MeshWork],
    model: impl Fn(usize) -> Option<MeshData> + Sync,
) -> Vec<Shaped> {
    let helpers = works.len().saturating_sub(1).min(3);
    let mut all: Vec<(&MeshWork, Option<Shaping>)> = works.iter().map(|w| (w, None)).collect();
    omsi_cfg::par::frame_each(&mut all, helpers, |(work, shaping)| {
        *shaping = Shaping::start(work, &model);
    });
    let blows = works.iter().flat_map(|w| &w.dents);
    for blow in 1..=blows.map(|d| d.0).max().unwrap_or(0) {
        let each = |all: &mut [(&MeshWork, Option<Shaping>)],
                    f: &(dyn Fn(&mut Shaping, &Dent) + Sync)| {
            omsi_cfg::par::frame_each(all, helpers, |(work, shaping)| {
                if let Some(shaping) = shaping {
                    (work.dents.iter().filter(|d| d.0 == blow)).for_each(|d| f(shaping, &d.1));
                }
            });
        };
        for coarser in shape::COARSER {
            let fits = std::sync::atomic::AtomicBool::new(true);
            each(&mut all, &|s, dent| {
                if !s.cut(dent, coarser) {
                    fits.store(false, std::sync::atomic::Ordering::Relaxed);
                }
            });
            if fits.into_inner() {
                break;
            }
            each(&mut all, &|s, _| s.undo_cut());
        }
        each(&mut all, &|s, dent| s.push_in(dent));
    }
    omsi_cfg::par::frame_each(&mut all, helpers, |(_, shaping)| {
        if let Some(shaping) = shaping {
            shaping.finish(&model);
        }
    });
    all.into_iter()
        .map(|(_, shaping)| shaping.map_or_else(Shaped::default, |s| s.out))
        .collect()
}

impl<'a> Shaping<'a> {
    fn start(
        work: &'a MeshWork,
        model: &impl Fn(usize) -> Option<MeshData>,
    ) -> Option<Shaping<'a>> {
        let (body, moved) = match (&work.body, &work.wheel) {
            (Some((body, moved)), _) => (body.clone(), moved.clone()),
            (None, Some(wheel)) => (wheel.clone(), Arc::default()),
            (None, None) => (Arc::new(model(work.mesh)?), Arc::default()),
        };
        let mut out = Shaped::default();
        if work.wheel.is_none()
            && work.body.is_none()
            && work.rubs.iter().any(|r| matches!(r, Rub::Scuff(_)))
        {
            out.wheel = Some(body.clone());
        }
        Some(Shaping {
            work,
            body,
            moved,
            rims: match work.dents.is_empty() {
                true => Vec::new(),
                false => (work.rims.iter())
                    .map(|(g, r)| (*g, (**r).clone()))
                    .collect(),
            },
            cut: None,
            bent: false,
            out,
        })
    }

    /// Whether any of it is left to bend (see [`nothing`]).
    fn is_there(&self) -> bool {
        self.body.indices != [0, 1, 2]
    }

    fn cut(&mut self, dent: &Dent, coarser: f32) -> bool {
        self.cut = None;
        if !self.is_there() {
            return true;
        }
        let (body, moved) = (
            Arc::make_mut(&mut self.body),
            Arc::make_mut(&mut self.moved),
        );
        self.cut = shape::cut_finer(body, moved, dent, coarser);
        self.cut.is_some()
    }

    fn undo_cut(&mut self) {
        if let Some(cut) = self.cut.take() {
            cut.undo(
                Arc::make_mut(&mut self.body),
                Arc::make_mut(&mut self.moved),
            );
        }
    }

    fn push_in(&mut self, dent: &Dent) {
        for (_, rim) in &mut self.rims {
            shape::apply_dent(&mut rim.data, &mut rim.moved, dent, &[]);
        }
        if !self.is_there() {
            return;
        }
        let kind = &self.work.kind;
        let body = Arc::make_mut(&mut self.body);
        let all: Vec<u32>;
        let glass = if self.work.all_glass {
            all = body.ranges.iter().map(|r| r.2).collect();
            &all
        } else {
            &kind.glass_slots
        };
        self.bent |= shape::push_in(body, Arc::make_mut(&mut self.moved), dent, glass);
    }

    fn finish(&mut self, model: &impl Fn(usize) -> Option<MeshData>) {
        let work = self.work;
        let mut changed = self.bent;
        if changed || !work.panes.is_empty() || !work.lost.is_empty() {
            let rest = shape::unbent(&self.body, &self.moved);
            let model = (work.some_fell).then(|| model(work.mesh)).flatten();
            let there = |point| {
                model
                    .as_ref()
                    .is_none_or(|m| shape::has_pane(&rest, m, point))
            };
            self.lay_panes(&rest, there);
            for (point, _) in &work.lost {
                if there(*point)
                    && let island = shape::pane_island(&rest, *point)
                    && let Some(left) = shape::without_pane(&self.body, &rest, &island)
                {
                    self.body = Arc::new(left);
                    changed = true;
                }
            }
            if self.body.indices.is_empty() {
                (self.body, self.moved) = (Arc::new(nothing()), Arc::default());
            }
        }
        self.out.panes.extend(
            std::mem::take(&mut self.rims)
                .into_iter()
                .map(|(glass, rim)| (glass, PaneNow::Rim(rim))),
        );
        self.lay_rubs(changed);
        if changed {
            let (body, moved) = (&mut self.body, &mut self.moved);
            self.out.body = Some((
                std::mem::take(Arc::make_mut(body)),
                std::mem::take(Arc::make_mut(moved)),
            ));
        }
    }

    /// The cracks of the panes that broke, bent or fell.
    fn lay_panes(&mut self, rest: &MeshData, there: impl Fn(Vec3) -> bool) {
        let work = self.work;
        let falls = |g: &BrokenGlass| work.lost.iter().any(|l| l.1 == Some(*g));
        let mut panes: Vec<_> = work.whole.iter().map(|g| (*g, false)).collect();
        let known = |g: &BrokenGlass| work.panes.contains(g) || work.whole.contains(g);
        let lost = work.lost.iter().filter_map(|l| l.1);
        panes.extend(lost.filter(|g| !known(g)).map(|g| (g, false)));
        panes.extend(work.panes.iter().map(|g| (*g, true)));
        let gone: Vec<bool> = (panes.iter())
            .map(|(g, new)| *new && !there(g.point))
            .collect();
        // (an AI vehicle's pane hit in two places is two here: the first of them stands for it)
        let islands: Vec<Option<Vec<usize>>> = (panes.iter().zip(&gone))
            .map(|((g, _), gone)| {
                (work.kind.dropped && !gone).then(|| shape::pane_island(rest, g.point))
            })
            .collect();
        let first = |k: usize| {
            let same = |i: &Option<Vec<usize>>| i.is_some() && *i == islands[k];
            islands.iter().position(same).unwrap_or(k)
        };
        for (k, &(glass, new)) in panes.iter().enumerate() {
            if gone[k] {
                self.out.panes.push((glass, PaneNow::Gone));
                continue;
            }
            let twice = new && first(k) != k;
            let fell = (0..panes.len()).any(|o| first(o) == first(k) && falls(&panes[o].0));
            if !self.bent && !new && !fell {
                continue;
            }
            let now = Some(&*self.body);
            let pane = if twice {
                PaneNow::Same
            } else if fell && glass.glass == Glass::Tempered {
                PaneNow::Rim(Rim::of(rest, &self.body, &glass))
            } else {
                let BrokenGlass {
                    seed,
                    point,
                    energy,
                    ..
                } = glass;
                PaneNow::Cracks(shape::glass_crack_mesh(
                    rest,
                    now,
                    seed,
                    point,
                    energy,
                    glass.glass,
                ))
            };
            let pane = match pane {
                PaneNow::Cracks(d) | PaneNow::Rim(Rim { data: d, .. }) if d.indices.is_empty() => {
                    PaneNow::Same
                }
                pane => pane,
            };
            self.out.panes.push((glass, pane));
        }
    }

    /// The scratches: the new ones added to the layer, or all of them laid anew on a mesh that
    /// `changed`.
    fn lay_rubs(&mut self, changed: bool) {
        let work = self.work;
        let (layer, old) = match &work.layer {
            Some((layer, old)) => (Some(&**layer), old.as_slice()),
            None => (None, &[][..]),
        };
        if work.rubs.is_empty() && !(changed && !old.is_empty()) {
            return;
        }
        let (mut meshes, mut rubs) = (Vec::new(), Vec::new());
        let mut vertices = 0;
        if !changed {
            vertices = layer.map_or(0, |l| l.positions.len());
            rubs.extend_from_slice(old);
        }
        let again = if changed { old } else { &[] };
        for rub in again.iter().chain(&work.rubs) {
            if vertices > MOST_SCRATCHED {
                break;
            }
            let fresh = match rub {
                Rub::Scratch(s) => shape::scratch_mesh(&self.body, s),
                Rub::Scuff(s) => shape::scuff_mesh(&self.body, s),
            };
            if !fresh.indices.is_empty() {
                vertices += fresh.positions.len();
                meshes.push(fresh);
                rubs.push(*rub);
            }
        }
        if meshes.is_empty() && (layer.is_none() || !changed) {
            return;
        }
        let before = layer.filter(|_| !changed);
        let mut all = joined(before.into_iter().chain(&meshes));
        fill_slots(&mut all);
        self.out.layer = Some((all, rubs));
    }
}

impl Rim {
    fn of(rest: &MeshData, now: &MeshData, glass: &BrokenGlass) -> Rim {
        let rim = |now| shape::glass_rim_mesh(rest, now, glass.mesh as u32, glass.point);
        let (data, flat) = (rim(Some(now)), rim(None));
        let moved = match data.positions.len() == flat.positions.len() {
            true => (data.positions.iter().zip(&flat.positions))
                .map(|(now, rest)| *now - *rest)
                .collect(),
            false => Vec::new(),
        };
        Rim { data, moved }
    }
}

/// [`shape_all`], and its meshes made ready to draw.
pub fn make_all(
    ty: &VehicleType,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    works: Vec<MeshWork>,
) -> Vec<MeshDone> {
    let shaped = shape_all(&works, |mesh| gpu_mesh_of(ty, mesh));
    let prepare = |data: &MeshData| omsi_render::prepare_mesh(device, queue, data);
    (works.into_iter().zip(shaped))
        .map(|(work, shaped)| MeshDone {
            work,
            body: shaped.body.as_ref().map(|b| prepare(&b.0)),
            panes: (shaped.panes.iter())
                .map(|(_, pane)| match pane {
                    PaneNow::Cracks(data) | PaneNow::Rim(Rim { data, .. }) => Some(prepare(data)),
                    PaneNow::Same | PaneNow::Gone => None,
                })
                .collect(),
            layer: shaped.layer.as_ref().map(|l| prepare(&l.0)),
            shaped,
        })
        .collect()
}

/// A face of no size for each of an overlay's slots that has none: an instance keeps the slots
/// of its first mesh, and a later scratch may need them all.
fn fill_slots(overlay: &mut MeshData) {
    if overlay.positions.is_empty() {
        *overlay = nothing();
    }
    for slot in 0..4 {
        if overlay.ranges.iter().all(|r| r.2 != slot) {
            let first = overlay.indices.len() as u32;
            overlay.indices.extend([0; 3]);
            overlay.ranges.push((first, 3, slot));
        }
    }
}

/// The faces of all `meshes`, slot by slot.
fn joined<'a>(meshes: impl Iterator<Item = &'a MeshData>) -> MeshData {
    let mut all = MeshData::default();
    let mut by_slot = std::collections::BTreeMap::<u32, Vec<u32>>::new();
    for m in meshes {
        let base = all.positions.len() as u32;
        for &(first, count, slot) in &m.ranges {
            let range = first as usize..(first + count) as usize;
            let list = by_slot.entry(slot).or_default();
            list.extend(m.indices[range].iter().map(|i| i + base));
        }
        all.positions.extend_from_slice(&m.positions);
        all.normals.extend_from_slice(&m.normals);
        all.uvs.extend_from_slice(&m.uvs);
    }
    for (slot, list) in by_slot {
        let first = all.indices.len() as u32;
        all.ranges.push((first, list.len() as u32, slot));
        all.indices.extend(list);
    }
    all
}

/// Nothing to draw: one triangle of no size.
fn nothing() -> MeshData {
    MeshData {
        positions: vec![Vec3::ZERO; 3],
        normals: vec![Vec3::Z; 3],
        uvs: vec![glam::Vec2::ZERO; 3],
        ranges: vec![(0, 3, 0)],
        indices: vec![0, 1, 2],
        one_sided: false,
    }
}

#[cfg(test)]
#[path = "body_damage_tests.rs"]
mod tests;
