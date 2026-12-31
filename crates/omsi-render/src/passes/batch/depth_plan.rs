//! Depth and MSAA prefill planning, including authored pane coverage.

use super::*;

pub(super) type PrepassPlan = (
    Vec<u32>,
    Vec<Batch>,
    Option<Vec<Batch>>,
    Vec<Batch>,
    MaskedPrefill,
);

/// Rebase the independent depth lists after the colour and cab entries.
pub(super) fn append_prepass(
    list: &mut Vec<u32>,
    plan: Option<PrepassPlan>,
) -> (Vec<Batch>, Option<Vec<Batch>>, Vec<Batch>, MaskedPrefill) {
    let Some((pre_list, mut pre_batches, mut pre_prefill, mut safe_batches, mut pre_masked)) = plan
    else {
        return Default::default();
    };
    let offset = list.len() as u32;
    let masked_batches = pre_masked
        .iter_mut()
        .flat_map(|(p, c)| p.iter_mut().chain(c.iter_mut()));
    for b in pre_batches
        .iter_mut()
        .chain(pre_prefill.iter_mut().flatten())
        .chain(&mut safe_batches)
        .chain(masked_batches)
    {
        b.instances = b.instances.start + offset..b.instances.end + offset;
    }
    list.extend(pre_list);
    (pre_batches, pre_prefill, safe_batches, pre_masked)
}

/// The least radius, for its distance, of what hides enough to lay its depth.
const LEAST_SIZE: f32 = 0.05;

/// The depth laid before the plain (not Enhanced) picture's colours.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Plain {
    PrefillOnly,
    BesideTheOcclusion,
}

/// What of the view's depth is laid.
#[derive(Clone, Copy)]
pub(super) struct Depth {
    reach: f32,
    plain: Option<Plain>,
}

#[cfg(test)]
pub(super) const ALL: Depth = Depth {
    reach: 1e9,
    plain: None,
};

impl Depth {
    pub(super) fn of(renderer: &Renderer, f: &FrameCtx) -> Depth {
        let plain = (!f.enhanced && renderer.prefills(f)).then_some(if f.prepass_on {
            Plain::BesideTheOcclusion
        } else {
            Plain::PrefillOnly
        });
        Depth {
            reach: f.prepass_reach,
            plain,
        }
    }
}

/// The colours cut this out at other places than its depth: a relief moves the texture, a
/// surface's is read sharper (`parallax_uv`, `road_mip_bias`).
fn cut_elsewhere(inst: &Instance, mat: &Material) -> bool {
    inst.surface || mat.uniform.pbr[0] > 3.5
}

pub(super) fn prepass_items(
    pool: Option<&rayon::ThreadPool>,
    scene: &Scene,
    visible: &[(usize, f32, bool)],
    deferred: bool,
    Depth { reach, plain }: Depth,
    bands: &order::DepthBands,
) -> PrepassPlan {
    let mut items: Vec<DrawItem> = Vec::new();
    let mut kept: Vec<DrawItem> = Vec::new();
    let mut cut_items: Vec<DrawItem> = Vec::new();
    let mut pane_items: Vec<DrawItem> = Vec::new();
    let mut any_cut = false;
    let mut safe_items = None;
    let first_panes = first_depth_panes(scene, visible);
    let any_ordered = !first_panes.is_empty();
    for &(i, z, _) in visible {
        let inst = &scene.instances[i];
        let far = z > reach
            && !inst.surface
            && !inst.presurface
            && z - Renderer::bounding_sphere(scene, inst).1 > reach;
        let phase = effective_render_phase(inst);
        let surface_phase = world_surface_phase(phase);
        let hides_little = plain.is_some()
            && ((phase as u8) < RenderPhase::Normal as u8
                || Renderer::bounding_sphere(scene, inst).1 < z * LEAST_SIZE);
        if hides_little && plain == Some(Plain::PrefillOnly) {
            continue;
        }
        let mut cut = inst.ordered
            && first_panes
                .get(&origin_key(inst.origin))
                .is_some_and(|&o| inst.draw_order > o);
        let cull = culls_back_faces(scene, inst);
        for (ri, (_, _, slot)) in scene.seen_ranges(inst, z).iter().enumerate() {
            let mat_id = inst.materials.get(*slot as usize).copied().unwrap_or(0);
            let Some(mat) = scene.materials.get(mat_id) else {
                warn_invalid_material(inst.mesh, *slot, mat_id);
                continue;
            };
            let kind = kind_of(mat.alpha);
            // A model drawn in its own order: an opaque part that a depth-writing pane
            // before it hides (a scroll box's line under its invisible cover) put its depth
            // here, kept the wall behind it from being drawn, and then failed against the
            // pane itself - a hole of the clear colour (#2059). So its parts after the first
            // such pane stay out of the prepass; the ones before it go in as any model's.
            // (0.2.46 left the whole model out: a bus with its glass listed early lost its
            // body from the depth that the ambient occlusion and the sun's glare read - no
            // contact shadow under it, the glare and the passengers through its roof.)
            let writes_depth = blend_writes_depth(mat);
            if inst.ordered && writes_depth {
                cut = true;
            }
            if any_ordered && writes_depth && (!surface_phase || inst.presurface) {
                let biased = instance_depth_bias(inst, mat) as u8;
                pane_items.push(DrawItem {
                    pipe: cull as u8 + 2 * biased,
                    mesh: inst.mesh as u32,
                    range: ri as u32,
                    material: 0,
                    look: 0,
                    entry: inst.base + *slot,
                });
            }
            // Ground blends compose before they may occlude later scenery.
            // The transmap body prepass is for ordinary meshes, not these
            // authored surface layers (including their terrain brush masks).
            if kind == PIPE_BLEND && surface_phase {
                continue;
            }
            if far && kind < PIPE_BLEND {
                continue;
            }
            if let Some(pre_kind) = depth_prepass_kind(kind, mat, inst.presurface) {
                // (a blended body can lose to a pane drawn before it: its depth would leave a hole)
                let left_out = plain.is_some()
                    && (hides_little
                        || pre_kind == PIPE_BLEND
                        || pre_kind == PIPE_ALPHA_TEST && cut_elsewhere(inst, mat));
                if left_out && plain == Some(Plain::PrefillOnly) {
                    continue;
                }
                // plain/alpha-tested materials use their ordinary depth pass;
                // blended transmaps use the opaque-pixels-only pass.
                let (material, look) = depth_only_material(pre_kind, mat_id, mat.look);
                let item = DrawItem {
                    pipe: pre_kind * 2 + cull as u8,
                    mesh: inst.mesh as u32,
                    range: ri as u32,
                    material,
                    look,
                    entry: inst.base + *slot,
                };
                // Ground must finish composing before its coverage can occlude later layers.
                // (A blended body stays out as well: it can lose to a pane drawn before it, and
                // its depth would leave a hole - the sky in a window of Thüringer Wald's pool.)
                if deferred {
                    let safe = !cut
                        && pre_kind != PIPE_BLEND
                        && phase as u8 >= RenderPhase::BeforeNormal as u8;
                    track_safe_prefill(&mut safe_items, &items, item, safe);
                }
                if cut || left_out {
                    if !any_cut {
                        kept.extend_from_slice(&items);
                        any_cut = true;
                    }
                    if cut && pre_kind == 0 {
                        cut_items.push(item);
                    }
                } else if any_cut {
                    kept.push(item);
                }
                items.push(item);
            }
        }
    }
    // Sort independent depth lists in parallel, then join in order.
    let sort = |items: &mut Vec<DrawItem>| {
        let (mut list, mut batches) = (Vec::new(), Vec::new());
        batch_items(scene, items, true, &mut list, &mut batches);
        bands.reorder(&list, &mut batches, true);
        (list, batches)
    };
    let sort = &sort;
    let (mut all, mut kept_sorted, mut safe_sorted) =
        ((Vec::new(), Vec::new()), None, (Vec::new(), Vec::new()));
    let (mut panes_sorted, mut cut_sorted) = (None, None);
    let all_safe = deferred && safe_items.is_none();
    let mut safe_items = safe_items.unwrap_or_default();
    if !any_cut && safe_items.is_empty() {
        let (list, batches) = sort(&mut items);
        let safe = if all_safe {
            batches.clone()
        } else {
            Vec::new()
        };
        return (list, batches, None, safe, None);
    }
    in_scope(pool, |s| {
        if any_cut {
            let (k, out) = (&mut kept, &mut kept_sorted);
            s.spawn(move |_| *out = Some(sort(k)));
            // No opaque draws behind panes: no mask pass or pane draw list is needed.
            if !cut_items.is_empty() {
                let (k, out) = (&mut pane_items, &mut panes_sorted);
                s.spawn(move |_| *out = Some(sort(k)));
                let (k, out) = (&mut cut_items, &mut cut_sorted);
                s.spawn(move |_| *out = Some(sort(k)));
            }
        }
        if !safe_items.is_empty() {
            let (k, out) = (&mut safe_items, &mut safe_sorted);
            s.spawn(move |_| *out = sort(k));
        }
        all = sort(&mut items);
    });
    let (mut list, batches) = all;
    let mut append = |(l, mut b): (Vec<u32>, Vec<Batch>)| {
        let at = list.len() as u32;
        for x in &mut b {
            x.instances = x.instances.start + at..x.instances.end + at;
        }
        list.extend(l);
        b
    };
    let prefill = kept_sorted.map(&mut append);
    let safe_batches = append(safe_sorted);
    let masked = panes_sorted
        .zip(cut_sorted)
        .map(|(p, c)| (append(p), append(c)));
    (list, batches, prefill, safe_batches, masked)
}

fn blend_writes_depth(mat: &Material) -> bool {
    mat.alpha == AlphaMode::Blend && (!mat.no_z_write || mat.writes_depth) && !mat.no_z_check
}

fn first_depth_panes(scene: &Scene, visible: &[(usize, f32, bool)]) -> HashMap<[u64; 3], u64> {
    let mut first: HashMap<[u64; 3], u64> = HashMap::new();
    for &(i, _, _) in visible {
        let inst = &scene.instances[i];
        if !inst.ordered {
            continue;
        }
        let pane = scene.meshes[inst.mesh].ranges.iter().any(|(_, _, slot)| {
            inst.materials
                .get(*slot as usize)
                .copied()
                .and_then(|id| scene.materials.get(id))
                .is_some_and(blend_writes_depth)
        });
        if pane {
            first
                .entry(origin_key(inst.origin))
                .and_modify(|o| *o = (*o).min(inst.draw_order))
                .or_insert(inst.draw_order);
        }
    }
    first
}

// Until the first excluded draw, the safe subset is identical to the full list.
// Only allocate a separate list when the two actually diverge.
fn track_safe_prefill(
    subset: &mut Option<Vec<DrawItem>>,
    preceding: &[DrawItem],
    item: DrawItem,
    safe: bool,
) {
    if safe {
        if let Some(kept) = subset {
            kept.push(item);
        }
    } else if subset.is_none() {
        *subset = Some(preceding.to_vec());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AlphaMode, MeshData, RenderOptions, Renderer};
    use glam::{DVec3, Mat4, Vec3};

    #[test]
    fn safe_subset_is_allocated_only_when_coverage_differs() {
        let make = |entry| DrawItem {
            pipe: 0,
            mesh: 0,
            range: 0,
            material: 0,
            look: 0,
            entry,
        };
        let mut subset = None;
        let first = make(0);
        let excluded = make(1);
        let last = make(2);
        track_safe_prefill(&mut subset, &[], first, true);
        assert!(subset.is_none());
        track_safe_prefill(&mut subset, &[first], excluded, false);
        track_safe_prefill(&mut subset, &[first, excluded], last, true);
        let entries: Vec<_> = subset.unwrap().iter().map(|d| d.entry).collect();
        assert_eq!(entries, [0, 2]);
    }

    /// A blended body can lose to a pane drawn before it: its depth, laid beneath an excavation's
    /// view, left a hole of the sky's colour in a window (Thüringer Wald's pool).
    #[test]
    fn a_blended_body_lays_no_depth_beside_an_excavation() {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let instance = wgpu::Instance::new(descriptor);
        let renderer = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions::default(),
        ))
        .expect("noop renderer");
        let mut scene = renderer.new_scene();
        let wall = renderer.add_material(&mut scene, None, AlphaMode::Opaque, [1.0; 4], true);
        let framed = renderer.add_material(&mut scene, None, AlphaMode::Blend, [1.0; 4], true);
        scene.materials[framed].transmap = Some((0, false));
        let data = MeshData {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0)],
            ..Default::default()
        };
        let mesh = renderer.add_mesh(&mut scene, &data);
        let [a, b] = [wall, framed]
            .map(|m| renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![m]));
        let visible = [(a, 1.0, false), (b, 1.0, false)];
        let bands = order::DepthBands::new(&scene, &visible);
        let (_, all, _, safe, _) = prepass_items(None, &scene, &visible, true, ALL, &bands);
        assert_eq!((all.len(), safe.len()), (2, 1));
    }
}
