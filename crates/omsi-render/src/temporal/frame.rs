//! A frame with temporal upscaling: `begin_frame` draws the picture small into the upscaler's
//! input, `temporal_jitter` shifts it by a sub-pixel amount every frame, the depth prepass
//! writes each pixel's motion (`motion.wgsl`), and `temporal_present` runs the upscaler on
//! wgpu's queue, then the HUD at full size.

#[cfg(target_os = "macos")]
use super::GenerationInputs;
use super::{
    FrameConstants, Inputs, TemporalQuality, TemporalUpscaler, fallback_render_size, fidelityfx,
    metalfx, streamline, taa,
};
use crate::passes::FrameCtx;
use crate::pipelines::common::uniform_buffer;
use crate::*;

pub(crate) const TEMPORAL_MOTION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// The window-sized result: a storage texture, and those can't be sRGB. It only ever holds the
/// sRGB-encoded numbers of the 8 bit picture the upscaler was given.
pub(super) const TEMPORAL_OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Where glass, its reflections and the rain on it lie (see `vs_mask`). Not R8: Streamline's
/// Vulkan layer cannot read VK_FORMAT_R8_UNORM back (`getFormat`), and logged four errors a frame.
pub(crate) const TEMPORAL_MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

/// An object moved further than this in one frame (m) gets no motion of its own. The engine hands
/// a freed entry to the next object loaded (`recycle_instance`), so for one frame the "last
/// matrix" can be some other house half the map away: the history pulled from there would flash
/// bits of picture over the scene. 8 m is about 290 km/h at 10 fps.
const MAX_FRAME_JUMP: f32 = 8.0;

/// How much `upscale.wgsl` sharpens DLSS's result unless the settings say otherwise
/// (`RenderOptions::dlss_sharpness`): DLSS no longer sharpens itself, FSR 3 does.
pub const DLSS_SHARPEN: f32 = 0.25;

/// How much `upscale.wgsl` sharpens MetalFX's result, which MetalFX never sharpens itself. Chosen
/// on St-Servan's pictures with `METALFX_MIP_BIAS`: 0.6 brought the gauges' numbers and the bark
/// closest to the picture drawn at the window's size, but the foliage shimmered more while the
/// view turned; no value up to 0.6 drew halos around the lamp posts against the sky.
const METALFX_SHARPEN: f32 = 0.4;

/// MetalFX's textures one mip level sharper than the render scale alone gives, as Apple advises
/// for its temporal scaler (log2(render / output) - 1, WWDC22 "Boost performance with MetalFX
/// Upscaling"): -1.58 at Quality. Without it the result was softer than the picture drawn at
/// the window's size (bark, the gauges' numbers, grass).
const METALFX_MIP_BIAS: f32 = -1.0;

/// How much `upscale.wgsl` sharpens our own anti-aliasing's result, softened a little by its
/// filter and by every fetch of the moving history: as DLSS's.
const TAA_SHARPEN: f32 = DLSS_SHARPEN;

pub(crate) struct TemporalPipelines {
    pub(crate) prepass: [wgpu::RenderPipeline; 6],
    pub(crate) late_motion: Option<[wgpu::RenderPipeline; 6]>,
    pub(crate) sky: wgpu::RenderPipeline,
    pub(crate) motion_layout: wgpu::BindGroupLayout,
    /// The late motion's group 2: the transparency mask's panes.
    pub(crate) glass_layout: wgpu::BindGroupLayout,
    pub(crate) glass_mask: [wgpu::RenderPipeline; 2],
    pub(crate) rain_mask: [wgpu::RenderPipeline; 2],
    pub(crate) screen_mask: [wgpu::RenderPipeline; 2],
}

pub(crate) struct TemporalTargets {
    render: (u32, u32),
    output: (u32, u32),
    color: wgpu::Texture,
    pub(crate) color_view: wgpu::TextureView,
    color_raw_view: wgpu::TextureView,
    pub(crate) color_bg: wgpu::BindGroup,
    pub(crate) motion: wgpu::Texture,
    pub(crate) motion_view: wgpu::TextureView,
    mask: wgpu::Texture,
    pub(crate) mask_view: wgpu::TextureView,
    /// The late motion's group 2 over `mask_view` (`TemporalPipelines::glass_layout`).
    pub(crate) late_glass_bg: Option<wgpu::BindGroup>,
    output_tex: wgpu::Texture,
    output_view: wgpu::TextureView,
    output_bg: wgpu::BindGroup,
}

#[derive(Clone, Copy)]
struct TemporalPrev {
    camera: Camera,
    aspect: f32,
    origin: DVec3,
    render: (u32, u32),
    output: (u32, u32),
    time: f32,
}

pub(crate) enum Runtime {
    Dlss(streamline::Runtime),
    Fsr(fidelityfx::Upscaler),
    MetalFx(metalfx::Upscaler),
    Taa(taa::Taa),
}

pub(crate) struct TemporalState {
    runtime: Runtime,
    pub(crate) targets: Option<TemporalTargets>,
    /// The textures of the last few frames, held a little longer: our D3D12 list runs after
    /// wgpu's submit, and wgpu would otherwise free a texture it thinks nobody needs.
    keep: std::collections::VecDeque<Vec<wgpu::Texture>>,
    motion_buf: wgpu::Buffer,
    blit_buf: wgpu::Buffer,
    pub(crate) prev_models: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    prev_epoch: u64,
    prev_entries: u32,
    prev: Option<TemporalPrev>,
    frame: u64,
    /// For frame generation: the window's picture before the HUD, two in turn (on Windows the
    /// swap chain may still read the last one while the next is drawn; on a Mac they are this
    /// frame's and the last one's), and the frame the newest was drawn in (a Mac's).
    #[cfg(any(windows, target_os = "macos"))]
    hudless: Vec<(wgpu::Texture, wgpu::TextureView)>,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    hudless_frame: Option<u64>,
}

impl TemporalState {
    pub(crate) fn uses_mask(&self) -> bool {
        match (&self.runtime, &self.targets) {
            (Runtime::Fsr(r), Some(t)) => r.uses_reactive(t.output, t.render),
            _ => true,
        }
    }
}

pub(crate) struct TemporalFrame {
    vp: Mat4,
    vp_prev_here: Mat4,
    pub(crate) jitter: [f32; 2],
    pub(crate) reset: bool,
    aspect: f32,
    dt: f32,
    time: f32,
}

pub(super) fn halton(mut i: u32, base: u32) -> f32 {
    let (mut f, mut r) = (1.0f32, 0.0f32);
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}

pub(super) fn sl_matrix(m: Mat4) -> [[f32; 4]; 4] {
    m.to_cols_array_2d()
}

pub(super) fn jitter_phases(render_w: u32, full_w: u32) -> u32 {
    let ratio = (full_w as f32 / render_w.max(1) as f32).max(1.0);
    ((8.0 * ratio * ratio).round() as u32).clamp(8, 64)
}

pub(super) fn opaque(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.chunks_exact_mut(4) {
        px[3] = 255;
    }
    rgba
}

pub(crate) fn window_fits(full: (u32, u32)) -> bool {
    full.0 >= 64 && full.1 >= 64
}

/// The textures' mip bias of an upscaled frame: log2(render width / window width), -0.79 at
/// Balanced, plus the upscaler's own `extra`. Without it the textures are sampled for the small
/// picture and the cab goes soft.
pub(crate) fn temporal_mip_bias(render_w: u32, full_w: u32, extra: f32) -> f32 {
    ((render_w.max(1) as f32 / full_w.max(1) as f32).log2() + extra).clamp(-3.0, 0.0)
}

/// A picture of the window's size and format for frame generation: a plain UNORM resource (the
/// sRGB-encoded numbers, as the upscaler's input), drawn through the renderer's sRGB view.
#[cfg(any(windows, target_os = "macos"))]
fn hudless_target(
    device: &wgpu::Device,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.tracked_texture(&wgpu::TextureDescriptor {
        label: Some("frame generation: the picture before the HUD"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: format.remove_srgb_suffix(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[format],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        format: Some(format),
        ..Default::default()
    });
    (texture, view)
}

impl Renderer {
    /// This upscaled frame's mip bias (`temporal_mip_bias`): MetalFX's one level sharper.
    pub(crate) fn temporal_textures_bias(&self, render_w: u32, full_w: u32) -> f32 {
        let extra = match self.temporal.as_ref().map(|d| &d.runtime) {
            Some(Runtime::MetalFx(_)) => METALFX_MIP_BIAS,
            _ => 0.0,
        };
        temporal_mip_bias(render_w, full_w, extra)
    }

    /// Whether a window of this size can be upscaled at all. A minimised one is 1x1: asked for
    /// that, NGX refuses (0xbad00005) and DLSS would be gone for the session. Its history does
    /// not outlive the gap.
    pub(crate) fn temporal_fits(&mut self, full: (u32, u32)) -> bool {
        let fits = window_fits(full);
        if !fits {
            self.temporal_forget();
        }
        fits
    }

    /// The window was drawn without the upscaler: its history and last picture are out of date.
    pub(crate) fn temporal_forget(&mut self) {
        if let Some(d) = self.temporal.as_mut() {
            d.prev = None;
        }
    }

    /// What frame generation reads of the upscaler's frames: the inputs of the last ones and the
    /// pictures before the HUD.
    #[cfg(windows)]
    pub(crate) fn temporal_generation_inputs(&self) -> Vec<wgpu::Texture> {
        self.temporal.as_ref().map_or_else(Vec::new, |d| {
            d.keep
                .iter()
                .flatten()
                .cloned()
                .chain(d.hudless.iter().map(|(h, _)| h.clone()))
                .collect()
        })
    }

    /// Before a rebuild drops what frame generation reads (the depth, the motion and the pictures
    /// before the HUD, read at the window's present after wgpu is done with them): its work done,
    /// on Windows on the vendor's queues too.
    pub(crate) fn settle_frame_generation(&self) {
        let Some(g) = &self.frame_generation else {
            return;
        };
        #[cfg(windows)]
        {
            g.pause();
            g.hold(self.temporal_generation_inputs());
            let _ = crate::wait_gpu(&self.device, None);
        }
        #[cfg(not(windows))]
        g.wait();
    }

    /// The running upscaler, its GPU work done, to go on in a renderer rebuilt on this device.
    pub(crate) fn temporal_runtime(&mut self) -> Option<Runtime> {
        let mut d = self.temporal.take()?;
        match &mut d.runtime {
            Runtime::Dlss(r) => r.wait(),
            Runtime::Fsr(r) => r.wait(),
            Runtime::MetalFx(r) => r.wait(),
            // (wgpu's own work: it keeps what its commands still use)
            Runtime::Taa(_) => {}
        }
        Some(d.runtime)
    }

    /// After the window let go of its swap chain, before it is made again for `kind`: DLSS on a
    /// Streamline session that does not suit `kind` is let go of, and loaded again at the next
    /// upscaled frame. NVIDIA's frame generation starts its own session, and DLSS that joined it
    /// needs that swap chain's presents.
    pub fn before_frame_generation(&mut self, kind: Option<FrameGenerationKind>) {
        let nvidia = matches!(kind, Some(FrameGenerationKind::Dlss(_)));
        let unsuited = |r: &Runtime| matches!(r, Runtime::Dlss(d) if d.own_session() == nvidia);
        let running = self.temporal.as_ref().is_some_and(|d| unsuited(&d.runtime));
        let kept = self.temporal_kept.as_ref().is_some_and(unsuited);
        if !running && !kept {
            return;
        }
        if running {
            drop(self.temporal_runtime());
        }
        if kept {
            self.temporal_kept = None;
        }
        let _ = crate::wait_gpu(&self.device, None);
        log::info!(
            "DLSS: let go of, to start again {}",
            if nvidia {
                "in frame generation's Streamline session"
            } else {
                "on a Streamline session of its own"
            }
        );
    }

    /// After [`Self::before_frame_generation`]: frame generation's Streamline session, once
    /// nothing holds it, is shut down.
    pub fn after_frame_generation(&mut self) {
        #[cfg(windows)]
        super::dlssg::abandon();
    }

    pub(crate) fn present_surface(
        &mut self,
        surface: &wgpu::Surface<'_>,
        frame: wgpu::SurfaceTexture,
    ) {
        #[cfg(windows)]
        if let Some(Runtime::Dlss(dlss)) = self.temporal.as_mut().map(|state| &mut state.runtime) {
            if let Err(err) = dlss.present(surface, &self.queue, frame) {
                log::warn!("DLSS upscaling is off after a Vulkan presentation error: {err:#}");
                self.temporal_failed = true;
            }
            return;
        }
        #[cfg(not(windows))]
        let _ = surface;
        if self.end_behind {
            crate::behind::hand_over(move || frame.present());
        } else {
            frame.present();
        }
    }

    pub(crate) fn temporal_start(&mut self) -> bool {
        if self.temporal_failed {
            if self.temporal.take().is_some() {
                // (its last commands may still use the textures that go with it)
                let _ = crate::wait_gpu(&self.device, None);
            }
            return false;
        }
        if self.temporal.is_some() {
            return true;
        }
        let Some(asked) = self
            .options
            .temporal
            .filter(|_| self.temporal_pipes.is_some())
        else {
            return false;
        };
        let fsr4 = asked.upscaler == TemporalUpscaler::Fsr4
            && (self.vulkan_for_fsr4
                || self.device.adapter_info().backend != wgpu::Backend::Vulkan);
        if asked.upscaler == TemporalUpscaler::Fsr4 && !fsr4 {
            log::info!("FSR 4 on Vulkan starts with the game: FSR 3 until then");
        }
        let loaded = match (asked.upscaler, self.temporal_kept.take()) {
            (TemporalUpscaler::Dlss, Some(r @ Runtime::Dlss(_)))
            | (TemporalUpscaler::MetalFx, Some(r @ Runtime::MetalFx(_)))
            | (TemporalUpscaler::Taa, Some(r @ Runtime::Taa(_))) => Ok(r),
            (u, Some(Runtime::Fsr(r))) if u.is_fsr() && r.newest() == fsr4 => Ok(Runtime::Fsr(r)),
            (TemporalUpscaler::Dlss, _) => {
                streamline::Runtime::load(&self.device).map(Runtime::Dlss)
            }
            (TemporalUpscaler::Fsr3 | TemporalUpscaler::Fsr4, _) => {
                fidelityfx::Upscaler::load(&self.device, fsr4).map(Runtime::Fsr)
            }
            (TemporalUpscaler::MetalFx, _) => {
                metalfx::Upscaler::load(&self.device).map(Runtime::MetalFx)
            }
            (TemporalUpscaler::Taa, _) => taa::Taa::load(&self.device).map(Runtime::Taa),
        };
        match loaded {
            Ok(runtime) => {
                self.temporal = Some(TemporalState {
                    runtime,
                    targets: None,
                    keep: Default::default(),
                    motion_buf: uniform_buffer(
                        &self.device,
                        "temporal motion",
                        std::mem::size_of::<MotionUniform>() as u64,
                    ),
                    blit_buf: uniform_buffer(&self.device, "temporal blit", 32),
                    prev_models: None,
                    prev_epoch: u64::MAX,
                    prev_entries: 0,
                    prev: None,
                    frame: 0,
                    #[cfg(any(windows, target_os = "macos"))]
                    hudless: Vec::new(),
                    hudless_frame: None,
                });
                log::info!(
                    "{} upscaling ({}) running on {}",
                    asked.upscaler.as_str(),
                    asked.quality.as_str(),
                    self.adapter_name
                );
                true
            }
            Err(e) => {
                log::warn!("{} upscaling is off: {e:#}", asked.upscaler.as_str());
                self.temporal_failed = true;
                false
            }
        }
    }

    /// Only a live FSR context can follow the minimum frame rate. A frame generator may
    /// still be reading the old depth and motion textures on another queue.
    pub fn can_adjust_fsr(&self) -> bool {
        self.frame_generation.is_none() && self.last_fsr_frame().is_some()
    }

    /// The provider and actual input size of the last FSR frame for benchmark samples.
    pub fn last_fsr_frame(&self) -> Option<(&'static str, (u32, u32))> {
        if self.temporal_failed {
            return None;
        }
        Some((self.fsr_label()?, self.temporal.as_ref()?.prev?.render))
    }

    /// The FSR that runs, which the card and its driver decide.
    pub(crate) fn fsr_label(&self) -> Option<&'static str> {
        match &self.temporal.as_ref()?.runtime {
            Runtime::Fsr(r) => r.label(),
            _ => None,
        }
    }

    /// The last upscaled picture, before the HUD: what a player's screenshot shows. None when none
    /// was upscaled. sRGB-encoded, without DLSS's light sharpening.
    pub fn temporal_picture(&self, width: u32, height: u32) -> Option<anyhow::Result<Vec<u8>>> {
        if self.temporal_failed {
            return None;
        }
        let d = self.temporal.as_ref().filter(|d| d.prev.is_some())?;
        let t = d.targets.as_ref().filter(|t| t.output == (width, height))?;
        Some(
            self.read_texture(&t.output_tex, wgpu::TextureAspect::All)
                .map(opaque),
        )
    }

    fn temporal_quality(&self) -> TemporalQuality {
        self.options
            .temporal
            .map_or_else(Default::default, |t| t.quality)
    }

    pub(crate) fn temporal_render_size(&mut self, full: (u32, u32)) -> (u32, u32) {
        let quality = self.temporal_quality();
        match self.temporal.as_mut().map(|t| &mut t.runtime) {
            Some(Runtime::Dlss(r)) => r.render_size(quality, full),
            Some(Runtime::MetalFx(r)) => r.render_size(quality, full),
            _ => fallback_render_size(quality, full),
        }
    }

    pub(crate) fn temporal_targets(&mut self, render: (u32, u32), output: (u32, u32)) {
        let Some(blit_buf) = self
            .temporal
            .as_ref()
            .filter(|d| {
                !d.targets
                    .as_ref()
                    .is_some_and(|t| t.render == render && t.output == output)
            })
            .map(|d| d.blit_buf.clone())
        else {
            return;
        };
        let tex = |label: &str,
                   (w, h): (u32, u32),
                   format: wgpu::TextureFormat,
                   usage: wgpu::TextureUsages| {
            self.device.tracked_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let targets = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        // The resource is plain UNORM, drawn through an sRGB view: cards that cast fully typed formats
        // would make an sRGB resource sRGB-typed, and FSR would read linear numbers, too dark.
        let color = self.device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("temporal scene"),
            size: wgpu::Extent3d {
                width: render.0,
                height: render.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format.remove_srgb_suffix(),
            usage: targets | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[self.format],
        });
        // (read back by the tests)
        let readable = if cfg!(test) {
            wgpu::TextureUsages::COPY_SRC
        } else {
            wgpu::TextureUsages::empty()
        };
        let motion = tex(
            "temporal motion vectors",
            render,
            TEMPORAL_MOTION_FORMAT,
            targets | readable,
        );
        let mask = tex(
            "temporal transparency mask",
            render,
            TEMPORAL_MASK_FORMAT,
            targets,
        );
        // (our own anti-aliasing draws into it: a storage texture is more than OpenGL has to give)
        let written = match self.temporal.as_ref().map(|d| &d.runtime) {
            Some(Runtime::Taa(_)) => wgpu::TextureUsages::empty(),
            _ => wgpu::TextureUsages::STORAGE_BINDING,
        };
        // Quality changes resize only the scene. The full-resolution storage texture is
        // still the right size and all writes to it are ordered on the same queue.
        let output_tex = self
            .temporal
            .as_ref()
            .and_then(|d| d.targets.as_ref())
            .filter(|t| t.output == output)
            .map(|t| t.output_tex.clone())
            .unwrap_or_else(|| {
                tex(
                    "temporal output",
                    output,
                    TEMPORAL_OUTPUT_FORMAT,
                    targets | written | wgpu::TextureUsages::COPY_SRC,
                )
            });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.format),
            ..Default::default()
        });
        let motion_view = motion.create_view(&Default::default());
        let mask_view = mask.create_view(&Default::default());
        let output_view = output_tex.create_view(&Default::default());
        let color_raw_view = color.create_view(&Default::default());
        let color_bg = self.picture_group(&color_view);
        let late_glass_bg = self.temporal_pipes.as_ref().map(|p| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("temporal late motion glass"),
                layout: &p.glass_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&mask_view),
                }],
            })
        });
        let output_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("temporal output"),
            layout: &self.scale.upscale_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: blit_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.tone.post_sampler),
                },
            ],
        });
        let d = self.temporal.as_mut().expect("temporal state");
        if let Some(old) = d.targets.take() {
            d.keep
                .push_back(vec![old.color, old.motion, old.mask, old.output_tex]);
        }
        d.prev = None;
        d.targets = Some(TemporalTargets {
            render,
            output,
            color,
            color_view,
            color_raw_view,
            color_bg,
            motion,
            motion_view,
            mask,
            mask_view,
            late_glass_bg,
            output_tex,
            output_view,
            output_bg,
        });
    }

    pub(crate) fn temporal_jitter(&mut self, scene: &Scene, f: &FrameCtx, vp_plain: Mat4) -> Mat4 {
        let (width, height, full_w, full_h, camera, ro) = (
            f.width,
            f.height,
            f.full_w,
            f.target.texture().height(),
            f.camera,
            f.ro,
        );
        let time = self.animation_time(f.lighting);
        let Some(pipes) = self.temporal_pipes.as_ref() else {
            return vp_plain;
        };
        let Some(d) = self.temporal.as_mut() else {
            return vp_plain;
        };
        d.frame += 1;
        let i = (d.frame % jitter_phases(width, full_w) as u64) as u32 + 1;
        let jitter = [halton(i, 2) - 0.5, halton(i, 3) - 0.5];
        let shift = Mat4::from_translation(Vec3::new(
            2.0 * jitter[0] / width as f32,
            -2.0 * jitter[1] / height as f32,
            0.0,
        ));
        let prev = d
            .prev
            .filter(|p| p.render == (width, height) && p.output == (full_w, full_h));
        let jumped = prev.is_some_and(|p| {
            (p.camera.position - camera.position).length() > 30.0
                || p.camera.forward().dot(camera.forward()) < 0.8
        });
        let (vp_prev, vp_prev_here) = match prev {
            Some(p) => (
                p.camera.view_proj(p.aspect, p.origin),
                p.camera.view_proj(p.aspect, ro),
            ),
            None => (vp_plain, vp_plain),
        };
        let origin_delta = prev.map_or(Vec3::ZERO, |p| (p.origin - ro).as_vec3());
        if let Some(GpuArray::Buffer(models)) = scene.model_buf.as_ref() {
            if d.prev_models
                .as_ref()
                .is_none_or(|(b, _)| b.size() < models.size())
            {
                let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("temporal last models"),
                    size: models.size(),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("temporal motion"),
                    layout: &pipes.motion_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: d.motion_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: buf.as_entire_binding(),
                        },
                    ],
                });
                d.prev_models = Some((buf, bg));
                d.prev_epoch = u64::MAX;
            }
        }
        let models_ok =
            prev.is_some() && d.prev_epoch == scene.model_epoch && d.prev_models.is_some();
        let mu = MotionUniform {
            vp: vp_plain.to_cols_array_2d(),
            vp_prev: vp_prev.to_cols_array_2d(),
            vp_prev_here: vp_prev_here.to_cols_array_2d(),
            vp_inv: vp_plain.inverse().to_cols_array_2d(),
            params: [
                width as f32,
                height as f32,
                if models_ok { 1.0 } else { 0.0 },
                d.prev_entries as f32,
            ],
            origin_delta: [
                origin_delta.x,
                origin_delta.y,
                origin_delta.z,
                MAX_FRAME_JUMP,
            ],
            time: [
                prev.map(|p| time - p.time)
                    .filter(|passed| (0.0..1.0).contains(passed))
                    .unwrap_or(0.0),
                0.0,
                0.0,
                0.0,
            ],
        };
        self.queue
            .write_buffer(&d.motion_buf, 0, bytemuck::bytes_of(&mu));
        self.temporal_pending = Some(TemporalFrame {
            vp: vp_plain,
            vp_prev_here,
            jitter,
            reset: prev.is_none() || jumped,
            aspect: f.aspect,
            dt: f.dt,
            time,
        });
        shift * vp_plain
    }

    /// Last commands of the scene encoder in an upscaled frame: the model matrices copied for the
    /// next frame's motion, and two empty passes so that the upscalers find their textures in the
    /// states they are told (render target, depth write).
    pub(crate) fn temporal_end_of_scene(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
    ) {
        let Some(d) = self.temporal.as_mut() else {
            return;
        };
        if let (Some(GpuArray::Buffer(models)), Some((prev, _))) =
            (scene.model_buf.as_ref(), d.prev_models.as_ref())
        {
            let bytes = (scene.uploaded_entries as u64 * 64)
                .min(models.size())
                .min(prev.size());
            if bytes > 0 {
                encoder.copy_buffer_to_buffer(models, 0, prev, 0, bytes);
            }
            d.prev_epoch = scene.model_epoch;
            d.prev_entries = (bytes / 64) as u32;
        }
        // (wgpu sees to the textures' states for a pass of its own)
        if matches!(d.runtime, Runtime::Taa(_)) {
            return;
        }
        let (Some(t), Some(ao)) = (d.targets.as_ref(), self.targets.ao.as_ref()) else {
            return;
        };
        let keep = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("temporal inputs"),
            color_attachments: &[
                keep(&t.color_view),
                keep(&t.motion_view),
                if d.uses_mask() {
                    keep(&t.mask_view)
                } else {
                    None
                },
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &ao.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("temporal output"),
            color_attachments: &[keep(&t.output_view)],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
    }

    pub(crate) fn temporal_present(&mut self, scene: &Scene, f: &FrameCtx, frame: TemporalFrame) {
        let (target, camera, ro) = (f.target, f.camera, f.ro);
        let render = (f.width, f.height);
        let full = (f.full_w, target.texture().height());
        let overlays = f.overlays.len();
        let quality = self.temporal_quality();
        let (Some(d), Some(ao)) = (self.temporal.as_mut(), self.targets.ao.as_ref()) else {
            return;
        };
        let Some(t) = d.targets.as_ref() else { return };
        let fov = camera.fov_deg.to_radians();
        let proj = Mat4::perspective_rh(fov, frame.aspect, camera.depth_far(), camera.near);
        let constants = FrameConstants {
            view_to_clip: sl_matrix(proj),
            clip_to_view: sl_matrix(proj.inverse()),
            clip_to_prev_clip: sl_matrix(frame.vp_prev_here * frame.vp.inverse()),
            prev_clip_to_clip: sl_matrix(frame.vp * frame.vp_prev_here.inverse()),
            jitter: frame.jitter,
            camera_pos: (camera.position - ro).as_vec3().to_array(),
            camera_up: camera.up().to_array(),
            camera_right: camera.right().to_array(),
            camera_fwd: camera.forward().to_array(),
            near: camera.near,
            far: camera.depth_far(),
            fov,
            aspect: frame.aspect,
            reset: frame.reset,
            frame_ms: frame.dt * 1000.0,
        };
        // (Windows' frame generation: the picture before the HUD is made before the upscaler
        // runs, which hands it to NVIDIA's too; a Mac's is made after it, below)
        #[cfg(windows)]
        let generate = self.frame_generation.clone().filter(|g| g.working());
        #[cfg(windows)]
        let hudless = generate.as_ref().map(|_| {
            if d.hudless
                .first()
                .is_none_or(|(h, _)| (h.width(), h.height()) != full)
            {
                d.hudless = (0..2)
                    .map(|_| hudless_target(&self.device, full, target.texture().format()))
                    .collect();
            }
            d.hudless[(d.frame % 2) as usize].clone()
        });
        #[cfg(not(windows))]
        let hudless: Option<(wgpu::Texture, wgpu::TextureView)> = None;
        let inputs = Inputs {
            color: &t.color,
            depth: &ao.depth_tex,
            motion: &t.motion,
            mask: &t.mask,
            output: &t.output_tex,
            hudless: hudless.as_ref().map(|(h, _)| h),
            render_size: render,
            output_size: full,
            views: [
                &t.color_raw_view,
                &ao.depth_view,
                &t.motion_view,
                &t.mask_view,
                &t.output_view,
            ],
        };
        let clock = std::time::Instant::now();
        let result = match &mut d.runtime {
            Runtime::Dlss(r) => r.evaluate(&self.queue, quality, &inputs, &constants),
            Runtime::Fsr(r) => r.upscale(&self.queue, &inputs, &constants),
            Runtime::MetalFx(r) => r.upscale(&self.queue, &inputs, &constants),
            Runtime::Taa(r) => r.resolve(&self.queue, &inputs, &constants),
        };
        let upscaled = clock.elapsed();
        let ok = match result {
            Ok(()) => true,
            Err(e) => {
                log::error!(
                    "upscaling stopped working ({e:#}); the picture is drawn without it from now on"
                );
                false
            }
        };
        d.keep.push_back(vec![
            t.color.clone(),
            ao.depth_tex.clone(),
            t.motion.clone(),
            t.mask.clone(),
            t.output_tex.clone(),
        ]);
        while d.keep.len() > 4 {
            d.keep.pop_front();
        }
        d.prev = Some(TemporalPrev {
            camera: *camera,
            aspect: frame.aspect,
            origin: ro,
            render,
            output: full,
            time: frame.time,
        });
        // (`upscale.wgsl`'s third mode: the upscalers return the sRGB-encoded numbers they were
        // given, and writing them to the sRGB window unconverted would encode them twice)
        let sharpen = match d.runtime {
            Runtime::Dlss(_) => self.options.dlss_sharpness.clamp(0.0, 1.0),
            Runtime::MetalFx(_) => METALFX_SHARPEN,
            Runtime::Taa(_) => TAA_SHARPEN,
            Runtime::Fsr(_) => 0.0,
        };
        self.queue.write_buffer(
            &d.blit_buf,
            0,
            bytemuck::cast_slice(&[
                full.0 as f32,
                full.1 as f32,
                sharpen,
                2.0,
                f.motion_blur,
                0.0,
                0.0,
                0.0,
            ]),
        );
        let bg = if ok { &t.output_bg } else { &t.color_bg };
        if !ok {
            // (the plain picture's bind group reads this buffer, which no upscaled frame writes)
            self.queue.write_buffer(
                &self.scale.upscale_buf,
                0,
                bytemuck::cast_slice(&[
                    render.0 as f32,
                    render.1 as f32,
                    0.0,
                    0.0,
                    f.motion_blur,
                    0.0,
                    0.0,
                    0.0,
                ]),
            );
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("temporal hud"),
            });
        // Frame generation: the same picture as the window's below the HUD, to the bit - it
        // tells the interface apart by what differs between the two. On Windows it was made
        // before the upscaler ran (NVIDIA's reads it there too); a Mac's is MetalFX's, which
        // takes the scaler's depth and motion, with this frame's picture and the last one's.
        #[cfg(not(target_os = "macos"))]
        let hud_view = hudless.as_ref().filter(|_| ok).map(|(_, view)| view);
        #[cfg(target_os = "macos")]
        let generation = self
            .frame_generation
            .clone()
            .filter(|g| ok && g.working() && matches!(d.runtime, Runtime::MetalFx(_)));
        #[cfg(target_os = "macos")]
        let hudless = generation.as_ref().map(|_| {
            if d.hudless
                .first()
                .is_none_or(|(h, _)| (h.width(), h.height()) != full)
            {
                d.hudless = (0..2)
                    .map(|_| hudless_target(&self.device, full, self.format))
                    .collect();
                d.hudless_frame = None;
            }
            let last = d
                .hudless_frame
                .filter(|at| at + 1 == d.frame)
                .map(|_| d.hudless[((d.frame + 1) % 2) as usize].0.clone());
            d.hudless_frame = Some(d.frame);
            (d.hudless[(d.frame % 2) as usize].clone(), last)
        });
        #[cfg(target_os = "macos")]
        let hud_view = hudless.as_ref().map(|((_, view), _)| view);
        if let Some(view) = hud_view {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame generation hudless"),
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
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.scale.upscale_pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("temporal hud"),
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
            pass.set_pipeline(&self.scale.upscale_pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
            if overlays > 0 {
                pass.set_pipeline(&self.overlay_pipeline_1x);
                for k in 0..overlays {
                    if let Some((_, _, bg, _)) = scene.overlay_res.get(k) {
                        pass.set_bind_group(0, bg, &[]);
                        pass.draw(0..6, 0..1);
                    }
                }
            }
        }
        self.queue.submit(Some(encoder.finish()));
        let hud_done = clock.elapsed();
        #[cfg(windows)]
        if let (Some(g), Some((h, _))) = (generate.filter(|_| ok), hudless.as_ref()) {
            g.prepare(&ao.depth_tex, &t.motion, h, render, &constants);
        }
        #[cfg(target_os = "macos")]
        if let (Some(g), Some(((picture, _), last_picture))) = (generation, hudless) {
            let scaler = match &d.runtime {
                Runtime::MetalFx(r) => r.scaler(),
                _ => None,
            };
            g.prepare(GenerationInputs {
                picture,
                last_picture,
                depth: ao.depth_tex.clone(),
                motion: t.motion.clone(),
                render_size: render,
                output_size: full,
                jitter: frame.jitter,
                near: camera.near,
                far: camera.depth_far(),
                fov,
                aspect: frame.aspect,
                seconds: frame.dt,
                cut: frame.reset,
                scaler,
            });
        }
        if self.profiling {
            let mut stats = self.stats.borrow_mut();
            *stats.entry("upscale").or_default() += upscaled.as_secs_f64();
            *stats.entry("upscale hud").or_default() += (hud_done - upscaled).as_secs_f64();
            if self.frame_generation.is_some() {
                *stats.entry("frame generation").or_default() +=
                    (clock.elapsed() - hud_done).as_secs_f64();
            }
        }
        if !ok {
            self.temporal_failed = true;
        }
    }
}
