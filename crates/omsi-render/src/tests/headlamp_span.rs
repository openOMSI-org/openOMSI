//! The part of a view ray a headlamp can light (`headlamp_span` in lamp_air.wgsl).

use crate::*;

fn function(text: &str, name: &str) -> String {
    let from = text.find(&format!("fn {name}(")).unwrap();
    let to = from + text[from..].find("\n}\n").unwrap() + 3;
    text[from..to].to_string()
}

/// Nothing the lamp lights is left out, and the stretch is much shorter than the ray.
#[test]
#[ignore = "requires a graphics adapter"]
fn a_beam_is_dark_outside_its_stretch_of_the_ray() {
    let air = include_str!("../lamp_air.wgsl");
    let mut source: String = ["headlamp", "clip_span", "headlamp_span"]
        .map(|f| function(air, f))
        .concat();
    source.push_str(
        "@group(0) @binding(0) var<storage, read_write> out: array<vec4<f32>>;
        fn h(n: u32) -> f32 { return fract(sin(f32(n) * 12.9898) * 43758.547) * 2.0 - 1.0; }
        @compute @workgroup_size(64)
        fn main(@builtin(global_invocation_id) id: vec3<u32>) {
            let k = id.x * 9u;
            let o = vec3<f32>(h(k), h(k + 1u), 0.1 * h(k + 2u)) * 30.0;
            let d = normalize(vec3<f32>(h(k + 3u), h(k + 4u), 0.3 * h(k + 5u)) + vec3<f32>(1e-4));
            let dir = normalize(vec3<f32>(h(k + 6u), h(k + 7u), 0.1 * h(k + 8u)) + vec3<f32>(1e-4));
            let low = (id.x & 1u) == 0u;
            let s = headlamp_span(vec2<f32>(0.0, 80.0), o, d, dir, low, 40.0);
            var lost = 0.0;
            var inside = 0.0;
            for (var i = 0u; i < 800u; i = i + 1u) {
                let t = (f32(i) + 0.5) * 0.1;
                let p = o + d * t;
                if (length(p) > 40.0) { continue; }
                let light = headlamp(normalize(p), dir, low);
                if (t < s.x - 1e-3 || t > s.y + 1e-3) { lost = max(lost, light); }
                else { inside = max(inside, light); }
            }
            out[id.x] = vec4<f32>(lost, inside, max(s.y - s.x, 0.0), 0.0);
        }",
    );
    const RAYS: u64 = 4096;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions::default(),
    ))
    .unwrap();
    let module = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = r
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
    let buffer = |usage| {
        r.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: RAYS * 16,
            usage,
            mapped_at_creation: false,
        })
    };
    let out = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
    let read = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let group = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: out.as_entire_binding(),
        }],
    });
    let mut encoder = r.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(RAYS as u32 / 64, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&out, 0, &read, 0, RAYS * 16);
    r.queue.submit([encoder.finish()]);
    read.slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.unwrap());
    r.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = read.slice(..).get_mapped_range();
    let rays: &[[f32; 4]] = bytemuck::cast_slice(&data);
    let lost = rays.iter().map(|r| r[0]).fold(0.0, f32::max);
    let brightest = rays.iter().map(|r| r[1]).fold(0.0, f32::max);
    let mean = rays.iter().map(|r| r[2]).sum::<f32>() / RAYS as f32;
    assert!(brightest > 0.5, "{brightest}");
    assert!(lost < 1e-3, "{lost}");
    assert!(mean < 30.0, "{mean}");
}
