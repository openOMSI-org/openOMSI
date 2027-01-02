//! Present the software UI to an existing swap chain, without touching the game scene.

use image::RgbaImage;
use omsi_render::{Acquired, SurfaceState};

pub(super) struct Presenter {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    image: Option<Upload>,
    refused: u32,
}

struct Upload {
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
}

impl Presenter {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("loading screen"),
            source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("loading screen"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if format.is_srgb() {
                    "fs_srgb"
                } else {
                    "fs_linear"
                }),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            sampler,
            image: None,
            refused: 0,
        }
    }

    fn sets_up_again(&mut self) -> bool {
        self.refused += 1;
        self.refused % omsi_render::SET_UP_AGAIN_EVERY == 1
    }

    pub(super) fn present(
        &mut self,
        surface: &mut SurfaceState<'_>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        window: &winit::window::Window,
        pixels: &RgbaImage,
    ) -> bool {
        let frame = match surface.acquire() {
            Acquired::Success(frame) | Acquired::Suboptimal(frame) => frame,
            Acquired::Validation if !self.sets_up_again() => return false,
            Acquired::Outdated | Acquired::Lost | Acquired::Validation => {
                let size = super::surface_size(window);
                surface.resize_on(device, size.width, size.height);
                return false;
            }
            _ => return false,
        };
        self.refused = 0;
        let size = wgpu::Extent3d {
            width: pixels.width(),
            height: pixels.height(),
            depth_or_array_layers: 1,
        };
        if self
            .image
            .as_ref()
            .is_none_or(|image| image.texture.size() != size)
        {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("loading screen pixels"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("loading screen pixels"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(
                            &texture.create_view(&Default::default()),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.image = Some(Upload { texture, bind });
        }
        let upload = self.image.as_ref().expect("loading screen texture");
        queue.write_texture(
            upload.texture.as_image_copy(),
            pixels.as_raw(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width * 4),
                rows_per_image: Some(size.height),
            },
            size,
        );
        let view = surface.view(device, &frame);
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("loading screen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &upload.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
        window.pre_present_notify();
        surface.present(device, queue, frame);
        true
    }
}
