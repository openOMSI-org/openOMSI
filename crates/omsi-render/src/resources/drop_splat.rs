//! The collector drops of a rain film, splatted into their canvas on the GPU
//! instead of painted on the CPU and uploaded (`drop_splat.wgsl`): the caller
//! hands over the stamps `omsi_weather::window_drops::Drops::stamps` made, a
//! few hundred capsules, and the texture is cleared and stamped in one small
//! pass - no per-frame upload of the canvas at all.

use super::textures::{GpuTexture, texture_bytes, try_create_texture, try_stand_in_texture};
use crate::{Scene, TextureId};

/// The GPU drops canvas's size in pixels: the CPU canvas's 512, since nothing
/// of it travels over the bus any more.
pub const GPU_DROPS_MAP: u32 = 512;

/// One stamp of a drops canvas, in the pane's own metres (see
/// `omsi_weather::window_drops::Stamp`, which the caller converts from).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropStamp {
    pub a: glam::Vec2,
    pub b: glam::Vec2,
    pub radius: f32,
    pub trail: bool,
}

/// Stamps a pass draws at most: a pane's drops are capped at 128
/// (`omsi_weather::window_drops`), each stamping at most four trail segments
/// and its head.
const MAX_STAMPS: usize = 1024;
/// Bytes per stamp in the instance buffer: a, b, radius, trail, padding.
const STAMP_BYTES: usize = 32;
/// Panes one batch submit stamps together, each in its own slot of the
/// instance and params buffers (a vehicle's films are far fewer).
const MAX_FILMS: usize = 32;
/// Bytes a film's params occupy in its slot: the uniform offset alignment.
const PARAM_BYTES: usize = 256;

/// The splat pass's resources, made once per renderer on first use.
pub(crate) struct DropsSplat {
    pipeline: wgpu::RenderPipeline,
    /// One bind group per film slot (its slice of the params buffer).
    bind_groups: Vec<wgpu::BindGroup>,
    instances: wgpu::Buffer,
    params: wgpu::Buffer,
}

impl crate::Renderer {
    /// A blank drops canvas of [`GPU_DROPS_MAP`] pixels, fit to be drawn into
    /// (`splat_drops_batch`) and sampled by the glass material as the CPU canvas was.
    /// Cleared to the canvas's empty pixel: slope 128,128, no track, no water.
    pub fn add_drops_texture(&self, scene: &mut Scene) -> TextureId {
        let texture = match try_create_texture(
            &self.device,
            &wgpu::TextureDescriptor {
                label: Some("drops canvas"),
                size: wgpu::Extent3d {
                    width: GPU_DROPS_MAP,
                    height: GPU_DROPS_MAP,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
        ) {
            Some(texture) => {
                let texture = GpuTexture::new(
                    texture,
                    (GPU_DROPS_MAP, GPU_DROPS_MAP),
                    texture_bytes(
                        wgpu::TextureFormat::Rgba8Unorm,
                        GPU_DROPS_MAP,
                        GPU_DROPS_MAP,
                        1,
                    ),
                );
                // (submitted now: a splat after this one comes after the clear;
                // a stand-in below has no RENDER_ATTACHMENT and is never drawn
                // into, so it is not cleared here either)
                let mut encoder =
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("drops canvas clear"),
                            ..Default::default()
                        });
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("drops canvas clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &texture.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(empty_pixel()),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                self.queue.submit([encoder.finish()]);
                texture
            }
            None => try_stand_in_texture(&self.device, &self.queue).expect("the stand-in texture"),
        };
        scene.textures.push(texture);
        scene.textures.len() - 1
    }

    /// Stamp every pane's drops into their canvases in one submit: each
    /// texture is cleared to the empty pixel and every stamp drawn over it
    /// (see `drop_splat.wgsl`). An empty `stamps` leaves the cleared canvas.
    /// One submit for the whole batch, ahead of the frame's own work, so the
    /// glass samples the finished canvases.
    pub fn splat_drops_batch(
        &self,
        scene: &Scene,
        films: &[(TextureId, glam::Vec2, &[DropStamp])],
    ) {
        let films: Vec<(TextureId, wgpu::TextureView, glam::Vec2, &[DropStamp])> = films
            .iter()
            .filter_map(|&(id, pane_size, stamps)| {
                let gt = scene.textures.get(id)?;
                if gt.size != (GPU_DROPS_MAP, GPU_DROPS_MAP)
                    || !pane_size.is_finite()
                    || pane_size.min_element() <= 0.0
                {
                    return None;
                }
                Some((id, gt.view.clone(), pane_size, stamps))
            })
            .collect();
        if films.is_empty() {
            return;
        }
        let splat = self.drops_splat();
        for chunk in films.chunks(MAX_FILMS) {
            let mut packed_lens = Vec::with_capacity(chunk.len());
            for (slot, &(_, _, pane_size, stamps)) in chunk.iter().enumerate() {
                self.queue.write_buffer(
                    &splat.params,
                    (slot * PARAM_BYTES) as u64,
                    bytemuck::bytes_of(&[
                        pane_size.x,
                        pane_size.y,
                        GPU_DROPS_MAP as f32,
                        GPU_DROPS_MAP as f32,
                    ]),
                );
                let stamps = &stamps[..stamps.len().min(MAX_STAMPS)];
                let mut packed = Vec::with_capacity(stamps.len() * STAMP_BYTES);
                for stamp in stamps {
                    packed.extend_from_slice(bytemuck::bytes_of(&stamp.a.to_array()));
                    packed.extend_from_slice(bytemuck::bytes_of(&stamp.b.to_array()));
                    packed.extend_from_slice(bytemuck::bytes_of(&[
                        stamp.radius,
                        stamp.trail as u32 as f32,
                        0.0,
                        0.0,
                    ]));
                }
                packed_lens.push(packed.len());
                if !packed.is_empty() {
                    self.queue.write_buffer(
                        &splat.instances,
                        (slot * MAX_STAMPS * STAMP_BYTES) as u64,
                        &packed,
                    );
                }
            }
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("drops splat"),
                    ..Default::default()
                });
            for (slot, &(id, ref view, _, stamps)) in chunk.iter().enumerate() {
                self.invalidate_texture_visibility(scene, id);
                let stamps = stamps.len().min(MAX_STAMPS);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("drops splat"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(empty_pixel()),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&splat.pipeline);
                pass.set_bind_group(0, &splat.bind_groups[slot], &[]);
                if stamps > 0 {
                    let base = (slot * MAX_STAMPS * STAMP_BYTES) as u64;
                    let _ = pass.set_vertex_buffer(
                        0,
                        splat.instances.slice(base..base + packed_lens[slot] as u64),
                    );
                    pass.draw(0..6, 0..stamps as u32);
                }
            }
            self.queue.submit([encoder.finish()]);
        }
    }

    fn drops_splat(&self) -> &DropsSplat {
        self.drops_splat.get_or_init(|| {
            let module = crate::pipelines::common::compile_shader(
                &self.device,
                wgpu::ShaderModuleDescriptor {
                    label: Some("drops splat"),
                    source: wgpu::ShaderSource::Wgsl(crate::shaders::DROPS_SPLAT.into()),
                },
            );
            let layout = self
                .device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("drops splat"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });
            let pipeline_layout =
                self.device
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("drops splat"),
                        bind_group_layouts: &[Some(&layout)],
                        immediate_size: 0,
                    });
            let params = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("drops splat params"),
                size: (PARAM_BYTES * MAX_FILMS) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_groups: Vec<wgpu::BindGroup> = (0..MAX_FILMS)
                .map(|slot| {
                    self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("drops splat"),
                        layout: &layout,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &params,
                                offset: (slot * PARAM_BYTES) as u64,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        }],
                    })
                })
                .collect();
            let instances = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("drops splat instances"),
                size: (MAX_STAMPS * STAMP_BYTES * MAX_FILMS) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let attr = |location, offset| wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset,
                shader_location: location,
            };
            let pipeline = crate::pipelines::common::compile_pipeline(
                &self.device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some("drops splat"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_main"),
                        buffers: &[wgpu::VertexBufferLayout {
                            array_stride: STAMP_BYTES as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &[attr(0, 0), attr(1, 8), attr(2, 16)],
                        }],
                        compilation_options: Default::default(),
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode: None,
                        front_face: wgpu::FrontFace::Ccw,
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState {
                        count: 1,
                        mask: !0,
                        alpha_to_coverage_enabled: false,
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            // slope and track blend over the stamps beneath, the
                            // coverage takes the strongest stamp's, as on the CPU
                            blend: Some(wgpu::BlendState {
                                color: wgpu::BlendComponent {
                                    src_factor: wgpu::BlendFactor::SrcAlpha,
                                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                    operation: wgpu::BlendOperation::Add,
                                },
                                alpha: wgpu::BlendComponent {
                                    src_factor: wgpu::BlendFactor::One,
                                    dst_factor: wgpu::BlendFactor::One,
                                    operation: wgpu::BlendOperation::Max,
                                },
                            }),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    multiview_mask: None,
                    cache: crate::pipeline_cache::get(&self.device).as_ref(),
                },
            );
            DropsSplat {
                pipeline,
                bind_groups,
                instances,
                params,
            }
        })
    }
}

/// The CPU canvas's empty pixel (slope centre, no track, no water).
fn empty_pixel() -> wgpu::Color {
    wgpu::Color {
        r: 128.0 / 255.0,
        g: 128.0 / 255.0,
        b: 0.0,
        a: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The splat shader must parse and validate: it is compiled only when the
    /// first rain film splats, so a typo would otherwise surface at runtime.
    #[test]
    fn the_splat_shader_validates() {
        let module =
            wgpu::naga::front::wgsl::parse_str(crate::shaders::DROPS_SPLAT).expect("parse");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("validate");
    }

    fn stamp(a: glam::Vec2, b: glam::Vec2, radius: f32, trail: bool) -> DropStamp {
        DropStamp {
            a,
            b,
            radius,
            trail,
        }
    }

    /// Copy a drops canvas back to CPU pixels (RGBA8, 512 rows of 2048 bytes).
    fn readback(renderer: &crate::Renderer, scene: &Scene, id: TextureId) -> Vec<u8> {
        const ROW: u32 = GPU_DROPS_MAP * 4;
        let bytes = (ROW * GPU_DROPS_MAP) as usize;
        let buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("drops splat test readback"),
            size: bytes as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &scene.textures[id].texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ROW),
                    rows_per_image: Some(GPU_DROPS_MAP),
                },
            },
            wgpu::Extent3d {
                width: GPU_DROPS_MAP,
                height: GPU_DROPS_MAP,
                depth_or_array_layers: 1,
            },
        );
        renderer.queue.submit([encoder.finish()]);
        let (send, receive) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            send.send(r).unwrap();
        });
        renderer
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        receive.recv().unwrap().unwrap();
        buffer.slice(..).get_mapped_range()[..bytes].to_vec()
    }

    fn px(pixels: &[u8], col: usize, row: usize) -> [u8; 4] {
        let at = (row * GPU_DROPS_MAP as usize + col) * 4;
        pixels[at..at + 4].try_into().unwrap()
    }

    /// The splat pass renders what the CPU `stamp()` painted in the channel
    /// the glass reads: a head's coverage, a trail's water only along its
    /// thin filament, overlap by maximum (not addition), and a cleared
    /// canvas when repainted empty. Pane is 1x1 m; texture row 0 is metre
    /// y=0, col 0 is metre x=0.
    #[test]
    #[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
    fn the_splat_renders_heads_trails_overlaps_and_clears() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let renderer = pollster::block_on(crate::Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            crate::RenderOptions {
                msaa: 1,
                shadow_size: 1024,
                ..Default::default()
            },
        ))
        .expect("test renderer");
        let mut scene = renderer.new_scene();
        let pane = glam::Vec2::ONE;
        let centre = glam::Vec2::splat(0.5);

        // A head: coverage at its centre, nothing at the corners.
        let head = renderer.add_drops_texture(&mut scene);
        renderer.splat_drops_batch(
            &scene,
            &[(head, pane, &[stamp(centre, centre, 0.05, false)])],
        );
        let pixels = readback(&renderer, &scene, head);
        assert!(px(&pixels, 255, 255)[3] > 250, "head centre has water");
        assert_eq!(px(&pixels, 0, 0)[3], 0, "head does not reach the corner");

        // A diagonal trail: water along the segment, track over the full
        // radius, no water off to the side of the filament.
        let trail = renderer.add_drops_texture(&mut scene);
        renderer.splat_drops_batch(
            &scene,
            &[(
                trail,
                pane,
                &[stamp(
                    glam::Vec2::splat(0.2),
                    glam::Vec2::splat(0.8),
                    0.04,
                    true,
                )],
            )],
        );
        let pixels = readback(&renderer, &scene, trail);
        assert!(px(&pixels, 255, 255)[3] > 250, "trail midpoint has water");
        assert!(px(&pixels, 255, 255)[2] > 250, "trail midpoint has track");
        let beside = px(&pixels, 246, 264);
        assert_eq!(beside[3], 0, "no water beside the trail's filament");

        // Overlap takes the maximum, as the CPU canvas kept the strongest
        // stamp: at the head's edge (half coverage) a second identical head
        // changes nothing, where adding would push the alpha up.
        let single = renderer.add_drops_texture(&mut scene);
        renderer.splat_drops_batch(
            &scene,
            &[(single, pane, &[stamp(centre, centre, 0.05, false)])],
        );
        let double = renderer.add_drops_texture(&mut scene);
        renderer.splat_drops_batch(
            &scene,
            &[(
                double,
                pane,
                &[
                    stamp(centre, centre, 0.05, false),
                    stamp(centre, centre, 0.05, false),
                ],
            )],
        );
        let edge = |id| readback(&renderer, &scene, id)[(255 * 512 + 281) * 4 + 3] as i32;
        let (one, two) = (edge(single), edge(double));
        assert!((120..=180).contains(&one), "edge is half covered: {one}");
        assert!(
            (one - two).abs() <= 2,
            "overlap is the maximum, not the sum: {one} vs {two}"
        );

        // Repainted empty, the canvas is the empty pixel again.
        renderer.splat_drops_batch(&scene, &[(head, pane, &[])]);
        let pixels = readback(&renderer, &scene, head);
        assert_eq!(px(&pixels, 255, 255), [128, 128, 0, 0], "cleared canvas");
        assert!(
            pixels.chunks_exact(4).all(|p| p[3] == 0),
            "no water anywhere"
        );
    }
}
