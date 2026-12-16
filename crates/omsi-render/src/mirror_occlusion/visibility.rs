//! Conservative policy and the bridge from the main draw list to asynchronous queries.
use super::MirrorOcclusion;
use crate::passes::{DrawPlan, FrameCtx};
use crate::*;
use std::hash::{Hash, Hasher};

pub(crate) struct Visibility {
    shader: wgpu::ShaderModule,
    vertex: wgpu::VertexBufferLayout<'static>,
    trees: &'static [(&'static str, f64)],
    pipeline: Option<(u32, wgpu::RenderPipeline)>,
    readback: Option<MirrorOcclusion>,
    active: bool,
    size: (u32, u32),
    frame: u64,
    requested: Vec<TextureId>,
    stable_key: Option<u64>,
    stable_view: Option<u64>,
    submitted_view: Option<u64>,
    cull_key: u64,
    pub(crate) recording: bool,
    submitted: std::time::Instant,
    pub(crate) queries: u64,
    pub(crate) culled: u64,
    last_collected: Option<(u64, u64, Vec<TextureId>)>,
    /// Cached bitset of textures referenced by any material in `scene.materials`,
    /// keyed by `(scene.serial, scene.materials.len(), scene.materials_rev)`.
    tex_used_cache: std::cell::RefCell<(u64, usize, u64, Vec<bool>)>,
}

impl Visibility {
    pub(crate) fn requested_texture(&self, scene: &Scene, id: TextureId) -> bool {
        // Rendering RGB into an opaque mirror cannot change depth coverage.
        // Do not exempt shared alpha maps or an old request from another view.
        self.active
            && self.readback.is_some()
            && self.requested.contains(&id)
            && opaque_mirror_texture(scene, id)
    }

    pub(crate) fn new(scene: &pipelines::scene::SceneBase) -> Self {
        Self {
            shader: scene.shader.clone(),
            vertex: scene.vertex_layout.clone(),
            trees: scene.trees,
            pipeline: None,
            readback: None,
            active: false,
            size: (0, 0),
            frame: 0,
            requested: Vec::new(),
            stable_key: None,
            stable_view: None,
            submitted_view: None,
            cull_key: 0,
            recording: false,
            submitted: std::time::Instant::now(),
            queries: 0,
            culled: 0,
            last_collected: None,
            tex_used_cache: std::cell::RefCell::new((u64::MAX, 0, 0, Vec::new())),
        }
    }
}

impl Scene {
    /// Call after externally changing geometry/coverage through public GPU handles.
    /// Renderer-managed instance, mesh and texture updates invalidate automatically.
    pub fn invalidate_mirror_visibility(&self) {
        self.visibility_revision
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn visibility_pending(&self) -> bool {
        self.dirty
            || !self.changed.is_empty()
            || self.origin_moved
            || self.origin_moved_z
            || self.uploaded_instances != self.instances.len()
    }
}

// Camera equality is deliberately exact. A delayed zero is not proof after any motion.
// The view key holds everything that is cheap to hash: the camera, the scene's own
// revisions and the requested set. `context_key` folds it into the full key, so frames
// with different view keys never share a context and need not hash the materials.
fn view_key(
    scene: &Scene,
    camera: &Camera,
    aspect: f32,
    size: (u32, u32),
    ids: &[TextureId],
    cull_key: u64,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cull_key.hash(&mut h);
    scene.serial.hash(&mut h);
    scene
        .visibility_revision
        .load(std::sync::atomic::Ordering::Relaxed)
        .hash(&mut h);
    camera.position.to_array().map(f64::to_bits).hash(&mut h);
    [
        camera.yaw,
        camera.pitch,
        camera.roll,
        camera.fov_deg,
        camera.near,
        camera.far,
        aspect,
    ]
    .map(f32::to_bits)
    .hash(&mut h);
    scene
        .render_origin
        .to_array()
        .map(f64::to_bits)
        .hash(&mut h);
    size.hash(&mut h);
    ids.hash(&mut h);
    for (texture, rect) in &scene.overlays {
        texture.hash(&mut h);
        rect.map(f32::to_bits).hash(&mut h);
    }
    h.finish()
}

// Linear in the materials and textures (a map has thousands): only hash it for a
// stable view or a ready result whose view matches.
fn context_key(view: u64, scene: &Scene) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut h);
    // Material edits do not necessarily upload instance buffers. Include coverage/depth
    // flags and resource identities, including slot reuse and in-place texture updates.
    for m in &scene.materials {
        bytemuck::bytes_of(&m.uniform).hash(&mut h);
        m.texture.hash(&mut h);
        m.transmap.hash(&mut h);
        m.nightmap.hash(&mut h);
        m.lightmap.hash(&mut h);
        m.env_mask.hash(&mut h);
        let envmap = m.envmap.map(|(id, factor)| (id, factor.to_bits()));
        envmap.hash(&mut h);
        let bump = m.bump.map(|(id, factor)| (id, factor.to_bits()));
        bump.hash(&mut h);
        std::mem::discriminant(&m.alpha).hash(&mut h);
        m.unlit.hash(&mut h);
        m.no_z_write.hash(&mut h);
        m.writes_depth.hash(&mut h);
        m.no_z_check.hash(&mut h);
        m.z_bias.hash(&mut h);
    }
    for t in &scene.textures {
        t.generation.hash(&mut h);
    }
    h.finish()
}

fn cull_context_key(options: &RenderOptions, lighting: &Lighting) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    options.max_obj_dist.to_bits().hash(&mut h);
    options.min_obj_size.to_bits().hash(&mut h);
    options.shadow_blobs.hash(&mut h);
    options.no_enhanced.hash(&mut h);
    lighting.min_obj_size.to_bits().hash(&mut h);
    lighting.fog_density.to_bits().hash(&mut h);
    lighting.fog_base.map(f64::to_bits).hash(&mut h);
    lighting.inside.map(|v| v.0.z.to_bits()).hash(&mut h);
    lighting.enhanced.hash(&mut h);
    h.finish()
}

/// Missing materials never certify a mirror as hidden.
fn batch_material<'a>(scene: &'a Scene, batch: &Batch) -> Option<&'a Material> {
    scene.materials.get(batch.material as usize)
}

fn opaque_mirror_texture(scene: &Scene, id: TextureId) -> bool {
    let safe = scene.materials.iter().all(|m| {
        if !m.uses_texture(id) {
            return true;
        }
        m.texture == Some(id)
            && m.alpha == AlphaMode::Opaque
            && m.unlit
            && !m.no_z_check
            && m.z_bias == 0
            && m.transmap.is_none()
            && !m.uniform.is_glass_pane()
            && m.uniform.wipe_bounds[2] == 0.0
            && m.uniform.wipe_bounds[3] >= 0.0
    });
    safe && !scene.overlays.iter().any(|o| o.0 == id)
}

fn uncertain_depth(pipe: u8) -> bool {
    matches!(pipe_kind(pipe), PIPE_BLEND | PIPE_SURFACE_DEPTH)
}

fn opaque_unbiased(pipe: u8) -> bool {
    pipe & 1 == 0 && pipe_kind(pipe) == PIPE_OPAQUE
}

impl Renderer {
    fn texture_used_by_any_material(&self, scene: &Scene, id: TextureId) -> bool {
        let mut cache = self.mirror_visibility.tex_used_cache.borrow_mut();
        if cache.0 != scene.serial
            || cache.1 != scene.materials.len()
            || cache.2 != scene.materials_rev
        {
            let max_tex = scene.textures.len();
            cache.3.clear();
            cache.3.resize(max_tex, false);
            for m in &scene.materials {
                for tid in m.textures().into_iter().flatten() {
                    if tid < cache.3.len() {
                        cache.3[tid] = true;
                    }
                }
            }
            cache.0 = scene.serial;
            cache.1 = scene.materials.len();
            cache.2 = scene.materials_rev;
        }
        cache.3.get(id).copied().unwrap_or(false)
    }

    pub(crate) fn invalidate_texture_visibility(&self, scene: &Scene, id: TextureId) {
        // 'active' is false between main views, even with a readback pending.
        // UI-only writes must not invalidate proofs during that interval.
        if self.mirror_visibility.readback.is_some()
            && self.texture_used_by_any_material(scene, id)
        {
            scene.invalidate_mirror_visibility();
        }
    }

    /// Opt in for one ordinary desktop frame. Other callers keep the original behavior.
    /// VR/triple views need visibility from every eye/screen and must pass `false`.
    pub fn begin_mirror_visibility_frame(
        &mut self,
        width: u32,
        height: u32,
        enabled: bool,
        lighting: &Lighting,
    ) {
        // Queries read the actual raster depth, not the upscaled output.
        // Spatial FSR and ordinary scaling do not change that visibility proof.
        let scene_size = self.scaled_size(width, height);
        let v = &mut self.mirror_visibility;
        v.frame = v.frame.wrapping_add(1);
        v.active = enabled
            && !omsi_cfg::flags::OMSI_NO_MIRROR_OCCLUSION.is_set()
            && width > 0
            && height > 0
            && matches!(
                self.device.adapter_info().backend,
                wgpu::Backend::Dx12 | wgpu::Backend::Vulkan | wgpu::Backend::Metal
            )
            && self.options.temporal.is_none()
            && self.texture_aspect.is_none();
        if !v.active {
            v.stable_key = None;
            v.stable_view = None;
        }
        v.cull_key = cull_context_key(&self.options, lighting);
        v.size = scene_size;
        v.requested.clear();
        v.recording = false;
    }

    /// Only fresh zero-sample proofs for all main-view surfaces using a texture are returned.
    /// A caller must preserve forced panels, fixed cameras and indirect dependencies.
    pub fn occluded_mirror_textures(
        &mut self,
        scene: &Scene,
        ids: &[TextureId],
        camera: &Camera,
        aspect: f32,
    ) -> Vec<TextureId> {
        let v = &mut self.mirror_visibility;
        if !v.active {
            return Vec::new();
        }
        v.requested = ids.to_vec();
        v.requested.sort_unstable();
        v.requested.dedup();
        if v.requested.is_empty()
            || scene.visibility_pending()
            || !aspect.is_finite()
            || aspect <= 0.0
        {
            return Vec::new();
        }
        // The projection in begin_frame uses the internal raster aspect.
        // Rounding at fractional scale can differ from the output aspect.
        let raster_aspect = v.size.0 as f32 / v.size.1.max(1) as f32;
        let view = view_key(
            scene,
            camera,
            raster_aspect,
            v.size,
            &v.requested,
            v.cull_key,
        );
        if let Some((frame, cached_view, cached_hidden)) = &v.last_collected
            && *frame == v.frame
            && *cached_view == view
        {
            return cached_hidden.clone();
        }
        if self.device.poll(wgpu::PollType::Poll).is_err() {
            return Vec::new();
        }
        // (a result submitted for another view is stale whatever the materials are)
        let submitted_view = v.submitted_view;
        let hidden = v
            .readback
            .as_mut()
            .map(|r| {
                r.collect(
                    || (submitted_view == Some(view)).then(|| context_key(view, scene)),
                    v.frame,
                )
            })
            .unwrap_or_default();
        // Slow readback, paused rendering and periodic refresh all render normally.
        if v.submitted.elapsed() > std::time::Duration::from_millis(100) || v.frame % 8 == 0 {
            v.last_collected = Some((v.frame, view, Vec::new()));
            return Vec::new();
        }
        v.culled += hidden.len() as u64;
        v.last_collected = Some((v.frame, view, hidden.clone()));
        hidden
    }

    /// Cumulative diagnostics: geometry queries submitted and direct-root skip decisions.
    pub fn mirror_visibility_counts(&self) -> (u64, u64) {
        (
            self.mirror_visibility.queries,
            self.mirror_visibility.culled,
        )
    }

    pub(crate) fn plan_mirror_queries(
        &mut self,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        camera: &Camera,
        ordinary: bool,
    ) -> Vec<(TextureId, Batch)> {
        if !f.with_overlays {
            return Vec::new();
        }
        let v = &mut self.mirror_visibility;
        v.recording = false;
        if !v.active
            || !ordinary
            || f.xr_view
            || f.temporal_frame
            || self.texture_aspect.is_some()
            || v.requested.is_empty()
            || v.size != (f.width, f.height)
        {
            return Vec::new();
        }
        let view = view_key(
            scene,
            camera,
            f.width as f32 / f.height as f32,
            v.size,
            &v.requested,
            cull_context_key(&self.options, f.lighting),
        );
        if v.stable_view.replace(view) != Some(view) {
            // A moving view never matches: skip the material hash below.
            v.stable_key = None;
            return Vec::new();
        }
        if v.readback.as_ref().is_some_and(|r| !r.available(1)) {
            // One readback in flight: no query can be recorded this frame (`available`
            // below). Keep the last stable key rather than hash the materials for nothing.
            return Vec::new();
        }
        let key = v
            .stable_key
            .filter(|_| v.stable_view == Some(view))
            .unwrap_or_else(|| context_key(view, scene));
        if v.stable_key.replace(key) != Some(key) {
            // Queries cannot save work while the scene/view keeps changing. Wait for
            // two matching main views before spending GPU time on a proof.
            return Vec::new();
        }
        // Time-deformed foliage cannot certify delayed depth. A future implementation can
        // exclude its depth; the initial integration conservatively renders all mirrors.
        if plan
            .main_batches
            .iter()
            .chain(&plan.cab_batches)
            .any(|b| batch_material(scene, b).is_none_or(|m| m.uniform.sway[0] > 0.0))
        {
            return Vec::new();
        }
        // Final depth written by a translucent layer is not proof that a
        // previously drawn mirror is invisible through that layer.
        if plan
            .main_batches
            .iter()
            .chain(&plan.cab_batches)
            .any(|b| uncertain_depth(b.pipe))
        {
            return Vec::new();
        }
        let mut batches = Vec::new();
        for &id in &v.requested {
            if !opaque_mirror_texture(scene, id)
                || plan
                    .rain_batches
                    .iter()
                    .any(|b| batch_material(scene, b).is_none_or(|m| m.uses_texture(id)))
            {
                continue;
            }
            let draws: Vec<_> = plan
                .main_batches
                .iter()
                .chain(&plan.cab_batches)
                .filter(|b| batch_material(scene, b).is_some_and(|m| m.uses_texture(id)))
                .collect();
            if draws.iter().any(|b| !opaque_unbiased(b.pipe)) {
                continue;
            }
            // A culled/unknown usage cannot certify the whole texture. Requiring
            // coverage of every visible instance also prevents LOD hysteresis from
            // revealing an unqueried surface under a delayed zero.
            let complete = scene
                .instances
                .iter()
                .filter(|i| i.visible && !i.mirror_only)
                .all(|i| {
                    i.materials.iter().enumerate().all(|(slot, &material)| {
                        let Some(mat) = scene.materials.get(material) else {
                            return false;
                        };
                        !mat.uses_texture(id)
                            || draws.iter().any(|b| {
                                plan.list[b.instances.start as usize..b.instances.end as usize]
                                    .contains(&(i.base + slot as u32))
                            })
                    })
                });
            if !complete {
                continue;
            }

            batches.extend(draws.into_iter().map(|b| (id, b.clone())));
        }
        if batches.is_empty() || batches.len() > super::MAX_QUERIES as usize {
            return Vec::new();
        }
        let r = v
            .readback
            .get_or_insert_with(|| MirrorOcclusion::new(&self.device));
        if !r.available(batches.len()) {
            return Vec::new();
        }
        if v.pipeline
            .as_ref()
            .is_none_or(|(samples, _)| *samples != self.options.msaa)
        {
            let layout = self
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("mirror visibility"),
                    bind_group_layouts: &[Some(&self.camera_layout), Some(&self.material_layout)],
                    immediate_size: 0,
                });
            let p = pipelines::common::compile_pipeline(
                &self.device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some("mirror visibility"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &v.shader,
                        entry_point: Some("vs_main"),
                        buffers: &[v.vertex.clone()],
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: v.trees,
                            ..Default::default()
                        },
                    },
                    primitive: wgpu::PrimitiveState {
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH_FORMAT,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: self.options.msaa,
                        ..Default::default()
                    },
                    fragment: None,
                    multiview_mask: None,
                    cache: crate::pipeline_cache::get(&self.device).as_ref(),
                },
            );
            v.pipeline = Some((self.options.msaa, p));
        }
        v.recording = true;
        batches
    }

    pub(crate) fn encode_mirror_queries(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        batches: &[(TextureId, Batch)],
    ) {
        if batches.is_empty() {
            return;
        }
        let v = &self.mirror_visibility;
        let depth = if self.shares_prepass_depth(f, plan) {
            &self.targets.ao.as_ref().unwrap().depth_view
        } else {
            &self.targets.msaa_targets[&(f.width, f.height)].1
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mirror visibility"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: Some(&v.readback.as_ref().unwrap().queries),
            multiview_mask: None,
        });
        pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        for (i, (_, batch)) in batches.iter().enumerate() {
            pass.begin_occlusion_query(i as u32);
            encode_batches(&mut pass, scene, std::slice::from_ref(batch), |_| {
                &v.pipeline.as_ref().unwrap().1
            });
            pass.end_occlusion_query();
        }
    }

    pub(crate) fn resolve_mirror_queries(
        &mut self,
        scene: &Scene,
        f: &FrameCtx,
        camera: &Camera,
        batches: Vec<(TextureId, Batch)>,
    ) {
        if !f.with_overlays {
            return;
        }
        let v = &mut self.mirror_visibility;
        v.active = false;
        v.recording = false;
        if batches.is_empty() {
            return;
        }
        let view = view_key(
            scene,
            camera,
            f.width as f32 / f.height as f32,
            v.size,
            &v.requested,
            cull_context_key(&self.options, f.lighting),
        );
        let key = v
            .stable_key
            .filter(|_| v.stable_view == Some(view))
            .unwrap_or_else(|| context_key(view, scene));
        let ids = batches.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        v.queries += ids.len() as u64;
        if v.readback
            .as_mut()
            .unwrap()
            .resolve(&self.device, &self.queue, key, v.frame, ids)
        {
            v.submitted = std::time::Instant::now();
            v.submitted_view = Some(view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translucent_depth_is_not_a_visibility_proof() {
        assert!(uncertain_depth(PIPE_BLEND * 16));
        assert!(uncertain_depth(PIPE_SURFACE_DEPTH * 16));
        assert!(!uncertain_depth(PIPE_OPAQUE * 16));
        assert!(!uncertain_depth(PIPE_ALPHA_TEST * 16));
        assert!(!uncertain_depth(PIPE_BLEND_NO_WRITE * 16));
        assert!(opaque_unbiased(PIPE_OPAQUE * 16 + PIPE_PLAIN));
        assert!(!opaque_unbiased(PIPE_OPAQUE * 16 + 1));
        assert!(!opaque_unbiased(PIPE_ALPHA_TEST * 16));
    }
    #[test]
    fn depth_visibility_changes_reject_the_previous_context() {
        let options = RenderOptions::default();
        let lighting = Lighting::default();
        let base = cull_context_key(&options, &lighting);
        assert_ne!(
            base,
            cull_context_key(
                &options,
                &Lighting {
                    fog_density: lighting.fog_density + 0.001,
                    ..lighting.clone()
                }
            )
        );
        assert_ne!(
            base,
            cull_context_key(
                &options,
                &Lighting {
                    min_obj_size: lighting.min_obj_size + 0.01,
                    ..lighting
                }
            )
        );
        assert_ne!(
            base,
            cull_context_key(
                &RenderOptions {
                    max_obj_dist: options.max_obj_dist + 1.0,
                    ..options
                },
                &Lighting::default()
            )
        );
    }
}
