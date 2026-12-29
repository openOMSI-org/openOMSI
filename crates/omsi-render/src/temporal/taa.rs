//! Our own temporal anti-aliasing (`taa.wgsl`): the picture at the window's size, its edges
//! smoothed over the last frames. It takes what the vendors' upscalers take, but is an ordinary
//! wgpu pass: no DLLs, any system and any card the motion prepass runs on.

use super::frame::TEMPORAL_OUTPUT_FORMAT;
use super::{FrameConstants, Inputs};
use crate::gpu::TrackedTexture;
use crate::pipelines::common::*;
use anyhow::{Result, anyhow, bail};

const HISTORY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The nearest depth round each pixel: only compared, so half the depth buffer's bits do.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

struct History {
    size: (u32, u32),
    /// Last frame's picture and this one's, in turn, each with its depth.
    views: [[wgpu::TextureView; 2]; 2],
}

pub struct Taa {
    device: wgpu::Device,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    buf: wgpu::Buffer,
    history: Option<History>,
    /// Which of the history's two the last frame was drawn into.
    front: usize,
}

impl Taa {
    pub fn load(device: &wgpu::Device) -> Result<Taa> {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("taa"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                float_texture_entry(1),
                texture_entry(
                    2,
                    wgpu::TextureSampleType::Depth,
                    wgpu::TextureViewDimension::D2,
                ),
                float_texture_entry(3),
                float_texture_entry(4),
                float_texture_entry(5),
                sampler_entry(6),
                float_texture_entry(7),
            ],
        });
        let pipeline = crate::gpu::optional_pipeline(device, "temporal anti-aliasing", || {
            let shader = compile_shader(
                device,
                wgpu::ShaderModuleDescriptor {
                    label: Some("taa"),
                    source: wgpu::ShaderSource::Wgsl(
                        crate::shaders::hot_wgsl(include_str!("taa.wgsl"), "temporal/taa.wgsl")
                            .into(),
                    ),
                },
            );
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("taa"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let targets = [
                target(HISTORY_FORMAT, None),
                target(DEPTH_FORMAT, None),
                target(TEMPORAL_OUTPUT_FORMAT, None),
            ];
            no_vertex_pipeline("taa", &pl, &shader, "fs_main", &targets).create(device)
        })
        .ok_or_else(|| anyhow!("the driver does not take its shader"))?;
        Ok(Taa {
            pipeline,
            layout,
            sampler: clamped_linear_sampler(device),
            buf: uniform_buffer(device, "taa", 160),
            history: None,
            front: 0,
            device: device.clone(),
        })
    }

    pub fn resolve(
        &mut self,
        queue: &wgpu::Queue,
        inputs: &Inputs,
        constants: &FrameConstants,
    ) -> Result<()> {
        let size = inputs.output_size;
        if inputs.render_size != size {
            bail!(
                "the picture is {:?}, the window {size:?}",
                inputs.render_size
            );
        }
        let kept = self.history.take().filter(|h| h.size == size);
        let go_on = kept.is_some() && !constants.reset;
        let history = kept.unwrap_or_else(|| self.new_history(size));
        let (w, h) = (size.0 as f32, size.1 as f32);
        let [jx, jy] = constants.jitter;
        queue.write_buffer(
            &self.buf,
            32,
            bytemuck::bytes_of(&[constants.clip_to_prev_clip, constants.prev_clip_to_clip]),
        );
        queue.write_buffer(
            &self.buf,
            0,
            bytemuck::cast_slice(&[
                w,
                h,
                1.0 / w,
                1.0 / h,
                jx,
                jy,
                if go_on { 1.0 } else { 0.0 },
                0.0,
            ]),
        );
        let (last, now) = (&history.views[self.front], &history.views[1 - self.front]);
        let [color, depth, motion, mask, output] = inputs.views;
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("taa"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.buf.as_entire_binding(),
                },
                view(1, color),
                view(2, depth),
                view(3, motion),
                view(4, mask),
                view(5, &last[0]),
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                view(7, &last[1]),
            ],
        });
        let drawn = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("taa") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("taa"),
                color_attachments: &[drawn(&now[0]), drawn(&now[1]), drawn(output)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(encoder.finish()));
        self.front = 1 - self.front;
        self.history = Some(history);
        Ok(())
    }

    fn new_history(&self, size: (u32, u32)) -> History {
        let view = |format| {
            self.device
                .tracked_texture(&wgpu::TextureDescriptor {
                    label: Some("taa history"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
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
        let both = || [view(HISTORY_FORMAT), view(DEPTH_FORMAT)];
        History {
            size,
            views: [both(), both()],
        }
    }
}
