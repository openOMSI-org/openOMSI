//! What a view draws: the batches of draw items sorted by pipeline and material, the
//! pipeline kinds, and the render bundles recorded from them.

use crate::passes::FrameCtx;
use crate::pipelines::dry::{Look, Weather};
use crate::*;

pub(crate) fn origin_key(origin: DVec3) -> [u64; 3] {
    // DVec3 equality treats -0 and +0 alike. Keep that property in the hash key.
    origin
        .to_array()
        .map(|v| if v == 0.0 { 0 } else { v.to_bits() })
}

/// For each distinct origin, the object's nearest blended mesh distance, rather than
/// the single point all its meshes share (a long vehicle's origin can be far from its
/// window nearest the camera). Full coordinates and the existing float equality apply.
pub(crate) fn nearest_by_origin(
    items: impl IntoIterator<Item = (DVec3, f32)>,
) -> hashbrown::HashMap<[u64; 3], f32> {
    let mut out: hashbrown::HashMap<[u64; 3], f32> = Default::default();
    for (origin, d) in items {
        // NaN origins never compared equal in the old lookup either.
        if origin.is_nan() {
            continue;
        }
        out.entry(origin_key(origin))
            .and_modify(|best| *best = best.min(d))
            .or_insert(d);
    }
    out
}

/// One draw of a mesh range with a material for one per-draw entry, before batching.
/// `pipe` picks the pipeline within a pass (and orders the batches).
#[derive(Clone, Copy)]
pub(crate) struct DrawItem {
    pub(crate) pipe: u8,
    pub(crate) mesh: u32,
    pub(crate) range: u32,
    pub(crate) material: u32,
    /// The material's look: draws of materials that look alike are batched together.
    pub(crate) look: u32,
    pub(crate) entry: u32,
}

/// Draws of the same mesh range with materials that look alike and the same pipeline, made as one instanced
/// draw: `instances` indexes the frame's draw list, which holds each instance's per-draw
/// entry (the vertex shader looks it up). Thousands of single draws were the biggest CPU
/// cost of a frame - wgpu validates and records every one - and trees, lamps, fences,
/// people and the AI cars' shared meshes collapse into a few hundred batches.
#[derive(Clone, PartialEq)]
pub(crate) struct Batch {
    pub(crate) pipe: u8,
    pub(crate) mesh: u32,
    pub(crate) first: u32,
    pub(crate) count: u32,
    pub(crate) material: u32,
    pub(crate) instances: std::ops::Range<u32>,
}

/// Turn draw items into batches, appending their entries to `list`. `sort`: the order does
/// not matter (depth-tested opaque and alpha-tested draws), so draws alike are gathered;
/// otherwise only neighbours are merged (the blended pass keeps its far-to-near order).
pub(crate) fn batch_items(
    scene: &Scene,
    items: &mut [DrawItem],
    sort: bool,
    list: &mut Vec<u32>,
    out: &mut Vec<Batch>,
) {
    // a batch keeps the material of the one before it when they look alike: no rebinding
    let mut last = (u32::MAX, 0);
    let mut push = |d: &DrawItem, start: u32, list: &Vec<u32>, out: &mut Vec<Batch>| {
        if last.0 != d.look {
            last = (d.look, d.material);
        }
        let (first, count, _) = scene.meshes[d.mesh as usize].ranges[d.range as usize];
        out.push(Batch {
            pipe: d.pipe,
            mesh: d.mesh,
            first,
            count,
            material: last.1,
            instances: start..list.len() as u32,
        });
    };
    // A one-item or empty run needs no key allocation or sorting.
    if sort && items.len() > 1 {
        let bits = |n: u32| u32::BITS - n.leading_zeros();
        let (mut look, mut mesh, mut range) = (0, 0, 0);
        for d in items.iter() {
            (look, mesh, range) = (look | d.look, mesh | d.mesh, range | d.range);
        }
        let mesh_shift = bits(range);
        let look_shift = mesh_shift + bits(mesh);
        let pipe_shift = look_shift + bits(look);
        if pipe_shift + 8 <= 64 {
            // one number a draw sorts twice as fast as comparing the four fields
            thread_local! {
                static SORT_KEYS: std::cell::RefCell<Vec<(u64, u32, u32)>> =
                    const { std::cell::RefCell::new(Vec::new()) };
            }
            SORT_KEYS.with_borrow_mut(|keys| {
                keys.clear();
                keys.reserve(items.len());
                keys.extend(items.iter().map(|d| {
                    let key = (pipe_rank(d.pipe) as u64) << pipe_shift
                        | (d.look as u64) << look_shift
                        | (d.mesh as u64) << mesh_shift
                        | d.range as u64;
                    (key, d.entry, d.material)
                }));
                keys.sort_unstable_by_key(|k| k.0);
                let field = |key: u64, from: u32, to: u32| {
                    ((key >> from) & ((1 << (to - from)) - 1)) as u32
                };
                let mut k = 0;
                while k < keys.len() {
                    let (key, _, material) = keys[k];
                    let d = DrawItem {
                        pipe: ((key >> pipe_shift) as u8).rotate_right(1),
                        mesh: field(key, mesh_shift, look_shift),
                        range: field(key, 0, mesh_shift),
                        material,
                        look: field(key, look_shift, pipe_shift),
                        entry: 0,
                    };
                    let start = align_bundle(scene, &d, list, out);
                    while k < keys.len() && keys[k].0 == key {
                        list.push(keys[k].1);
                        k += 1;
                    }
                    push(&d, start, list, out);
                }
            });
            return;
        }
        items.sort_unstable_by_key(|d| (pipe_rank(d.pipe), d.look, d.mesh, d.range));
    }
    let mut k = 0;
    while k < items.len() {
        let d = items[k];
        let start = align_bundle(scene, &d, list, out);
        while k < items.len()
            && (items[k].pipe, items[k].mesh, items[k].range, items[k].look)
                == (d.pipe, d.mesh, d.range, d.look)
        {
            list.push(items[k].entry);
            k += 1;
        }
        push(&d, start, list, out);
    }
}

/// The main pass's bundles are cut before batches picked by what they draw, and the entries
/// of each start at a multiple of `BUNDLE_ALIGN` in the draw list: a draw come or gone changes
/// the bundle it is in, and those after it can be kept (`record_main_bundles`). Cut by number,
/// with the entries packed, all after it were recorded anew in most frames of a drive.
pub(crate) const BUNDLE_ALIGN: usize = 128;
/// The fewest batches of a bundle (twice as many on average).
const BUNDLE_MIN: usize = 128;

/// Where the entries of the next batch, `d`, start in the draw list.
fn align_bundle(scene: &Scene, d: &DrawItem, list: &mut Vec<u32>, out: &[Batch]) -> u32 {
    let first = scene.meshes[d.mesh as usize].ranges[d.range as usize].0;
    if may_start_bundle(d.mesh, first, d.look)
        && out.len() > BUNDLE_MIN
        && !out[out.len() - BUNDLE_MIN..]
            .iter()
            .any(|b| starts_bundle(scene, b))
    {
        list.resize(list.len().next_multiple_of(BUNDLE_ALIGN), 0);
    }
    list.len() as u32
}

fn may_start_bundle(mesh: u32, first: u32, look: u32) -> bool {
    let h = [mesh, first, look].into_iter().fold(0u32, |h, v| {
        (h ^ v).wrapping_mul(0x9E37_79B1).rotate_left(15)
    });
    h.is_multiple_of(BUNDLE_MIN as u32)
}

fn starts_bundle(scene: &Scene, b: &Batch) -> bool {
    (b.instances.start as usize).is_multiple_of(BUNDLE_ALIGN)
        && may_start_bundle(b.mesh, b.first, scene.materials[b.material as usize].look)
}

/// The material and look a depth-only draw (shadow map, depth prepass) is batched with: an
/// opaque surface writes its depth whatever its texture, so all of them share the first
/// material and batch across materials; an alpha-tested one needs its own texture for the cut-out.
pub(crate) fn depth_only_material(kind: u8, material: MaterialId, look: u32) -> (u32, u32) {
    if kind == 0 {
        (0, 0)
    } else {
        (material as u32, look)
    }
}

/// Record batches into a pass or a bundle, setting pipeline, buffers and material only
/// when they change.
pub(crate) fn encode_batches<'a, E: wgpu::util::RenderEncoder<'a>>(
    pass: &mut E,
    scene: &'a Scene,
    batches: &[Batch],
    pipeline: impl Fn(u8) -> &'a wgpu::RenderPipeline,
) {
    encode_batches_filtered(pass, scene, batches, |_| true, pipeline);
}

/// Record the batches accepted by `include`, setting pipeline, buffers and material only
/// when they change.
pub(crate) fn encode_batches_filtered<'a, E: wgpu::util::RenderEncoder<'a>>(
    pass: &mut E,
    scene: &'a Scene,
    batches: &[Batch],
    include: impl Fn(&Batch) -> bool,
    pipeline: impl Fn(u8) -> &'a wgpu::RenderPipeline,
) {
    let (mut pipe, mut mesh, mut material) = (u8::MAX, u32::MAX, u32::MAX);
    let mut page: Option<(&wgpu::Buffer, &wgpu::Buffer)> = None;
    let (mut base_vertex, mut first_index) = (0i32, 0u32);
    for b in batches {
        if !include(b) {
            continue;
        }
        if b.pipe != pipe {
            pass.set_pipeline(pipeline(b.pipe));
            pipe = b.pipe;
        }
        if b.mesh != mesh {
            let m = &scene.meshes[b.mesh as usize];
            if page.is_none_or(|(v, i)| *v != m.vertex_buf || *i != m.index_buf) {
                pass.set_vertex_buffer(0, m.vertex_buf.slice(..));
                pass.set_index_buffer(m.index_buf.slice(..), m.index_format);
                page = Some((&m.vertex_buf, &m.index_buf));
            }
            (base_vertex, first_index) = (m.base_vertex, m.first_index);
            mesh = b.mesh;
        }
        if b.material != material {
            pass.set_bind_group(
                1,
                Some(&scene.materials[b.material as usize].bind_group),
                &[],
            );
            material = b.material;
        }
        pass.draw_indexed(
            first_index + b.first..first_index + b.first + b.count,
            base_vertex,
            b.instances.clone(),
        );
    }
}

/// The state changes `encode_batches` makes for `chunks` (each recorded on its own, as the
/// main pass's bundles are): (pipeline switches, material bind groups set). OMSI_PROFILE.
pub(crate) fn state_changes(chunks: &[&[Batch]]) -> (usize, usize) {
    let (mut pipes, mut binds) = (0, 0);
    for chunk in chunks {
        let (mut pipe, mut material) = (u8::MAX, u32::MAX);
        for b in chunk.iter() {
            pipes += (b.pipe != pipe) as usize;
            binds += (b.material != material) as usize;
            (pipe, material) = (b.pipe, b.material);
        }
    }
    (pipes, binds)
}

/// What `state_changes` would count if each run of opaque and alpha-tested batches (as
/// `batch_items` sorts them: by pipeline, then look) were ordered by material first, the
/// cull and bias variants of a kind after it - an estimate for OMSI_PROFILE of what such an
/// order would save in bind groups and cost in pipeline switches. A run ends where the
/// pipeline code goes down (the next sorted call) or a blended batch comes.
pub(crate) fn state_changes_by_material(batches: &[Batch]) -> (usize, usize) {
    // The estimate only reads pipe and material. Reuse one compact scratch run
    // rather than clone every batch and allocate a second full draw list.
    let mut run = Vec::new();
    let (mut pipes, mut binds) = (0, 0);
    let (mut prev_pipe, mut prev_material) = (u8::MAX, u32::MAX);
    let mut count = |pipe: u8, material: u32| {
        pipes += (pipe != prev_pipe) as usize;
        binds += (material != prev_material) as usize;
        (prev_pipe, prev_material) = (pipe, material);
    };
    let mut k = 0;
    while k < batches.len() {
        let sortable = |b: &Batch| pipe_kind(b.pipe) <= PIPE_ALPHA_TEST;
        if !sortable(&batches[k]) {
            count(batches[k].pipe, batches[k].material);
            k += 1;
            continue;
        }
        let start = k;
        k += 1;
        while k < batches.len()
            && sortable(&batches[k])
            && pipe_rank(batches[k].pipe) >= pipe_rank(batches[k - 1].pipe)
        {
            k += 1;
        }
        run.clear();
        // Consecutive draws with identical state stay together after sorting.
        // Only the first can switch a pipeline or a material.
        for b in &batches[start..k] {
            let key =
                ((pipe_kind(b.pipe) as u64) << 40) | ((b.material as u64) << 8) | b.pipe as u64;
            if run.last() != Some(&key) {
                run.push(key);
            }
        }
        run.sort_unstable();
        for &key in &run {
            count(key as u8, (key >> 8) as u32);
        }
    }
    (pipes, binds)
}

/// Main pass pipeline kinds (`pipe_code`): opaque, alpha-tested, blended, blended
/// without depth write, depth-only surface coverage, and painted terrain without depth write.
pub(crate) const PIPE_OPAQUE: u8 = 0;
pub(crate) const PIPE_ALPHA_TEST: u8 = 1;
pub(crate) const PIPE_BLEND: u8 = 2;
pub(crate) const PIPE_BLEND_NO_WRITE: u8 = 3;
pub(crate) const PIPE_SURFACE_DEPTH: u8 = 4;
pub(crate) const PIPE_TERRAIN_PAINT: u8 = 5;
pub(crate) const PIPE_KINDS: u8 = 6;

pub(crate) fn effective_render_phase(instance: &Instance) -> RenderPhase {
    if instance.presurface {
        RenderPhase::PreSurface
    } else {
        instance.render_phase
    }
}

pub(crate) fn world_surface_phase(phase: RenderPhase) -> bool {
    matches!(
        phase,
        RenderPhase::PreSurface
            | RenderPhase::Surface
            | RenderPhase::Spline
            | RenderPhase::OnSurface
    )
}

/// Only diffuse-alpha ground coverage is committed after the surface phases. Painted
/// terrain masks, ordinary glass, and explicit no-Z-check materials keep their semantics.
pub(crate) fn surface_depth_coverage(
    phase: RenderPhase,
    alpha: AlphaMode,
    transmap: bool,
    no_z_check: bool,
) -> bool {
    world_surface_phase(phase) && alpha == AlphaMode::Blend && !transmap && !no_z_check
}
/// Which depth-prepass variant a material contributes to. A blended material normally has
/// no prepass because its fragments are see-through; a transmap is the useful exception:
/// fully opaque texels are usually the vehicle body while lower-alpha texels are its windows.
/// Presurfaces also contribute fully transparent blended texels, which seal the ground.
/// Materials explicitly marked no-Z-write/no-Z-check remain excluded, just as they are from
/// the ordinary prepass.
pub(crate) fn depth_prepass_kind(kind: u8, material: &Material, presurface: bool) -> Option<u8> {
    if material.no_z_check {
        return None;
    }
    if kind < PIPE_BLEND {
        Some(kind)
    } else if presurface && !material.no_z_write {
        // Alpha blending preserves colour, but even fully transparent cover texels
        // occlude later ground. AO must see the same cover as the colour pass.
        Some(PIPE_OPAQUE)
    } else if kind == PIPE_BLEND && material.transmap.is_some() && !material.no_z_write {
        Some(2)
    } else {
        None
    }
}

pub(crate) fn instance_depth_bias(instance: &Instance, material: &Material) -> bool {
    // Surfaces already receive a planar view-space pull in vs_main. Adding a
    // slope-scaled raster bias lets roads cover raised floors at grazing angles.
    // Keep raster bias for explicit material overrides only.
    material.z_bias > 0 || (material.no_z_check && !instance.surface)
}

pub(crate) fn surface_instance_code(
    blob: bool,
    ground_layer: bool,
    decal: bool,
    surface: bool,
    surface_bias: bool,
    paint: bool,
) -> f32 {
    if blob {
        2.0
    } else if paint && surface && surface_bias && !decal {
        // a road's painted lines (`RenderPhase::BeforeNormal` spline paint): pulled a little
        // more than the surface objects, so that a crossing laid over the road - drawn after
        // them, and losing the depth test to the paint a millimetre over the road in
        // Omsi.exe - does not cover the lines it overlaps (#1694)
        1.4
    } else if ground_layer {
        0.75
    } else if decal {
        if surface_bias { 1.25 } else { 0.9 }
    } else if surface {
        if surface_bias { 1.0 } else { 0.9 }
    } else {
        0.0
    }
}

/// OMSI's spline blend sort is horizontal in the x/z ground plane; Rust's vertical axis is z.
pub(crate) fn horizontal_sort_distance(
    origin: DVec3,
    render_origin: DVec3,
    camera_relative: Vec3,
) -> f32 {
    let p = (origin - render_origin).as_vec3() - camera_relative;
    glam::Vec2::new(p.x, p.y).length()
}

/// A main-pass draw's pipeline: the kind, whether the shading leaves out the PBR and glass code
/// (`no_pbr`, not for the depth-only surface kind), whether it lays the road dirt on vehicle
/// parts (`dirt`, always for the shading with the PBR code), whether back faces are culled, and
/// whether the raster depth bias applies (`[matl_Zbias]` and no-depth-check decals). The
/// opaque and alpha-tested draws are batched in this order (kinds 0 and 1 first).
pub(crate) fn pipe_code(kind: u8, no_pbr: bool, dirt: bool, cull: bool, surface: bool) -> u8 {
    debug_assert!(kind < PIPE_KINDS);
    debug_assert!(!no_pbr || kind != PIPE_SURFACE_DEPTH);
    debug_assert!(no_pbr || dirt);
    kind * 16
        + (dirt as u8) * PIPE_DIRT
        + (no_pbr as u8) * PIPE_PLAIN
        + (cull as u8) * 2
        + surface as u8
}

/// The bit of a pipeline code (`pipe_code`) for the shading without the PBR and glass code.
pub(crate) const PIPE_PLAIN: u8 = 4;
/// The bit of a pipeline code for the shading with the road dirt on vehicle parts.
pub(crate) const PIPE_DIRT: u8 = 8;

/// The bit for the shading without the lamps' code (`PassPipelines::unlit`).
pub(crate) const PIPE_UNLIT: u8 = 128;

/// A pipeline code's place in the order of the sorted draws: the kind first, so that a cut-out
/// laid on a wall comes after it, lit or not.
pub(crate) fn pipe_rank(pipe: u8) -> u8 {
    pipe.rotate_left(1)
}

/// Whether `pipe` is a slot of the `SIMPLE` shading: plain, without the road dirt.
pub(crate) fn simple_slot(pipe: u8) -> bool {
    pipe & (PIPE_PLAIN | PIPE_DIRT) == PIPE_PLAIN && pipe_kind(pipe) != PIPE_SURFACE_DEPTH
}

/// Whether the material has no light of its own by day (`SIMPLE`): no light map, glow or
/// emission, no switched night map nor one that cuts it out. (A terrain's detail texture rides in
/// the light map's slot.)
pub(crate) fn simple_material(u: &MaterialUniform) -> bool {
    (u.params2[0] <= 0.5 || u.extra[0] > 0.5)
        && (u.params2[3] + 0.5) as u32 & 16 == 0
        && u.extra[3] <= 1.5
        && u.glow[0] <= 0.0
        && u.emission[3] <= 0.5
}

/// Whether a frame may draw with the `SIMPLE` shading: day, no windows lit for the rain and the
/// player's headlight off.
pub(crate) fn simple_frame(l: &Lighting, lights: &[PointLight]) -> bool {
    l.night_maps.unwrap_or(l.night) <= 0.0
        && l.rain_lights <= 0.0
        && crate::passes::player_spot(lights).is_none()
}

/// The codes of `SceneBase::dashboard_pipelines`, past every `pipe_code`.
pub(crate) const PIPE_DASHBOARD: u8 = PIPE_KINDS * 16;

pub(crate) fn dashboard_pipe(pipe: u8) -> Option<u8> {
    let kind = pipe_kind(pipe);
    (kind <= PIPE_BLEND_NO_WRITE).then_some(PIPE_DASHBOARD + kind * 4 + (pipe & 3))
}

/// The bit of a cab's draw without the night map's, the light map's and the glow's code. (The cab
/// takes a night map by its strength alone, not by the hour.)
pub(crate) fn cab_code(set: UnlitSet, material: &Material) -> u8 {
    let day = matches!(set, UnlitSet::Simple { .. });
    let none = material.simple && material.uniform.extra[3] <= 0.5;
    if day && none { PIPE_UNLIT } else { 0 }
}

/// The same for a solid draw's depth alone.
pub(crate) fn dashboard_depth_pipe(pipe: u8) -> u8 {
    PIPE_DASHBOARD + 16 + pipe_kind(pipe).min(PIPE_ALPHA_TEST) * 4 + (pipe & 3)
}

pub(crate) fn pipe_kind(pipe: u8) -> u8 {
    (pipe & !PIPE_UNLIT) / 16
}

/// Whether `pipe` is the slot of the rich shading without the panes' weather (`WEATHER_GLASS`):
/// a blended kind with neither the plain nor the dirt bit, a code `pipe_code` never gives (the
/// rich shading always has the dirt).
pub(crate) fn dry_glass_slot(pipe: u8) -> bool {
    pipe & (PIPE_PLAIN | PIPE_DIRT) == 0
        && matches!(
            pipe_kind(pipe),
            PIPE_BLEND | PIPE_BLEND_NO_WRITE | PIPE_TERRAIN_PAINT
        )
}

/// On OpenGL, which has no set for dry weather, the `dry_glass_slot`s draw the rain films: their
/// code inside the rich shading took DirectX 11's compiler two thirds of its time.
pub(crate) fn film_slots() -> bool {
    gl_backend() && crate::pipelines::passes::plain_variants()
}

/// Whether `pipe` is the slot of an opaque or cut-out draw the rain does not wet: neither the
/// plain nor the dirt bit, a code `pipe_code` never gives.
pub(crate) fn rain_free_slot(pipe: u8) -> bool {
    pipe & (PIPE_PLAIN | PIPE_DIRT) == 0 && matches!(pipe_kind(pipe), PIPE_OPAQUE | PIPE_ALPHA_TEST)
}

/// In the rain, the plain draws without `[moisture]` and off the vehicles take `rain_free_slot`:
/// outside Enhanced the rain only wets the others.
pub(crate) fn rain_free(items: &mut [DrawItem], scene: &Scene) {
    for it in items {
        if it.pipe & (PIPE_PLAIN | PIPE_DIRT) == PIPE_PLAIN
            && rain_free_slot(it.pipe & !PIPE_PLAIN)
            && scene.materials[it.material as usize].uniform.params2[2] <= 0.0
        {
            it.pipe &= !PIPE_PLAIN;
        }
    }
}

/// Whether the panes of the player's vehicle, and all the others, have no weather the shader
/// would draw: the condensation on the player's (`glass_condensation`, every pane's film under
/// 0.001) and the rain on the traffic's windows (`pane_rain`, under 0.01 of road wetness; the
/// player's carry theirs on films of their own).
pub(crate) fn panes_dry(wetness: f32, condensation: [f32; 4]) -> [bool; 2] {
    let clear = condensation[..3].iter().all(|&c| c <= 0.001);
    [clear, clear && wetness.clamp(0.0, 1.0) * 1.3 <= 0.01]
}

/// While the panes are dry the rich blended draws take `dry_glass_slot`: that code, never run
/// then, still cost the panes a third of their shading on Apple's GPUs (its registers).
pub(crate) fn dry_glass(pipe: u8) -> u8 {
    if pipe & (PIPE_PLAIN | PIPE_DIRT) == PIPE_DIRT && dry_glass_slot(pipe & !PIPE_DIRT) {
        pipe & !PIPE_DIRT
    } else {
        pipe
    }
}

/// Which rich blended draws of a picture take their `dry_glass_slot`.
pub(crate) struct PaneSlots {
    films: bool,
    enhanced: bool,
    own: Option<DVec3>,
    dry: [bool; 2],
}

impl PaneSlots {
    pub(crate) fn of(f: &FrameCtx, set: Weather) -> Self {
        // (only these sets have the panes' own shading, `simple_pane`)
        let own_panes = f.enhanced || matches!(set, Weather::Dry | Weather::Rain);
        PaneSlots {
            films: film_slots(),
            enhanced: f.enhanced,
            own: f.lighting.inside.map(|v| v.0),
            dry: match own_panes {
                true => panes_dry(f.lighting.wetness, f.lighting.condensation),
                false => [false; 2],
            },
        }
    }

    pub(crate) fn takes(&self, inst: &Instance, mat: &Material) -> bool {
        if self.films {
            return mat.uniform.emissive[3] > 1.5;
        }
        self.dry[(self.own != Some(inst.origin)) as usize]
            && if self.enhanced {
                crate::lighting::debug_view() == 0.0 && clear_glass(&mat.uniform)
            } else {
                simple_pane(&mat.uniform)
            }
    }
}

/// Whether `u` is a clear pane as the buses have them: glass with or without an environment map
/// and none of the features the `PANE` shading leaves out.
pub(crate) fn simple_pane(u: &MaterialUniform) -> bool {
    let bits = (u.params2[3] + 0.5) as u32;
    u.params[0] > 1.5
        && (u.params[1] == 0.0 || (0.2..0.3).contains(&u.params[1]))
        && u.extra[0] == 0.0
        && u.extra[3] == 0.0
        && u.params2[0] <= 0.5
        && u.params2[2] <= 0.0
        && bits & 16 == 0
        && u.emissive[3] < 1.5
        && u.emissive[..3].iter().any(|&c| c <= 0.99)
        && u.bump[1] == 0.0
        && u.pbr == [0.0; 4]
        && u.base_color[3] == 0.0
        && u.emission[3] == 0.0
        && u.glow[0] <= 0.0
        && u.ambient[3] <= 1.5
        && u.sway[0] <= 0.5
        && u.wipe_bounds[2] == 0.0
        && u.wipe_bounds[3] >= 0.0
}

/// `simple_pane` for the Enhanced picture, whose `PANE` shading takes every draw for glass:
/// only what the full shading takes for glass too (`glass` in enhanced/04_shade.wgsl).
pub(crate) fn clear_glass(u: &MaterialUniform) -> bool {
    let named = u.emissive[3] > 0.5;
    simple_pane(u)
        && u.flags[0] < 0.5
        && (named || (u.bump[2] > 0.5 && (u.params2[1] > 0.0 || u.params[2] > 0.5)))
}

/// Whether the draw takes the shading with the road dirt: the rich shading always, the plain
/// one only on a part of a vehicle in reach of it (`DirtReach`).
pub(crate) fn dirt_draw(plain: bool, soiled: bool) -> bool {
    !plain || soiled
}

/// Whether the draw takes the shading without the PBR and glass code: a material with no PBR
/// data and no glass, for which the full shader gives the same picture (blended ones too: most
/// of a night's blended draws are plain, and the full shader's registers cost them waves).
/// Outside Enhanced a `[matl_envmap]` is rich as well: `RICH` holds the reflection there.
pub(crate) fn plain_material(kind: u8, material: &Material, look: Look) -> bool {
    debug_assert_eq!(material.plain, plain_looks(&material.uniform));
    kind != PIPE_SURFACE_DEPTH && material.plain[look as usize]
}

/// `Material::plain`: worked out once, as it reads the whole uniform.
pub(crate) fn plain_looks(u: &MaterialUniform) -> [bool; 3] {
    [Look::Classic, Look::Plain, Look::Enhanced].map(|look| {
        let mirrors = look != Look::Enhanced && u.params2[1] > 0.0;
        !mirrors && !u.is_rich_in(look == Look::Classic)
    })
}

/// The pipeline of a main-pass batch (`DrawItem::pipe`).
pub(crate) fn main_pipeline(pp: &PassPipelines, pipe: u8) -> &wgpu::RenderPipeline {
    if (PIPE_DASHBOARD..PIPE_UNLIT).contains(&pipe) {
        return &pp.dashboard[(pipe - PIPE_DASHBOARD) as usize];
    }
    if pipe & PIPE_UNLIT != 0 {
        return &pp.unlit[(pipe & !PIPE_UNLIT) as usize];
    }
    &pp.pipelines[pipe as usize]
}

/// Rasterizer state of a scene pipeline. The content meshes keep Direct3D's winding: the
/// visible side of a triangle is the one it shows clockwise on the screen (the side its
/// normals face). Turning y and z round for the right-handed world (`mesh_from_o3d`)
/// mirrors the mesh, but the right-handed camera mirrors the picture back, so the visible
/// side still arrives clockwise here (`o3d_front_faces_arrive_clockwise`). D3D culls the
/// other side by default, and models rely on it: the SD202's front flap click spot is an
/// inside-out shell over the right headlight, invisible from outside, and windows are
/// modelled twice, once per side, with different glass.
pub(crate) fn one_sided_primitive(cull: bool) -> wgpu::PrimitiveState {
    wgpu::PrimitiveState {
        topology: wgpu::PrimitiveTopology::TriangleList,
        cull_mode: cull.then_some(wgpu::Face::Back),
        front_face: wgpu::FrontFace::Cw,
        ..Default::default()
    }
}

/// Are the back faces of this instance culled? Content meshes only, and not when the
/// instance is mirrored (a negative determinant turns the winding round).
/// `OMSI_NO_CULL=1` draws every mesh from both sides, for comparison.
pub(crate) fn culls_back_faces(scene: &Scene, inst: &Instance) -> bool {
    static NO_CULL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    scene.meshes[inst.mesh].one_sided
        && !*NO_CULL.get_or_init(|| omsi_cfg::flags::OMSI_NO_CULL.is_set())
        && if scene.cache_bounds {
            inst.bounds.unmirrored
        } else {
            unmirrored(inst.transform)
        }
}

/// The batches each bundle of `record_bundles` is made of, in order (see `BUNDLE_ALIGN`).
pub(crate) fn bundle_chunks<'b>(scene: &Scene, batches: &'b [Batch]) -> Vec<&'b [Batch]> {
    if batches.is_empty() {
        return vec![batches];
    }
    batches.chunk_by(|_, b| !starts_bundle(scene, b)).collect()
}

/// The main pass's batches as render bundles, one per chunk of `bundle_chunks`, recorded on
/// up to four threads. Checking every draw is the costliest CPU step of a frame; a bundle is
/// checked when it is made, and the pass that runs it only replays it. The bundles keep the
/// batches' order (the blended ones are far to near). None where a part could not be recorded.
pub(crate) fn record_bundles(
    device: &wgpu::Device,
    pool: Option<&rayon::ThreadPool>,
    scene: &Scene,
    chunks: &[&[Batch]],
    pp: &PassPipelines,
    camera: &wgpu::BindGroup,
    format: wgpu::TextureFormat,
    samples: u32,
    surfaces: bool,
) -> Vec<Option<wgpu::RenderBundle>> {
    let color_formats = [
        Some(format),
        Some(MASK_FORMAT),
        Some(GBUF_FORMAT),
        Some(AUX_FORMAT),
    ];
    let record = |chunk: &[Batch]| -> wgpu::RenderBundle {
        let mut bundle =
            device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
                label: Some("main pass part"),
                color_formats: &color_formats[..if format != HDR_FORMAT {
                    1
                } else if surfaces {
                    4
                } else {
                    2
                }],
                depth_stencil: Some(wgpu::RenderBundleDepthStencil {
                    format: DEPTH_FORMAT,
                    depth_read_only: false,
                    stencil_read_only: true,
                }),
                sample_count: samples,
                multiview: None,
            });
        bundle.set_bind_group(0, camera, &[]);
        encode_batches(&mut bundle, scene, chunk, |pipe| main_pipeline(pp, pipe));
        bundle.finish(&wgpu::RenderBundleDescriptor {
            label: Some("main pass part"),
        })
    };
    // a bundle wgpu refuses (a buffer it names could not be made: the card ran out of
    // memory) panics in `finish`: that part of the picture is left out for the frame and
    // the game goes on - it ended the game on Windows right after an "Out of memory"
    let record = |chunk: &[Batch]| -> Option<wgpu::RenderBundle> {
        let r = catch(|| record(chunk)).ok_or(());
        match r {
            Ok(b) => Some(b),
            Err(_) => {
                static SAID: std::sync::atomic::AtomicBool =
                    std::sync::atomic::AtomicBool::new(false);
                if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    log::error!(
                        "a part of the picture could not be recorded (the graphics card is out of memory?); left out"
                    );
                }
                None
            }
        }
    };
    if chunks.is_empty() {
        return Vec::new();
    }
    // (a thread per part without a pool)
    let parts = chunks.len().min(pool.map_or(4, |_| usize::MAX));
    let share = chunks.len().div_ceil(parts);
    run_parts(pool, parts, |p| {
        let of = chunks.iter().skip(p * share).take(share);
        of.map(|c| record(c)).collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect()
}

/// The sun's and the lamps' shadow maps, their pipelines, and the cascades as last drawn.
pub(crate) struct ShadowRes {
    pub(crate) shadow_view: wgpu::TextureView,
    pub(crate) shadow_view_far: wgpu::TextureView,
    pub(crate) shadow_sampler: wgpu::Sampler,
    pub(crate) shadow_layout: wgpu::BindGroupLayout,
    /// [near opaque, near alpha-tested, far opaque, far alpha-tested, close opaque, close
    /// alpha-tested], then the lamps' (6 + kind; not with `basic_pipelines`)
    pub(crate) shadow_pipelines: Vec<wgpu::RenderPipeline>,
    /// Where the lamps' tiles lie under the far cascade (the shaders read it from the
    /// camera uniform).
    pub(crate) lamp_atlas: LampAtlas,
    /// The lamps' matrices as the window's last frame drew them: the mirrors look the tiles
    /// up with them (see `Renderer::prepare_camera`).
    pub(crate) lamp_matrices: std::cell::RefCell<Vec<Mat4>>,
    /// The far shadow cascade as last drawn: its light matrix, frames since, the render
    /// origin and the sun it was drawn for.
    pub(crate) shadow_far_cache: std::cell::Cell<(Mat4, u32, DVec3, Vec3)>,
    /// The same for the near cascade, drawn every other frame (see `render_inner`), with the
    /// window frames counted instead of its age (the frame's `ShadowPhase`).
    pub(crate) shadow_near_cache: std::cell::Cell<(Mat4, u32, DVec3, Vec3)>,
    /// What the near cascade was drawn for (None: all round the camera).
    pub(crate) shadow_near_sweep: std::cell::Cell<Option<crate::passes::SunSweep>>,
    /// The close cascade as the window last drew it: its light matrix, the render origin and
    /// the sun it was drawn for. The mirrors look the window's three cascades up from where
    /// they are, without a shadow pass of their own.
    pub(crate) shadow_close_cache: std::cell::Cell<(Mat4, DVec3, Vec3)>,
    /// The sun the maps are drawn for (`stepped_sun`).
    pub(crate) held_sun: std::cell::Cell<Vec3>,
    /// Shadow atlas matrices from the first OpenXR eye, reused by the second eye.
    pub(crate) xr_shadow_cache: std::cell::Cell<Option<(DVec3, Vec3, Mat4, Mat4, Mat4)>>,
    /// Depth-only pipeline that fills its viewport with the far depth: clears the close
    /// cascade's part of the atlas when the near part is kept from the frame before.
    pub(crate) shadow_clear_pipeline: wgpu::RenderPipeline,
    /// What the street lamps' shadow tiles hold, kept while nothing in them changes.
    pub(crate) lamp_tiles: std::cell::Cell<passes::LampTiles>,
    /// Which parts of the player's vehicle stand still in it (the saloon's lamp tiles hold those).
    pub(crate) cabin_motion: std::cell::RefCell<passes::CabinMotion>,
    /// What stands over the ground round the camera, for the rain and the snow.
    pub(crate) precip: passes::PrecipMap,
}

/// What the views drew in their last frames, which the next frame's culling and bundles go by.
pub(crate) struct ViewHistory {
    pub(crate) triple_culling: [ViewCulling; 3],
    pub(crate) xr_culling: [ViewCulling; 2],
    /// `OMSI_DEBUG_FLICKER`: which near instances in view were drawn last frame.
    pub(crate) flicker: std::cell::RefCell<HashMap<usize, bool>>,
    /// The window's main-pass bundles as last recorded, with what they were made of (see
    /// `record_main_bundles`).
    pub(crate) main_bundles: std::cell::RefCell<Option<passes::batch::MainBundles>>,
    /// The same for each mirror (by its picture's texture), the latest last.
    pub(crate) mirror_bundles: std::cell::RefCell<Vec<(TextureId, passes::batch::MainBundles)>>,
    /// The window's last main pass: bundles recorded anew and bundles kept from the frame
    /// before (the tests check the reuse by it).
    pub(crate) bundle_stats: std::cell::Cell<(usize, usize)>,
    /// Instances the main view drew last frame (a bit each): they keep being drawn a little
    /// past the size and distance limits, so that an object right at a limit does not pop
    /// in and out as the camera sways.
    pub(crate) cull_drawn: std::cell::RefCell<Vec<u64>>,
    /// The screen size each object (origin and radius) was judged by in the main view's last
    /// frame: all its meshes and LOD levels take the same one, so exactly one level of an
    /// object is drawn and it does not flip between levels with the view's jitter.
    pub(crate) object_sizes: std::cell::RefCell<hashbrown::HashMap<[u64; 4], f32>>,
    /// Cleared and reused as the next main view's object-size history.
    pub(crate) object_sizes_scratch: std::cell::RefCell<hashbrown::HashMap<[u64; 4], f32>>,
}

#[derive(Default)]
pub(crate) struct ViewCulling {
    pub(crate) drawn: Vec<u64>,
    pub(crate) sizes: hashbrown::HashMap<[u64; 4], f32>,
    pub(crate) scratch: hashbrown::HashMap<[u64; 4], f32>,
}

impl MaterialUniform {
    pub(crate) fn is_glass_pane(&self) -> bool {
        self.emissive[3] > 0.5
    }

    /// Whether the shader's PBR or glass code reads anything of it: a PBR map flag or factor
    /// bit, a pane (`emissive.w`, or what the enhanced shader takes for `glass`: blended,
    /// no depth write, with an envmap or a transmap, not terrain nor a screen) or a snow pane
    /// (`wipe_bounds.w`).
    #[cfg(test)]
    pub(crate) fn is_rich(&self) -> bool {
        self.is_rich_in(false)
    }

    /// Vanilla does not need the PBR lighting variants. A diffuse base-colour
    /// factor is still a material colour, not a lighting model; preserve it
    /// (including glTF materials). Glass, water and snow keep the same variants.
    pub(crate) fn is_rich_in(&self, classic: bool) -> bool {
        let material_data = if classic {
            (self.base_color[3] as u32 & 1) != 0
        } else {
            self.pbr.iter().any(|&f| f != 0.0) || self.base_color[3] != 0.0
        };
        material_data
            || self.is_glass_pane()
            || (self.params[0] > 1.5
                && self.bump[2] > 0.5
                && (self.params2[1] > 0.0 || self.params[2] > 0.5)
                && self.extra[0] <= 0.5
                && self.flags[0] < 0.5)
            || self.wipe_bounds[2] != 0.0
            || self.wipe_bounds[3] < 0.0
    }
}
