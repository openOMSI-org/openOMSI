//! Enhanced, *Glow of lights*: how much of each lamp's corona the eye sees, worked out on
//! the GPU from the window's depth prepass (`glare_sight.wgsl`) before the main pass, one
//! texel a corona. The corona shader draws a lamp's glare over the picture by it.
//!
//! The glare quad is many times the lamp's sprite. Depth-tested as a flat quad standing in
//! the air it was cut by every wall it reached into, along the line where the wall passed
//! through the quad's plane: by a facade beside a street lamp, a bright slab with a hard
//! diagonal edge (0.3.59, where the quad was moved towards the eye by its whole radius).
//! A glare is the eye's and the lens's: whether the lamp itself is in sight decides it.

use crate::pipelines::common::*;
use crate::*;

/// The texels a row of the sight texture holds (`ROW` in glare_sight.wgsl and
/// `GLARE_SIGHT_ROW` in corona.wgsl).
pub(crate) const GLARE_SIGHT_ROW: u32 = 1024;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlareSightUniform {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
}

#[cfg(test)]
pub(crate) const GLARE_SIGHT_UNIFORM_SIZE: usize = std::mem::size_of::<GlareSightUniform>();

/// Whether the device can run the test: it reads the coronas as a storage buffer.
pub(crate) fn glare_sight_supported() -> bool {
    !basic_pipelines() && !gl_backend() && !omsi_cfg::flags::OMSI_NO_LAMP_SIGHT.is_set()
}

pub(crate) struct GlareSight {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    /// The sight texture, its row capacity, and the cached group 2 bind group for coronas.
    target: Option<(wgpu::TextureView, u32, wgpu::BindGroup)>,
    /// Cached bind group for the sight pass itself, keyed by `(depth, coronas, cut)`.
    test_bg: Option<(
        wgpu::TextureView,
        wgpu::Buffer,
        wgpu::TextureView,
        wgpu::BindGroup,
    )>,
    /// The corona pipelines' group 2 pointing at this frame's sight, while it is the
    /// window's picture's (None: the stand-in is bound, and the glare keeps its depth test).
    pub(crate) group: Option<wgpu::BindGroup>,
}

impl GlareSight {
    pub(crate) fn new(device: &wgpu::Device, leave_out_enhanced: bool) -> Option<GlareSight> {
        if leave_out_enhanced || !glare_sight_supported() {
            return None;
        }
        optional_pipeline(device, "the glare sight", || GlareSight::build(device))
    }

    fn build(device: &wgpu::Device) -> GlareSight {
        let module = compile_shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("glare sight"),
                source: wgpu::ShaderSource::Wgsl(
                    crate::shaders::hot_wgsl(
                        include_str!("../glare_sight.wgsl"),
                        "glare_sight.wgsl",
                    )
                    .into(),
                ),
            },
        );
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glare sight test"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                texture_entry(
                    1,
                    wgpu::TextureSampleType::Depth,
                    wgpu::TextureViewDimension::D2,
                ),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(
                    3,
                    wgpu::TextureSampleType::Depth,
                    wgpu::TextureViewDimension::D2,
                ),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glare sight"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let targets = [target(wgpu::TextureFormat::R8Unorm, None)];
        let pipeline =
            no_vertex_pipeline("glare sight", &pl, &module, "fs_sight", &targets).create(device);
        GlareSight {
            pipeline,
            layout,
            uniform: uniform_buffer(
                device,
                "glare sight",
                std::mem::size_of::<GlareSightUniform>() as u64,
            ),
            target: None,
            test_bg: None,
            group: None,
        }
    }

    /// Forgets the last frame's sight: until `encode` runs for the window's picture again
    /// the coronas are drawn with the stand-in.
    pub(crate) fn reset(&mut self) {
        self.group = None;
    }

    /// Tests the frame's `count` coronas in `coronas` against `depth` (the window's depth
    /// prepass) and `cut` (what it left out), and points `group` at the result.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        corona_layout: &wgpu::BindGroupLayout,
        [depth, cut]: [&wgpu::TextureView; 2],
        coronas: &wgpu::Buffer,
        count: u32,
        view_proj: Mat4,
        eye: Vec3,
        timers: &mut crate::passes::PassTimers,
    ) {
        self.group = None;
        if count == 0 || !coronas.usage().contains(wgpu::BufferUsages::STORAGE) {
            return;
        }
        let rows = count.div_ceil(GLARE_SIGHT_ROW);
        if self.target.as_ref().is_none_or(|t| t.1 < rows) {
            // (room for some more, so that a few more coronas do not make it anew)
            let room = (rows + rows / 4 + 1).min(device.limits().max_texture_dimension_2d);
            if room < rows {
                return;
            }
            let texture = device.tracked_texture(&wgpu::TextureDescriptor {
                label: Some("glare sight"),
                size: wgpu::Extent3d {
                    width: GLARE_SIGHT_ROW,
                    height: room,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let corona_bg =
                crate::pipelines::coronas::glare_sight_group(device, corona_layout, &view);
            self.target = Some((view, room, corona_bg));
        }
        let Some((view, _, corona_bg)) = self.target.as_ref() else {
            return;
        };
        let u = GlareSightUniform {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            eye: [eye.x, eye.y, eye.z, count as f32],
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
        if self
            .test_bg
            .as_ref()
            .is_none_or(|(d, c, t, _)| d != depth || c != coronas || t != cut)
        {
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glare sight test"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: coronas.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(cut),
                    },
                ],
            });
            self.test_bg = Some((depth.clone(), coronas.clone(), cut.clone(), bg));
        }
        let bg = &self.test_bg.as_ref().unwrap().3;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glare sight"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: crate::gpu::pass_timer(
                    timers.set.as_ref(),
                    &mut timers.timed,
                    "glare sight",
                ),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bg, &[]);
            // (only the rows that hold this frame's coronas)
            pass.set_scissor_rect(0, 0, GLARE_SIGHT_ROW, rows);
            pass.draw(0..3, 0..1);
        }
        self.group = Some(corona_bg.clone());
    }
}

impl Renderer {
    /// The glare's sight for the window's picture, after its depth prepass (only with
    /// *Glow of lights*, which alone draws a glare quad); any other picture keeps the
    /// stand-in, the headset's eyes and the triple screens too: only the first of them leads,
    /// and its glares would not match the others' (#5048).
    pub(crate) fn encode_glare_sight(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &crate::passes::FrameCtx,
        cut: Option<&wgpu::TextureView>,
        vp_mat: Mat4,
        timers: &mut crate::passes::PassTimers,
    ) {
        if !f.lead_view {
            return;
        }
        let lost = self.device_lost().is_some();
        let Some(g) = self.tone.glare_sight.as_mut() else {
            return;
        };
        g.reset();
        if lost
            || !f.enhanced
            || !f.prepass_on
            || !self.options.light_glow
            || f.projection.is_some()
        {
            return;
        }
        if let (Some(ao), Some(cb)) = (self.targets.ao.as_ref(), scene.corona_buf.as_ref()) {
            g.encode(
                &self.device,
                &self.queue,
                encoder,
                &self.lights.glare_sight_layout,
                [&ao.depth_view, cut.unwrap_or(&ao.depth_view)],
                cb,
                scene.corona_count,
                vp_mat,
                f.cam_rel,
                timers,
            );
        }
    }
}
