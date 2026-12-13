//! The enhanced graphics' post passes (glow, metering, adaptation, tone curve, FXAA).

use super::common::*;
use crate::*;

pub(crate) struct Post {
    pub pipelines: Option<PostPipelines>,
    pub layout: wgpu::BindGroupLayout,
    pub buf: wgpu::Buffer,
    pub sampler: wgpu::Sampler,
    pub meter_view: wgpu::TextureView,
    pub adapt_views: [wgpu::TextureView; 2],
    pub adapt_bg: [wgpu::BindGroup; 2],
    pub lut_view: wgpu::TextureView,
    pub lut_bg: wgpu::BindGroup,
}

/// post.wgsl `LUT_N`, `LUT_COLS` and `LUT_ROWS`: the tone map's table, its slices in a grid
/// (2304 texels in a row passed the 2048 some devices allow).
const TONE_LUT_N: u32 = 48;
const TONE_LUT_GRID: (u32, u32) = (8, 6);

pub(crate) fn build(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    hdr_format: wgpu::TextureFormat,
    white_texture: &GpuTexture,
    enhanced: bool,
) -> Post {
    let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("post"),
        entries: &[
            uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
            float_texture_entry(1),
            sampler_entry(2),
            float_texture_entry(3),
            float_texture_entry(4),
            // (the screen mask for the tone mapping: the condensation on the bus's
            // panes, see post.wgsl `misted`)
            float_texture_entry(5),
        ],
    });
    let post_buf = uniform_buffer(
        device,
        "post params",
        std::mem::size_of::<PostUniform>() as u64,
    );
    let post_sampler = clamped_linear_sampler(device);
    // (the tone map reads its table, `fs_tone_lut`'s, as group 1)
    let lut_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("tone lut"),
        entries: &[float_texture_entry(0)],
    });
    let lut_view = device
        .tracked_texture(&wgpu::TextureDescriptor {
            label: Some("tone lut"),
            size: wgpu::Extent3d {
                width: TONE_LUT_N * TONE_LUT_GRID.0,
                height: TONE_LUT_N * TONE_LUT_GRID.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let lut_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tone lut"),
        layout: &lut_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&lut_view),
        }],
    });
    let post = enhanced.then(|| {
        // --- enhanced graphics: the post passes (glow, metering, adaptation, tone curve, FXAA)
        log::info!("renderer: compiling the post passes shaders");
        let post_shader = compile_shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("post"),
                source: wgpu::ShaderSource::Wgsl(
                    crate::shaders::hot_wgsl(include_str!("../post.wgsl"), "post.wgsl").into(),
                ),
            },
        );
        let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&post_layout)],
            immediate_size: 0,
        });
        let post_pipeline = |entry: &str, format: wgpu::TextureFormat| {
            no_vertex_pipeline(
                entry,
                &post_pl,
                &post_shader,
                entry,
                &[target(format, None)],
            )
            .create(device)
        };
        let tonemap_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tone map"),
            bind_group_layouts: &[Some(&post_layout), Some(&lut_layout)],
            immediate_size: 0,
        });
        let tonemap_pipeline = |entry: &str, format: wgpu::TextureFormat| {
            no_vertex_pipeline(
                entry,
                &tonemap_pl,
                &post_shader,
                entry,
                &[target(format, None)],
            )
            .create(device)
        };
        PostPipelines {
            down_first: post_pipeline("fs_down_first", hdr_format),
            down: post_pipeline("fs_down", hdr_format),
            up: post_pipeline("fs_up", hdr_format),
            meter: post_pipeline("fs_meter", hdr_format),
            adapt: post_pipeline("fs_adapt", hdr_format),
            tonemap: tonemap_pipeline("fs_tonemap", format),
            tonemap_encoded: tonemap_pipeline(
                "fs_tonemap_encoded",
                wgpu::TextureFormat::Rgba8Unorm,
            ),
            tone_lut: post_pipeline("fs_tone_lut", wgpu::TextureFormat::Rgba16Float),
            fxaa: post_pipeline("fs_fxaa", format),
            history: post_pipeline("fs_history", wgpu::TextureFormat::Rgba16Float),
        }
    });
    let one = wgpu::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let tiny = |label: &str| {
        device
            .tracked_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: one,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: hdr_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let meter_view = tiny("exposure meter");
    let adapt_views = [tiny("exposure a"), tiny("exposure b")];
    // adapt_bg[k] reads the meter and adapt[k] (and draws into the other one)
    let adapt_bg = [0usize, 1].map(|k| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("exposure"),
            layout: &post_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: post_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&meter_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&post_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&adapt_views[k]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&white_texture.view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&white_texture.view),
                },
            ],
        })
    });
    Post {
        pipelines: post,
        layout: post_layout,
        buf: post_buf,
        sampler: post_sampler,
        meter_view,
        adapt_views,
        adapt_bg,
        lut_view,
        lut_bg,
    }
}
