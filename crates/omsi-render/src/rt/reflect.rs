//! The ray-traced reflections' own passes (see `rt.rs`): their encoding after the main
//! pass, the denoiser's pipelines and its a-trous steps, and the texture means the records
//! read. (Out of `rt.rs`, which outgrew its size budget.)

use super::*;

/// The reflections' denoiser: its bind group layout and its temporal and a-trous passes.
pub(super) fn denoise_pipelines(
    device: &wgpu::Device,
    div: &[(&str, f64)],
) -> (
    wgpu::BindGroupLayout,
    wgpu::ComputePipeline,
    wgpu::ComputePipeline,
) {
    let unfilt = wgpu::TextureSampleType::Float { filterable: false };
    let denoise_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rt reflections denoiser"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Params>() as u64),
                },
                count: None,
            },
            texture_entry(5, unfilt),
            texture_entry(6, unfilt),
            texture_entry(7, unfilt),
            texture_entry(8, unfilt),
            storage_texture(9),
            storage_texture(10),
            wgpu::BindGroupLayoutEntry {
                binding: 11,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            },
            texture_entry(14, unfilt),
            texture_entry(16, unfilt),
        ],
    });
    let denoise_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("rt reflections denoiser"),
        source: wgpu::ShaderSource::Wgsl(denoise_source().into()),
    });
    let denoise_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("rt reflections denoiser"),
        bind_group_layouts: &[Some(&denoise_layout)],
        immediate_size: 0,
    });
    let denoise_pass = |entry: &str| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&denoise_pl),
            module: &denoise_module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: div,
                ..Default::default()
            },
            cache: crate::pipeline_cache::get(device).as_ref(),
        })
    };
    let temporal_refl = denoise_pass("cs_temporal");
    let atrous = denoise_pass("cs_atrous");
    (denoise_layout, temporal_refl, atrous)
}

/// The pass that takes each texture's mean colour for the records (`encode_texture_means`).
pub(super) fn tex_mean_pipeline(
    device: &wgpu::Device,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    let atlas_entries = rt_tex::TexStore::avg_entries();
    let avg_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("texture means"),
        entries: &[
            texture_entry(0, wgpu::TextureSampleType::Float { filterable: true }),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            storage_buffer(2, false, true, 32),
            atlas_entries[0],
            atlas_entries[1],
        ],
    });
    let avg_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("texture means"),
        source: wgpu::ShaderSource::Wgsl(
            crate::shaders::hot_wgsl(include_str!("../rt_avg.wgsl"), "rt_avg.wgsl").into(),
        ),
    });
    let avg_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("texture means"),
        bind_group_layouts: &[Some(&avg_layout)],
        immediate_size: 0,
    });
    let avg_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("texture means"),
        layout: Some(&avg_pl),
        module: &avg_module,
        entry_point: Some("cs_tex_avg"),
        compilation_options: Default::default(),
        cache: crate::pipeline_cache::get(device).as_ref(),
    });
    (avg_layout, avg_pipeline)
}

/// The reflections' a-trous passes' steps, 1, 2 and 4 rays apart, each at its own uniform
/// offset `stride` (the first takes the variance from the moments; the temporal pass reads
/// the first and ignores it); and 8 for the traced global illumination's fourth pass.
pub(super) fn refl_steps(stride: u64) -> Vec<u8> {
    let mut steps = vec![0u8; 4 * stride as usize];
    for (k, step) in [
        [1.0f32, 1.0, 0.0, 0.0],
        [2.0, 0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0, 0.0],
        [8.0, 0.0, 0.0, 0.0],
    ]
    .iter()
    .enumerate()
    {
        let at = k * stride as usize;
        steps[at..at + 16].copy_from_slice(bytemuck::cast_slice(step));
    }
    steps
}

fn ensure_refl_targets(device: &wgpu::Device, rt: &mut RayTracer, half: (u32, u32)) {
    if rt.refl.as_ref().is_some_and(|r| r.0 == half) {
        return;
    }
    let mk = |label: &str| {
        device
            .tracked_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: half.0,
                    height: half.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    rt.refl = Some((
        half,
        ReflTargets {
            raw: mk("rt reflection rays"),
            meta: [mk("rt reflection surfaces"), mk("rt reflection surfaces")],
            hist: [mk("rt reflection history"), mk("rt reflection history")],
            moments: [mk("rt reflection moments"), mk("rt reflection moments")],
            a: mk("rt reflection filter"),
            b: mk("rt reflection filter"),
        },
    ));
}

#[allow(clippy::too_many_arguments)]
fn make_refl_bind_group(
    device: &wgpu::Device,
    rt: &RayTracer,
    depth_view: &wgpu::TextureView,
    gbuf0: &wgpu::TextureView,
    gbuf1: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    probe_view: &wgpu::TextureView,
    enh_buf: &wgpu::Buffer,
    lb: &wgpu::Buffer,
    gb: &wgpu::Buffer,
    out: &wgpu::TextureView,
    scene: &wgpu::TextureView,
    h12: &wgpu::TextureView,
    meta_out: &wgpu::TextureView,
    meta_in: &wgpu::TextureView,
) -> wgpu::BindGroup {
    let view = |binding, v| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(v),
    };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ray-traced reflections"),
        layout: &rt.refl_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: rt.params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: rt.tlas.as_binding(),
            },
            view(2, depth_view),
            wgpu::BindGroupEntry {
                binding: 3,
                resource: rt.records_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: rt.tex_avg.as_entire_binding(),
            },
            view(5, gbuf0),
            view(6, gbuf1),
            view(7, out),
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            view(9, scene),
            view(10, probe_view),
            wgpu::BindGroupEntry {
                binding: 11,
                resource: enh_buf.as_entire_binding(),
            },
            view(12, h12),
            wgpu::BindGroupEntry {
                binding: 13,
                resource: rt.tex.uvs.as_entire_binding(),
            },
            view(14, &rt.tex.atlas_view),
            view(15, meta_out),
            view(16, meta_in),
            wgpu::BindGroupEntry {
                binding: 17,
                resource: lb.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 18,
                resource: gb.as_entire_binding(),
            },
        ],
    })
}

impl Renderer {
    /// The ray-traced reflections of the window's picture, added to `HdrTargets::view` after
    /// the main pass (and before the rain on the glass, which looks through it).
    pub(crate) fn encode_rt_reflections(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        w: u32,
        h: u32,
        queries: Option<&wgpu::QuerySet>,
        timed: &mut Vec<&'static str>,
    ) {
        let motion_tex = self
            .temporal
            .as_ref()
            .and_then(|d| d.targets.as_ref())
            .map(|t| t.motion_view.clone());
        let fallback_motion = self.black_texture.view.clone();
        let (Some(rt), Some(hdr), Some(ao), Some(probe)) = (
            self.rt.as_mut(),
            self.targets.hdr_targets.get(&(w, h)),
            self.targets.ao.as_ref(),
            self.tone.probe.as_ref(),
        ) else {
            return;
        };
        let motion = motion_tex
            .as_ref()
            .filter(|_| rt.motion_on)
            .unwrap_or(&fallback_motion);
        let Some(gbuf) = hdr.gbuf.as_ref() else {
            return;
        };
        let half = (w.div_ceil(refl_div()), h.div_ceil(refl_div()));
        ensure_refl_targets(&self.device, rt, half);
        let (_, rtg) = rt.refl.as_ref().unwrap();
        let raw = &rtg.raw;
        let dummy = &self.black_texture.view;
        let lamps = |a: &Option<crate::gpu::GpuArray>| match a {
            Some(crate::gpu::GpuArray::Buffer(b)) => Some(b.clone()),
            _ => None,
        };
        let (lights, grid) = (lamps(&scene.light_buf), lamps(&scene.grid_buf));
        let (lb, gb) = match (lights.as_ref(), grid.as_ref()) {
            (Some(l), Some(gr)) => (l, gr),
            _ => (&rt.no_lamps, &rt.no_lamps),
        };
        let group = |out, scene, h12, meta_out, meta_in| {
            make_refl_bind_group(
                &self.device,
                rt,
                &ao.depth_view,
                &gbuf[0].1,
                &gbuf[1].1,
                &self.tone.lin_sampler,
                &probe.view,
                &self.tone.enh_buf,
                lb,
                gb,
                out,
                scene,
                h12,
                meta_out,
                meta_in,
            )
        };
        // (no pass's output is among its inputs)
        let key = (
            (
                rt.bind_gen,
                vec![
                    ao.depth_view.clone(),
                    gbuf[0].1.clone(),
                    gbuf[1].1.clone(),
                    raw.clone(),
                    rtg.meta[0].clone(),
                    rtg.a.clone(),
                    hdr.view.clone(),
                    probe.view.clone(),
                    dummy.clone(),
                ],
            ),
            lights.clone(),
            grid.clone(),
        );
        if rt.refl_groups.as_ref().is_none_or(|g| g.0 != key) {
            let per_refl = |p: usize| {
                [
                    group(raw, &hdr.view, dummy, &rtg.meta[p], dummy),
                    group(&rt.spare[0], dummy, &rtg.a, &rt.spare[1], &rtg.meta[p]),
                ]
            };
            rt.refl_groups = Some((key, [per_refl(0), per_refl(1)]));
        }
        let parity = (rt.frame % 2) as usize;
        let [trace_bg, composite_bg] = &rt.refl_groups.as_ref().expect("made above").1[parity];
        // The denoiser's passes (rt_denoise.wgsl): the temporal one by this frame's parity
        // (last frame's history and surface meta in, this frame's out), then the three a-trous
        // passes (reading this frame's temporal history age via binding 16).
        let dgroup = |meta: &wgpu::TextureView,
                      cur: &wgpu::TextureView,
                      prev: &wgpu::TextureView,
                      prev_m: &wgpu::TextureView,
                      out: &wgpu::TextureView,
                      out_m: &wgpu::TextureView,
                      prev_meta: &wgpu::TextureView| {
            let view = |binding, v| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(v),
            };
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rt reflections denoiser"),
                layout: &rt.denoise_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: rt.params.as_entire_binding(),
                    },
                    view(5, meta),
                    view(6, cur),
                    view(7, prev),
                    view(8, prev_m),
                    view(9, out),
                    view(10, out_m),
                    wgpu::BindGroupEntry {
                        binding: 11,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &rt.steps,
                            offset: 0,
                            size: wgpu::BufferSize::new(16),
                        }),
                    },
                    view(14, motion),
                    view(16, prev_meta),
                ],
            })
        };
        let dkey: RtBindKey = (
            rt.bind_gen,
            vec![
                raw.clone(),
                rtg.meta[0].clone(),
                rtg.hist[0].clone(),
                rtg.moments[0].clone(),
                rtg.a.clone(),
                motion.clone(),
            ],
        );
        if rt.denoise_groups.as_ref().is_none_or(|g| g.0 != dkey) {
            let (h, m, mt, sp) = (&rtg.hist, &rtg.moments, &rtg.meta, &rt.spare[2]);
            let per = |p: usize| {
                [
                    dgroup(&mt[p], raw, &h[1 - p], &m[1 - p], &h[p], &m[p], &mt[1 - p]),
                    dgroup(&mt[p], &h[p], raw, &m[p], &rtg.a, sp, &h[p]),
                    dgroup(&mt[p], &rtg.a, raw, &m[p], &rtg.b, sp, &h[p]),
                    dgroup(&mt[p], &rtg.b, raw, &m[p], &rtg.a, sp, &h[p]),
                ]
            };
            rt.denoise_groups = Some((dkey, [per(0), per(1)]));
        }
        let dg = &rt.denoise_groups.as_ref().expect("made above").1[parity];
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rt reflections"),
                timestamp_writes: pass_timer(queries, timed, "rt reflections").map(|t| {
                    wgpu::ComputePassTimestampWrites {
                        query_set: t.query_set,
                        beginning_of_pass_write_index: t.beginning_of_pass_write_index,
                        end_of_pass_write_index: t.end_of_pass_write_index,
                    }
                }),
            });
            let (gx, gy) = (half.0.div_ceil(8), half.1.div_ceil(8));
            pass.set_pipeline(&rt.reflect);
            pass.set_bind_group(0, trace_bg, &[]);
            pass.dispatch_workgroups(gx, gy, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rt reflections denoiser"),
                timestamp_writes: pass_timer(queries, timed, "rt reflections denoise").map(|t| {
                    wgpu::ComputePassTimestampWrites {
                        query_set: t.query_set,
                        beginning_of_pass_write_index: t.beginning_of_pass_write_index,
                        end_of_pass_write_index: t.end_of_pass_write_index,
                    }
                }),
            });
            let (gx, gy) = (half.0.div_ceil(8), half.1.div_ceil(8));
            let stride = rt.step_stride as u32;
            pass.set_pipeline(&rt.temporal_refl);
            pass.set_bind_group(0, &dg[0], &[0]);
            pass.dispatch_workgroups(gx, gy, 1);
            pass.set_pipeline(&rt.atrous);
            for (bg, offset) in [(&dg[1], 0), (&dg[2], stride), (&dg[3], 2 * stride)] {
                pass.set_bind_group(0, bg, &[offset]);
                pass.dispatch_workgroups(gx, gy, 1);
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rt reflections composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &hdr.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: pass_timer(queries, timed, "rt composite"),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&rt.composite);
        pass.set_bind_group(0, composite_bg, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cut_out_screen_gaps_do_not_sample_scene_colour_in_reflections() {
        // At a cut-out gap on screen (`sc.x == 2.0`), `t_scene` holds what lies behind the card
        // along the camera ray (e.g. a vehicle's own body behind an overhanging tree crown or
        // fence), not along the reflection ray. Sampling `t_scene` or stopping the ray on
        // `sc.x == 2.0` caused vehicles to reflect themselves.
        let refl = include_str!("../rt_reflect.wgsl");
        assert!(
            !refl.contains("sc.x == 1.0 || (cut && sc.x == 2.0)"),
            "hit_light must not sample t_scene for cut-out depth gaps (sc.x == 2.0)"
        );
        assert!(
            !refl.contains("sc.x != 1.0 && sc.x != 2.0"),
            "cs_reflect must not treat cut-out depth gaps (sc.x == 2.0) as opaque hits"
        );
        assert!(
            refl.contains("let hidden = sc.x != 1.0;") && refl.contains("MASK_SOLID_SEEN"),
            "cs_reflect must test cut-out alpha for sc.x != 1.0 and fall through to MASK_SOLID_SEEN"
        );
        let gi = include_str!("../rt_gi.wgsl");
        assert!(
            gi.contains("MASK_SOLID_SEEN"),
            "rt_gi cut-out gap pass-through must trace MASK_SOLID_SEEN so non-shadow-casters still block sky"
        );
    }
}
