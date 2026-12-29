//! Enhanced graphics: the volumetric fog (volumetric_fog.wgsl, the settings'
//! `volumetric_fog`). The air between the camera and the depth prepass is marched at a
//! quarter of the size each frame, blended into the frames before, and exchanged over the
//! full picture for the analytic air the main pass laid on. Off - or in Vanilla, or where the
//! pipelines could not be made - the main pass's analytic fog is all there is, as before.

use crate::passes::{FrameCtx, PassTimers};
use crate::pipelines::common::*;
use crate::*;

/// The side of the density noise's tiling cube (texels).
const NOISE_SIZE: u32 = 64;
/// The noise's span in the world (m) - the shader's `VF_BANKS` and `VF_EDDIES`: the
/// offsets are passed within these periods (a float of the world's coordinates far from
/// the map's origin would not keep the fog still).
const BANKS: [f64; 3] = [260.0, 260.0, 70.0];
const EDDIES: [f64; 3] = [52.0, 52.0, 26.0];
/// Steps along a ray: the settings' cloud quality (`Lighting::low_clouds`) halves them.
const STEPS: f32 = 16.0;
const STEPS_LOW: f32 = 8.0;
/// The picture's pixels one marched ray stands for, a side - the shader's `VF_CELL`.
const CELL: u32 = 4;
/// How far the air is marched (m): past it the analytic fog goes on. Through a broken sky
/// the sun's beams are followed farther (they stand kilometres long under the clouds).
const REACH: f32 = 1200.0;
const REACH_GAPS: f32 = 3000.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct VolFogUniform {
    pub(crate) inv_view_proj: [[f32; 4]; 4],
    pub(crate) prev_view_proj: [[f32; 4]; 4],
    pub(crate) size: [f32; 4],
    pub(crate) march: [f32; 4],
    pub(crate) prev_cam: [f32; 4],
    pub(crate) detail: [f32; 4],
}

/// The quarter-size results of one picture size: each frame marches into one pair and reads
/// the other (the last frame's), and the composite reads the one just marched.
struct Targets {
    size: (u32, u32),
    depth: wgpu::Texture,
    air: [wgpu::TextureView; 2],
    dist: [wgpu::TextureView; 2],
    march: [wgpu::BindGroup; 2],
    composite: [wgpu::BindGroup; 2],
}

/// What the next frame follows its history by.
#[derive(Clone, Copy)]
struct Last {
    view_proj: Mat4,
    ro: DVec3,
    cam_rel: Vec3,
    exposure: f32,
    size: (u32, u32),
}

pub(crate) struct VolFog {
    layout: wgpu::BindGroupLayout,
    buf: wgpu::Buffer,
    march: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    /// (group 1, which these entry points leave unread: an empty one)
    empty: wgpu::BindGroup,
    noise: wgpu::TextureView,
    sampler: wgpu::Sampler,
    targets: Option<Targets>,
    frame: u32,
    /// Whether this frame's air was marched (then it goes over the picture).
    marched: bool,
    last: Option<Last>,
    /// How far the wind has carried the banks and the eddies since the start (m, world).
    drift: [DVec3; 2],
}

/// The shader module: the lamps-in-the-fog module (its camera, its shadow look-ups and
/// enhanced_common.wgsl) with the volumetric fog's entry points added.
pub(crate) fn shader_source() -> String {
    format!(
        "{}\n{}",
        fog_lamps_shader_source(),
        crate::shaders::hot_wgsl(include_str!("volumetric_fog.wgsl"), "volumetric_fog.wgsl")
    )
}

impl VolFog {
    /// The pipelines and the noise; `None` where the lamps-in-the-fog pass cannot be made
    /// either (OpenGL, no storage buffers) or the driver fails on them.
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera_layout: &wgpu::BindGroupLayout,
        hdr_format: wgpu::TextureFormat,
        gl: bool,
    ) -> Option<VolFog> {
        if gl || array_path().no_storage() || basic_pipelines() {
            return None;
        }
        optional_pipeline(device, "the volumetric fog", || {
            log::info!("renderer: compiling the volumetric fog shaders");
            let module = compile_shader(
                device,
                wgpu::ShaderModuleDescriptor {
                    label: Some("volumetric fog"),
                    source: wgpu::ShaderSource::Wgsl(shader_source().into()),
                },
            );
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("volumetric fog"),
                entries: &[
                    uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                    texture_entry(
                        1,
                        wgpu::TextureSampleType::Depth,
                        wgpu::TextureViewDimension::D2,
                    ),
                    texture_entry(
                        2,
                        wgpu::TextureSampleType::Float { filterable: true },
                        wgpu::TextureViewDimension::D2,
                    ),
                    texture_entry(
                        3,
                        wgpu::TextureSampleType::Float { filterable: true },
                        wgpu::TextureViewDimension::D2,
                    ),
                    texture_entry(
                        4,
                        wgpu::TextureSampleType::Float { filterable: true },
                        wgpu::TextureViewDimension::D3,
                    ),
                    sampler_entry(5),
                ],
            });
            // (group 1 is the lamps-in-the-fog pass's, which these entry points do not read:
            // an empty group stands in for it)
            let none = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("volumetric fog (empty)"),
                entries: &[],
            });
            let empty = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("volumetric fog (empty)"),
                layout: &none,
                entries: &[],
            });
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("volumetric fog"),
                bind_group_layouts: &[Some(camera_layout), Some(&none), Some(&layout)],
                immediate_size: 0,
            });
            let march_targets = [
                target(wgpu::TextureFormat::Rgba16Float, None),
                target(wgpu::TextureFormat::R16Float, None),
            ];
            let march = no_vertex_pipeline(
                "volumetric fog march",
                &pl,
                &module,
                "fs_vol_march",
                &march_targets,
            )
            .vs("vs_vol_fog")
            .create(device);
            // the picture times the source's alpha, plus the source: the analytic air the
            // picture holds exchanged for the marched one
            let exchange = wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::SrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            };
            let composite = no_vertex_pipeline(
                "volumetric fog composite",
                &pl,
                &module,
                "fs_vol_composite",
                &[target(hdr_format, Some(exchange))],
            )
            .vs("vs_vol_over")
            .depth(depth_test(wgpu::CompareFunction::Greater))
            .create(device);
            let noise = noise_texture(device, queue);
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("volumetric fog noise"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let buf = uniform_buffer(
                device,
                "volumetric fog params",
                std::mem::size_of::<VolFogUniform>() as u64,
            );
            VolFog {
                layout,
                buf,
                march,
                composite,
                empty,
                noise,
                sampler,
                targets: None,
                frame: 0,
                marched: false,
                last: None,
                drift: [DVec3::ZERO; 2],
            }
        })
    }

    /// The quarter-size targets and bind groups for this picture size and depth prepass.
    fn ensure_targets(
        &mut self,
        device: &wgpu::Device,
        w: u32,
        h: u32,
        depth: &wgpu::Texture,
        depth_view: &wgpu::TextureView,
    ) {
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.size == (w, h) && t.depth == *depth)
        {
            return;
        }
        let small = wgpu::Extent3d {
            width: w.div_ceil(CELL),
            height: h.div_ceil(CELL),
            depth_or_array_layers: 1,
        };
        let make = |label: &str, format: wgpu::TextureFormat| {
            device
                .tracked_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: small,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let air = [
            make("volumetric fog", wgpu::TextureFormat::Rgba16Float),
            make("volumetric fog", wgpu::TextureFormat::Rgba16Float),
        ];
        let dist = [
            make("volumetric fog distance", wgpu::TextureFormat::R16Float),
            make("volumetric fog distance", wgpu::TextureFormat::R16Float),
        ];
        let bg = |k: usize| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("volumetric fog"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&air[k]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&dist[k]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&self.noise),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            })
        };
        // (the march into k reads the other pair; the composite reads k)
        let march = [bg(1), bg(0)];
        let composite = [bg(0), bg(1)];
        self.targets = Some(Targets {
            size: (w, h),
            depth: depth.clone(),
            air,
            dist,
            march,
            composite,
        });
        self.last = None;
    }
}

impl Renderer {
    /// Whether this frame's picture gets the volumetric fog in place of the analytic one:
    /// the option, the pipelines and the Enhanced picture (`enh.vol_fog.x`).
    pub(crate) fn vol_fog_enabled(&self, lighting: &Lighting) -> bool {
        self.options.volumetric_fog
            && lighting.enhanced
            && !lighting.plain
            && self.lights.vol_fog.is_some()
    }

    /// The air of this frame marched into the small picture, before the main pass: it wants the
    /// prepass's depth and the shadow maps only, and after the main pass it held up what follows.
    pub(crate) fn encode_vol_march(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        vp_mat: Mat4,
        timers: &mut PassTimers,
    ) {
        // (a mirror has none, and drawing it leaves the window's history alone)
        if !f.with_overlays {
            return;
        }
        // Drawn wherever the camera looks while there is anything to show of it (`shown`): by
        // the sun's shafts alone it came and went as the camera turned.
        // (asked before the pass is taken out: `vol_fog_enabled` looks whether it is there)
        let wanted = self.vol_fog_enabled(f.lighting)
            && f.enhanced
            && f.prepass_on
            && f.masked_frame
            && self.tone.enh_last.vol_fog2[3] > 0.0;
        let Some(mut vf) = self.lights.vol_fog.take() else {
            return;
        };
        vf.marched = wanted && self.record_vol_march(&mut vf, encoder, scene, f, vp_mat, timers);
        if !vf.marched {
            vf.last = None;
            vf.targets = None;
        }
        self.lights.vol_fog = Some(vf);
    }

    #[allow(clippy::too_many_arguments)]
    fn record_vol_march(
        &self,
        vf: &mut VolFog,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        vp_mat: Mat4,
        timers: &mut PassTimers,
    ) -> bool {
        let (Some(ao), Some(cam_bg)) = (self.targets.ao.as_ref(), scene.camera_bind_group.as_ref())
        else {
            return false;
        };
        let (w, h) = (f.width, f.height);
        if (ao.depth_tex.width(), ao.depth_tex.height()) != (w, h) {
            return false;
        }
        vf.ensure_targets(&self.device, w, h, &ao.depth_tex, &ao.depth_view);
        let exposure = self.tone.enh_last.exposure[0].max(1e-12);
        let cam_rel = f.cam_rel;
        // the last frame's camera taken to this frame's render origin
        let last = vf
            .last
            .filter(|l| l.size == (w, h) && !f.xr_view && f.dt < 1.0);
        let (prev_vp, prev_cam, ratio) = match last {
            Some(l) => (
                l.view_proj * Mat4::from_translation((f.ro - l.ro).as_vec3()),
                l.cam_rel + (l.ro - f.ro).as_vec3(),
                exposure / l.exposure.max(1e-12),
            ),
            None => (vp_mat, cam_rel, 1.0),
        };
        vf.frame = vf.frame.wrapping_add(1);
        let k = (vf.frame & 1) as usize;
        // (the block's pixels in a scattered order: 7 and 16 share no factor)
        let sub = (vf.frame % (CELL * CELL) * 7 % (CELL * CELL)) as f32;
        let detail = wrapped(f.ro - vf.drift[1], EDDIES);
        let inv = vp_mat.inverse();
        // (aboard, the cab's air is clear: its pixels fail the composite's depth test)
        let aboard = (f.lighting.inside.as_ref())
            .is_some_and(|bus| crate::point_in_vehicle_box(f.camera.position, bus));
        let ahead = (inv.project_point3(Vec3::new(0.0, 0.0, 0.5)) - cam_rel).normalize_or_zero();
        let from = vp_mat.project_point3(cam_rel + ahead * if aboard { 2.0 } else { 0.3 });
        let u = VolFogUniform {
            inv_view_proj: inv.to_cols_array_2d(),
            prev_view_proj: prev_vp.to_cols_array_2d(),
            size: [
                w as f32,
                h as f32,
                w.div_ceil(CELL) as f32,
                h.div_ceil(CELL) as f32,
            ],
            march: [
                // (a thick fog is marched over a short way: half the steps are as dense)
                if f.lighting.low_clouds || self.tone.enh_last.vol_fog[2] < 400.0 {
                    STEPS_LOW
                } else {
                    STEPS
                },
                (vf.frame as f32 * 0.618_034).fract(),
                if last.is_some() { 1.0 } else { 0.0 },
                ratio,
            ],
            prev_cam: [prev_cam.x, prev_cam.y, prev_cam.z, sub],
            detail: [detail.x, detail.y, detail.z, from.z.clamp(0.0, 1.0)],
        };
        self.queue.write_buffer(&vf.buf, 0, bytemuck::bytes_of(&u));
        let t = vf.targets.as_ref().unwrap();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("volumetric fog march"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.air[k],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.dist[k],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: None,
                timestamp_writes: pass_timer(
                    timers.set.as_ref(),
                    &mut timers.timed,
                    "volumetric fog",
                ),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&vf.march);
            pass.set_bind_group(0, cam_bg, &[]);
            pass.set_bind_group(1, &vf.empty, &[]);
            pass.set_bind_group(2, &t.march[k], &[]);
            pass.draw(0..3, 0..1);
        }
        vf.last = Some(Last {
            view_proj: vp_mat,
            ro: f.ro,
            cam_rel,
            exposure,
            size: (w, h),
        });
        true
    }

    /// The marched air over this frame's picture `view`, before the lamps' light in the air is
    /// added to it (`encode_fog_lamps`).
    pub(crate) fn encode_vol_composite(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        view: &wgpu::TextureView,
    ) {
        let (Some(vf), Some(ao), Some(cam_bg)) = (
            self.lights.vol_fog.as_ref().filter(|v| v.marched),
            self.targets.ao.as_ref(),
            scene.camera_bind_group.as_ref(),
        ) else {
            return;
        };
        let Some(t) = vf.targets.as_ref() else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("volumetric fog composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            // (read only: the shader reads it as well)
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &ao.depth_view,
                depth_ops: None,
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&vf.composite);
        pass.set_bind_group(0, cam_bg, &[]);
        pass.set_bind_group(1, &vf.empty, &[]);
        pass.set_bind_group(2, &t.composite[(vf.frame & 1) as usize], &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The enhanced uniform's slots (enhanced_common.wgsl `vol_fog`, `vol_fog2`) for the volumetric
/// fog `vf` (`None`: off this frame), and the wind's drift of the fog carried on by `dt`: x 1
/// with the volumetric fog on, y how much the fog thickens and thins in banks (0 even), z how
/// far the air is marched (m); xyz of the second the banks' offset in the noise (m, within its
/// period), w how much of it all is shown (`shown`).
pub(crate) fn slots(
    vf: Option<&mut VolFog>,
    lighting: &Lighting,
    ro: DVec3,
    weather_fog: f32,
    dt: f32,
    cloud_shadows: bool,
) -> ([f32; 4], [f32; 4]) {
    let Some(vf) = vf else {
        return ([0.0; 4], [0.0; 4]);
    };
    // The banks go with the wind; in a calm they still creep (a radiation fog is never
    // quite still), and the small eddies run a little faster and rise and sink as they go.
    let wind = lighting.wind.as_dvec3();
    let calm = DVec3::new(0.35, 0.2, 0.0);
    let dt = dt.clamp(0.0, 0.5) as f64;
    vf.drift[0] += (wind + calm) * dt;
    vf.drift[1] += (wind * 1.4 + calm + DVec3::new(0.0, 0.0, 0.12)) * dt;
    let banks = wrapped(ro - vf.drift[0], BANKS);
    // the droplets' share of the weather's extinction: a mist or a fog lies in banks, the
    // haze of rain or falling snow is even
    let rain = if lighting.rain > 0.0 && lighting.snowfall <= 0.0 {
        2.3 / (2500.0 - 1800.0 * lighting.rain.clamp(0.0, 1.0))
    } else {
        0.0
    };
    let snow = snowfall_extinction(lighting.snowfall);
    let droplets = if weather_fog > 0.0 {
        ((weather_fog - rain - snow) / weather_fog).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let reach = march_reach(weather_fog, lighting.cloud_density > 0.0 && cloud_shadows);
    // (the haze is lost in a thick fog of the weather's own: none to march there)
    let haze = ground_haze(lighting) * (1.0 - weather_fog / HAZE_FOG_OUT).clamp(0.0, 1.0);
    (
        [1.0, 0.85 * droplets, reach, haze],
        [
            banks.x,
            banks.y,
            banks.z,
            shown(haze, weather_fog * droplets),
        ],
    )
}

/// How much of the marched air is shown in place of the analytic one (0: none, and it is not
/// marched): all of it in a mist or a low sun's haze, none in the thin even air of a fair day,
/// of rain or of snow, where the two look alike. It fades between, so nothing pops.
pub(crate) fn shown(haze: f32, mist: f32) -> f32 {
    crate::atmosphere::smoothstep(0.0012, 0.003, mist).max((haze / 0.0006).min(1.0))
}

/// The low haze over the ground the volumetric fog marches besides the weather's own fog
/// (1/m at the ground, thinning over some 40 m - volumetric_fog.wgsl `HAZE_HEIGHT`): the
/// moisture and dust of the lowest air, thickest round sunrise and sunset (dew and the
/// evening's cooling), swept away by wind and washed out by rain. It is what shows the
/// sun's shafts through the crowns and between the houses on a clear morning, a low sun's
/// beams through a street's trees - the weather's fog alone is zero then, and the air was as
/// clear as a vacuum to them. None under a high sun, where it only greyed the picture, nor in
/// the dark, where nothing lights it: the clear day and the clear night cost no march.
pub(crate) fn ground_haze(lighting: &Lighting) -> f32 {
    let alt = lighting
        .sun_dir
        .normalize_or_zero()
        .z
        .clamp(-1.0, 1.0)
        .asin()
        .to_degrees();
    let low_sun = (-((alt - 3.0) / 10.0).powi(2)).exp();
    let day = crate::atmosphere::smoothstep(-10.0, -2.0, alt);
    let wind = lighting.wind.truncate().length();
    let swept = 1.0 / (1.0 + wind / 5.0);
    let washed = 1.0 - 0.6 * lighting.rain.clamp(0.0, 1.0);
    (HAZE_LOW_SUN * low_sun * day * swept * washed - HAZE_UNSEEN).max(0.0)
}

/// The ground haze's density round a low sun, and what is too thin to see (1/m).
const HAZE_LOW_SUN: f32 = 0.0035;
const HAZE_UNSEEN: f32 = 0.0004;
/// The weather's fog (1/m) at which the ground haze is gone in it.
const HAZE_FOG_OUT: f32 = 0.004;

/// How far the air is marched (m): in a thick fog only as far as anything shows through it
/// (all the steps where they are seen), in clear air or a mist as far as `REACH`, under a
/// broken sky whose beams are drawn as far as `REACH_GAPS`.
pub(crate) fn march_reach(weather_fog: f32, gaps: bool) -> f32 {
    let most = if gaps { REACH_GAPS } else { REACH };
    if weather_fog > 1e-5 {
        (6.0 / weather_fog).clamp(220.0, most)
    } else {
        most
    }
}

/// `p` within the noise's periods (each axis in [0, period)).
fn wrapped(p: DVec3, period: [f64; 3]) -> Vec3 {
    Vec3::new(
        p.x.rem_euclid(period[0]) as f32,
        p.y.rem_euclid(period[1]) as f32,
        p.z.rem_euclid(period[2]) as f32,
    )
}

/// The fog's density noise: a cube of `NOISE_SIZE` texels that tiles on every side, a sum of
/// three octaves of smooth value noise, its values spread over 0..1.
fn density_noise() -> Vec<u8> {
    let n = NOISE_SIZE as usize;
    let hash = |x: u32, y: u32, z: u32, seed: u32| {
        let mut h = x.wrapping_mul(0x8da6_b343)
            ^ y.wrapping_mul(0xd816_3841)
            ^ z.wrapping_mul(0xcb1a_b31f)
            ^ seed.wrapping_mul(0x9e37_79b9);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297a_2d39);
        h ^= h >> 15;
        (h & 0xffff) as f32 / 65535.0
    };
    let smooth = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    // (cells per side of each octave: the noise wraps at every one of them)
    let octaves = [(4u32, 0.55f32, 1u32), (8, 0.3, 2), (16, 0.15, 3)];
    let mut v = vec![0.0f32; n * n * n];
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let mut sum = 0.0;
                for &(cells, weight, seed) in &octaves {
                    let s = cells as f32 / n as f32;
                    let (fx, fy, fz) = (x as f32 * s, y as f32 * s, z as f32 * s);
                    let (ix, iy, iz) = (fx.floor() as u32, fy.floor() as u32, fz.floor() as u32);
                    let (tx, ty, tz) = (smooth(fx.fract()), smooth(fy.fract()), smooth(fz.fract()));
                    let at = |dx: u32, dy: u32, dz: u32| {
                        hash(
                            (ix + dx) % cells,
                            (iy + dy) % cells,
                            (iz + dz) % cells,
                            seed,
                        )
                    };
                    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
                    let x0 = lerp(
                        lerp(at(0, 0, 0), at(1, 0, 0), tx),
                        lerp(at(0, 1, 0), at(1, 1, 0), tx),
                        ty,
                    );
                    let x1 = lerp(
                        lerp(at(0, 0, 1), at(1, 0, 1), tx),
                        lerp(at(0, 1, 1), at(1, 1, 1), tx),
                        ty,
                    );
                    sum += weight * lerp(x0, x1, tz);
                }
                v[(z * n + y) * n + x] = sum;
            }
        }
    }
    let (lo, hi) = v
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
    v.iter()
        .map(|&x| (((x - lo) / (hi - lo).max(1e-6)) * 255.0).round() as u8)
        .collect()
}

fn noise_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: NOISE_SIZE,
        height: NOISE_SIZE,
        depth_or_array_layers: NOISE_SIZE,
    };
    let tex = device.tracked_texture(&wgpu::TextureDescriptor {
        label: Some("volumetric fog noise"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &density_noise(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(NOISE_SIZE),
            rows_per_image: Some(NOISE_SIZE),
        },
        size,
    );
    tex.create_view(&Default::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_density_noise_tiles_and_spans_its_range() {
        let v = density_noise();
        let n = NOISE_SIZE as usize;
        assert_eq!(v.len(), n * n * n);
        assert_eq!(
            (*v.iter().min().unwrap(), *v.iter().max().unwrap()),
            (0, 255)
        );
        // (the last texel and the first of the next tile differ as little as neighbours do)
        let at = |x: usize, y: usize, z: usize| v[(z * n + y) * n + x] as i32;
        let mut worst = 0;
        for a in 0..n {
            for b in 0..n {
                worst = worst
                    .max((at(n - 1, a, b) - at(0, a, b)).abs())
                    .max((at(a, n - 1, b) - at(a, 0, b)).abs())
                    .max((at(a, b, n - 1) - at(a, b, 0)).abs());
            }
        }
        assert!(worst < 40, "seam of {worst}");
        let mean = v.iter().map(|&x| x as f64).sum::<f64>() / v.len() as f64;
        assert!((mean - 127.5).abs() < 40.0, "mean {mean}");
    }

    #[test]
    fn the_march_reaches_as_far_as_the_fog_lets_anything_show() {
        assert_eq!(march_reach(0.0, false), REACH);
        assert_eq!(march_reach(0.0, true), REACH_GAPS);
        // a fog of 100 m visibility: its first couple of hundred metres
        assert_eq!(march_reach(0.03, false), 220.0);
        assert!((march_reach(0.01, false) - 600.0).abs() < 1.0);
    }

    #[test]
    fn the_offsets_stay_within_their_periods() {
        let w = wrapped(DVec3::new(-1.0, 123_456.7, 70.0), BANKS);
        assert!((w.x - 259.0).abs() < 1e-3 && w.y >= 0.0 && w.y < 260.0 && w.z.abs() < 1e-3);
    }
}
