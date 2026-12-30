//! Drawing a frame: the entry points (window, triple screen, headset eyes, images), the
//! fallbacks when a device refuses a feature, and the post pass with its exposure metering.

use crate::*;

mod rebuild_options;
mod transient;
mod xr_eye;

/// One single-sampled full-screen pass.
pub(crate) fn post_pass(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    timer: Option<wgpu::RenderPassTimestampWrites<'_>>,
    pipeline: &wgpu::RenderPipeline,
    bg: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("post"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: timer,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bg, &[]);
    pass.draw(0..3, 0..1);
}

/// `OMSI_DEBUG_EXPOSURE=1`: the enhanced path's exposure as it adapts - the light model's
/// pre-exposure, the metered picture and the correction the tone mapping applies, logged
/// about four times a second (the metered value lives on the GPU and is read back).
pub(crate) struct ExposureLog {
    pub(crate) buf: wgpu::Buffer,
    pub(crate) ready: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) waiting: bool,
    pub(crate) frame: u64,
    pub(crate) started: std::time::Instant,
    /// the pre-exposure (log2) and the metering settings of the frame being read back
    pub(crate) pending: (f32, [f32; 6]),
    /// The tone mapping's metering correction last read back (EV). Self-lit surfaces (a
    /// display's text, a script texture) are drawn this much brighter or darker in advance,
    /// so that they come out at their own brightness whatever the metering does to the
    /// rest of the picture: a destination display was darkened with a sunlit street and
    /// hardly readable by day.
    pub(crate) ev: f32,
    /// `OMSI_DEBUG_EXPOSURE`: log what is read.
    pub(crate) log: bool,
}

impl ExposureLog {
    pub(crate) fn new(device: &wgpu::Device) -> Option<ExposureLog> {
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exposure readback"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Some(ExposureLog {
            buf,
            ready: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            waiting: false,
            frame: 0,
            started: std::time::Instant::now(),
            pending: (0.0, [0.0; 6]),
            ev: 0.0,
            log: omsi_cfg::flags::OMSI_DEBUG_EXPOSURE.is_set(),
        })
    }

    pub(crate) fn sample(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        adapted: &wgpu::TextureView,
        pre_log2: f32,
        meter: [f32; 6],
    ) {
        self.frame += 1;
        if self.waiting && self.ready.swap(false, std::sync::atomic::Ordering::Relaxed) {
            {
                let view = self.buf.slice(0..8).get_mapped_range();
                let bits = u16::from_le_bytes([view[0], view[1]]);
                let metered = atmosphere::half_to_f32(bits);
                let (pre, m) = self.pending;
                let gap = m[1] - metered;
                let ev = (gap
                    * if gap > 0.0 {
                        shortfall_adaptation(pre, m[3], m[0]).1
                    } else {
                        m[0]
                    })
                .clamp(-m[2], m[3])
                    + m[4];
                if ev.is_finite() {
                    self.ev = ev;
                }
                if self.log {
                    log::info!(
                        "exposure t={:.2}s: light model {:+.2} EV, metered picture log2 {:+.2}, correction {:+.2} EV, total {:+.2} EV",
                        self.started.elapsed().as_secs_f32(),
                        pre,
                        metered,
                        ev,
                        pre + ev
                    );
                }
            }
            self.buf.unmap();
            self.waiting = false;
        }
        if self.waiting || self.frame % 8 != 0 {
            return;
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: adapted.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        self.pending = (pre_log2, meter);
        let ready = self.ready.clone();
        // mapped once the frame's commands are submitted (see `render_inner`)
        self.waiting = true;
        encoder.map_buffer_on_submit(&self.buf, wgpu::MapMode::Read, .., move |r| {
            ready.store(r.is_ok(), std::sync::atomic::Ordering::Relaxed)
        });
    }
}

impl Renderer {
    /// Whether the street-scale light (the wide occlusion and the bounced light) is on: the
    /// setting's, or as the chip allows (`RenderOptions::street_light`).
    pub(crate) fn street_light(&self) -> bool {
        self.options.street_light.unwrap_or(true)
    }

    /// Whether the lamps' shadow atlas holds the cube maps' tiles (made when the game started with
    /// *Light has shadows: Every light*); without them that setting takes the street lamps' level
    /// until the next start.
    pub fn lamp_cube_maps(&self) -> bool {
        self.shadows.lamp_atlas.has_cubes()
    }

    /// The lightning strikes since the last call, as (seconds until the thunder is heard,
    /// distance in m, direction): the sound plays the thunder of what the picture showed.
    pub fn take_strikes(&mut self) -> Vec<(f32, f32, [f32; 2])> {
        std::mem::take(&mut self.tone.lightning.strikes)
            .into_iter()
            .map(|s| (s.delay, s.distance, s.dir))
            .collect()
    }

    /// Change the dynamic parameters of an instance. `slot_alpha` entries beyond the mesh's
    /// slot count are ignored; missing ones keep 1.0.
    pub fn set_params(
        &self,
        scene: &mut Scene,
        instance: usize,
        slot_alpha: &[f32],
        visible: bool,
        slot_uv: &[[f32; 2]],
    ) {
        let i = &mut scene.instances[instance];
        let mut changed = i.visible != visible;
        for (k, a) in i.slot_alpha.iter_mut().enumerate() {
            let requested = slot_alpha.get(k).copied().unwrap_or(1.0);
            // Every material keeps full opacity. Most traffic slots stay there.
            if requested == 1.0 && *a == 1.0 {
                continue;
            }
            let v = i
                .materials
                .get(k)
                .and_then(|id| scene.materials.get(*id))
                .map_or(requested, |m| {
                    Self::clamp_slot_alpha(requested, m.alpha, m.transmap_declared())
                });
            changed |= *a != v;
            *a = v;
        }
        for (k, u) in i.slot_uv.iter_mut().enumerate() {
            let v = slot_uv.get(k).copied().unwrap_or([0.0; 2]);
            changed |= *u != v;
            *u = v;
        }
        i.visible = visible;
        if changed {
            scene.update_active_film(instance);
            Self::mark_changed(scene, instance);
        }
    }

    /// One step lighter on the graphics card, for a picture the card cannot keep up with at
    /// the smallest render scale: SSAO off. What was switched off, or None when it is off.
    pub fn lighten(&mut self) -> Option<&'static str> {
        if self.options.ssao {
            self.options.ssao = false;
            return Some("ambient occlusion (SSAO) off");
        }
        None
    }

    /// `Self::build` again with `options`: on ANGLE on the compiler thread of its own (see
    /// `angle::compile`: on this thread's stack the D3D compiler overflowed it). With it,
    /// whether the device reported an error while it was built (a resource the card had no
    /// memory for, left invalid: see `rebuild_in_place`).
    fn rebuilt_checked(&self, options: RenderOptions) -> (Option<Renderer>, Option<String>) {
        let (device, queue, name, format) = (
            self.device.clone(),
            self.queue.clone(),
            self.adapter_name.clone(),
            self.format,
        );
        // (the error scopes are the thread's own: pushed and popped where the renderer is
        // built, on ANGLE the compiler thread, as in `build_with_fallbacks`)
        let build = move || {
            let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let renderer = Self::build(device, queue, name, format, options, &|_| {});
            let validation = pollster::block_on(validation.pop());
            let memory = pollster::block_on(memory.pop());
            (renderer, memory, validation)
        };
        let (built, memory, validation) =
            if cfg!(windows) && gl_backend() && self.adapter_name.contains("ANGLE") {
                angle::compile(&self.device, build)
            } else {
                build()
            };
        let (renderer, build_err) =
            built.map_or_else(|e| (None, Some(format!("{e:#}"))), |r| (Some(r), None));
        if memory.is_some() || build_err.is_some() {
            crate::pipelines::errors::note_out_of_memory();
            let errors = renderer.as_ref().map_or(&self.errors, |r| &r.errors);
            errors
                .out_of_memory
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let error = memory
            .or(validation)
            .map(|e| gpu_error_text(&e))
            .or(build_err);
        #[cfg(test)]
        let error = error.or_else(|| {
            REBUILDS.set(REBUILDS.get() + 1);
            (REBUILD_FAULTS.get() > 0).then(|| {
                REBUILD_FAULTS.set(REBUILD_FAULTS.get() - 1);
                "Out of Memory (test)".to_string()
            })
        });
        (renderer, error)
    }

    /// Rebuild without the ray tracing after a GPU error while it was on (see `rt_error`).
    pub(crate) fn fall_back_without_ray_tracing(&mut self, scene: &mut Scene) {
        log::error!(
            "ray tracing failed on {}; it is left out from now on",
            self.adapter_name
        );
        let options = RenderOptions {
            ray_tracing: false,
            ..self.options
        };
        RT_BUFFERS.store(false, std::sync::atomic::Ordering::Relaxed);
        self.rebuild_in_place(scene, options);
    }

    /// The upscaler could not start or stopped working: back to the player's anti-aliasing.
    /// With the card out of memory (the upscaler's own textures could not be made) the
    /// player's multisampling would only take more of it - 8x MSAA after DLSS gave up, and
    /// the shadows went down to 512 - so the picture is drawn with FXAA instead, and the
    /// upscaler, kept, is tried once more when the texture budget has lowered the textures.
    pub(crate) fn fall_back_without_upscaler(&mut self, scene: &mut Scene) {
        let memory_short = crate::pipelines::errors::out_of_memory_within(
            crate::pipelines::errors::OUT_OF_MEMORY_SPELL,
        );
        if memory_short && !self.upscaler_retried && self.options.temporal.is_some() {
            log::warn!(
                "the upscaler failed with the graphics card out of memory: drawing without it, with FXAA, until it is tried once more in {} s",
                crate::pipelines::errors::OUT_OF_MEMORY_SPELL.as_secs()
            );
            self.upscaler_retry = Some((std::time::Instant::now(), self.options));
            self.rebuild_with(scene, Self::without_upscaler(self.options, true));
            return;
        }
        let options = Self::without_upscaler(self.options, memory_short);
        if memory_short {
            log::warn!(
                "drawing without the upscaler from now on, with FXAA (the graphics card is out of memory)"
            );
        } else {
            log::warn!(
                "drawing without the upscaler from now on, with {}x MSAA",
                options.msaa
            );
        }
        self.upscaler_retry = None;
        self.rebuild_with(scene, options);
    }

    /// `options` without the upscaler: the player's multisampling back, or, with the card out
    /// of memory, none and FXAA.
    pub(crate) fn without_upscaler(options: RenderOptions, memory_short: bool) -> RenderOptions {
        if memory_short {
            RenderOptions {
                temporal: None,
                msaa: 1,
                fxaa: true,
                ..options
            }
        } else {
            RenderOptions {
                temporal: None,
                msaa: options.msaa_fallback.max(1),
                msaa_fallback: 0,
                ..options
            }
        }
    }

    /// The upscaler again, once, after it failed with the card out of memory (see
    /// `fall_back_without_upscaler`): with the options it was drawn with.
    pub(crate) fn retry_upscaler(&mut self, scene: &mut Scene) {
        let Some((_, was)) = self.upscaler_retry.take() else {
            return;
        };
        // (only while the picture is still drawn as the fallback left it: a player who turned
        // the upscaler off, or chose other anti-aliasing, in the meantime keeps that)
        let fallback = Self::without_upscaler(was, true);
        let o = &self.options;
        if o.temporal.is_some()
            || o.msaa != fallback.msaa
            || o.fxaa != fallback.fxaa
            || o.msaa_fallback != fallback.msaa_fallback
        {
            log::info!("the upscaler is not tried again: the anti-aliasing was changed since");
            return;
        }
        self.upscaler_retried = true;
        log::info!("the upscaler is tried once more, now that the textures were lowered");
        self.rebuild_with(
            scene,
            RenderOptions {
                temporal: was.temporal,
                msaa: was.msaa,
                msaa_fallback: was.msaa_fallback,
                fxaa: was.fxaa,
                ..self.options
            },
        );
    }

    /// Rebuild the pipelines and targets without multisampling after a GPU error with it.
    /// The scene's materials stay valid (the device hands out the same bind group layout
    /// for identical entries); its per-draw buffers and camera bind group are made anew,
    /// because the camera buffer belongs to the renderer.
    pub(crate) fn fall_back_to_single_sample(&mut self, scene: &mut Scene) {
        log::error!(
            "{}x MSAA failed on {}; drawing without multisampling from now on",
            self.options.msaa,
            self.adapter_name
        );
        update_ceiling(|ceiling| {
            if let Some(c) = ceiling.as_mut() {
                c.msaa = 1;
            }
        });
        let options = RenderOptions {
            msaa: 1,
            ..self.options
        };
        self.rebuild_in_place(scene, options);
    }

    pub(crate) fn rebuild_in_place(&mut self, scene: &mut Scene, options: RenderOptions) {
        // (the same device: the upscaler goes on, and Streamline on Vulkan could not start again;
        // without one in the new options it is dropped here, with its context and textures -
        // unless it is to be tried again, see `fall_back_without_upscaler`)
        self.settle_frame_generation();
        let upscaler = self
            .temporal_runtime()
            .or_else(|| self.temporal_kept.take())
            .filter(|_| options.temporal.is_some() || self.upscaler_retry.is_some());
        // Release what the new renderer makes again before it is built. Keeping the old
        // targets, ray tracing, sky cube and clouds alive while the new renderer is built
        // turned a recoverable OOM into another allocation failure: the rebuild after the
        // timetable's preloading filled the card left the clouds, the sky cube and the
        // precipitation roof map invalid for the rest of the session.
        self.release_for_rebuild(scene);
        // (wgpu destroys what was let go of once the GPU is done with it)
        let _ = wait_gpu(&self.device, None);
        let ceiling_before = ceiling();
        let (built, error) = self.rebuilt_checked(options);
        let shadows_short = built
            .as_ref()
            .is_some_and(|b| b.options.shadow_size < options.shadow_size);
        self.take_over(scene, built, upscaler);
        // What the old renderer still held (its shadow maps, its pipelines' resources) is
        // gone now: a build that the card could not give all its memory to - an error, or
        // shadow maps smaller than asked for - is made once more, with the memory it freed.
        if error.is_some() || shadows_short {
            if let Some(e) = &error {
                log::warn!(
                    "the renderer was rebuilt with the graphics card full ({e}): built once more now that the old one is gone"
                );
            } else {
                log::warn!(
                    "the renderer was rebuilt with a {} shadow map instead of {}: built once more now that the old one is gone",
                    self.options.shadow_size,
                    options.shadow_size
                );
            }
            let _ = wait_gpu(&self.device, None);
            update_ceiling(|c| *c = ceiling_before);
            let upscaler = self.temporal_kept.take();
            self.release_for_rebuild(scene);
            let _ = wait_gpu(&self.device, None);
            let (built, error) = self.rebuilt_checked(options);
            self.take_over(scene, built, upscaler);
            if let Some(e) = error {
                log::error!(
                    "the renderer could not be built whole with the graphics card full: {e}"
                );
            }
        }
    }

    /// Let go of what a rebuild makes anew, before it is built: the size-keyed targets, the
    /// ray tracing, the reflection probe (the sky cube and the clouds), the volumetric fog,
    /// the recorded passes and the scene's groups that bind them.
    fn release_for_rebuild(&mut self, scene: &mut Scene) {
        self.targets.depth = None;
        self.pane_depth = None;
        self.targets.msaa_targets.clear();
        self.targets.ao = None;
        self.targets.ground = None;
        self.targets.hdr_targets.clear();
        self.targets.scale_targets.clear();
        self.targets.triple_targets = None;
        self.targets.glass_picture = None;
        self.targets.glass_mips = None;
        self.targets.target_use.clear();
        // (the shadow maps, the largest of the renderer's own textures - 4096 texels, two
        // of them - held until the new renderer was built, which then had no room for its
        // own and went down to 512; the stand-in is never drawn with, the new renderer
        // takes the place of this one before any frame)
        let stand_in = || {
            self.device
                .tracked_texture(&wgpu::TextureDescriptor {
                    label: Some("shadow map released for a rebuild"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        self.shadows.shadow_view = stand_in();
        self.shadows.shadow_view_far = stand_in();
        self.rt = None;
        self.tone.probe = None;
        self.lights.vol_fog = None;
        self.history.main_bundles = Default::default();
        self.history.mirror_bundles = Default::default();
        scene.camera_bind_group = None;
        scene.ground_camera_bind_group = None;
        scene.shadow_bind_group = None;
        scene.precip_bind_group = None;
        scene.sky_bind_group = None;
    }

    /// Strength of the soft glow around nightmap-lit surfaces (0 = off). Set by the game each
    /// frame; the renderer's default keeps views that never set it unchanged.
    pub fn set_nightmap_glow(&mut self, strength: f32) {
        self.nightmap_glow = if strength.is_finite() {
            strength.clamp(0.0, 4.0)
        } else {
            0.0
        };
    }

    /// Render the scene into `target` (which must have the renderer's format).
    pub fn render(
        &mut self,
        scene: &mut Scene,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
    ) {
        self.render_view(scene, target, width, height, camera, lighting, false);
    }

    fn render_view(
        &mut self,
        scene: &mut Scene,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
        main_view: bool,
    ) {
        // (the triple screen's panels are not kept once it is turned off)
        if self.targets.triple_targets.take().is_some() {
            self.history.triple_culling = Default::default();
        }
        self.render_inner(
            scene, target, width, height, camera, lighting, true, None, None, false, main_view,
        );
    }

    /// `render` for the window's own picture, the only one temporal upscaling draws: a photo or
    /// an off-screen picture would rebuild its targets and lose its history.
    pub fn render_window(
        &mut self,
        scene: &mut Scene,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
    ) {
        self.temporal_window = true;
        self.render_view(scene, target, width, height, camera, lighting, true);
        self.temporal_window = false;
    }

    /// Three independently culled and shaded physical panels, composited into a
    /// spanning window. HUD and menu remain in window pixels and are drawn once.
    pub fn render_triple(
        &mut self,
        scene: &mut Scene,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
        rig: &TripleScreen,
    ) {
        self.render_triple_view(scene, target, width, height, camera, lighting, rig, true);
    }

    fn render_triple_view(
        &mut self,
        scene: &mut Scene,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
        rig: &TripleScreen,
        main_view: bool,
    ) {
        if width < 3 || height == 0 || self.device_lost().is_some() {
            return;
        }
        self.temporal_forget();
        let views = rig.views(camera, width, height);
        // all panels have the same size: they share the size-keyed targets
        let pw = rig.panel_width(width);
        let made = self.targets.triple_targets.as_ref();
        if made.map(|t| (t.0, t.1.len())) != Some(((width, height), views.len())) {
            let targets = views
                .iter()
                .map(|v| {
                    let w = pw;
                    let texture = self.device.tracked_texture(&wgpu::TextureDescriptor {
                        label: Some("triple screen panel"),
                        size: wgpu::Extent3d {
                            width: w,
                            height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: self.format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    let view = texture.create_view(&Default::default());
                    // (z: where the panel starts in the window, for `fs_panel`)
                    let params = crate::pipelines::upscale::panel_params(w, height, v.viewport[0]);
                    let buf = buffer_init(
                        &self.device,
                        &self.queue,
                        Some("triple screen composite"),
                        bytemuck::cast_slice(&params),
                        wgpu::BufferUsages::UNIFORM,
                    );
                    let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("triple screen composite"),
                        layout: &self.scale.upscale_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&self.sky.sky_sampler),
                            },
                        ],
                    });
                    (view, group)
                })
                .collect();
            self.targets.triple_targets = Some(((width, height), targets));
        }
        // the HUD is drawn once over the whole window, after the panels: they draw none
        // (its rect buffers are kept aside, not rebuilt each frame)
        let overlays = std::mem::take(&mut scene.overlays);
        let overlay_res = std::mem::take(&mut scene.overlay_res);
        let env_heading = self.env_heading.replace(Some(camera.yaw));
        // The main panel meters exposure and updates shared lighting once. All panels
        // then use that same exposure and sun shadow atlas.
        let main = rig.layout.main();
        let sides = (0..views.len()).filter(|i| *i != main);
        for (turn, i) in std::iter::once(main).chain(sides).enumerate() {
            let view = self.targets.triple_targets.as_ref().unwrap().1[i].0.clone();
            self.swap_triple_culling(i);
            self.render_inner(
                scene,
                &view,
                pw,
                height,
                &views[i].camera,
                lighting,
                true,
                None,
                Some(views[i].projection),
                turn != 0,
                main_view,
            );
            self.swap_triple_culling(i);
        }
        self.env_heading.set(env_heading);
        scene.overlays = overlays;
        scene.overlay_res = overlay_res;
        self.prepare_overlays(scene, width, height);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("triple screen composite"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("triple screen composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.scale.panel_pipeline);
            for (i, v) in views.iter().enumerate() {
                // (the right panel loses its last pixel or two at the window's edge)
                let [x, y, w, h] = v.viewport;
                pass.set_scissor_rect(x, y, w.min(width - x), h);
                pass.set_bind_group(
                    0,
                    &self.targets.triple_targets.as_ref().unwrap().1[i].1,
                    &[],
                );
                pass.draw(0..3, 0..1);
            }
            pass.set_scissor_rect(0, 0, width, height);
            pass.set_pipeline(&self.overlay_pipeline_1x);
            for (_, _, group, _) in &scene.overlay_res {
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..6, 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
    }

    pub(crate) fn swap_triple_culling(&mut self, panel: usize) {
        // Visibility and LOD hysteresis belong to one projection. A side panel
        // must not replace the previous centre view's history each frame.
        let history = &mut self.history.triple_culling[panel];
        std::mem::swap(self.history.cull_drawn.get_mut(), &mut history.drawn);
        std::mem::swap(self.history.object_sizes.get_mut(), &mut history.sizes);
        std::mem::swap(
            self.history.object_sizes_scratch.get_mut(),
            &mut history.scratch,
        );
    }

    /// Composite the shared game menu and a world-positioned pointer into each eye.
    /// Eye-specific positions make the menu fuse into one virtual panel.
    pub fn render_xr_ui(
        &self,
        scene: &mut Scene,
        eyes: &[wgpu::TextureView; 2],
        desktop_size: (u32, u32),
        eye_size: (u32, u32),
        panels: &[usize],
        dimmed: bool,
        panel_transforms: [Mat4; 2],
        cursor_overlay: Option<usize>,
        tooltip_overlay: Option<usize>,
        cursor_transforms: [Option<Mat4>; 2],
        navigator: Option<(TextureId, [Mat4; 2])>,
    ) {
        let panels: Vec<_> = panels
            .iter()
            .filter_map(|i| scene.overlays.get(*i))
            .collect();
        if panels.is_empty() && cursor_transforms.iter().all(Option::is_none) && navigator.is_none()
        {
            scene.xr_ui_res.clear();
            return;
        }
        let (w, h) = (desktop_size.0.max(1) as f32, desktop_size.1.max(1) as f32);
        let (eye_w, eye_h) = (eye_size.0.max(1) as f32, eye_size.1.max(1) as f32);
        let prepare = |id: &TextureId, quad: [Vec4; 4]| {
            let texture = scene.textures.get(*id)?;
            let mut uniform = [0.0f32; 20];
            for (index, corner) in quad.iter().enumerate() {
                uniform[index * 4..index * 4 + 4].copy_from_slice(&corner.to_array());
            }
            uniform[16] = scene.premultiplied.contains(id) as u8 as f32;
            Some(((*id, texture.generation), uniform))
        };
        let mut prepared = [Vec::new(), Vec::new()];
        for eye in 0..2 {
            if let Some((id, transforms)) = navigator.as_ref() {
                let quad = [
                    Vec4::new(-1.0, 1.0, 0.0, 1.0),
                    Vec4::new(1.0, 1.0, 0.0, 1.0),
                    Vec4::new(1.0, -1.0, 0.0, 1.0),
                    Vec4::new(-1.0, -1.0, 0.0, 1.0),
                ]
                .map(|p| transforms[eye] * p);
                if let Some(item) = prepare(id, quad) {
                    prepared[eye].push(item);
                }
            }
            for (index, (id, rect)) in panels.iter().enumerate() {
                // An open menu's first rectangle dims the view. Every other rectangle
                // is projected from the same plane in world space.
                let transform = if dimmed
                    && index == 0
                    && rect[0] <= 0.0
                    && rect[1] <= 0.0
                    && rect[2] >= w
                    && rect[3] >= h
                {
                    Mat4::IDENTITY
                } else {
                    panel_transforms[eye]
                };
                let x0 = rect[0] / w * 2.0 - 1.0;
                let y0 = 1.0 - rect[1] / h * 2.0;
                let x1 = rect[2] / w * 2.0 - 1.0;
                let y1 = 1.0 - rect[3] / h * 2.0;
                let quad = [
                    transform * Vec4::new(x0, y0, 0.0, 1.0),
                    transform * Vec4::new(x1, y0, 0.0, 1.0),
                    transform * Vec4::new(x1, y1, 0.0, 1.0),
                    transform * Vec4::new(x0, y1, 0.0, 1.0),
                ];
                if let Some(item) = prepare(id, quad) {
                    prepared[eye].push(item);
                }
            }
            if let (Some(index), Some(transform)) = (cursor_overlay, cursor_transforms[eye]) {
                if let Some((id, rect)) = scene.overlays.get(index) {
                    let half_x = (rect[2] - rect[0]) / eye_w;
                    let half_y = (rect[3] - rect[1]) / eye_h;
                    let quad = [
                        transform * Vec4::new(-half_x, half_y, 0.0, 1.0),
                        transform * Vec4::new(half_x, half_y, 0.0, 1.0),
                        transform * Vec4::new(half_x, -half_y, 0.0, 1.0),
                        transform * Vec4::new(-half_x, -half_y, 0.0, 1.0),
                    ];
                    if let Some(item) = prepare(id, quad) {
                        prepared[eye].push(item);
                    }
                }
                if let Some((id, rect)) = tooltip_overlay.and_then(|i| scene.overlays.get(i)) {
                    let pointer_width = scene
                        .overlays
                        .get(index)
                        .map(|(_, r)| r[2] - r[0])
                        .unwrap_or(24.0);
                    let left = (pointer_width * 0.5 + 8.0) * 2.0 / eye_w;
                    let right = left + (rect[2] - rect[0]) * 2.0 / eye_w;
                    let bottom = -(rect[3] - rect[1]) * 2.0 / eye_h;
                    let quad = [
                        transform * Vec4::new(left, 0.0, 0.0, 1.0),
                        transform * Vec4::new(right, 0.0, 0.0, 1.0),
                        transform * Vec4::new(right, bottom, 0.0, 1.0),
                        transform * Vec4::new(left, bottom, 0.0, 1.0),
                    ];
                    if let Some(item) = prepare(id, quad) {
                        prepared[eye].push(item);
                    }
                }
            }
        }
        let first_eye = prepared[0].len();
        self.keep_xr_ui(scene, prepared.concat());
        let (left, right) = scene.xr_ui_res.split_at(first_eye);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("OpenXR menu"),
            });
        for (quads, target) in [left, right].into_iter().zip(eyes) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("OpenXR menu"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.xr_ui_pipeline);
            for (_, _, group, _) in quads {
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..6, 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
    }

    /// The headset's rectangles, kept from frame to frame as `prepare_overlays` keeps the window's.
    fn keep_xr_ui(&self, scene: &mut Scene, quads: Vec<((TextureId, u64), [f32; 20])>) {
        scene.xr_ui_res.truncate(quads.len());
        for (k, (key, uniform)) in quads.into_iter().enumerate() {
            if let Some((_, buffer, _, last)) = scene.xr_ui_res.get_mut(k).filter(|q| q.0 == key) {
                if *last != uniform {
                    self.queue
                        .write_buffer(buffer, 0, bytemuck::cast_slice(&uniform));
                    *last = uniform;
                }
                continue;
            }
            let buffer = buffer_init(
                &self.device,
                &self.queue,
                Some("OpenXR menu rectangle"),
                bytemuck::cast_slice(&uniform),
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            );
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("OpenXR menu rectangle"),
                layout: &self.overlay_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&scene.textures[key.0].view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sky.sky_sampler),
                    },
                ],
            });
            let quad = (key, buffer, group, uniform);
            match scene.xr_ui_res.get_mut(k) {
                Some(slot) => *slot = quad,
                None => scene.xr_ui_res.push(quad),
            }
        }
    }

    pub(crate) fn prepare_overlays(&self, scene: &mut Scene, full_w: u32, full_h: u32) {
        let overlays = &scene.overlays;
        // the HUD's rect buffers and bind groups live on between frames: making them
        // anew for every overlay of every frame was a steady stream of GPU allocations
        scene.overlay_res.truncate(overlays.len());
        for (k, (tex, r)) in overlays.iter().copied().enumerate() {
            let r = snap_rect(r);
            let ndc = [
                r[0] / full_w as f32 * 2.0 - 1.0,
                1.0 - r[1] / full_h as f32 * 2.0,
                r[2] / full_w as f32 * 2.0 - 1.0,
                1.0 - r[3] / full_h as f32 * 2.0,
                scene.premultiplied.contains(&tex) as u8 as f32,
                scene.transposed.contains(&tex) as u8 as f32,
                0.0,
                0.0,
            ];
            if let Some((_, buf, _, last)) = scene.overlay_res.get_mut(k).filter(|o| o.0 == tex) {
                if *last != ndc {
                    self.queue.write_buffer(buf, 0, bytemuck::cast_slice(&ndc));
                    *last = ndc;
                }
                continue;
            }
            let buf = buffer_init(
                &self.device,
                &self.queue,
                Some("overlay rect"),
                bytemuck::cast_slice(&ndc),
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            );
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("overlay"),
                layout: &self.overlay_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&scene.textures[tex].view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sky.sky_sampler),
                    },
                ],
            });
            if k < scene.overlay_res.len() {
                scene.overlay_res[k] = (tex, buf, bg, ndc);
            } else {
                scene.overlay_res.push((tex, buf, bg, ndc));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_inner(
        &mut self,
        scene: &mut Scene,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
        with_overlays: bool,
        exclude_texture: Option<TextureId>,
        projection: Option<Mat4>,
        second_eye: bool,
        main_view: bool,
    ) {
        // the frame's switches from the environment, each read once
        let env = FrameEnv::read();
        if !self.frame_hooks(scene, &env, with_overlays) {
            return;
        }
        // OMSI_GPU_TIMERS: GPU time per pass, one frame at a time
        self.collect_gpu_timers();
        let timer_view = view_index(with_overlays, projection.is_some(), second_eye);
        let mut pictures = self.pictures.get();
        pictures[timer_view] += 1;
        self.pictures.set(pictures);
        let mut timers = PassTimers {
            view: timer_view,
            set: self.gpu_timers[timer_view]
                .as_ref()
                .filter(|t| {
                    !t.waiting
                        && !t.unresolved
                        && (omsi_cfg::flags::OMSI_GPU_TIMERS.is_set()
                            || (lighting.enhanced
                                && lighting.lamp_shadows
                                && !omsi_cfg::flags::OMSI_NO_ADAPTIVE_GPU_TIMERS.is_set()
                                && pictures[timer_view] % 8 == 0))
                })
                .map(|t| t.set.clone()),
            timed: Vec::new(),
        };
        // OMSI_PROFILE: time per stage, the mirrors apart from the window's picture
        let mut clock = StageClock::new(with_overlays);
        let args = FrameArgs {
            target,
            width,
            height,
            camera,
            lighting,
            with_overlays,
            exclude_texture,
            projection,
            second_eye,
            main_view,
            cull_candidates: if with_overlays {
                None
            } else {
                self.cull_restrict.clone()
            },
        };
        scene.near_ranges = crate::pipelines::scene::details_trees(&self.options);
        let f = self.begin_frame(scene, env, args, &mut clock);
        let sh = self.plan_shadow_cache(scene, &f);
        let (vp_mat, cu, probe_redraw) = self.frame_uniforms(scene, &f, &sh, &mut clock);
        // --- what every pass draws, as batches over one draw list (see `Batch`): the shadow
        // casters of each cascade, the depth prepass and the main pass. The list is built
        // and uploaded before any pass is encoded.
        clock.stage(self, "setup", "mirror.setup");
        let (visible, mut plan, shadow_batches) = self.plan_draws(scene, &f, &sh, &mut clock);
        if plan.ground.active() {
            // (the frame's uniform was written with the flag off: the base is lit from the ground picture)
            let flag = 1.0f32;
            self.queue.write_buffer(
                &self.camera_buf,
                (std::mem::offset_of!(CameraUniform, lod) + 4) as u64,
                bytemuck::bytes_of(&flag),
            );
        }
        self.count_draws(
            scene,
            with_overlays,
            &visible,
            &plan,
            &shadow_batches,
            timer_view,
        );
        clock.stage(self, "items", "mirror.items");
        plan.split_rain(scene, f.glass_on);
        self.upload_draw_list(scene, &plan.list);
        clock.stage(self, "upload", "mirror.upload");
        let mirror_queries =
            self.plan_mirror_queries(scene, &f, &plan, camera, projection.is_none());
        // A mirror generally reads existing shadow maps and has no depth prepass.
        // Keep mesh uploads and skinning before the first colour part in every case.
        let shadow_work = sh.draw_shadows
            || sh.precip.is_some()
            || !f.lamp_shadows.is_empty()
            || !self.pending_skin.borrow().is_empty();
        let depth_work =
            f.prepass_on || plan.ground.active() || f.enhanced_sky || f.rt_frame || probe_redraw;
        let make = |label| {
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) })
        };
        let mut enc = Encoders {
            shadow: (shadow_work || f.lead_view && !depth_work).then(|| make("shadow maps")),
            prepass: depth_work.then(|| make("depth prepass")),
            picture: make("picture"),
        };
        // Still run pass setup for cache invalidation when no drawing is due.
        let shadow = enc
            .shadow
            .as_mut()
            .or(enc.prepass.as_mut())
            .unwrap_or(&mut enc.picture);
        self.flush_pending_meshes(scene, shadow);
        self.encode_shadow_maps(shadow, scene, &sh, &shadow_batches, &mut timers);
        self.encode_lamp_shadows(shadow, scene, &f, &shadow_batches, &mut timers);
        self.encode_precip_map(shadow, scene, &sh, &shadow_batches, &mut timers);
        let depth = enc
            .prepass
            .as_mut()
            .or(enc.shadow.as_mut())
            .unwrap_or(&mut enc.picture);
        let prepass_batches = if self.shares_prepass_depth(&f, &plan) {
            plan.prefill_batches()
        } else {
            &plan.prepass_batches
        };
        self.encode_depth_prepass(depth, scene, &f, prepass_batches, &mut timers);
        if plan.ground.active() {
            self.encode_ground(depth, scene, &plan.ground, &mut timers);
        }
        self.encode_glare_sight(depth, scene, &f, vp_mat, &mut timers);
        if f.enhanced && f.lead_view && f.prepass_on && self.device_lost().is_none() {
            if let (Some(s), Some(ao)) = (self.tone.lamp_sight.as_mut(), self.targets.ao.as_ref()) {
                s.encode(
                    &self.device,
                    &self.queue,
                    depth,
                    &ao.depth_view,
                    vp_mat,
                    f.ro,
                    f.cam_rel,
                );
            }
        }
        if f.rt_frame {
            self.encode_rt_whole_depth(depth, scene, &f, &plan, &mut timers);
            self.encode_ray_tracing(depth, scene, timers.set.as_ref(), &mut timers.timed);
        }
        self.encode_sky_cube(depth, scene, &f, probe_redraw, &mut timers);
        self.encode_clouds(depth, scene, &f, vp_mat, &mut timers);
        self.encode_probe(depth, scene, probe_redraw, &mut timers);
        self.encode_vol_march(depth, scene, &f, vp_mat, &mut timers);
        let early_shadow = self.finish_shadow_early(&mut enc, &f, &plan);
        clock.stage(self, "encode", "mirror.encode");
        let main_bundles = self.record_main_bundles(scene, &f, &mut plan);
        clock.stage(self, "bundles", "mirror.bundles");
        let mut main_parts = self.encode_main_pass(
            &mut enc.picture,
            scene,
            &f,
            &plan,
            &main_bundles,
            &mut timers,
        );
        self.encode_mirror_queries(&mut enc.picture, scene, &f, &plan, &mirror_queries);
        // Turning the recorded passes into Metal commands is the costliest CPU step of a
        // frame (wgpu checks every draw): the shadow maps, the prepass, the main pass and
        // the passes after it are finished side by side on helper threads and this one.
        let split_mirror = f.secondary() && !main_parts.is_empty() && !f.env.main_split;
        let big = split_mirror
            || !f.secondary()
                && (shadow_batches.iter().map(|b| b.len()).sum::<usize>()
                    + plan.prepass_batches.len()
                    > 64
                    || !main_parts.is_empty()
                    || (!cfg!(any(target_os = "macos", target_os = "ios"))
                        && plan.main_batches.len() >= 500));
        // Keep post work in the existing command buffer on GL, where the
        // backend replays the buffers serially through its context.
        let post = f.masked_frame || f.scaled || f.temporal_frame || f.glass_on;
        if big && post && !split_mirror && !gl_backend() && !f.env.no_post_split {
            let rest = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("after the main pass"),
                });
            main_parts.push(std::mem::replace(&mut enc.picture, rest));
        }
        let puddles_on =
            self.encode_scene_reflections(&mut enc.picture, scene, &f, &plan, &cu, &mut timers);
        self.encode_fog_lamps(&mut enc.picture, scene, &f, vp_mat, puddles_on, &mut timers);
        self.encode_temporal_glass_mask(&mut enc.picture, scene, &f, &plan);
        self.encode_temporal_late_motion(&mut enc.picture, scene, &f, &plan);
        self.encode_temporal_mask(&mut enc.picture, scene, &f, &plan);
        self.encode_rain_film(&mut enc.picture, scene, &f, &plan, puddles_on, &mut timers);
        self.encode_classic_present(&mut enc.picture, scene, &f, puddles_on);
        if f.enhanced {
            self.encode_post(&mut enc.picture, scene, &f, puddles_on, &mut timers);
        }
        self.encode_upscale(&mut enc.picture, scene, &f, &plan, &mut timers);
        clock.stage(self, "encode", "mirror.encode");
        let behind = self.temporal_window
            && !f.temporal_frame
            && !gl_backend()
            && crate::behind::available();
        self.end_behind = behind;
        self.finish_and_submit(
            enc,
            early_shadow,
            main_parts,
            big,
            with_overlays,
            split_mirror || f.pool(self.encoding_pool.as_deref()).is_some(),
            behind,
            &mut clock,
            timers,
        );
        self.resolve_mirror_queries(scene, &f, camera, mirror_queries);
        // the picture is on the queue now: the upscaler brings it up into the window, the HUD after
        if let Some(frame) = self.temporal_pending.take().filter(|_| f.temporal_frame) {
            self.temporal_present(scene, &f, frame);
        }
    }

    /// Render off-screen and return RGBA8 pixels.
    pub fn render_to_image(
        &mut self,
        scene: &mut Scene,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
    ) -> Result<Vec<u8>> {
        self.render_image(scene, width, height, camera, lighting, None)
    }

    /// A picture as `render_to_image`, and the distance along the view (m) of what each of
    /// its pixels shows, from the depth prepass (None where the renderer has none).
    pub fn render_to_image_with_depth(
        &mut self,
        scene: &mut Scene,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
    ) -> Result<(Vec<u8>, Option<Vec<f32>>)> {
        let copies = self.adapter.as_ref().map_or(!gl_backend(), |a| {
            a.get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::DEPTH_TEXTURE_AND_BUFFER_COPIES)
        });
        self.depth_readback = copies;
        let px = self.render_image(scene, width, height, camera, lighting, None);
        self.depth_readback = false;
        let px = px?;
        let tex = self
            .targets
            .ao
            .as_ref()
            .filter(|a| copies && a.size == (width, height))
            .map(|a| a.depth_tex.clone());
        let depth = match tex {
            Some(t) => {
                // (a backend that cannot copy depth back: the picture without it)
                match self.read_texture(&t, wgpu::TextureAspect::DepthOnly) {
                    Ok(raw) => {
                        // reversed depth (1 at the near plane, 0 at the far one) of
                        // `perspective_rh(fov, aspect, far, near)` back to the distance along
                        // the view
                        let (near, far) = (camera.near as f64, camera.depth_far() as f64);
                        let r = near / (far - near);
                        Some(
                            raw.chunks_exact(4)
                                .take((width * height) as usize)
                                .map(|b| {
                                    let d = f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64;
                                    (r * far / (d + r)).min(far) as f32
                                })
                                .collect(),
                        )
                    }
                    Err(e) => {
                        log::warn!("the depth could not be read back: {e}");
                        None
                    }
                }
            }
            None => None,
        };
        Ok((px, depth))
    }

    /// Capture all three physical screen projections, including the shared HUD.
    pub fn render_triple_to_image(
        &mut self,
        scene: &mut Scene,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
        rig: &TripleScreen,
    ) -> Result<Vec<u8>> {
        self.render_image(scene, width, height, camera, lighting, Some(rig))
    }

    pub(crate) fn render_image(
        &mut self,
        scene: &mut Scene,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
        rig: Option<&TripleScreen>,
    ) -> Result<Vec<u8>> {
        let tex = self
            .try_create_transient_texture(&wgpu::TextureDescriptor {
                label: Some("offscreen"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .context("offscreen image target could not be allocated on the GPU")?;
        let view = tex.create_view(&Default::default());
        // a picture on its own: the enhanced exposure is where the light puts it at once
        self.instant_exposure = true;
        let max_scene = self.options.max_scene.take();
        if let Some(rig) = rig {
            self.render_triple_view(scene, &view, width, height, camera, lighting, rig, false);
        } else {
            self.render_view(scene, &view, width, height, camera, lighting, false);
        }
        self.options.max_scene = max_scene;
        self.instant_exposure = false;
        let mut out = self.read_texture(&tex, wgpu::TextureAspect::All)?;
        // BGRA surfaces → swap
        if matches!(
            self.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for px in out.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
        }
        Ok(out)
    }

    pub(crate) fn read_texture(
        &self,
        texture: &wgpu::Texture,
        aspect: wgpu::TextureAspect,
    ) -> Result<Vec<u8>> {
        let (width, height) = (texture.width(), texture.height());
        let row_bytes = width
            * texture
                .format()
                .block_copy_size(Some(aspect))
                .context("unsupported readback format")?;
        let bpr = row_bytes.div_ceil(256) * 256;
        let buf = self
            .try_create_transient_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: (bpr * height) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
            .context("image readback buffer could not be allocated on the GPU")?;
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let idx = self.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        wait_gpu(&self.device, Some(idx)).map_err(|e| anyhow!("poll: {e:?}"))?;
        rx.recv()
            .context("map")?
            .map_err(|e| anyhow!("map: {e:?}"))?;
        let data = slice.get_mapped_range();
        let mut out = Vec::with_capacity((row_bytes * height) as usize);
        for row in 0..height {
            let start = (row * bpr) as usize;
            out.extend_from_slice(&data[start..start + row_bytes as usize]);
        }
        drop(data);
        buf.unmap();
        Ok(out)
    }
}

/// The enhanced picture's post pass and exposure: pipelines, metering, the eye's adaptation, the lighting uniform and probe.
pub(crate) struct ToneMapping {
    pub(crate) post: Option<PostPipelines>,
    pub(crate) post_layout: wgpu::BindGroupLayout,
    pub(crate) post_buf: wgpu::Buffer,
    pub(crate) post_sampler: wgpu::Sampler,
    /// The metered mean log luminance (1x1), and the adapted value in two textures drawn
    /// into by turns (`adapt_front` is the current one), with their bind groups.
    pub(crate) meter_view: wgpu::TextureView,
    pub(crate) adapt_views: [wgpu::TextureView; 2],
    pub(crate) adapt_bg: [wgpu::BindGroup; 2],
    pub(crate) adapt_front: usize,
    /// The tone map's table (`fs_tone_lut`) and its bind group, group 1 of the tone map.
    pub(crate) lut_view: wgpu::TextureView,
    pub(crate) lut_bg: wgpu::BindGroup,
    /// OMSI_DEBUG_EXPOSURE: the adapted metering read back now and then, and logged.
    pub(crate) exposure_log: Option<ExposureLog>,
    pub(crate) lamp_sight: Option<LampSight>,
    /// Enhanced, *Glow of lights*: how much of each lamp's corona is in sight, for its glare.
    pub(crate) glare_sight: Option<GlareSight>,
    /// Enhanced lighting: its uniform, the sky table, the sampler both use, the reflection
    /// probe, the sky last computed and the exposure as it follows it.
    pub(crate) enh_buf: wgpu::Buffer,
    pub(crate) lin_sampler: wgpu::Sampler,
    pub(crate) probe: Option<Probe>,
    /// The lamps' and headlights' light on what the camera looks at (`view_lamp_light`),
    /// which the eye adapts to by night.
    pub(crate) view_lamps: Option<f32>,
    /// The pre-exposure (natural log) as it follows the sky's.
    pub(crate) exposure: Option<f32>,
    /// The enhanced lighting uniform as last written (`prepare_enhanced`), for the passes
    /// that decide on the CPU whether they have anything to draw (`shafts_seen`).
    pub(crate) enh_last: crate::uniforms::EnhancedUniform,
    /// The thunderstorm's flashes (`Lightning`) and the strikes the sound has not yet taken.
    pub(crate) lightning: crate::lighting::Lightning,
    /// This frame's flash (stepped for every pipeline, drawn by the Enhanced one).
    pub(crate) flash: crate::lighting::Flash,
    /// The last frame of the window's picture the bounced light read back: its view and
    /// projection, render origin, size and where it looked (see `bounce_history`).
    pub(crate) bounce_prev: Option<(Mat4, DVec3, (u32, u32), Vec3, Vec3)>,
    /// From a view-space point to the last frame's clip space, and whether that picture can
    /// be read (0 or 1), for the AO pass.
    pub(crate) bounce_reproj: ([[f32; 4]; 4], f32),
}

#[cfg(test)]
thread_local! {
    /// Rebuilds made on this thread (`rebuilt_checked`), and how many more of them are taken for
    /// failed with the card full: the retry in `rebuild_in_place` without a card to fill.
    pub(crate) static REBUILDS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    pub(crate) static REBUILD_FAULTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod upscaler_fallback_tests {
    use super::*;

    fn upscaled() -> RenderOptions {
        RenderOptions {
            msaa: 1,
            msaa_fallback: 8,
            fxaa: false,
            temporal: Some(Temporal {
                upscaler: TemporalUpscaler::Dlss,
                quality: TemporalQuality::Balanced,
            }),
            ..Default::default()
        }
    }

    /// The upscaler gone with memory to spare: the player's multisampling, as set.
    #[test]
    fn without_the_upscaler_the_player_s_msaa_comes_back() {
        let o = Renderer::without_upscaler(upscaled(), false);
        assert_eq!(
            (o.temporal, o.msaa, o.msaa_fallback, o.fxaa),
            (None, 8, 0, false)
        );
    }

    /// The upscaler gone with the card out of memory: no multisampling (8x took more of the
    /// memory that was short), FXAA instead, and the player's MSAA kept for later.
    #[test]
    fn without_the_upscaler_and_memory_fxaa_and_no_msaa() {
        let o = Renderer::without_upscaler(upscaled(), true);
        assert_eq!(
            (o.temporal, o.msaa, o.msaa_fallback, o.fxaa),
            (None, 1, 8, true)
        );
    }
}
