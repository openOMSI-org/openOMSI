//! Shadow comparisons on a card that does not smooth them. The shaders count on the sampler's
//! linear filter between texels; NVIDIA's driver 621.47 was seen to leave it out (#5511, #5775).

use crate::AdapterBool;
use std::borrow::Cow;
use std::sync::atomic::Ordering::Relaxed;

const COMPARE: &str = "textureSampleCompareLevel(";

/// The shaders smooth the comparisons themselves (set before a renderer's shaders are made).
static OWN_SMOOTHING: AdapterBool = AdapterBool::new(10);

pub(crate) fn sampler(device: &wgpu::Device) -> wgpu::Sampler {
    let filter = match omsi_cfg::flags::OMSI_SHADOW_SMOOTHING.var() {
        Some("none") => wgpu::FilterMode::Nearest,
        _ => wgpu::FilterMode::Linear,
    };
    sampler_with(device, filter)
}

fn sampler_with(device: &wgpu::Device, filter: wgpu::FilterMode) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: filter,
        min_filter: filter,
        compare: Some(wgpu::CompareFunction::LessEqual),
        ..Default::default()
    })
}

/// Settle who smooths the comparisons on this device. OpenGL has no gather to do it with.
pub(crate) fn settle(device: &wgpu::Device, queue: &wgpu::Queue) {
    let own = match omsi_cfg::flags::OMSI_SHADOW_SMOOTHING.var() {
        _ if crate::gl_backend() => false,
        Some("own") => true,
        Some("none") => false,
        _ => {
            let started = std::time::Instant::now();
            let smooth = asked(device, queue);
            log::info!(
                "renderer: the graphics card smooths shadow comparisons: {smooth:?} ({:.1} ms)",
                started.elapsed().as_secs_f64() * 1000.0
            );
            smooth == Some(false)
        }
    };
    if own {
        log::warn!(
            "renderer: this graphics driver does not smooth shadow comparisons; the shaders do it"
        );
    }
    OWN_SMOOTHING.store(own, Relaxed);
}

/// `smooths` for the game: a driver that fails on it must not cost the renderer.
fn asked(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<bool> {
    let ask = || {
        crate::gpu::optional_pipeline(device, "the check of the shadow smoothing", || {
            smooths(device, queue, &sampler(device))
        })
    };
    // (waiting for a device that is lost panics)
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(ask)).ok()??
}

pub(crate) fn shader_source(source: Cow<'_, str>) -> Cow<'_, str> {
    if OWN_SMOOTHING.load(Relaxed) && source.contains(COMPARE) {
        Cow::Owned(own_smoothing(&source))
    } else {
        source
    }
}

fn own_smoothing(source: &str) -> String {
    source.replace(COMPARE, "smooth_compare(") + "\n" + include_str!("../compare.wgsl")
}

/// Compare across an edge between a covered and an open texel. None: no usable answer.
fn smooths(device: &wgpu::Device, queue: &wgpu::Queue, sampler: &wgpu::Sampler) -> Option<bool> {
    let [covered, between, open] = measure(device, queue, sampler, PROBE)?;
    (covered < 10 && open > 245).then_some((64..192).contains(&between))
}

const PROBE: &str = "
@group(0) @binding(0) var map: texture_depth_2d;
@group(0) @binding(1) var smp: sampler_comparison;
fn corner(i: u32) -> vec2<f32> {
    return vec2<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0);
}
// the left half of the map lies at depth 0
@vertex fn vs_map(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = array(vec2<f32>(-1.0, -1.0), vec2<f32>(0.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(0.0, -1.0), vec2<f32>(0.0, 1.0));
    return vec4<f32>(p[i], 0.0, 1.0);
}
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(corner(i), 0.0, 1.0);
}
@fragment fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let x = 0.5 + (floor(at.x) - 1.0) * 0.25;
    return vec4<f32>(textureSampleCompareLevel(map, smp, vec2<f32>(x, 0.5), 0.5));
}
";

fn measure(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    sampler: &wgpu::Sampler,
    source: &str,
) -> Option<[u8; 3]> {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("shadow smoothing"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let colour = [Some(wgpu::TextureFormat::R8Unorm.into())];
    let pipeline = |vs, depth: bool| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow smoothing"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(vs),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            depth_stencil: depth.then(|| wgpu::DepthStencilState {
                format: crate::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: (!depth).then(|| wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &colour,
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let texture = |width, height, format, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow smoothing"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
    };
    let map = texture(
        64,
        64,
        crate::DEPTH_FORMAT,
        wgpu::TextureUsages::TEXTURE_BINDING,
    );
    let out = texture(
        3,
        1,
        wgpu::TextureFormat::R8Unorm,
        wgpu::TextureUsages::COPY_SRC,
    );
    let (map_view, out_view) = (
        map.create_view(&Default::default()),
        out.create_view(&Default::default()),
    );
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shadow smoothing"),
        size: 256,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let compare = pipeline("vs", false);
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &compare.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&map_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &map_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&pipeline("vs_map", true));
        pass.draw(0..6, 0..1);
    }
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &out_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&compare);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
    enc.copy_texture_to_buffer(
        out.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(1),
            },
        },
        out.size(),
    );
    queue.submit([enc.finish()]);
    let (done, mapped) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = done.send(r.is_ok());
    });
    device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    if !mapped.try_recv().unwrap_or(false) {
        return None;
    }
    let data = read.slice(..).get_mapped_range();
    Some([data[0], data[1], data[2]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_that_does_not_smooth_is_found_out_and_helped() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("no graphics card: not tested");
            return;
        };
        if adapter.get_info().backend == wgpu::Backend::Gl {
            eprintln!("OpenGL: not tested");
            return;
        }
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let rough = sampler_with(&device, wgpu::FilterMode::Nearest);
        assert_eq!(smooths(&device, &queue, &rough), Some(false));
        let helped = measure(&device, &queue, &rough, &own_smoothing(PROBE)).unwrap();
        assert!(
            helped[0] < 10 && (120..136).contains(&helped[1]) && helped[2] > 245,
            "{helped:?}"
        );
    }

    #[test]
    fn every_shadow_look_up_of_the_scene_can_be_smoothed_by_the_shader() {
        let source = own_smoothing(&crate::shaders::scene_shader_for(
            false,
            crate::ArrayPath::Storage,
        ));
        assert!(!source.contains(COMPARE));
        let module = naga::front::wgsl::parse_str(&source).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }
}
