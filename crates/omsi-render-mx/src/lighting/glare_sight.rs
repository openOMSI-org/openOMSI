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

/// Whether the device can run the test: it reads the coronas as a storage buffer.
pub(crate) fn glare_sight_supported() -> bool {
    !basic_pipelines() && !gl_backend() && !omsi_cfg::flags::OMSI_NO_LAMP_SIGHT.is_set()
}

/// glare_sight.wgsl, its group read from the heap.
pub(crate) static GLARE_SIGHT: HeapModule = HeapModule::new(|| {
    crate::shaders::hot_wgsl(include_str!("../glare_sight.wgsl"), "glare_sight.wgsl").to_string()
});

pub(crate) struct GlareSight {
    pipeline: mx::RenderPipeline,
    uniform: mx::Buffer,
    /// The sight texture and the rows it has room for.
    target: Option<(mx::TextureView, u32)>,
    /// The corona pipelines' group 2 pointing at this frame's sight, while it is the
    /// window's picture's (None: the stand-in is set, and the glare keeps its depth test).
    pub(crate) group: Option<HeapGroup>,
}

impl GlareSight {
    pub(crate) fn new(device: &mx::Device, leave_out_enhanced: bool) -> Option<GlareSight> {
        if leave_out_enhanced || !glare_sight_supported() {
            return None;
        }
        optional_pipeline(device, "the glare sight", || GlareSight::build(device))
    }

    fn build(device: &mx::Device) -> GlareSight {
        let module = compile_shader(
            device,
            mx::ShaderModuleDescriptor {
                label: Some("glare sight"),
                source: &GLARE_SIGHT.wgsl(),
            },
        );
        let targets = [target(mx::TextureFormat::R8Unorm, None)];
        let pipeline =
            no_vertex_pipeline("glare sight", &module, "fs_sight", &targets).create(device);
        GlareSight {
            pipeline,
            uniform: uniform_buffer(
                device,
                "glare sight",
                std::mem::size_of::<GlareSightUniform>() as u64,
            ),
            target: None,
            group: None,
        }
    }

    /// Forgets the last frame's sight: until `encode` runs for the window's picture again
    /// the coronas are drawn with the stand-in.
    pub(crate) fn reset(&mut self) {
        self.group = None;
    }

    /// Tests the frame's `count` coronas in `coronas` against `depth` (the window's depth
    /// prepass) and points `group` at the result.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode(
        &mut self,
        device: &mx::Device,
        queue: &mx::Queue,
        encoder: &mut mx::CommandEncoder,
        corona_layout: &crate::shaders::HeapLayout,
        depth: &mx::TextureView,
        coronas: &mx::Buffer,
        count: u32,
        view_proj: Mat4,
        eye: Vec3,
    ) {
        self.group = None;
        if count == 0 || !coronas.usage().contains(mx::BufferUsages::STORAGE) {
            return;
        }
        let rows = count.div_ceil(GLARE_SIGHT_ROW);
        if self.target.as_ref().is_none_or(|t| t.1 < rows) {
            // (room for some more, so that a few more coronas do not make it anew)
            let room = (rows + rows / 4 + 1).min(device.limits().max_texture_dimension_2d);
            if room < rows {
                return;
            }
            let Ok(texture) = device.create_texture(&mx::TextureDescriptor {
                label: Some("glare sight"),
                size: mx::Extent3d {
                    width: GLARE_SIGHT_ROW,
                    height: room,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: mx::TextureDimension::D2,
                format: mx::TextureFormat::R8Unorm,
                usage: mx::TextureUsages::RENDER_ATTACHMENT | mx::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }) else {
                return;
            };
            let Ok(view) = texture.create_view(&Default::default()) else {
                return;
            };
            self.target = Some((view, room));
        }
        let Some((view, _)) = self.target.as_ref() else {
            return;
        };
        let u = GlareSightUniform {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            eye: [eye.x, eye.y, eye.z, count as f32],
        };
        if queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u))
            .is_err()
        {
            return;
        }
        let bg = HeapGroup::of(
            GLARE_SIGHT.layout(),
            0,
            &mx::BindGroupDescriptor {
                label: Some("glare sight test"),
                entries: &[
                    mx::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform.as_entire_binding(),
                    },
                    mx::BindGroupEntry {
                        binding: 1,
                        resource: mx::BindingResource::TextureView(depth),
                    },
                    mx::BindGroupEntry {
                        binding: 2,
                        resource: coronas.as_entire_binding(),
                    },
                ],
            },
        );
        {
            let mut pass = encoder.begin_render_pass(&mx::RenderPassDescriptor {
                label: Some("glare sight"),
                color_attachments: &[Some(mx::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: mx::Operations {
                        load: mx::LoadOp::Clear(mx::Color::WHITE),
                        store: mx::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            bg.set(&mut pass);
            // (only the rows that hold this frame's coronas)
            pass.set_scissor_rect(0, 0, GLARE_SIGHT_ROW, rows);
            pass.draw(0..3, 0..1);
        }
        self.group = Some(glare_sight_group(corona_layout, view));
    }
}

/// The corona pipelines' group 2 holding `view` (the sight, or the one-texel stand-in).
pub(crate) fn glare_sight_group(
    corona_layout: &crate::shaders::HeapLayout,
    view: &mx::TextureView,
) -> HeapGroup {
    HeapGroup::of(
        corona_layout,
        2,
        &mx::BindGroupDescriptor {
            label: Some("glare sight"),
            entries: &[mx::BindGroupEntry {
                binding: 0,
                resource: mx::BindingResource::TextureView(view),
            }],
        },
    )
}

impl Renderer {
    /// The glare's sight for the window's picture, after its depth prepass (only with
    /// *Glow of lights*, which alone draws a glare quad); any other picture keeps the
    /// stand-in.
    pub(crate) fn encode_glare_sight(
        &mut self,
        encoder: &mut mx::CommandEncoder,
        scene: &Scene,
        f: &crate::passes::FrameCtx,
        vp_mat: Mat4,
    ) {
        if !f.lead_view {
            return;
        }
        let lost = self.device_lost().is_some();
        let Some(g) = self.tone.glare_sight.as_mut() else {
            return;
        };
        g.reset();
        if lost || !f.enhanced || !f.prepass_on || !self.options.light_glow {
            return;
        }
        if let (Some(ao), Some(cb)) = (self.targets.ao.as_ref(), scene.corona_buf.as_ref()) {
            g.encode(
                &self.device,
                &self.queue,
                encoder,
                &self.lights.corona_layout,
                &ao.depth_view,
                cb,
                scene.corona_count,
                vp_mat,
                f.cam_rel,
            );
        }
    }
}
