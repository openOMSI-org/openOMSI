//! The main pass: the multisampled depth prepass, the parts of a split main pass and the
//! picture itself with the sky, the smoke, the snowfall, the coronas and the cab.

use super::*;
use crate::precip_field::{self, whole_cells};

/// Where the main pass draws, and how its targets start.
struct MainTargets<'t> {
    draw_view: &'t wgpu::TextureView,
    resolve_view: Option<&'t wgpu::TextureView>,
    depth_view: &'t wgpu::TextureView,
    hdr: Option<&'t HdrTargets>,
    pp: &'t PassPipelines,
    sky_pipe: &'t wgpu::RenderPipeline,
    sky_clear: wgpu::LoadOp<wgpu::Color>,
    depth_first: wgpu::LoadOp<f32>,
    depth_store: wgpu::StoreOp,
    parts: usize,
    presurface_prefill: bool,
    /// the ordinary scenery's depth, laid into the multisampled buffer at the start of
    /// the pass (of its first part) before the colour draws (see `encode_prefill`)
    prefill: Option<(&'t [Batch], &'t [wgpu::RenderPipeline; 6])>,
    masked: Option<(
        &'t [Batch],
        &'t [wgpu::RenderPipeline; 2],
        &'t wgpu::BindGroup,
    )>,
    /// the bundles of the last part (all of them when the pass is not split)
    bundles: &'t [wgpu::RenderBundle],
}

/// Whether shading less makes up for drawing the depth first: not in a small picture, where a
/// computer waits for its processor.
fn prefill_pays(width: u32, height: u32) -> bool {
    cfg!(any(test, target_os = "android")) || width * height >= 1280 * 720
}

impl Renderer {
    /// The main pass lays the scenery's depth before its colours, where it has none to share.
    pub(crate) fn prefills(&self, f: &FrameCtx) -> bool {
        if f.enhanced {
            return f.prepass_on;
        }
        f.with_overlays
            && self.plain_prefill
            && prefill_pays(f.width, f.height)
            && (self.options.msaa > 1 || !f.prepass_on || f.reflection_frame)
            && !f.env.no_msaa_prepass
    }

    pub(crate) fn shares_prepass_depth(&self, f: &FrameCtx, plan: &DrawPlan) -> bool {
        f.prepass_on
            && self.options.msaa <= 1
            && self.targets.ao.is_some()
            && !plan.has_presurface
            && !f.puddles_wanted
    }

    /// The main pass into `encoder`, the parts before its last one (when it is split) into
    /// encoders of their own, which are returned.
    pub(crate) fn encode_main_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        main_bundles: &[wgpu::RenderBundle],
        timers: &mut PassTimers,
    ) -> Vec<wgpu::CommandEncoder> {
        let (width, height, enhanced, with_overlays, lighting) =
            (f.width, f.height, f.enhanced, f.with_overlays, f.lighting);
        let want_mask = plan.masked.is_some()
            && with_overlays
            && !f.xr_view
            && !f.eye_color
            && plan.msaa_prepass(self, f)
            && !self.shares_prepass_depth(f, plan);
        if want_mask {
            self.ensure_pane_depth(width, height);
        }
        // Without multisampling the main pass tests against the depth the prepass left
        // (when there was one): the costly shading - lighting, the shadow filter - is then
        // done once per pixel for the surface that is seen, not for every tree and wall
        // hidden behind it.
        let single = self.options.msaa <= 1;
        // A presurface must colour its below-ground faces before its invisible cover
        // seals them. Reusing prepass depth would reject those faces (or let terrain
        // reject them first). The prepass still supplies AO; colour rebuilds its depth.
        // A depth-writing window in the colour pass must not replace the road receiver.
        let share_depth = self.shares_prepass_depth(f, plan);
        // (the colour only where the picture is drawn into it: not into the HDR targets)
        let msaa_color =
            !single && !(f.masked_frame && self.targets.hdr_targets.contains_key(&(width, height)));
        let targets = if share_depth {
            None
        } else {
            Some(self.msaa_targets(width, height, msaa_color))
        };
        // With multisampling the prepass above (single-sampled, for the ambient occlusion)
        // cannot be the main pass's depth: the enhanced picture lays its depth again into
        // the multisampled buffer first. Without it every wall, tree and car hidden behind
        // the one in front ran the whole enhanced shading (11 ms of a 1080p frame in
        // central Spandau with 4x MSAA).
        // Apple's hidden-surface removal already handles ordinary opaque draws.
        // Preserve that fast path. In the measured mixed views, prefilling MSAA
        // depth before cutouts/blends saved more hidden shading than the pass cost.
        let msaa_prepass = plan.msaa_prepass(self, f);
        let presurface_prefill = plan.presurface_prefill(self, f);
        // Discrete Vulkan and DX12 adapters can keep the attachments between parts cheaply.
        // Leave small views, tile renderers and the extra HDR attachments alone.
        let mut parts = 1;
        if main_bundles.len() >= 2 && !cfg!(target_vendor = "apple") && !crate::gl_backend() {
            if f.env.main_split {
                parts = 2;
            } else if (f.with_overlays || f.exclude_texture.is_some())
                && !f.masked_frame
                && f.projection.is_none()
                && plan.main_batches.len() >= if f.with_overlays { 2000 } else { 700 }
                && self
                    .encoding_pool
                    .as_deref()
                    .is_some_and(|p| p.current_num_threads() >= 4)
            {
                let info = self.device.adapter_info();
                if info.device_type == wgpu::DeviceType::DiscreteGpu {
                    // On DX12, extra command lists increase submission and worker
                    // cost. Split only the large window pass, and only in two.
                    parts = match info.backend {
                        wgpu::Backend::Dx12 if f.with_overlays => 2,
                        wgpu::Backend::Vulkan => (plan.main_batches.len()
                            / if f.with_overlays { 1000 } else { 500 })
                        .clamp(2, 5)
                        .min(main_bundles.len()),
                        _ => 1,
                    };
                }
            }
        }
        let mut cuts = [0; 5];
        if parts > 1 {
            for i in 1..parts {
                cuts[i] = i * main_bundles.len() / parts;
            }
            // The last part includes the cab. Glass and other blended
            // surfaces also change materials much more often than terrain.
            let mut balance = |cache: &super::batch::MainBundles| {
                cache.split_points(
                    &mut cuts[..parts],
                    main_bundles.len(),
                    plan.cab_batches.len(),
                );
            };
            if f.projection.is_none() && !f.second_eye {
                if f.with_overlays {
                    if let Some(cache) = self.history.main_bundles.borrow().as_ref() {
                        balance(cache);
                    }
                } else if let Some(texture) = f.exclude_texture {
                    let mirrors = self.history.mirror_bundles.borrow();
                    if let Some((_, cache)) = mirrors.iter().find(|m| m.0 == texture) {
                        balance(cache);
                    }
                }
            }
        }
        let mut lead = (parts > 1).then(|| {
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("main part"),
                })
        });
        // The prefill is drawn inside the main pass, before its colour draws (as with an
        // excavation, `presurface_prefill`): as a render pass of its own it stored the
        // multisampled depth (133 MB at 4K) and the main pass loaded it straight back.
        let prefill = (msaa_prepass && !presurface_prefill && targets.is_some())
            .then_some(())
            .and(self.prefill_pipelines(f))
            .map(|pipes| (plan.prefill_batches(), pipes));
        let masked = (prefill.is_some() || (presurface_prefill && targets.is_some()))
            .then_some(())
            .filter(|_| want_mask)
            .and_then(|_| {
                let (panes, cut) = plan.masked.as_ref()?;
                let mask = self.pane_mask.as_ref()?;
                let (_, view, bg) = self.pane_depth.as_ref()?;
                let pass_encoder = lead.as_mut().unwrap_or(&mut *encoder);
                let mut pass = pass_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pane depth"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: pass_timer(
                        timers.set.as_ref(),
                        &mut timers.timed,
                        "pane depth",
                    ),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
                encode_batches(&mut pass, scene, panes, |pipe| &mask.panes[pipe as usize]);
                Some((&cut[..], &mask.prefill, bg))
            });
        let mut main_parts: Vec<wgpu::CommandEncoder> = Vec::new();
        {
            // The enhanced sky dome was meant to cover everything, so this used to clear to
            // black on that assumption - but the dome is a hemisphere, not a full sphere, and
            // wherever the ground does not quite reach (a streamed tile not loaded yet, a gap
            // right at the horizon) that showed as a stark black void, where vanilla's plain
            // sky colour clear made the very same gap invisible. Using that same colour here
            // (unscaled - multiplying it by the enhanced exposure blew a night sky's dim clear
            // colour out to white instead) keeps a real gap from ever reading as a rendering
            // bug of its own.
            let sky = if lighting.classic && !enhanced {
                lighting.sky_color.map(|v| {
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                })
            } else {
                lighting.sky_color
            };
            let msaa_color = targets.as_ref().and_then(|t| t.0.as_ref());
            let depth_view: &wgpu::TextureView = match &targets {
                Some(t) => &t.1,
                None => &self.targets.ao.as_ref().unwrap().depth_view,
            };
            // the enhanced path draws into a high-range picture the post pass then grades
            let hdr = if f.masked_frame {
                self.targets.hdr_targets.get(&(width, height))
            } else {
                None
            };
            let scene_view = f.scene_view();
            let (draw_view, resolve_view): (&wgpu::TextureView, Option<&wgpu::TextureView>) =
                match hdr {
                    Some(h) => match &h.msaa_view {
                        Some(m) => (m, Some(&h.view)),
                        None => (&h.view, None),
                    },
                    None => {
                        if single {
                            (scene_view, None)
                        } else {
                            (msaa_color.expect("multisampled target"), Some(scene_view))
                        }
                    }
                };
            let pp = self.main_pass(f);
            // (a mirror of an Enhanced picture, plainly shaded: the window's sky, see
            // `sky_mirror_pipeline`)
            let sky_pipe = match &self.sky.sky_mirror_pipeline {
                Some(p)
                    if lighting.enhanced
                        && !enhanced
                        && !with_overlays
                        && !f.enhanced_sky
                        && self.sky.sky_state.is_some()
                        && !f.env.no_enhanced =>
                {
                    p
                }
                _ => &pp.sky_pipeline,
            };
            let sky_clear = wgpu::LoadOp::Clear(wgpu::Color {
                r: sky.x as f64,
                g: sky.y as f64,
                b: sky.z as f64,
                a: 1.0,
            });
            let depth_first = if share_depth {
                wgpu::LoadOp::Load
            } else {
                wgpu::LoadOp::Clear(0.0)
            };
            let tail = cuts[parts - 1];
            let mt = MainTargets {
                draw_view,
                resolve_view,
                depth_view,
                hdr,
                pp,
                sky_pipe,
                sky_clear,
                depth_first,
                // (nothing reads the picture's own depth buffer after the pass - the
                // ambient occlusion, the fog and the rain films read the prepass's
                // texture - so unless that is the buffer drawn into, a tile-based GPU
                // need not flush a full-size (multisampled) depth buffer back)
                depth_store: if share_depth || self.mirror_visibility.recording {
                    wgpu::StoreOp::Store
                } else {
                    wgpu::StoreOp::Discard
                },
                parts,
                presurface_prefill,
                prefill,
                masked,
                bundles: &main_bundles[tail..],
            };
            for g in 0..parts.saturating_sub(1) {
                let first = g == 0;
                let mut part = lead.take().unwrap_or_else(|| {
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("main part"),
                        })
                });
                self.encode_main_part(
                    &mut part,
                    scene,
                    f,
                    plan,
                    &mt,
                    &main_bundles[cuts[g]..cuts[g + 1]],
                    first,
                    timers,
                );
                main_parts.push(part);
            }
            self.encode_main(encoder, scene, f, plan, &mt, timers);
        }
        main_parts
    }

    /// The ordinary scenery's depth laid into the main pass before the colour
    /// draws: every wall, tree and car hidden behind the one in front then fails the depth
    /// test before the enhanced shading runs for it.
    fn encode_prefill<'p>(
        &self,
        pass: &mut wgpu::RenderPass<'p>,
        scene: &'p Scene,
        f: &FrameCtx,
        batches: &[Batch],
        pipes: &'p [wgpu::RenderPipeline; 6],
    ) {
        pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        // Alpha-tested colour draws use alpha-to-coverage, which covers a cut-out's
        // edge in part: those samples must keep the depth of what lies behind (or the
        // sky shows through the houses behind the foliage), so a cut-out lays only the
        // depth of its fully covered inside here (`fs_depth_cover`) - the trees' crowns
        // then hide the houses and the other leaves behind them before their shading.
        if self.profiling && f.with_overlays {
            let key = if self.options.msaa > 1 {
                "msaa prepass batches"
            } else {
                "presurface prepass batches"
            };
            *self.counts.borrow_mut().entry(key).or_default() += batches.len() as f64;
        }
        // (the pipelines: plain, cut-out and transmap depth, each without and with culling)
        encode_batches(pass, scene, batches, |pipe| &pipes[pipe as usize]);
    }

    fn ensure_pane_depth(&mut self, width: u32, height: u32) {
        let Some(mask) = self.pane_mask.as_ref() else {
            return;
        };
        let (pw, ph) = (width.div_ceil(2), height.div_ceil(2));
        if self.pane_depth.as_ref().is_some_and(|d| d.0 == (pw, ph)) {
            return;
        }
        let texture = self.device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("pane depth"),
            size: wgpu::Extent3d {
                width: pw,
                height: ph,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pane depth"),
            layout: &mask.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        self.pane_depth = Some(((pw, ph), view, bg));
    }

    /// The sky dome (see sky.wgsl `vs_main`: it lies on the far plane and is tested against
    /// the depth there is).
    fn encode_sky<'p>(
        &self,
        pass: &mut wgpu::RenderPass<'p>,
        scene: &'p Scene,
        sky_pipe: &'p wgpu::RenderPipeline,
    ) {
        if let Some(sky) = &scene.sky_bind_group {
            pass.set_pipeline(sky_pipe);
            pass.set_bind_group(1, sky, &[]);
            pass.set_vertex_buffer(0, self.sky.sky_mesh.0.slice(..));
            pass.set_index_buffer(self.sky.sky_mesh.1.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.sky.sky_mesh.2, 0, 0..1);
        }
    }

    /// One part of a split main pass (the first one with the sky), its bundles executed.
    fn encode_main_part(
        &self,
        part: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        mt: &MainTargets,
        bundles: &[wgpu::RenderBundle],
        first: bool,
        timers: &mut PassTimers,
    ) {
        let MainTargets {
            draw_view,
            depth_view,
            hdr,
            pp,
            sky_pipe,
            sky_clear,
            depth_first,
            prefill,
            masked,
            presurface_prefill,
            ..
        } = *mt;
        let part_colors = [
            Some(wgpu::RenderPassColorAttachment {
                view: draw_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if first { sky_clear } else { wgpu::LoadOp::Load },
                    store: wgpu::StoreOp::Store,
                },
            }),
            hdr.map(|h| wgpu::RenderPassColorAttachment {
                view: h.mask_msaa.as_ref().unwrap_or(&h.mask),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if first {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
            }),
            hdr.filter(|_| !f.eye_color)
                .and_then(|h| h.gbuf.as_ref())
                .map(|g| wgpu::RenderPassColorAttachment {
                    view: g[0].0.as_ref().unwrap_or(&g[0].1),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if first {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                }),
            hdr.filter(|_| !f.eye_color)
                .and_then(|h| h.gbuf.as_ref())
                .map(|g| wgpu::RenderPassColorAttachment {
                    view: g[1].0.as_ref().unwrap_or(&g[1].1),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if first {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                }),
        ];
        // Time the first part as well as the final part of the main pass.
        let stamp = if first {
            pass_timer(
                timers.set.as_ref(),
                &mut timers.timed,
                if f.with_overlays || f.xr_view {
                    "main part"
                } else {
                    "mirror part"
                },
            )
        } else {
            None
        };
        let mut pass = part.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("main part"),
            color_attachments: if part_colors[2].is_some() {
                &part_colors[..]
            } else if part_colors[1].is_some() {
                &part_colors[..2]
            } else {
                &part_colors[..1]
            },
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: if first {
                        depth_first
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: stamp,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        if first {
            let prefill_timer = if presurface_prefill || prefill.is_some() {
                section_timer(
                    &self.device,
                    timers.set.as_ref(),
                    &mut timers.timed,
                    "subpass: main prefill",
                )
            } else {
                None
            };
            let sky_late = prefill.is_some() && f.exclude_texture.is_none();
            if !sky_late {
                self.encode_sky(&mut pass, scene, sky_pipe);
            }
            // (an excavation coloured and sealed first, as `encode_main` does for an unsplit pass)
            if presurface_prefill {
                encode_batches(
                    &mut pass,
                    scene,
                    &plan.main_batches[..plan.presurface_batch_end],
                    |pipe| main_pipeline(pp, pipe),
                );
                section_stamp(&mut pass, prefill_timer, false);
                self.encode_prefill(
                    &mut pass,
                    scene,
                    f,
                    &plan.msaa_safe_batches,
                    self.prefill_pipelines(f).unwrap(),
                );
                encode_masked(&mut pass, scene, masked);
                section_stamp(&mut pass, prefill_timer, true);
            }
            if let Some((batches, pipes)) = prefill {
                section_stamp(&mut pass, prefill_timer, false);
                self.encode_prefill(&mut pass, scene, f, batches, pipes);
                encode_masked(&mut pass, scene, masked);
                section_stamp(&mut pass, prefill_timer, true);
            }
            if sky_late {
                self.encode_sky(&mut pass, scene, sky_pipe);
            }
        }
        let draw_timer = section_timer(
            &self.device,
            timers.set.as_ref(),
            &mut timers.timed,
            "subpass: main first draws",
        );
        section_stamp(&mut pass, draw_timer, false);
        pass.execute_bundles(bundles.iter());
        section_stamp(&mut pass, draw_timer, true);
    }

    /// The main pass (the last part of a split one).
    fn encode_main(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        mt: &MainTargets,
        timers: &mut PassTimers,
    ) {
        let MainTargets {
            draw_view,
            resolve_view,
            depth_view,
            hdr,
            pp,
            sky_pipe,
            sky_clear,
            depth_first,
            depth_store,
            parts,
            presurface_prefill,
            prefill,
            masked,
            bundles,
        } = *mt;
        // the enhanced pass's screen mask beside the picture (see `MASK_FORMAT`)
        let mask_attachment = hdr.map(|h| wgpu::RenderPassColorAttachment {
            view: h.mask_msaa.as_ref().unwrap_or(&h.mask),
            depth_slice: None,
            resolve_target: h.mask_msaa.as_ref().map(|_| &h.mask),
            ops: wgpu::Operations {
                load: if parts > 1 {
                    wgpu::LoadOp::Load
                } else {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                },
                store: if h.mask_msaa.is_some() {
                    wgpu::StoreOp::Discard
                } else {
                    wgpu::StoreOp::Store
                },
            },
        });
        let main_attachment = Some(wgpu::RenderPassColorAttachment {
            view: draw_view,
            depth_slice: None,
            resolve_target: resolve_view,
            ops: wgpu::Operations {
                load: if parts > 1 {
                    wgpu::LoadOp::Load
                } else {
                    sky_clear
                },
                store: if resolve_view.is_none() {
                    wgpu::StoreOp::Store
                } else {
                    wgpu::StoreOp::Discard
                },
            },
        });
        let gbuf_attachments = hdr
            .filter(|_| !f.eye_color)
            .and_then(|h| h.gbuf.as_ref())
            .map(|g| {
                g.each_ref().map(|(msaa, view)| {
                    Some(wgpu::RenderPassColorAttachment {
                        view: msaa.as_ref().unwrap_or(view),
                        depth_slice: None,
                        resolve_target: msaa.as_ref().map(|_| view),
                        ops: wgpu::Operations {
                            load: if parts > 1 {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            },
                            store: if msaa.is_some() {
                                wgpu::StoreOp::Discard
                            } else {
                                wgpu::StoreOp::Store
                            },
                        },
                    })
                })
            });
        let [g0, g1] = gbuf_attachments.unwrap_or([None, None]);
        // the sun's sight for its glow, counted after the scene and the cab (sun_glow.rs)
        let sun_sight = self
            .sun_sight
            .as_ref()
            .filter(|s| f.sun_glow && s.free() && pp.sun_probe.is_some());
        let colors = [main_attachment, mask_attachment, g0, g1];
        let colors = if colors[2].is_some() {
            &colors[..]
        } else if colors[1].is_some() {
            &colors[..2]
        } else {
            &colors[..1]
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("main"),
            // drawn with MSAA samples and resolved into the real target at the end
            // (without multisampling straight into the target)
            color_attachments: colors,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: if parts > 1 {
                        wgpu::LoadOp::Load
                    } else {
                        depth_first
                    },
                    store: depth_store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: pass_timer(
                timers.set.as_ref(),
                &mut timers.timed,
                if f.with_overlays || f.xr_view {
                    "main"
                } else {
                    "mirror"
                },
            ),
            occlusion_query_set: sun_sight.map(|s| s.set()),
            multiview_mask: None,
        });
        pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        // The sky after the prefill: over the laid depth it shades only the pixels no
        // scenery covers (an excavation's floor is coloured before its prefill, so there it
        // goes first, over the cleared depth, as it always did; and where a texture is left
        // out of the picture its depth is still in the prefill, with the sky to show there).
        let prefill = prefill.filter(|_| parts == 1);
        let prefill_timer = if parts == 1 && (presurface_prefill || prefill.is_some()) {
            section_timer(
                &self.device,
                timers.set.as_ref(),
                &mut timers.timed,
                "subpass: main prefill",
            )
        } else {
            None
        };
        let sky_late = prefill.is_some() && f.exclude_texture.is_none();
        if parts == 1 && !sky_late {
            self.encode_sky(&mut pass, scene, sky_pipe);
        }
        if presurface_prefill && parts == 1 {
            // Colour and seal the excavation first; prefill ordinary scenery without
            // storing and reloading the colour attachments in a separate pass.
            encode_batches(
                &mut pass,
                scene,
                &plan.main_batches[..plan.presurface_batch_end],
                |pipe| main_pipeline(pp, pipe),
            );
            // At 1x an excavation still prevents sharing the earlier prepass depth.
            // Refill ordinary scenery here, after its floor and cover have been coloured.
            let pipes = self.prefill_pipelines(f).unwrap();
            section_stamp(&mut pass, prefill_timer, false);
            self.encode_prefill(&mut pass, scene, f, &plan.msaa_safe_batches, pipes);
            encode_masked(&mut pass, scene, masked);
            section_stamp(&mut pass, prefill_timer, true);
        } else if let Some((batches, pipes)) = prefill {
            section_stamp(&mut pass, prefill_timer, false);
            self.encode_prefill(&mut pass, scene, f, batches, pipes);
            encode_masked(&mut pass, scene, masked);
            section_stamp(&mut pass, prefill_timer, true);
            if sky_late {
                self.encode_sky(&mut pass, scene, sky_pipe);
            }
        }
        let draw_timer = section_timer(
            &self.device,
            timers.set.as_ref(),
            &mut timers.timed,
            if parts > 1 {
                "subpass: main remaining draws"
            } else {
                "subpass: main draws"
            },
        );
        section_stamp(&mut pass, draw_timer, false);
        if bundles.is_empty() {
            pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
            encode_batches(
                &mut pass,
                scene,
                if presurface_prefill {
                    &plan.main_batches[plan.presurface_batch_end..]
                } else {
                    &plan.main_batches
                },
                |pipe| main_pipeline(pp, pipe),
            );
        } else {
            // the batches, recorded as bundles on several threads (see `record_bundles`)
            pass.execute_bundles(bundles.iter());
            // a bundle leaves the pass without bind groups
            pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        }
        section_stamp(&mut pass, draw_timer, true);
        let late_timer = section_timer(
            &self.device,
            timers.set.as_ref(),
            &mut timers.timed,
            "subpass: main overlays",
        );
        section_stamp(&mut pass, late_timer, false);
        self.encode_main_late(&mut pass, scene, f, plan, pp);
        if let Some(s) = sun_sight {
            self.encode_sun_sight(&mut pass, scene, pp, s);
        }
        section_stamp(&mut pass, late_timer, true);
    }

    /// The sun's sight for its glow (sun_glow.rs): the dome round the sun drawn writing
    /// nothing, where no scenery covers it and everywhere, each counted by its query.
    fn encode_sun_sight<'p>(
        &self,
        pass: &mut wgpu::RenderPass<'p>,
        scene: &'p Scene,
        pp: &'p PassPipelines,
        sight: &crate::lighting::SunSight,
    ) {
        let (Some(probes), Some(sky)) = (pp.sun_probe.as_ref(), scene.sky_bind_group.as_ref())
        else {
            return;
        };
        for (k, pipe) in probes.iter().enumerate() {
            pass.begin_occlusion_query(k as u32);
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
            pass.set_bind_group(1, sky, &[]);
            pass.draw(0..6, 0..1);
            pass.end_occlusion_query();
        }
        sight.counted.set(true);
    }

    /// What the main pass draws after the batches: the smoke, the snowfall, the coronas
    /// with the cab, the HUD.
    fn encode_main_late<'p>(
        &self,
        pass: &mut wgpu::RenderPass<'p>,
        scene: &'p Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        pp: &'p PassPipelines,
    ) {
        let lighting = f.lighting;
        let cab_batches = &plan.cab_batches;
        let overlays = &f.overlays;
        // (a mirror's small picture leaves the smoke and the snowfall out: 150 000 flakes
        // in each of a frame's mirrors were the costliest part of a mirror in a snowfall,
        // for a few pixels of them; see also `prepare_smoke` in `begin_frame`)
        let particles = f.exclude_texture.is_none();
        if !f.reflection_frame {
            encode_batches(pass, scene, &plan.sharp.held, |pipe| {
                main_pipeline(pp, pipe)
            });
        }
        // (the smoke a mirror is given is the window's of the frame before: the mirrors are drawn
        // ahead of the picture, and `prepare_smoke` is not run for them)
        let smoke = particles || self.options.mirror_particles;
        // smoke, blended over the scene
        if smoke && scene.smoke_count > 0 && !f.env.no_smoke {
            if let Some(sb) = &scene.smoke_buf {
                pass.set_pipeline(&pp.smoke_pipeline);
                pass.set_bind_group(1, &self.lights.smoke_bind_group, &[]);
                pass.set_bind_group(2, &self.lights.glare_sight_none, &[]);
                pass.set_vertex_buffer(0, sb.slice(..));
                pass.draw(0..6, 0..scene.smoke_count);
            }
        }
        let (at, origin) = ((f.camera.position - f.ro).as_vec3(), f.ro.truncate());
        let eye = precip_field::Eye {
            view_proj: match f.projection {
                Some(p) => p * Mat4::look_to_rh(at, f.camera.forward(), f.camera.up()),
                None => f.camera.view_proj(f.aspect, f.ro),
            },
            at,
            // (as `CameraUniform::world_origin` has it)
            world: at.truncate() + origin.map(|v| v.rem_euclid(1000.0)).as_vec2(),
        };
        // the snowfall, every flake worked out on the GPU (snow.wgsl), over the world and
        // under the cab of the vehicle the camera is in
        if let Some(snow) = pp
            .snow_pipeline
            .as_ref()
            .filter(|_| particles && lighting.snowfall > 0.01 && !f.env.no_snowfall)
        {
            let wind = lighting.wind.truncate();
            let now = self.started.elapsed().as_secs_f64();
            let drift = self.shadows.precip.drift.step(wind, 0.6, now);
            let (mut counts, mean) = snowfall_flakes(lighting.snowfall);
            // (the enhanced snowfall's flakes are drawn as their shapes, and as many as the
            // `rain_quality` setting asks for; beyond them its veil)
            let veil = if f.enhanced {
                let k = [0.5, 0.75, 1.0][scene.rainfall.quality.min(2) as usize];
                counts = counts.map(|n| whole_cells((n as f32 * k) as u32));
                veil_panels(scene.rainfall.quality)
            } else {
                0
            };
            let flakes = counts.iter().sum::<u32>();
            let u = SnowUniform {
                wind: lighting.wind.extend((now % 20000.0) as f32).to_array(),
                fall: [lighting.snowfall, mean, counts[0] as f32, counts[1] as f32],
                roof: self.shadows.precip.uniform().0,
                roof_on: [self.shadows.precip.uniform().1, drift.x, drift.y, drift.z],
                ext: [flakes as f32, veil as f32, 0.7, f.height as f32],
            };
            self.queue
                .write_buffer(&self.lights.snow_buf, 0, bytemuck::bytes_of(&u));
            pass.set_pipeline(snow);
            pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
            pass.set_bind_group(1, &self.lights.snow_bind_group, &[]);
            let layers = [(4.0, -2.5, 5.5), (10.0, -3.0, 9.0), (24.0, -3.0, 16.0)];
            // (a flake's sway and flutter, its size, and the gusts)
            let margin = 0.5 + 0.5 * wind.length();
            let mut first = 0;
            for ((half, bottom, top), count) in layers.into_iter().zip(counts) {
                let layer = precip_field::Layer {
                    drops: first..first + count,
                    half,
                    bottom,
                    top,
                    reach: f32::MAX,
                    drift: drift.truncate(),
                    margin,
                };
                precip_field::seen(&eye, &layer, |flakes| pass.draw(0..4, flakes));
                first += count;
            }
            pass.draw(0..4, flakes..flakes + veil);
        }
        // the rainfall, as the snowfall (rain.wgsl)
        let rf = scene.rainfall;
        if let Some(rain) = pp
            .rain_fall_pipeline
            .as_ref()
            .filter(|_| particles && rf.rate > 0.001 && lighting.snowfall <= 0.01 && !f.env.no_rain)
        {
            let wind = rf.wind.truncate();
            let now = self.started.elapsed().as_secs_f64();
            let drift = self.shadows.precip.drift.step(wind, 1.0, now);
            let counts = rainfall_drops(rf.rate, rf.quality);
            let veil = if f.enhanced {
                veil_panels(rf.quality)
            } else {
                0
            };
            let u = RainUniform {
                wind: rf.wind.extend((now % 20000.0) as f32).to_array(),
                // (the eye's time: a seventieth of a second's way of the drop, a streak of
                // some ten centimetres in a downpour)
                eye: rf.eye_velocity.extend(1.0 / 70.0).to_array(),
                fall: [
                    rf.rate,
                    rf.drop_mm * 0.001,
                    counts[0] as f32,
                    counts[1] as f32,
                ],
                view: [
                    f.width as f32,
                    f.height as f32,
                    0.85,
                    (counts[0] + counts[1] + counts[2]) as f32,
                ],
                roof: self.shadows.precip.uniform().0,
                roof_on: [self.shadows.precip.uniform().1, drift.x, drift.y, drift.z],
                // (the enhanced rain's far veil after the drops and the splashes)
                ext: [
                    counts.iter().sum::<u32>() as f32,
                    veil as f32,
                    0.7,
                    rf.quality.min(2) as f32,
                ],
            };
            self.queue
                .write_buffer(&self.lights.rain_buf, 0, bytemuck::bytes_of(&u));
            pass.set_pipeline(rain);
            pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
            pass.set_bind_group(1, &self.lights.rain_bind_group, &[]);
            let outer = if f.enhanced { 48.0 } else { 32.0 };
            // (a streak's length and the gusts; the splashes stay where they land)
            let margin = 0.5 + 0.75 * wind.length() + (rf.wind - rf.eye_velocity).length() / 70.0;
            let (drift, still) = (drift.truncate(), glam::Vec2::ZERO);
            let layers = [
                (5.0, -2.5, 6.0, 5.0, drift, margin),
                (14.0, -3.0, 12.0, 14.0, drift, margin),
                (outer, -3.0, 22.0, f32::MAX, drift, margin),
                (14.0, -300.0, 50.0, 16.0, still, 0.2),
            ];
            let mut first = 0;
            for ((half, bottom, top, reach, drift, margin), count) in layers.into_iter().zip(counts)
            {
                let layer = precip_field::Layer {
                    drops: first..first + count,
                    half,
                    bottom,
                    top,
                    reach,
                    drift,
                    margin,
                };
                precip_field::seen(&eye, &layer, |drops| pass.draw(0..4, drops));
                first += count;
            }
            pass.draw(0..4, first..first + veil);
        }
        // light coronas, additive: the world's, then the vehicle the camera is in -
        // drawn over them as Omsi.exe draws it last (see `cab_items`) - then its own
        let coronas_on = scene.corona_count > 0 && !f.env.no_coronas;
        for late in [false, true] {
            if late && !cab_batches.is_empty() {
                if let Some(bundle) = &plan.cab_bundle {
                    pass.execute_bundles(std::iter::once(bundle));
                } else {
                    pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
                    encode_batches(pass, scene, cab_batches, |pipe| main_pipeline(pp, pipe));
                }
            }
            if let Some(cb) = scene.corona_buf.as_ref().filter(|_| coronas_on) {
                pass.set_pipeline(&pp.corona_pipeline);
                pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
                // (the window's picture: each lamp's sight, its glare drawn over the scene by
                // it; a mirror, a headset's eye or a picture without the test: the stand-in)
                let sight = self
                    .tone
                    .glare_sight
                    .as_ref()
                    .and_then(|g| g.group.as_ref())
                    .filter(|_| f.lead_view);
                pass.set_bind_group(2, sight.unwrap_or(&self.lights.glare_sight_none), &[]);
                pass.set_vertex_buffer(0, cb.slice(..));
                // in runs by picture (the standard glow, the lights' own bitmaps, the cone)
                for &(tex, first, count, _) in scene.corona_runs.iter().filter(|r| r.3 == late) {
                    let bg = self
                        .lights
                        .corona_textures
                        .get(tex as usize)
                        .and_then(|b| b.as_ref())
                        .unwrap_or(&self.lights.corona_bind_group);
                    pass.set_bind_group(1, bg, &[]);
                    pass.draw(0..6, first..first + count);
                }
            }
        }
        // HUD overlays (on the vanilla path at full size; the enhanced path draws them
        // after grading, a scaled picture after scaling it up)
        if !overlays.is_empty() && !f.masked_frame && !f.scaled {
            pass.set_pipeline(&self.overlay_pipeline);
            for (k, _) in overlays.iter().enumerate() {
                if let Some((_, _, bg, _)) = scene.overlay_res.get(k) {
                    pass.set_bind_group(0, bg, &[]);
                    pass.draw(0..6, 0..1);
                }
            }
        }
    }
}

fn encode_masked<'p>(
    pass: &mut wgpu::RenderPass<'p>,
    scene: &'p Scene,
    masked: Option<(&[Batch], &'p [wgpu::RenderPipeline; 2], &'p wgpu::BindGroup)>,
) {
    if let Some((batches, pipes, bg)) = masked {
        pass.set_bind_group(3, bg, &[]);
        encode_batches(pass, scene, batches, |pipe| &pipes[pipe as usize]);
    }
}
