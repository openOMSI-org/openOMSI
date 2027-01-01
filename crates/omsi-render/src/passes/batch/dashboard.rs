//! The inside of the bus at the window's size over a scaled picture (`Renderer::sharp_dashboard`).

use super::*;
use hashbrown::HashMap as FastHashMap;

#[derive(Clone, Copy)]
struct TotalF32(f32);

impl PartialEq for TotalF32 {
    fn eq(&self, other: &Self) -> bool {
        self.0.total_cmp(&other.0).is_eq()
    }
}
impl Eq for TotalF32 {}
impl PartialOrd for TotalF32 {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TotalF32 {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// A pane whose mesh is larger than this (its radius in metres) is a window: it stays in the
/// small picture, at the window's size it would cost as much as the rest of the bus.
const WINDOW: f32 = 2.0;
const PERSON: f32 = 1.5;

#[derive(Default)]
pub(crate) struct Sharp {
    /// Drawn before the small picture is scaled up, and over it.
    pub solid: Vec<Batch>,
    pub blended: Vec<Batch>,
    /// The solid parts' depth in the small picture, whose colours leave them out.
    pub held: Vec<Batch>,
}

pub(super) struct Inside {
    bus: DVec3,
    /// The bus's own instances and the people in it.
    parts: Vec<(usize, f32, bool)>,
    /// All but them: in the depth prepass they kept the world from being drawn up to their edges.
    pub prepass: Vec<(usize, f32, bool)>,
    /// How far each of their draw entries is from the eye, and its mesh's radius.
    entries: FastHashMap<u32, (f32, f32)>,
}

impl Inside {
    pub(super) fn of(
        renderer: &Renderer,
        scene: &Scene,
        f: &FrameCtx,
        visible: &[(usize, f32, bool)],
    ) -> Option<Self> {
        let bus = (f.lighting.inside.as_ref()).filter(|_| renderer.sharp_dashboard(f))?;
        let mut inside = Inside {
            bus: bus.0,
            parts: Vec::with_capacity(64),
            prepass: Vec::with_capacity(visible.len()),
            entries: FastHashMap::with_capacity(128),
        };
        for &v in visible {
            let inst = &scene.instances[v.0];
            let (centre, radius) = Renderer::bounding_sphere(scene, inst);
            // (the size and the phase leave out a piece of road the bus stands on)
            let person = radius < PERSON
                && effective_render_phase(inst) as usize >= RenderPhase::Normal as usize
                && point_in_vehicle_box(scene.render_origin + centre.as_dvec3(), bus);
            let part = inst.origin == bus.0 || person;
            if !part || f.reflection_frame {
                inside.prepass.push(v);
            }
            if part {
                let away = (centre - f.cam_rel).length();
                inside.parts.push(v);
                for (_, _, slot) in &scene.meshes[inst.mesh].ranges {
                    inside.entries.insert(inst.base + slot, (away, radius));
                }
            }
        }
        Some(inside)
    }

    /// (A wet road's reflections read the colours of the whole small picture.)
    pub(super) fn leave_out(&self, f: &FrameCtx, items: &mut Vec<DrawItem>) {
        if !f.reflection_frame {
            items.retain(|d| !self.entries.contains_key(&d.entry));
        }
    }

    /// The solid draws, nearest first; the blended ones, taken out of `cab` in the model's
    /// order; and the depth of the solid ones for the small picture.
    pub(super) fn batches(
        &self,
        scene: &Scene,
        f: &FrameCtx,
        (dirt, look, unlit): (&DirtReach, Look, UnlitSet),
        list: &mut Vec<u32>,
        cab: &mut Vec<DrawItem>,
    ) -> Sharp {
        let (mut solid, mut people) = (Vec::new(), Vec::new());
        opaque_items(
            scene,
            &self.parts,
            None,
            f.exclude_texture,
            dirt,
            look,
            unlit,
            &mut solid,
            &mut people,
        );
        let cab_pipe = |d: &DrawItem| {
            let material = &scene.materials[d.material as usize];
            dashboard_pipe(d.pipe).map_or(d.pipe, |p| p | cab_code(unlit, material))
        };
        solid.sort_by_cached_key(|d| {
            (
                pipe_kind(d.pipe) != PIPE_OPAQUE,
                TotalF32(self.entries[&d.entry].0),
            )
        });
        let mut held = solid.clone();
        for d in &mut held {
            d.pipe = dashboard_depth_pipe(d.pipe);
        }
        for d in &mut solid {
            d.pipe = cab_pipe(d);
        }
        // the bus's own wait in `cab`: what is left is the people's hair and glasses
        people.retain(|i| scene.instances[*i].origin != self.bus);
        let mut blended = Vec::new();
        blended_items(
            scene,
            people.into_iter().map(|i| (0, 0.0, i)).collect(),
            None,
            f.exclude_texture,
            false,
            dirt,
            look,
            unlit,
            &|_, _| false,
            &mut blended,
            &mut Vec::new(),
        );
        for d in &mut blended {
            d.pipe = cab_pipe(d);
        }
        cab.retain_mut(|d| {
            let u = &scene.materials[d.material as usize].uniform;
            let large = self.entries.get(&d.entry).is_none_or(|e| e.1 > WINDOW);
            let film = u.emissive[3] > 1.5 || u.wipe_bounds[2] != 0.0;
            if film || large && (u.is_glass_pane() || u.params2[1] > 0.0) {
                if dry_glass_slot(d.pipe) && !f.reflection_frame {
                    d.pipe = cab_pipe(d);
                }
                return true;
            }
            d.pipe = cab_pipe(d);
            blended.push(*d);
            false
        });
        let mut batched = |mut items: Vec<DrawItem>| {
            let mut batches = Vec::new();
            batch_items(scene, &mut items, false, list, &mut batches);
            batches
        };
        Sharp {
            solid: batched(solid),
            blended: batched(blended),
            held: batched(held),
        }
    }
}
