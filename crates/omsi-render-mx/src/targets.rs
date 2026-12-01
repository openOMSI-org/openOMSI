//! The size-keyed targets a picture is drawn into: depth, multisampled colour and depth,
//! ambient occlusion, the enhanced HDR chain, the render scale's smaller targets and the
//! glass's copy of the picture behind it - made on first use and let go of when unused.

use crate::*;

/// High-range colour targets of the enhanced path for one size: the multisampled one the
/// scene is drawn into, the single-sampled one it resolves into, the glow's levels, the
/// tone-mapped picture FXAA reads, and the bind groups of the passes between them.
pub(crate) struct HdrTargets {
    pub(crate) msaa_view: Option<mx::TextureView>,
    pub(crate) view: mx::TextureView,
    /// The screen mask (`MASK_FORMAT`), multisampled and resolved like the picture.
    pub(crate) mask_msaa: Option<mx::TextureView>,
    pub(crate) mask: mx::TextureView,
    /// Enhanced+: the reflections' surfaces (`GBUF_FORMAT`, `AUX_FORMAT`): (multisampled,
    /// resolved) each.
    pub(crate) gbuf: Option<[(Option<mx::TextureView>, mx::TextureView); 2]>,
    /// Glow levels at 1/2, 1/4, ... of the size, and the upsampled sums per level.
    pub(crate) down: Vec<mx::TextureView>,
    pub(crate) up: Vec<mx::TextureView>,
    pub(crate) ldr: mx::TextureView,
    /// down[i] reads the picture (i = 0) or down[i - 1]; up[i] reads up[i + 1] (or the
    /// last down level) and down[i].
    pub(crate) down_bg: Vec<HeapGroup>,
    pub(crate) up_bg: Vec<HeapGroup>,
    pub(crate) meter_bg: HeapGroup,
    /// Tone mapping with the adapted exposure in `adapt[k]`.
    pub(crate) tonemap_bg: [HeapGroup; 2],
    pub(crate) fxaa_bg: HeapGroup,
    /// Classic shading is presented directly, without the Enhanced tone curve.
    pub(crate) classic_bg: HeapGroup,
    /// Allocated only when wet roads need scene reflections in the main view.
    pub(crate) puddles: Option<puddles::Targets>,
}

/// The enhanced path's reflection probe: a cube map of the sky around the camera with a
/// GGX-blurred mip chain, drawn now and then.
pub(crate) struct Probe {
    pub(crate) view: mx::TextureView,
    /// Per mip level, per face: the view the level is drawn into.
    pub(crate) faces: Vec<Vec<mx::TextureView>>,
    /// Per mip level, the two passes' bind groups (faces 0-2 and 3-5).
    pub(crate) bind_groups: Vec<[HeapGroup; 2]>,
    pub(crate) sky_pipeline: mx::RenderPipeline,
    pub(crate) filter_pipeline: mx::RenderPipeline,
    /// The sky table scale it was drawn with (when, see `SkySched`).
    pub(crate) scale: f32,
    /// The enhanced sky itself at `SKY_CUBE_SIZE` a face (a cheaper march of the clouds),
    /// drawn a slice a frame: the probe's sharpest level, which the reflections and the sky
    /// of the mirrors read. The window's own sky has its clouds traced per pixel (`clouds`).
    pub(crate) cube_faces: Vec<mx::TextureView>,
    pub(crate) cube_bind_groups: Vec<HeapGroup>,
    pub(crate) cube_pipeline: mx::RenderPipeline,
    pub(crate) cube_next: u32,
    pub(crate) cube_filled: bool,
    /// Redraws so far (picks the round of the next).
    pub(crate) cube_round: u32,
    /// Which slices of the cube are drawn when, and the probe's turn.
    pub(crate) sched: SkySched,
    /// The window's volumetric clouds (cloud_pass.rs): the dome reads them (camera binding
    /// 17).
    pub(crate) clouds: crate::cloud_pass::CloudPass,
}

/// The textures of the ambient-occlusion pass for one target size.
pub(crate) struct AoTargets {
    pub(crate) size: (u32, u32),
    pub(crate) depth_view: mx::TextureView,
    /// (the texture itself, to read the depth back for the photo mode)
    pub(crate) depth_tex: mx::Texture,
    pub(crate) ao_view: mx::TextureView,
    pub(crate) blur_view: mx::TextureView,
    /// The last frame's picture (absolute radiance) for the bounced light.
    pub(crate) hist_view: mx::TextureView,
    /// Whether `hist_view` is a picture (not the single texel of the other pipelines).
    pub(crate) bounce: bool,
    pub(crate) ssao_bg: HeapGroup,
    pub(crate) blur_bg: HeapGroup,
    /// The lamps' light in the fog (`fog_lamps.wgsl`): worked out at half size into
    /// `fog_view`, then added onto the picture (bind groups of the two passes).
    pub(crate) fog_view: mx::TextureView,
    pub(crate) fog_bg: Option<[HeapGroup; 2]>,
}

impl Renderer {
    /// The smaller colour target of the render scale for this size, with its bind group.
    pub(crate) fn scale_target(&mut self, w: u32, h: u32) -> (mx::TextureView, HeapGroup) {
        self.targets
            .target_use
            .insert((w, h), std::time::Instant::now());
        if let Some(t) = self.targets.scale_targets.get(&(w, h)) {
            return t.clone();
        }
        self.evict_targets();
        let raw_formats = [self.format.remove_srgb_suffix()];
        let tex = self
            .device
            .create_texture(&mx::TextureDescriptor {
                label: Some("scaled scene"),
                size: mx::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: mx::TextureDimension::D2,
                format: self.format,
                usage: mx::TextureUsages::RENDER_ATTACHMENT
                    | mx::TextureUsages::TEXTURE_BINDING
                    | mx::TextureUsages::COPY_SRC,
                // (FSR 1 may read it as stored, `shaders::fsr1_raw_input`)
                view_formats: if crate::shaders::fsr1_raw_input(self.format) {
                    &raw_formats
                } else {
                    &[]
                },
            })
            .expect("mX: a texture");
        let view = tex
            .create_view(&Default::default())
            .expect("mX: a texture view");
        let bg = self.picture_group(&view);
        self.targets
            .scale_targets
            .insert((w, h), (view.clone(), bg.clone()));
        (view, bg)
    }

    pub(crate) fn picture_group(&self, view: &mx::TextureView) -> HeapGroup {
        HeapGroup::of(
            picture_layout(),
            0,
            &mx::BindGroupDescriptor {
                label: Some("scene picture"),
                entries: &[
                    mx::BindGroupEntry {
                        binding: 0,
                        resource: self.scale.upscale_buf.as_entire_binding(),
                    },
                    mx::BindGroupEntry {
                        binding: 1,
                        resource: mx::BindingResource::TextureView(view),
                    },
                    mx::BindGroupEntry {
                        binding: 2,
                        resource: mx::BindingResource::Sampler(&self.tone.post_sampler),
                    },
                ],
            },
        )
    }

    /// The scene's slot for the picture behind the glass (black until a frame is drawn).
    pub(crate) fn glass_slot(&self, scene: &mut Scene) -> TextureId {
        if let Some(id) = scene.glass_slot {
            return id;
        }
        scene.textures.push(GpuTexture::showing(
            self.black_texture.texture.clone(),
            self.black_texture.view.clone(),
            (1, 1),
        ));
        let id = scene.textures.len() - 1;
        scene.glass_slot = Some(id);
        id
    }

    /// Refraction reads a copy made before drawing films, avoiding rain/wiper feedback.
    pub(crate) fn prepare_glass_behind(
        &mut self,
        scene: &mut Scene,
        width: u32,
        height: u32,
        format: mx::TextureFormat,
    ) {
        let Some(id) = scene.glass_slot else { return };
        if self.targets.glass_picture.as_ref().is_none_or(|v| {
            v.texture().width() != width
                || v.texture().height() != height
                || v.texture().format() != format
        }) {
            let tex = self
                .device
                .create_texture(&mx::TextureDescriptor {
                    label: Some("picture behind glass"),
                    size: mx::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: crate::glass_mips::glass_mip_levels(width, height, format),
                    sample_count: 1,
                    dimension: mx::TextureDimension::D2,
                    format,
                    usage: mx::TextureUsages::COPY_DST
                        | mx::TextureUsages::COPY_SRC
                        | mx::TextureUsages::TEXTURE_BINDING
                        | mx::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .expect("mX: a texture");
            // (the enhanced picture's copy keeps smaller levels for the wet panes' blur)
            self.targets.glass_mips = (tex.mip_level_count() > 1)
                .then(|| crate::glass_mips::GlassMips::new(&self.device, &tex));
            self.targets.glass_picture = Some(
                tex.create_view(&Default::default())
                    .expect("mX: a texture view"),
            );
        }
        let view = self.targets.glass_picture.as_ref().unwrap();
        if scene.textures[id].view != *view {
            scene.textures[id] =
                GpuTexture::showing(view.texture().clone(), view.clone(), (width, height));
            self.rebind_textures(scene, &[id]);
        }
    }

    /// The ambient-occlusion textures for a target of this size (rebuilt on resize).
    /// The ground albedo picture at this size when `wanted`, let go of when not. True when it
    /// came, went or changed size.
    pub(crate) fn ensure_ground(&mut self, w: u32, h: u32, wanted: bool) -> bool {
        match (&self.targets.ground, wanted) {
            (None, false) => false,
            (Some((size, ..)), true) if *size == (w, h) => false,
            (_, false) => {
                self.targets.ground = None;
                true
            }
            (None, true) if self.targets.ground_failed == Some((w, h)) => false,
            (_, true) => {
                self.targets.ground = None;
                match self.ground_pair(w, h) {
                    Ok((view, depth)) => {
                        self.targets.ground = Some(((w, h), view, depth));
                        self.targets.ground_failed = None;
                    }
                    Err(e) => {
                        log::warn!(
                            "mX: no ground picture at {w}x{h} ({e}): the terrain is drawn without it"
                        );
                        self.targets.ground_failed = Some((w, h));
                    }
                }
                true
            }
        }
    }

    /// The ground albedo picture for a frame of this size: made for the frames that draw it
    /// (`ground_ok`), let go of once the window's frame cannot draw it. A mirror's or the other
    /// eye's frame leaves it as it is, at the window's size: a plainly shaded mirror let it go
    /// in every frame, and the window's next frame made it again.
    pub(crate) fn keep_ground(
        &mut self,
        w: u32,
        h: u32,
        ground_ok: bool,
        enhanced: bool,
        lead_view: bool,
    ) {
        if ground_ok {
            self.ensure_ground(w, h, true);
        } else if lead_view && (!enhanced || !self.ground_eligible()) {
            self.ensure_ground(w, h, false);
        }
    }

    /// The ground albedo picture and the terrain depth it is drawn with.
    fn ground_pair(&self, w: u32, h: u32) -> mx::Result<(mx::TextureView, mx::TextureView)> {
        let target = |label, format, usage| {
            self.device
                .create_texture(&mx::TextureDescriptor {
                    label: Some(label),
                    size: mx::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: mx::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })?
                .create_view(&Default::default())
        };
        Ok((
            target(
                "ground albedo",
                pipelines::scene::GROUND_FORMAT,
                mx::TextureUsages::RENDER_ATTACHMENT | mx::TextureUsages::TEXTURE_BINDING,
            )?,
            target(
                "ground depth",
                DEPTH_FORMAT,
                mx::TextureUsages::RENDER_ATTACHMENT,
            )?,
        ))
    }

    pub(crate) fn ensure_ao(&mut self, w: u32, h: u32, bounce: bool) -> bool {
        if self
            .targets
            .ao
            .as_ref()
            .map(|a| a.size == (w, h) && (a.bounce || !bounce))
            .unwrap_or(false)
        {
            return false;
        }
        let size = mx::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let depth = self
            .device
            .create_texture(&mx::TextureDescriptor {
                label: Some("prepass depth"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: mx::TextureDimension::D2,
                format: DEPTH_FORMAT,
                // (copied from: by the puddles, and read back for the photo mode's depth of field)
                usage: mx::TextureUsages::RENDER_ATTACHMENT
                    | mx::TextureUsages::TEXTURE_BINDING
                    | mx::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .expect("mX: a texture");
        // the AO itself at half size: four times fewer pixels, and the blur hides the rest
        let half = mx::Extent3d {
            width: w.div_ceil(2),
            height: h.div_ceil(2),
            depth_or_array_layers: 1,
        };
        let mk = |label: &str| {
            self.device
                .create_texture(&mx::TextureDescriptor {
                    label: Some(label),
                    size: half,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: mx::TextureDimension::D2,
                    // r the occlusion, g the view depth (m) it was worked out at: the main
                    // pass upsamples it by depth, not bilinearly (see `ao_at` in shader.wgsl);
                    // b and a the light the surfaces round the point send back to it
                    // (ssao.wgsl `bounce_pack`)
                    // (two channels without the bounced light)
                    format: if bounce {
                        mx::TextureFormat::Rgba16Float
                    } else {
                        mx::TextureFormat::Rg16Float
                    },
                    usage: mx::TextureUsages::RENDER_ATTACHMENT
                        | mx::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .expect("mX: a texture")
        };
        let ao = mk("ssao");
        let blur = mk("ssao blur");
        // the last frame's picture at this size as absolute radiance, written after the
        // frame's main pass (post.wgsl `fs_history`) and read by the next frame's AO
        // (only the Enhanced picture with bounced light has one: another pipeline binds a
        // single texel)
        let hist = if bounce {
            mk("ssao history")
        } else {
            self.device
                .create_texture(&mx::TextureDescriptor {
                    label: Some("ssao history (unused)"),
                    size: mx::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: mx::TextureDimension::D2,
                    format: mx::TextureFormat::Rgba16Float,
                    usage: mx::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .expect("mX: a texture")
        };
        let hist_view = hist
            .create_view(&Default::default())
            .expect("mX: a texture view");
        let depth_view = depth
            .create_view(&Default::default())
            .expect("mX: a texture view");
        let ao_view = ao
            .create_view(&Default::default())
            .expect("mX: a texture view");
        let blur_view = blur
            .create_view(&Default::default())
            .expect("mX: a texture view");

        let bg = |label: &str, tex: &mx::TextureView| {
            HeapGroup::of(
                pipelines::ssao::SSAO.layout(),
                0,
                &mx::BindGroupDescriptor {
                    label: Some(label),
                    entries: &[
                        mx::BindGroupEntry {
                            binding: 0,
                            resource: self.ao_buf.as_entire_binding(),
                        },
                        mx::BindGroupEntry {
                            binding: 1,
                            resource: mx::BindingResource::TextureView(&depth_view),
                        },
                        mx::BindGroupEntry {
                            binding: 2,
                            resource: mx::BindingResource::TextureView(tex),
                        },
                        mx::BindGroupEntry {
                            binding: 3,
                            resource: mx::BindingResource::TextureView(&hist_view),
                        },
                    ],
                },
            )
        };
        // the SSAO pass reads no AO texture, but the layout wants one: bind the blur target
        let ssao_bg = bg("ssao", &blur_view);
        let blur_bg = bg("ssao blur", &ao_view);
        let fog_view = self
            .device
            .create_texture(&mx::TextureDescriptor {
                label: Some("fog lamps"),
                // (one row more: the sun's visibility, see fog_lamps.wgsl)
                size: mx::Extent3d {
                    height: half.height + 1,
                    ..half
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: mx::TextureDimension::D2,
                format: mx::TextureFormat::Rgba16Float,
                usage: mx::TextureUsages::RENDER_ATTACHMENT | mx::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .expect("mX: a texture")
            .create_view(&Default::default())
            .expect("mX: a texture view");
        let fog_bg = self.lights.fog_lamps_pipeline.is_some().then(|| {
            // (the half-size pass reads no result: the layout wants one, the AO's is bound)
            [&ao_view, &fog_view].map(|read| {
                HeapGroup::of(
                    &self.lights.fog_lamps_layout,
                    1,
                    &mx::BindGroupDescriptor {
                        label: Some("fog lamps"),
                        entries: &[
                            mx::BindGroupEntry {
                                binding: 0,
                                resource: self.lights.fog_lamps_buf.as_entire_binding(),
                            },
                            mx::BindGroupEntry {
                                binding: 1,
                                resource: mx::BindingResource::TextureView(&depth_view),
                            },
                            mx::BindGroupEntry {
                                binding: 2,
                                resource: mx::BindingResource::TextureView(read),
                            },
                        ],
                    },
                )
            })
        });
        self.targets.ao = Some(AoTargets {
            size: (w, h),
            depth_view,
            depth_tex: depth.clone(),
            ao_view,
            blur_view,
            hist_view,
            bounce,
            ssao_bg,
            blur_bg,
            fog_view,
            fog_bg,
        });
        true
    }

    /// Before a new size's targets are made: let go of the sizes nobody asked for lately
    /// (dragging the window's edge made a full set per frame, and the old caches, cleared
    /// only past a dozen entries, could hold gigabytes meanwhile), and past a handful of
    /// sizes the least recently used (the window, the scaled picture and the mirrors are
    /// asked for every frame they are drawn).
    pub(crate) fn evict_targets(&mut self) {
        self.evict_targets_unused_for(std::time::Duration::from_millis(250));
    }

    fn evict_targets_unused_for(&mut self, stale: std::time::Duration) {
        const KEEP: usize = 10;
        let now = std::time::Instant::now();
        self.targets.evicted_at = now;
        let mut uses: Vec<((u32, u32), std::time::Instant)> = self
            .targets
            .target_use
            .iter()
            .map(|(k, t)| (*k, *t))
            .collect();
        uses.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
        let keep: std::collections::HashSet<(u32, u32)> = uses
            .iter()
            .filter(|(_, t)| now.duration_since(*t) < stale)
            .take(KEEP)
            .map(|(k, _)| *k)
            .collect();
        self.targets.target_use.retain(|k, _| keep.contains(k));
        self.targets.scale_targets.retain(|k, _| keep.contains(k));
        self.targets.msaa_targets.retain(|k, _| keep.contains(k));
        self.targets.hdr_targets.retain(|k, _| keep.contains(k));
    }

    /// The multisampled colour (`color`: where the pass draws into it) and depth attachments
    /// for a target of this size. The colour is made the first time it is asked for: the
    /// Enhanced picture draws into a multisampled target of its own and only the depth is
    /// used, and a colour of the window's size was made for nothing (130 MB at 4K with 4x).
    pub(crate) fn msaa_targets(
        &mut self,
        w: u32,
        h: u32,
        color: bool,
    ) -> (Option<mx::TextureView>, mx::TextureView) {
        self.targets
            .target_use
            .insert((w, h), std::time::Instant::now());
        if !self.targets.msaa_targets.contains_key(&(w, h)) {
            self.evict_targets();
        } else if self.targets.evicted_at.elapsed() > std::time::Duration::from_secs(1) {
            self.evict_targets_unused_for(std::time::Duration::from_secs(5));
        }
        let size = mx::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let make_color = || {
            self.device
                .create_texture(&mx::TextureDescriptor {
                    label: Some("msaa colour"),
                    size,
                    mip_level_count: 1,
                    sample_count: self.options.msaa,
                    dimension: mx::TextureDimension::D2,
                    format: self.format,
                    usage: mx::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .expect("mX: a texture")
                .create_view(&Default::default())
                .expect("mX: a texture view")
        };
        if let Some(t) = self.targets.msaa_targets.get_mut(&(w, h)) {
            if color && t.0.is_none() {
                t.0 = Some(make_color());
            }
            return t.clone();
        }
        let depth = self
            .device
            .create_texture(&mx::TextureDescriptor {
                label: Some("msaa depth"),
                size,
                mip_level_count: 1,
                sample_count: self.options.msaa,
                dimension: mx::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: mx::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .expect("mX: a texture");
        let t = (
            color.then(make_color),
            depth
                .create_view(&Default::default())
                .expect("mX: a texture view"),
        );
        self.targets.msaa_targets.insert((w, h), t.clone());
        t
    }

    /// The HDR colour targets of the enhanced path for this size, with the glow's levels,
    /// the tone-mapped picture FXAA reads and the post passes' bind groups.
    pub(crate) fn hdr_targets(&mut self, w: u32, h: u32, surfaces: bool) -> bool {
        self.targets
            .target_use
            .insert((w, h), std::time::Instant::now());
        if let Some(hdr) = self.targets.hdr_targets.get(&(w, h)) {
            if !surfaces || hdr.gbuf.is_some() {
                return false;
            }
        }
        // A desktop view may reuse an eye's dimensions. Upgrade once if it needs
        // ray-reflection surfaces; switching back to VR must not reallocate them.
        self.targets.hdr_targets.remove(&(w, h));
        self.evict_targets();
        let fmt = mx::TextureFormat::Rgba16Float;
        let target = |label: &str, tw: u32, th: u32, format: mx::TextureFormat, samples: u32| {
            let usage = if samples > 1 {
                mx::TextureUsages::RENDER_ATTACHMENT
            } else {
                mx::TextureUsages::RENDER_ATTACHMENT
                    | mx::TextureUsages::TEXTURE_BINDING
                    | mx::TextureUsages::COPY_SRC
            };
            self.device
                .create_texture(&mx::TextureDescriptor {
                    label: Some(label),
                    size: mx::Extent3d {
                        width: tw.max(1),
                        height: th.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: mx::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .expect("mX: a texture")
                .create_view(&Default::default())
                .expect("mX: a texture view")
        };
        let msaa_view =
            (self.options.msaa > 1).then(|| target("hdr msaa", w, h, fmt, self.options.msaa));
        let view = target("hdr", w, h, fmt, 1);
        let mask_msaa = (self.options.msaa > 1)
            .then(|| target("screen mask msaa", w, h, MASK_FORMAT, self.options.msaa));
        let mask = target("screen mask", w, h, MASK_FORMAT, 1);
        let gbuf = surfaces.then(|| {
            [GBUF_FORMAT, AUX_FORMAT].map(|f| {
                (
                    (self.options.msaa > 1)
                        .then(|| target("rt surfaces msaa", w, h, f, self.options.msaa)),
                    target("rt surfaces", w, h, f, 1),
                )
            })
        });
        // the glow: halving until the smallest level is a few dozen pixels across
        let levels = GLOW_LEVELS
            .min((w.min(h).max(16) as f32).log2() as usize - 3)
            .max(1);
        let down: Vec<mx::TextureView> = (1..=levels)
            .map(|k| target("glow down", w >> k, h >> k, fmt, 1))
            .collect();
        let up: Vec<mx::TextureView> = (1..=levels)
            .map(|k| target("glow up", w >> k, h >> k, fmt, 1))
            .collect();
        let ldr = target("tone mapped", w, h, mx::TextureFormat::Rgba8Unorm, 1);
        let bg_with = |src: &mx::TextureView,
                       base: &mx::TextureView,
                       adapt: &mx::TextureView,
                       screen_mask: &mx::TextureView| {
            HeapGroup::of(
                pipelines::post::POST.layout(),
                0,
                &mx::BindGroupDescriptor {
                    label: Some("post"),
                    entries: &[
                        mx::BindGroupEntry {
                            binding: 0,
                            resource: self.tone.post_buf.as_entire_binding(),
                        },
                        mx::BindGroupEntry {
                            binding: 1,
                            resource: mx::BindingResource::TextureView(src),
                        },
                        mx::BindGroupEntry {
                            binding: 2,
                            resource: mx::BindingResource::Sampler(&self.tone.post_sampler),
                        },
                        mx::BindGroupEntry {
                            binding: 3,
                            resource: mx::BindingResource::TextureView(base),
                        },
                        mx::BindGroupEntry {
                            binding: 4,
                            resource: mx::BindingResource::TextureView(adapt),
                        },
                        mx::BindGroupEntry {
                            binding: 5,
                            resource: mx::BindingResource::TextureView(screen_mask),
                        },
                    ],
                },
            )
        };
        let bg = |src: &mx::TextureView, base: &mx::TextureView, adapt: &mx::TextureView| {
            bg_with(src, base, adapt, &self.black_texture.view)
        };
        let none = &self.white_texture.view;
        // (the first level of the glow reads the screen mask as its `t_base`: no light from
        // the screens)
        let down_bg: Vec<HeapGroup> = (0..levels)
            .map(|i| {
                bg(
                    if i == 0 { &view } else { &down[i - 1] },
                    if i == 0 { &mask } else { none },
                    none,
                )
            })
            .collect();
        let up_bg: Vec<HeapGroup> = (0..levels)
            .map(|i| {
                bg(
                    if i + 1 == levels {
                        &down[i]
                    } else {
                        &up[i + 1]
                    },
                    &down[i],
                    none,
                )
            })
            .collect();
        let meter_bg = bg(&down[levels - 1], none, none);
        let tonemap_bg = [
            bg_with(&view, &up[0], &self.tone.adapt_views[0], &mask),
            bg_with(&view, &up[0], &self.tone.adapt_views[1], &mask),
        ];
        // (FXAA reads the screen mask as its `t_base` and leaves the screens as they are)
        let fxaa_bg = bg(&ldr, &mask, none);
        let classic_bg = self.picture_group(&view);
        self.targets.hdr_targets.insert(
            (w, h),
            HdrTargets {
                msaa_view,
                view,
                mask_msaa,
                mask,
                gbuf,
                down,
                up,
                ldr,
                down_bg,
                up_bg,
                meter_bg,
                tonemap_bg,
                fxaa_bg,
                classic_bg,
                puddles: None,
            },
        );
        true
    }

    #[allow(dead_code)]
    pub(crate) fn ensure_depth(&mut self, w: u32, h: u32) {
        if let Some((_, _, dw, dh)) = &self.targets.depth {
            if *dw == w && *dh == h {
                return;
            }
        }
        let tex = self
            .device
            .create_texture(&mx::TextureDescriptor {
                label: Some("depth"),
                size: mx::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: mx::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: mx::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .expect("mX: a texture");
        let view = tex
            .create_view(&Default::default())
            .expect("mX: a texture view");
        self.targets.depth = Some((tex, view, w, h));
    }
}

/// The size-keyed targets (see targets.rs): made on first use, let go of when unused.
pub(crate) struct Targets {
    pub(crate) depth: Option<(mx::Texture, mx::TextureView, u32, u32)>,
    /// Multisampled colour and depth targets per size (the window, each mirror).
    pub(crate) msaa_targets: HashMap<(u32, u32), (Option<mx::TextureView>, mx::TextureView)>,
    /// Screen-space ambient occlusion: depth prepass and AO textures of the window's size.
    pub(crate) ao: Option<AoTargets>,
    /// The ground albedo picture (`fs_ground`) of the window's size and the terrain's own
    /// depth it is drawn with, made only while the ground pass can run
    /// (`Renderer::ground_eligible`): the main pass reads it through the heap (`FrameHeap`).
    pub(crate) ground: Option<((u32, u32), mx::TextureView, mx::TextureView)>,
    /// The size the ground pair could not be made at: not tried again every frame, the
    /// terrain is drawn without the pass until the size changes.
    pub(crate) ground_failed: Option<(u32, u32)>,
    /// Enhanced path: the HDR targets per size, the post pipelines and their resources.
    pub(crate) hdr_targets: HashMap<(u32, u32), HdrTargets>,
    pub(crate) scale_targets: HashMap<(u32, u32), (mx::TextureView, HeapGroup)>,
    pub(crate) triple_targets: Option<((u32, u32), Vec<(mx::TextureView, HeapGroup)>)>,
    /// Full-resolution current scene before rain films, in its original colour format.
    pub(crate) glass_picture: Option<mx::TextureView>,
    /// What makes the smaller levels of `glass_picture` (enhanced: the wet panes' blur).
    pub(crate) glass_mips: Option<crate::glass_mips::GlassMips>,
    /// When each size of the size-keyed targets (scale, MSAA, HDR) was last asked for.
    pub(crate) target_use: HashMap<(u32, u32), std::time::Instant>,
    pub(crate) evicted_at: std::time::Instant,
}

/// Full-sized EASU output kept between frames, recreated when the window size changes.
/// Reuse matters on low-memory cards: allocating this each frame causes VRAM churn.
pub(crate) struct FsrTarget {
    pub(crate) size: (u32, u32),
    /// When a picture of this size last went through it (a size not seen for a while - the
    /// window's before a resize - is let go).
    pub(crate) used: std::cell::Cell<std::time::Instant>,
    pub(crate) _texture: mx::Texture,
    pub(crate) view: mx::TextureView,
    pub(crate) bind_group: HeapGroup,
}

/// The render scale: the pipelines that scale the 3D picture up to the window or copy a panel, and the governor's factor.
pub(crate) struct Upscale {
    /// Render scale: the pipeline that scales the 3D picture up to the window, its
    /// parameters, and the smaller targets per size (with their bind groups).
    pub(crate) upscale_pipeline: mx::RenderPipeline,
    pub(crate) fsr: Option<crate::pipelines::upscale::Fsr1>,
    /// FSR 1's full-sized intermediate pictures by size (the window's, a VR eye's, a
    /// triple-screen panel's: a few, kept, not made anew each frame).
    pub(crate) fsr_target: std::cell::RefCell<Vec<FsrTarget>>,
    /// FSR 1's passes were refused by the driver once (`set_upscaler`): not tried again.
    pub(crate) fsr_refused: bool,
    /// What `set_upscaler` was last asked for (at the start: the settings'), FSR 1, its
    /// sharpening and the render scale: see `Renderer::upscaler_asked`.
    pub(crate) upscaler_asked: (bool, f32, f32),
    /// OMSI_FSR_RAW_INPUT: the scene picture it was made for and the bind group reading it
    /// through a view that is not sRGB (made again only for a new picture, not each frame).
    pub(crate) fsr_raw_bg: std::cell::RefCell<Option<(mx::Texture, HeapGroup)>>,
    /// FSR 1 without its mip bias (OMSI_NO_FSR_MIP_BIAS; the tests compare with it).
    pub(crate) fsr_mip_bias_off: std::cell::Cell<bool>,
    pub(crate) copy_pipeline: mx::RenderPipeline,
    /// Triple screen: a panel's picture copied 1:1 to its place in the window.
    pub(crate) panel_pipeline: mx::RenderPipeline,
    pub(crate) upscale_buf: mx::Buffer,
    /// The game's frame-rate governor on top of the render scale (1 = none; see
    /// `set_dynamic_scale`).
    pub(crate) dynamic_scale: std::cell::Cell<f32>,
}
