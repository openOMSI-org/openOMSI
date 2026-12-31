//! The start of a frame: the test hooks and fallbacks, the frame's modes and targets, and
//! the camera's uniforms.

use super::*;

const AO_PREPASS_REACH: f32 = 250.0;

/// Whether the frame needs the copy of the clean picture the rain films look through. A
/// film washed on by the wipers is shown even when the weather is dry: without the copy it
/// has only the sky's irradiance to draw and paints the pane as a pale rectangle (#4222).
/// The classic pictures read it in the films alone: with none shown (a snowfall, whose films
/// are snow panes) it only cost a full-reach prepass, a scaled target and its copy.
pub(crate) fn glass_picture_needed(
    rain: f32,
    wetness: f32,
    active_film: bool,
    enhanced: bool,
) -> bool {
    active_film || (enhanced && (rain > 0.001 || wetness > 0.02))
}

/// What `inside_c.w` and `inside2_c.w` take on top for the front and the rear section of the
/// player's vehicle when its outer skin is out of sight from `eye`: an eighth for an eye aboard,
/// two when it is past the section's right side, three past its left one. (A bent bus shows the
/// one side of its other section through the windows, never both.)
pub(crate) fn skin_out_of_sight(eye: DVec3, lighting: &Lighting) -> [f32; 2] {
    // (an outside mirror's camera may stand inside a box wider than the body, but close to its
    // side: it sees the skin)
    const MIRROR_ARM: f32 = 0.2;
    let front = lighting
        .inside
        .map(|(o, h, bb)| (o, h, lighting.inside_glass.unwrap_or(bb)));
    let sections = [front, lighting.puddle_parts.first().copied()];
    let aboard = sections.iter().flatten().any(|&(o, h, mut bb)| {
        bb[0] -= 2.0 * MIRROR_ARM;
        point_in_vehicle_box(eye, &(o, h, bb))
    });
    sections.map(|s| {
        let Some((o, h, bb)) = s.filter(|_| aboard) else {
            return 0.0;
        };
        let (sh, ch) = (h as f32).to_radians().sin_cos();
        let d = (eye - o).as_vec3();
        let x = d.x * ch - d.y * sh - bb[3];
        if x.abs() <= bb[0] * 0.5 {
            0.125
        } else if x > 0.0 {
            0.25
        } else {
            0.375
        }
    })
}

impl Renderer {
    fn frame_scene_target(
        &mut self,
        temporal_frame: bool,
        scaled: bool,
        width: u32,
        height: u32,
    ) -> Option<(wgpu::TextureView, wgpu::BindGroup)> {
        if temporal_frame {
            // (the picture goes into the upscaler's input, not into the render scale's target)
            self.temporal
                .as_ref()
                .and_then(|d| d.targets.as_ref())
                .map(|t| (t.color_view.clone(), t.color_bg.clone()))
        } else if scaled {
            Some(self.scale_target(width, height))
        } else {
            None
        }
    }

    /// The test hooks and the fallbacks after a GPU error. False: the device is gone and
    /// nothing is drawn.
    pub(crate) fn frame_hooks(
        &mut self,
        scene: &mut Scene,
        env: &FrameEnv,
        with_overlays: bool,
    ) -> bool {
        #[cfg(not(feature = "test-hooks"))]
        let _ = (env, with_overlays);
        // test hook for a lost device (a driver reset): its resources are taken away and
        // the session has to end in order
        #[cfg(feature = "test-hooks")]
        if env.fake_gpu_error == Some("lost")
            && with_overlays
            && self.started.elapsed().as_secs_f32() > 3.0
            && self.device_lost().is_none()
        {
            log::error!("the graphics device was lost (test): OMSI_FAKE_GPU_ERROR=lost");
            self.device.destroy();
            *self
                .errors
                .device_lost
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some("test".into());
        }
        // the device is gone: nothing can be drawn, and the readbacks (the exposure meter)
        // would find their buffers taken away - "Error in Buffer::get_mapped_range:
        // Validation Error" ended the game instead of the session ending in order
        if self
            .errors
            .device_lost
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
        {
            return false;
        }
        #[cfg(feature = "test-hooks")]
        if env.fake_gpu_error == Some("frame")
            && self.options.msaa > 1
            && self.started.elapsed().as_secs_f32() > 3.0
        {
            // test hook for the fallback below
            let _ = self.device.tracked_texture(&wgpu::TextureDescriptor {
                label: Some("invalid"),
                size: wgpu::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 3,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
        }
        if self
            .errors
            .rt_error
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.fall_back_without_ray_tracing(scene);
        } else if self
            .errors
            .gpu_error
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.fall_back_to_single_sample(scene);
        } else if self.options.temporal.is_some()
            && (self.temporal_failed || self.temporal_pipes.is_none())
        {
            self.fall_back_without_upscaler(scene);
        } else if self
            .upscaler_retry
            .is_some_and(|(at, _)| at.elapsed() >= crate::pipelines::errors::OUT_OF_MEMORY_SPELL)
        {
            self.retry_upscaler(scene);
        }
        // the device turning the frames' work away, frame after frame: a resource of the
        // renderer's that could not be made is made again, and if that does not help either,
        // the device is taken for lost (the game starts anew)
        let refused = self
            .errors
            .refused_submits
            .swap(0, std::sync::atomic::Ordering::Relaxed);
        let mut run = self.errors.rejected.get();
        let verdict = run.frame_with_count(refused);
        self.errors.rejected.set(run);
        match verdict {
            crate::pipelines::errors::Rejected::Fine => {}
            crate::pipelines::errors::Rejected::Rebuild => {
                log::error!(
                    "the graphics card refused {} frames in a row: the renderer is built again",
                    crate::pipelines::errors::REJECTED_FRAMES
                );
                self.rebuild_in_place(scene, self.options);
            }
            crate::pipelines::errors::Rejected::Lost => {
                log::error!(
                    "the graphics card still refuses every frame after the renderer was built again: the device is taken for lost"
                );
                *self
                    .errors
                    .device_lost
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(format!(
                    "Unknown: {} frames in a row refused, also after a rebuild",
                    crate::pipelines::errors::REJECTED_FRAMES
                ));
                return false;
            }
        }
        true
    }

    /// The frame's modes (render scale, Enhanced, the reflections, the prepass, ray
    /// tracing) and the targets they need, the lights, coronas and smoke prepared.
    pub(crate) fn begin_frame<'a>(
        &mut self,
        scene: &mut Scene,
        env: FrameEnv,
        a: FrameArgs<'a>,
        clock: &mut StageClock,
    ) -> FrameCtx<'a> {
        let FrameArgs {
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
            cull_candidates,
        } = a;
        // render origin: the camera position rounded to 100 m, kept while the camera stays near it
        if (camera.position - scene.render_origin).abs().max_element() > 200.0 {
            self.set_render_origin(scene, (camera.position / 100.0).floor() * 100.0);
        }
        let ro = scene.render_origin;
        // The window's 3D picture may be drawn smaller (render scale): `width`/`height` are the
        // picture's size, `full_*` the window's (HUD); mirrors keep their own size.
        let (full_w, full_h) = (width, height);
        // With temporal upscaling the window's picture (only it: no mirror, headset eye or
        // texture) is drawn at the upscaler's size; it does what FXAA and the render scale would
        let temporal_frame = with_overlays
            && projection.is_none()
            && self.temporal_window
            && self.texture_aspect.is_none()
            && self.temporal_fits((full_w, full_h))
            && self.temporal_start();
        let (width, height) = if temporal_frame {
            let size = self.temporal_render_size((full_w, full_h));
            self.temporal_targets(size, (full_w, full_h));
            size
        } else if with_overlays && self.temporal_window {
            self.scene_size(full_w, full_h)
        } else if with_overlays && self.options.temporal.is_some() {
            // (a photo, or a triple screen turned on in the menu: no upscaler's picture, and not
            // the render scale either, whose row is hidden while an upscaler is chosen)
            (full_w, full_h)
        } else if with_overlays {
            self.scaled_size(full_w, full_h)
        } else if let Some(s) = self.xr_fsr_scale().filter(|_| projection.is_some()) {
            // (a VR eye with FSR 1: drawn smaller, scaled up to the headset's image)
            (
                ((full_w as f32 * s).round() as u32).max(1),
                ((full_h as f32 * s).round() as u32).max(1),
            )
        } else {
            (full_w, full_h)
        };
        // FXAA on the plain graphics too, where there is no multisampling to smooth the
        // edges (the Enhanced path has it in its post passes): the picture is drawn into a
        // texture of the window's size and smoothed on its way to the window, the HUD after
        let enhanced_light = lighting.enhanced && self.enhanced_sky_made() && !env.no_enhanced;
        let enhanced_view = enhanced_light && !lighting.plain && self.hdr_pass.is_some();
        let vanilla_fxaa = with_overlays
            && !temporal_frame
            && (width, height) == (full_w, full_h)
            && self.options.fxaa
            && self.options.msaa <= 1
            && !enhanced_view
            && !env.no_fxaa;
        let blur = self.driving_blur_amount(with_overlays && projection.is_none());
        // Rain films are drawn after copying the clean current-frame scene. Classic
        // graphics need a sampleable scene target too, even without puddles or scaling.
        let glass_film = !self.options.studio && (scene.has_film() || lighting.glass_frost > 0.001);
        let glass_on = with_overlays
            && scene.glass_slot.is_some()
            && glass_picture_needed(lighting.rain, lighting.wetness, glass_film, enhanced_view)
            && !env.no_glass_picture;
        // The mirrors are drawn with the plain shading even in Enhanced: a mirror has no depth
        // prepass (sized for the window), so every layer of its picture runs the enhanced shader
        // - 12.7 ms of GPU time for one 256-pixel mirror against 5.8 ms for the whole window on a
        // weak card; plainly shaded it is 0.6 ms, and a mirror's small picture shows no
        // difference worth that - unless the player asks for it (`mirror_quality=enhanced`,
        // `RenderOptions::mirror_enhanced`) or `OMSI_MIRROR_ENHANCED=1`.
        // The headset's eyes are the real picture as much as the window is (#784: VR showed
        // the plain graphics with Enhanced on); the first eye is the one that moves the
        // exposure, the sky cube and the frame clock on, as the window does without VR.
        let xr_view = projection.is_some();
        let eye_color = enhanced_view && !with_overlays && xr_view && self.hdr_eye_pass.is_some();
        let lead_view = (with_overlays || xr_view) && !second_eye;
        let enhanced_frame = enhanced_view
            && (with_overlays || xr_view || env.mirror_enhanced || self.options.mirror_enhanced);
        // the mirrors are drawn by the same path as the window (their picture graded with
        // the window's exposure, see the post passes)
        let enhanced = enhanced_frame;
        let enhanced_sky =
            enhanced || (enhanced_light && lighting.plain && (with_overlays || xr_view));
        // Rain reflections belong to all graphics modes. Classic shading uses the same
        // scene/mask targets, then presents their linear colour without Enhanced grading.
        let puddles_wanted = with_overlays
            && self.puddles.is_some()
            && self.options.reflections
            && self.options.puddle_reflections
            && lighting.puddles > 0
            && lighting.wetness * (1.0 - lighting.snow.clamp(0.0, 1.0)) > 0.05
            && scene.materials.iter().any(|m| m.uniform.params2[2] > 0.0)
            && debug_view() == 0.0
            && !env.no_puddle_reflections;
        // (asked for by every classic picture, so that it is there when the rain comes)
        let reflection_frame =
            !enhanced && with_overlays && self.reflections().is_some() && puddles_wanted;
        let masked_frame = enhanced || reflection_frame;
        // (the classic picture with the puddles' reflections has its films drawn on its own
        // HDR target and copied from there: the window takes it straight from its present)
        let scaled = (width, height) != (full_w, full_h)
            || vanilla_fxaa
            || (glass_on && !masked_frame)
            || temporal_frame
            || blur > 0.0;
        let scene_target = self.frame_scene_target(temporal_frame, scaled, width, height);
        let aspect = self
            .texture_aspect
            .unwrap_or(width as f32 / height.max(1) as f32);
        let cam_rel = (camera.position - ro).as_vec3();
        let eye = LightEye {
            cam_rel,
            view_proj: projection.is_none().then(|| camera.view_proj(aspect, ro)),
            vehicle: lighting
                .inside
                .as_ref()
                .map(|b| (b, lighting.inside_rotation)),
            // (the cube maps' tiles are there only if the atlas was made with them)
            level: self
                .options
                .light_shadows
                .min(1 + u8::from(self.shadows.lamp_atlas.has_cubes())),
            tunnels: &lighting.tunnels,
        };
        let (grid, lamp_shadows) = self.prepare_lights(
            scene,
            &eye,
            enhanced_frame,
            // (the saloon's lamps always have their maps in the Enhanced picture - the
            // seats', the handrails' and the partitions' shadows under them; the street's
            // and the headlamps' follow `light_shadows`, see `LampTiles::tiles`)
            enhanced_frame
                && lighting.lamp_shadows
                && with_overlays
                && projection.is_none()
                && self.shadows.shadow_pipelines.len() > 6,
        );
        let sun_glow =
            self.sun_glow_frame(enhanced_sky, with_overlays && !xr_view, exclude_texture);
        self.prepare_coronas(
            scene,
            lighting.night,
            lighting
                .inside
                .as_ref()
                .filter(|v| point_in_vehicle_box(camera.position, v)),
            sun_glow,
        );
        // (the mirrors draw no smoke, see `encode_main_late`)
        if exclude_texture.is_none() {
            // (the mirrors' smoke, when they have any, is this one: then none is left out)
            let seen = eye.view_proj.filter(|_| !self.options.mirror_particles);
            self.prepare_smoke(scene, camera.position, seen);
        }
        // ambient occlusion only for the real picture, not for the mirrors
        // Enhanced+: the window's picture traces its sun shadow and ambient occlusion (not the
        // mirrors, a headset's eyes or a triple screen's panels: they keep the shadow map)
        let rt_frame = self.rt.is_some()
            && enhanced
            && with_overlays
            && projection.is_none()
            && !env.no_rt_frame;
        let ao_on = with_overlays
            && self.rt.is_none()
            && self.options.ssao
            && self.plain_ssao_pipeline.is_some()
            && !env.no_ao;
        // the enhanced path's shading is costly: the depth prepass keeps it to the visible
        // surface (without multisampling, see `share_depth`)
        let depth_wanted = puddles_wanted
            || glass_on
            || (enhanced && (with_overlays || xr_view))
            || (self.depth_readback && projection.is_none())
            || temporal_frame;
        let prepass_on = ao_on || depth_wanted;
        // the terrain's paint laid into one albedo picture first: the window's enhanced
        // picture, single-sampled, with the camera group's slot 8 free of the AO
        let ground_ok = with_overlays
            && enhanced
            && projection.is_none()
            && !second_eye
            && !ao_on
            && !rt_frame
            && prepass_on
            && self.options.msaa <= 1
            && exclude_texture.is_none()
            && !env.no_ground_pass
            && self.ground_eligible();
        let prepass_reach = if depth_wanted || env.no_ao_reach {
            f32::MAX
        } else {
            AO_PREPASS_REACH
        };
        // (only the bind group is made again, by `upload_draw_list`: dropping the instance
        // buffers for it wrote every instance's entries again at each render-scale step)
        let bounce = crate::lighting::bounce_wanted(ao_on, enhanced_frame, self.street_light());
        if prepass_on && self.ensure_ao(width, height, bounce, depth_wanted) {
            // a new AO texture: the camera bind group must point at it
            scene.camera_bind_group = None;
            self.targets.hdr_targets.clear();
        }
        // (the window's clouds: the camera group reads them. With an upscaler they are
        // traced from the window's size up to a cap, not from the smaller picture it is
        // given: DLSS Balanced drew a 1680x1050 window at 974x609, and the clouds marched at
        // a quarter of that, 244x153, came out blurred on top of the upscaler's own blur;
        // `trace_size`)
        let cloud_size =
            crate::cloud_pass::trace_size(temporal_frame, (full_w, full_h), (width, height));
        if enhanced_sky && lead_view && self.ensure_cloud_targets(cloud_size.0, cloud_size.1) {
            scene.camera_bind_group = None;
        }
        // (the ground albedo picture only while that pass can run)
        if prepass_on && self.ensure_ground(width, height, self.ground_eligible()) {
            scene.camera_bind_group = None;
        }
        // (slot 8 holds the AO's picture or the ground albedo's: the group is made again when that changes)
        if prepass_on && self.ground_bound.get() != self.ground_should_bind() {
            scene.camera_bind_group = None;
        }
        if rt_frame
            && self
                .rt
                .as_mut()
                .is_some_and(|rt| rt.ensure_targets(&self.device, width, height))
        {
            // the camera bind group must point at the new lighting texture
            scene.camera_bind_group = None;
        }
        if rt_frame && self.ensure_rt_gi(width, height) {
            scene.camera_bind_group = None;
        }
        if masked_frame {
            self.hdr_targets(width, height, rt_gbuf() && !eye_color);
        }
        if glass_on {
            self.prepare_glass_behind(
                scene,
                width,
                height,
                if masked_frame {
                    HDR_FORMAT
                } else {
                    self.format
                },
            );
        }
        let dt = {
            let now = std::time::Instant::now();
            let dt = self
                .last_frame
                .map(|t| (now - t).as_secs_f32())
                .unwrap_or(0.0);
            if lead_view {
                self.last_frame = Some(now);
            }
            dt
        };
        clock.stage(self, "setup", "mirror.setup");
        self.prepare(scene);
        clock.stage(self, "prepare", "mirror.prepare");
        // overlay uniforms/bind groups (rects in pixels → NDC)
        let overlays: Vec<(TextureId, [f32; 4])> = if with_overlays {
            scene.overlays.clone()
        } else {
            Vec::new()
        };
        if with_overlays {
            self.prepare_overlays(scene, full_w, full_h);
        }
        FrameCtx {
            env,
            target,
            camera,
            lighting,
            with_overlays,
            exclude_texture,
            projection,
            second_eye,
            main_view,
            cull_candidates,
            ro,
            full_w,
            temporal_frame,
            width,
            height,
            vanilla_fxaa,
            motion_blur: blur,
            glass_on,
            scaled,
            scene_target,
            aspect,
            cam_rel,
            xr_view,
            eye_color,
            lead_view,
            enhanced_frame,
            enhanced,
            enhanced_sky,
            puddles_wanted,
            reflection_frame,
            dry: crate::pipelines::dry::dry_frame(lighting, enhanced),
            rainy: crate::pipelines::dry::rainy_frame(lighting, enhanced),
            masked_frame,
            grid,
            lamp_shadows,
            rt_frame,
            ao_on,
            ground_ok,
            prepass_on,
            prepass_reach,
            dt,
            overlays,
            sun_glow,
        }
    }

    /// Write `bytes` at `at` of `buf` unless they are the last ones written there (`sent`):
    /// each write costs wgpu a staging buffer.
    pub(crate) fn write_changed(
        &self,
        buf: &wgpu::Buffer,
        at: u64,
        bytes: &[u8],
        sent: &std::cell::RefCell<Vec<u8>>,
    ) {
        let mut sent = sent.borrow_mut();
        if *sent != bytes {
            self.queue.write_buffer(buf, at, bytes);
            sent.clear();
            sent.extend_from_slice(bytes);
        }
    }

    /// Where the tile light maps and the snow tracks lie, and the plain picture's sky.
    fn write_place_uniforms(&self, lighting: &Lighting, ro: DVec3, enhanced: bool) {
        // where the tile light maps lie, relative to the render origin
        {
            let (lx, ly, side) = self.lights.lm_place.get();
            let v: [f32; 4] = [
                (lx - ro.x) as f32,
                (ly - ro.y) as f32,
                side as f32,
                if side > 0.0 { 1.0 } else { 0.0 },
            ];
            self.write_changed(
                &self.lights.lm_uniform,
                0,
                bytemuck::cast_slice(&v),
                &self.places_sent[0],
            );
        }
        {
            let v = &lighting.vanilla_sky;
            let u = VanillaSkyUniform {
                cloud: [
                    v.cloud_height,
                    v.cloud_size,
                    v.cloud_offset[0],
                    v.cloud_offset[1],
                ],
                haze: [
                    v.fog_range,
                    v.visibility,
                    if v.overcast { 1.0 } else { 0.0 },
                    ro.z as f32,
                ],
                moon: lighting
                    .moon_dir
                    .normalize_or_zero()
                    .extend(crate::lighting::MOON_RADIUS)
                    .to_array(),
            };
            self.write_changed(
                &self.sky.vanilla_sky_buf,
                0,
                bytemuck::bytes_of(&u),
                &self.places_sent[1],
            );
        }
        // the snow track field: the render origin modulo its side (it wraps around the
        // world), and how the roads' snow stands (road_snow.wgsl)
        {
            let side = SNOW_TRACK_SIDE;
            let v: [f32; 8] = [
                ro.x.rem_euclid(side) as f32,
                ro.y.rem_euclid(side) as f32,
                side as f32,
                if lighting.snow_tracks { 1.0 } else { 0.0 },
                lighting
                    .road_snow
                    .map(|r| r.clamp(0.0, 1.0))
                    .unwrap_or(-1.0),
                lighting.snow_fallen.rem_euclid(65536.0) as f32,
                lighting.snow_ruts.clamp(0.0, 1.0),
                // (Enhanced: how far it thaws to slush, `precip::precip_ext`)
                if enhanced {
                    crate::precip::precip_ext(lighting)[1]
                } else {
                    0.0
                },
            ];
            self.write_changed(
                &self.lights.snow_track_uniform,
                0,
                bytemuck::cast_slice(&v),
                &self.places_sent[2],
            );
        }
    }

    fn camera_uniform(
        &self,
        scene: &Scene,
        f: &FrameCtx,
        sh: &ShadowPlan,
        vp_mat: Mat4,
        lamp_mats: &[Mat4],
    ) -> CameraUniform {
        let (camera, lighting, ro, cam_rel) = (f.camera, f.lighting, f.ro, f.cam_rel);
        let (enhanced, rt_frame, ao_on, glass_on, shadows) =
            (f.enhanced, f.rt_frame, f.ao_on, f.glass_on, sh.shadows);
        let lamp_shadows = &f.lamp_shadows;
        // (the same pictures as take the window's sky, `sky_mirror_pipeline`)
        let mirror = lighting.enhanced
            && !enhanced
            && (!f.with_overlays || f.enhanced_sky)
            && !f.env.no_enhanced;
        let [sun_color, secondary, ambient, fog_color] = mirror
            .then(|| self.mirror_light(lighting))
            .flatten()
            .unwrap_or([
                lighting.sun_color,
                lighting.secondary,
                lighting.ambient,
                lighting.fog_color,
            ]);
        let skin_out_of_sight = skin_out_of_sight(camera.position, lighting);
        CameraUniform {
            post: [
                if enhanced { 1.0 } else { 0.0 },
                self.animation_time(lighting),
                // (z: the roads are kept clear of the snow, `Lighting::roads_clear`)
                if lighting.roads_clear { 1.0 } else { 0.0 },
                // (the sun's height on the screen is read by no shader any more: the close
                // shadow map's size over the near map's)
                self.options.shadow_size.min(SHADOW_CLOSE_MAX) as f32
                    / self.options.shadow_size.max(1) as f32,
            ],
            view_proj: vp_mat.to_cols_array_2d(),
            cam_pos: cam_rel
                .extend(lighting.reflection_strength.clamp(0.0, 1.0))
                .to_array(),
            // (modulo the shaders' PATTERN_PERIOD, 1000 m: the patterns repeat with it, and
            // the whole map coordinate has no precision left for them in 32 bits)
            // (zw: the origin modulo CLOUD_ORIGIN_PERIOD for the sky's clouds, which are
            // drawn over ground points: taken relative to the floating origin, the whole
            // cloud field jumped by the origin's step each time it moved on)
            world_origin: [
                ro.x.rem_euclid(1000.0) as f32,
                ro.y.rem_euclid(1000.0) as f32,
                ro.x.rem_euclid(CLOUD_ORIGIN_PERIOD) as f32,
                ro.y.rem_euclid(CLOUD_ORIGIN_PERIOD) as f32,
            ],
            sun_dir: lighting
                .sun_dir
                .normalize()
                .extend(
                    lighting.sun_intensity
                        * crate::lighting::open_sky_share(lighting.global_enclosed()),
                )
                .to_array(),
            ambient: (ambient * crate::lighting::open_sky_share(lighting.global_enclosed()))
                .extend(lighting.snow.clamp(0.0, 1.0))
                .to_array(),
            fog: fog_color.extend(lighting.fog_density).to_array(),
            sun_color: sun_color
                .extend(lighting.night_maps.unwrap_or(lighting.night))
                .to_array(),
            sky_color: (secondary * crate::lighting::open_sky_share(lighting.global_enclosed()))
                .extend(if lighting.classic && !enhanced {
                    1.0
                } else {
                    0.0
                })
                .to_array(),
            light_grid: f.grid,
            sky: [
                lighting.sun_azimuth,
                lighting.sky_weights[0],
                lighting.sky_weights[1],
                lighting.sky_weights[2],
            ],
            clouds: [
                lighting.cloud_density,
                lighting.cloud_offset[0],
                lighting.cloud_offset[1],
                // (1: half-size AO, 1.25: quarter-size AO, 2/3: traced lighting)
                if rt_frame
                    && self.options.rt_gi
                    && self.rt.as_ref().is_some_and(|r| r.gi_view().is_some())
                {
                    3.0
                } else if rt_frame {
                    2.0
                } else if ao_on && self.targets.ao.as_ref().is_some_and(|ao| ao.divisor == 4) {
                    1.25
                } else if ao_on {
                    1.0
                } else {
                    0.0
                },
            ],
            // (w: the heading the sphere maps are laid out by in the headset, see
            // `set_env_heading`; flagged by cam_up.w)
            cam_right: camera
                .right()
                .extend(
                    self.env_heading
                        .get()
                        .map(|h| h.to_radians())
                        .unwrap_or(0.0),
                )
                .to_array(),
            cam_up: camera
                .right()
                .cross(camera.forward())
                .normalize_or_zero()
                .extend(if self.env_heading.get().is_some() {
                    1.0
                } else {
                    0.0
                })
                .to_array(),
            light_view_proj: sh.light_view_proj.to_cols_array_2d(),
            light_view_proj_far: sh.light_view_proj_far.to_cols_array_2d(),
            shadow: [
                if shadows { 1.0 } else { 0.0 },
                1.0 / self.options.shadow_size as f32,
                SHADOW_RANGE,
                lighting.wetness.clamp(0.0, 1.0),
            ],
            inside_a: match lighting.inside {
                Some((o, h, _)) => {
                    let r = (o - ro).as_vec3();
                    [r.x, r.y, r.z, (h as f32).to_radians().sin()]
                }
                None => [0.0; 4],
            },
            inside_b: match lighting.inside {
                Some((_, h, bb)) => {
                    let bb = lighting.inside_glass.unwrap_or(bb);
                    [
                        (h as f32).to_radians().cos(),
                        bb[0] * 0.5,
                        bb[1] * 0.5,
                        bb[2] * 0.5,
                    ]
                }
                None => [1.0, 0.0, 0.0, 0.0],
            },
            inside_c: match lighting.inside {
                Some(v @ (_, _, bb)) => {
                    let block = !f.env.no_own_vehicle_lamp_block
                        && point_in_vehicle_box(camera.position, &v);
                    let bb = lighting.inside_glass.unwrap_or(bb);
                    let w = if block { 2.0 } else { 1.0 };
                    [bb[3], bb[4], bb[5], w + skin_out_of_sight[0]]
                }
                None => [0.0; 4],
            },
            flags: [
                if lighting.detail { 1.0 } else { 0.0 },
                if enhanced { 1.0 } else { 0.0 },
                // (below zero: the rain films have the clean current picture to look through,
                // see `glass_film`; above zero is an old branch never taken)
                if glass_on { -1.0 } else { 0.0 },
                if shadows { SHADOW_RANGE_CLOSE } else { 0.0 },
            ],
            light_view_proj_close: sh.light_view_proj_close.to_cols_array_2d(),
            wind: [
                lighting.glass_wind.x,
                lighting.glass_wind.y,
                lighting.glass_wind.z,
                1.0 + lighting.rain_lights.clamp(0.0, 1.0),
            ],
            lamp_view_proj: std::array::from_fn(|k| lamp_mats[k].to_cols_array_2d()),
            lamp_atlas: self.shadows.lamp_atlas.uniform(),
            tree_wind: {
                // the gusts drift with the wind: summed over the frames (the wind changes
                // with the weather), in f64 and modulo the shaders' pattern period
                let now = self.started.elapsed().as_secs_f64();
                let (drift, last) = self.tree_gust_drift.get();
                let drift = (drift
                    + tree_wind(lighting.wind).as_dvec2() * (now - last).clamp(0.0, 1.0))
                .rem_euclid(glam::DVec2::splat(1000.0));
                self.tree_gust_drift.set((drift, now));
                let wind = if lighting.windy_trees {
                    tree_wind(lighting.wind)
                } else {
                    glam::Vec2::ZERO
                };
                [wind.x, wind.y, drift.x as f32, drift.y as f32]
            },
            inside2_a: match lighting.puddle_parts.first() {
                Some((o, h, _)) => {
                    let r = (*o - ro).as_vec3();
                    [r.x, r.y, r.z, (*h as f32).to_radians().sin()]
                }
                None => [0.0; 4],
            },
            inside2_b: match lighting.puddle_parts.first() {
                Some((_, h, bb)) => [
                    (*h as f32).to_radians().cos(),
                    bb[0] * 0.5,
                    bb[1] * 0.5,
                    bb[2] * 0.5,
                ],
                None => [1.0, 0.0, 0.0, 0.0],
            },
            inside2_c: match lighting.puddle_parts.first() {
                Some((_, _, bb)) if lighting.inside.is_some() => {
                    [bb[3], bb[4], bb[5], 1.0 + skin_out_of_sight[1]]
                }
                _ => [0.0; 4],
            },
            cookies: self.lights.cookies.fields(),
            cabin_lamps: {
                let mut at = [-1.0f32; 16];
                for (k, l) in lamp_shadows
                    .iter()
                    .filter(|l| l.cabin.is_some())
                    .take(16)
                    .enumerate()
                {
                    at[k] = l.index as f32;
                }
                std::array::from_fn(|r| std::array::from_fn(|c| at[r * 4 + c]))
            },
            // y belongs to the ground prepass and is set only by render_inner.
            lod: [
                self.fsr_mip_bias(f),
                0.0,
                lighting.road_glare.clamp(0.0, 2.0),
                lighting.air_temp.clamp(-40.0, 45.0),
            ],
            glass: glass_uniform(lighting),
            spot: classic_spot(&scene.lights, ro),
            ground: ground_uniform(lighting, camera.position),
            tunnels: {
                // (the nearest tubes' pieces, from the camera's place to the piece's middle)
                let mut near: Vec<&TunnelSeg> = lighting.tunnels.iter().collect();
                near.sort_by(|a, b| {
                    let d = |t: &TunnelSeg| {
                        // (to the piece's nearest point: a long piece's middle may lie far off)
                        let ab = t.b - t.a;
                        let u = ((camera.position - t.a).dot(ab) / ab.length_squared().max(1e-6))
                            .clamp(0.0, 1.0);
                        (t.a + ab * u - camera.position).length_squared()
                    };
                    d(a).total_cmp(&d(b))
                });
                let mut out = [[0.0f32; 4]; TUNNEL_SEGS * 2];
                for (k, t) in near.into_iter().take(TUNNEL_SEGS).enumerate() {
                    let (a, b) = ((t.a - ro).as_vec3(), (t.b - ro).as_vec3());
                    out[k * 2] = [a.x, a.y, a.z, t.half_width];
                    out[k * 2 + 1] = [b.x, b.y, b.z, t.height + 1.0];
                }
                out
            },
        }
    }

    /// The camera's uniforms (and the light maps' place), the ray tracing's preparation,
    /// the lamps' light on the view and the sky. Returns the view-projection matrix, the
    /// uniform and whether the reflection probe is redrawn this frame.
    pub(crate) fn frame_uniforms(
        &mut self,
        scene: &Scene,
        f: &FrameCtx,
        sh: &ShadowPlan,
        clock: &mut StageClock,
    ) -> (Mat4, CameraUniform, bool) {
        let (camera, lighting, ro, cam_rel, aspect) =
            (f.camera, f.lighting, f.ro, f.cam_rel, f.aspect);
        let (enhanced, lead_view, rt_frame, ao_on) = (f.enhanced, f.lead_view, f.rt_frame, f.ao_on);
        let lamp_shadows = &f.lamp_shadows;
        // The lamps' matrices: the window's frame draws the tiles and keeps what it drew them
        // with; a mirror's picture looks the same tiles up, as it looks the sun's cascades up.
        let lamp_mats: Vec<Mat4> = if f.with_overlays && f.projection.is_none() {
            let m: Vec<Mat4> = (0..LAMP_SHADOWS)
                .map(|k| {
                    lamp_shadows
                        .iter()
                        .find(|l| l.slot == k)
                        .map_or(Mat4::ZERO, |l| l.view_proj())
                })
                .collect();
            self.shadows.lamp_matrices.borrow_mut().clone_from(&m);
            m
        } else {
            self.shadows.lamp_matrices.borrow().clone()
        };
        let vp_mat = f
            .projection
            .map(|p| {
                p * Mat4::look_to_rh(
                    (camera.position - ro).as_vec3(),
                    camera.forward(),
                    camera.up(),
                )
            })
            .unwrap_or_else(|| camera.view_proj(aspect, ro));
        // (temporal upscaling: the projection moved by this frame's sub-pixel offset)
        self.temporal_pending = None;
        let vp_mat = if f.temporal_frame {
            self.temporal_jitter(scene, f, vp_mat)
        } else {
            vp_mat
        };
        // the last frame's picture for the bounced light, found again under this frame's view
        if lead_view {
            let size = (f.width, f.height);
            self.tone.bounce_reproj =
                if crate::lighting::bounce_wanted(ao_on, enhanced, self.street_light()) {
                    let view = Mat4::look_to_rh(cam_rel, camera.forward(), camera.up());
                    crate::lighting::bounce_history(
                        self.tone.bounce_prev,
                        view,
                        ro,
                        size,
                        cam_rel,
                        camera.forward(),
                        f.dt,
                    )
                } else {
                    (Mat4::ZERO.to_cols_array_2d(), 0.0)
                };
            self.tone.bounce_prev = crate::lighting::bounce_wanted(
                ao_on,
                enhanced,
                self.street_light(),
            )
            .then_some((vp_mat, ro, size, cam_rel, camera.forward()));
        }
        self.write_place_uniforms(lighting, ro, enhanced);
        let cu = self.camera_uniform(scene, f, sh, vp_mat, &lamp_mats);
        self.queue
            .write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&cu));
        if let Some(m) = sh.precip.and_then(RoofMap::drawn) {
            self.write_precip_camera(&cu, m);
        }
        if rt_frame {
            self.prepare_frame_rt(scene, f, vp_mat, clock);
        }
        // (a mirror takes the window's light - its own call would move the exposure on -
        // unless it comes before the window's first frame)
        if enhanced && lead_view {
            let ground = lighting
                .fog_base
                .or(lighting.inside.map(|v| v.0.z))
                .map(|z| (z - scene.render_origin.z) as f32);
            let device_lost = self.device_lost().is_some();
            if let Some(s) = self.tone.lamp_sight.as_mut() {
                s.take(device_lost);
            }
            let sight = self.tone.lamp_sight.as_ref();
            let seen = |at: DVec3| sight.map_or(1.0, |s| s.seen(at));
            self.tone.view_lamps = Some(view_lamp_light(
                &scene.lights,
                scene.render_origin,
                cam_rel,
                camera,
                aspect,
                ground,
                &seen,
            ));
            if let Some(s) = self.tone.lamp_sight.as_mut().filter(|s| s.idle()) {
                s.candidates = brightest_glare(
                    &scene.lights,
                    scene.render_origin,
                    cam_rel,
                    camera.forward(),
                    vp_mat,
                );
            }
            if f.env.debug_view_lamps {
                log::info!("view lamps: {:.6}", self.tone.view_lamps.unwrap_or(0.0));
            }
        }
        // the night sky's glow from the lamps round the camera (the window's view leads), in
        // steps of a tenth: the sky is recomputed for a new value, not for every metre driven
        if f.enhanced_sky && lead_view {
            let raw = lamp_sky_glow(scene, cam_rel);
            let target = raw.clamp(0.03, 1.5);
            let step = (target.ln() * 10.0).round() / 10.0;
            let changed = self
                .sky
                .city_glow
                .is_none_or(|g| (g.ln() - step).abs() > 0.15);
            if changed {
                self.sky.city_glow = Some(step.exp());
            }
            if f.env.debug_sky && changed {
                log::info!(
                    "sky glow from the lamps: {raw:.3} (taken {:.3})",
                    step.exp()
                );
            }
        }
        // the lightning goes on for every pipeline (the sound follows it); only the Enhanced one draws it
        if lead_view {
            self.tone.lightning.seed_once(lighting.day_seed);
            let storm = crate::lighting::forced_storm()
                .map_or(lighting.storm, |f| f.0)
                .clamp(0.0, 1.0);
            self.tone.flash = self.tone.lightning.step(storm, f.dt);
        }
        // (the enhanced uniform is written whole for the lead view, and the first frame)
        let whole = f.enhanced_sky && (lead_view || self.sky.sky_state.is_none());
        let probe_redraw = whole && self.prepare_enhanced(lighting, cam_rel, ro, f.dt);
        self.vehicle_dirt_for_view(lighting, ro, whole, !enhanced, lead_view);
        (vp_mat, cu, probe_redraw)
    }

    fn prepare_frame_rt(
        &mut self,
        scene: &Scene,
        f: &FrameCtx<'_>,
        vp_mat: Mat4,
        clock: &mut StageClock,
    ) {
        let proj = Mat4::perspective_rh(
            f.camera.fov_deg.to_radians(),
            f.aspect,
            f.camera.depth_far(),
            f.camera.near,
        );
        self.prepare_ray_tracing(
            scene,
            f.camera,
            f.lighting,
            vp_mat,
            proj,
            f.width,
            f.height,
            f.dt,
            f.grid,
            f.temporal_frame,
        );
        clock.stage(self, "ray tracing", "mirror.ray tracing");
    }
}

/// The camera uniform's `glass`: how much frost the cabin's air has grown on the player's
/// panes, how far its defroster has cleared the windscreen, and whether it holds snow.
fn glass_uniform(lighting: &crate::Lighting) -> [f32; 4] {
    let frozen = lighting.glass_snow || (lighting.snowfall > 0.01 && lighting.air_temp <= 0.0);
    [
        lighting.glass_frost.clamp(0.0, 1.0),
        lighting.glass_defrost.clamp(0.0, 1.0),
        f32::from(frozen),
        0.0,
    ]
}

/// The camera uniform's `ground`: x is on only for the Enhanced `ground_bump` option, y the
/// player's van's bonnet seen from outside (`Lighting::inside_bonnet`), z on where the trees'
/// shadows sway.
fn ground_uniform(lighting: &Lighting, eye: DVec3) -> [f32; 4] {
    let outside = (lighting.inside.as_ref()).is_some_and(|v| !point_in_vehicle_box(eye, v));
    let bonnet = lighting.inside_bonnet.filter(|_| outside).unwrap_or(-1.0);
    let bump = lighting.enhanced && lighting.ground_bump;
    [
        f32::from(bump),
        bonnet,
        f32::from(lighting.moving_tree_shadows),
        0.0,
    ]
}

/// The camera uniform's `spot`: the player's `[spotlight]`, the one classic player spot
/// (the scene gives the player's alone, as Omsi.exe lights the road by it alone, 0x708acc);
/// none while it is off or in a frame without a player's vehicle.
fn classic_spot(lights: &[crate::PointLight], ro: DVec3) -> [[f32; 4]; 4] {
    // Omsi.exe's coarse vertices spread the usual 70 degree cone over the whole road; lit per
    // pixel from a lamp at the bus's face it is a strip narrower than the lane.
    const OUTER_COS_AT_MOST: f32 = 0.6428; // half of 100 degrees
    let spot = lights.iter().find_map(|l| {
        let s = l.d3d_spot?;
        (s.player && l.mode == crate::LightMode::Vanilla && l.intensity > 0.0).then_some((l, s))
    });
    let Some((l, s)) = spot else {
        return [[0.0; 4]; 4];
    };
    let at = (l.position - ro).as_vec3();
    let source = (s.source - ro).as_vec3();
    let d = l.direction.normalize_or_zero();
    let c = l.color;
    [
        [at.x, at.y, at.z, s.range],
        [d.x, d.y, d.z, l.cone[1].min(OUTER_COS_AT_MOST)],
        [
            c[0] * l.intensity,
            c[1] * l.intensity,
            c[2] * l.intensity,
            l.cone[0],
        ],
        [source.x, source.y, source.z, 0.0],
    ]
}

impl Renderer {
    /// The clock the scene moves by (s).
    pub(crate) fn animation_time(&self, lighting: &Lighting) -> f32 {
        lighting
            .animation_time
            .unwrap_or_else(|| self.started.elapsed().as_secs_f32())
    }
}

/// The wind the trees stand in: the weather's, and light air in a calm. Most of OMSI's fair
/// weathers have no wind at all, and the whole street stood still in them.
fn tree_wind(weather: Vec3) -> glam::Vec2 {
    const LIGHT_AIR: f32 = 2.5;
    let wind = weather.truncate();
    wind + glam::Vec2::X * (LIGHT_AIR - wind.length()).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{D3dSpot, LightMode, PointLight};

    #[test]
    fn classic_spot_keeps_the_declared_source_on_a_tilted_vehicle() {
        let origin = DVec3::new(1_000_000.0, -2_000_000.0, 300.0);
        let body = glam::Mat4::from_rotation_z(0.7) * glam::Mat4::from_rotation_x(0.2);
        let source = origin + body.transform_point3(Vec3::new(0.4, 2.0, 0.8)).as_dvec3();
        let face = origin + body.transform_point3(Vec3::new(0.4, 5.9, 0.8)).as_dvec3();
        // Sideways aim and pitch must not be used to reconstruct the vehicle's Y axis.
        let direction = body.transform_vector3(Vec3::new(0.2, 1.0, -0.3).normalize());
        let lamp = PointLight {
            position: face,
            direction,
            mode: LightMode::Vanilla,
            color: [1.0, 0.9, 0.8],
            intensity: 0.5,
            cone: [0.95, 0.8],
            d3d_spot: Some(D3dSpot {
                range: 100.0,
                source,
                player: true,
            }),
            ..Default::default()
        };
        let spot = classic_spot(&[lamp], origin);
        let p = (face - origin).as_vec3();
        let s = (source - origin).as_vec3();
        assert_eq!(spot[0], [p.x, p.y, p.z, 100.0]);
        assert_eq!(spot[3], [s.x, s.y, s.z, 0.0]);
        assert_eq!(spot[2], [0.5, 0.45, 0.4, 0.95]);
        let d = direction.normalize_or_zero();
        assert_eq!(spot[1], [d.x, d.y, d.z, 0.6428]);
        // Both positions must be rebased, including a change of render origin.
        let shift = DVec3::new(512.0, -256.0, 16.0);
        let moved = classic_spot(&[lamp], origin + shift);
        assert!((Vec3::from_slice(&moved[3]) - (s - shift.as_vec3())).length() < 1e-4);
    }

    #[test]
    fn classic_spot_ignores_non_player_and_disabled_lights() {
        let player = PointLight {
            mode: LightMode::Vanilla,
            d3d_spot: Some(D3dSpot {
                range: 100.0,
                source: DVec3::ZERO,
                player: true,
            }),
            ..Default::default()
        };
        let other = PointLight {
            d3d_spot: Some(D3dSpot {
                player: false,
                ..player.d3d_spot.unwrap()
            }),
            ..player
        };
        let off = PointLight {
            intensity: 0.0,
            ..player
        };
        let enhanced = PointLight {
            mode: LightMode::Enhanced,
            ..player
        };
        assert_eq!(classic_spot(&[], DVec3::ZERO), [[0.0; 4]; 4]);
        assert_eq!(
            classic_spot(&[other, off, enhanced], DVec3::ZERO),
            [[0.0; 4]; 4]
        );
        assert_eq!(
            classic_spot(&[other, off, enhanced, player], DVec3::ZERO)[0][3],
            100.0
        );
    }
}
