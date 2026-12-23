//! The materials' uniform values, many to one buffer. A buffer of its own for each took 64 KB
//! on DirectX 12, where every buffer is a resource with that alignment, for some 200 bytes: a
//! hundred megabytes for a map's 1,600 materials.
use crate::*;

/// One buffer's size: what DirectX 12 takes for the smallest one anyway.
const PAGE: u64 = 64 << 10;

/// A material's place in a buffer it shares with others.
#[derive(Clone)]
pub(crate) struct UniformSlice {
    pub(crate) buffer: wgpu::Buffer,
    pub(crate) offset: u64,
}

impl UniformSlice {
    pub(crate) fn binding(&self) -> wgpu::BindingResource<'_> {
        wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &self.buffer,
            offset: self.offset,
            size: std::num::NonZeroU64::new(std::mem::size_of::<MaterialUniform>() as u64),
        })
    }
}

/// The buffer being filled. A place is never given out twice: a recorded render bundle may
/// still draw with a freed material's bind group. A buffer goes once nothing is bound to it,
/// so it lives as long as the last of its materials, which a tile makes and frees together.
#[derive(Default)]
pub(crate) struct UniformPages {
    page: Option<(wgpu::Buffer, u64)>,
}

impl UniformPages {
    pub(crate) fn put(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uniform: &MaterialUniform,
    ) -> UniformSlice {
        let bytes = bytemuck::bytes_of(uniform);
        let align = u64::from(device.limits().min_uniform_buffer_offset_alignment);
        let stride = (bytes.len() as u64).next_multiple_of(align.max(16));
        if self.page.as_ref().is_none_or(|p| p.1 + stride > PAGE) {
            self.page = try_create_buffer(
                device,
                &wgpu::BufferDescriptor {
                    label: Some("material values"),
                    size: PAGE,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                },
            )
            .map(|b| (b, 0));
        }
        let Some((buffer, top)) = &mut self.page else {
            // (no memory for a page: a small one of its own, the next asks for a page again)
            let buffer = buffer_init(device, queue, None, bytes, wgpu::BufferUsages::UNIFORM);
            return UniformSlice { buffer, offset: 0 };
        };
        let offset = *top;
        *top += stride;
        queue.write_buffer(buffer, offset, bytes);
        UniformSlice {
            buffer: buffer.clone(),
            offset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map's worth of different materials in a handful of buffers, each with its own place,
    /// and a new texture on one leaves its values where they were.
    #[test]
    fn materials_share_their_buffers_and_never_a_place() {
        let r = crate::tests::skinning::noop_renderer();
        let mut scene = r.new_scene();
        for i in 0..1000 {
            let color = [i as f32 / 1000.0, 0.0, 0.0, 1.0];
            r.add_material(&mut scene, None, AlphaMode::Opaque, color, false);
        }
        let mut buffers: Vec<wgpu::Buffer> = Vec::new();
        let mut places = std::collections::HashSet::new();
        for m in &scene.materials {
            let b = buffers.iter().position(|b| *b == m.buf.buffer);
            let b = b.unwrap_or_else(|| {
                buffers.push(m.buf.buffer.clone());
                buffers.len() - 1
            });
            assert!(places.insert((b, m.buf.offset)));
            assert!(m.buf.offset + std::mem::size_of::<MaterialUniform>() as u64 <= PAGE);
        }
        assert!(buffers.len() <= 5, "{} buffers", buffers.len());
        // a freed material's place is not handed on
        r.free_material(&mut scene, 0);
        r.prepare(&mut scene);
        let id = r.add_material(&mut scene, None, AlphaMode::Opaque, [0.5; 4], true);
        let m = &scene.materials[id];
        let b = buffers.iter().position(|b| *b == m.buf.buffer);
        assert!(b.is_none_or(|b| !places.contains(&(b, m.buf.offset))));
    }

    /// What a shader reads through each place on a real driver is what was put there.
    #[test]
    #[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
    fn a_shader_reads_each_materials_own_values() {
        const N: u64 = 600;
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(
                "@group(0) @binding(0) var<uniform> color: vec4<f32>;
                 @group(0) @binding(1) var<storage, read_write> out: vec4<f32>;
                 @compute @workgroup_size(1) fn main() { out = color; }"
                    .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &shader,
            entry_point: None,
            compilation_options: Default::default(),
            cache: None,
        });
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: N * 256,
                usage,
                mapped_at_creation: false,
            })
        };
        let out = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let read = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let mut pages = UniformPages::default();
        let mut encoder = device.create_command_encoder(&Default::default());
        for i in 0..N {
            let mut u = <MaterialUniform as bytemuck::Zeroable>::zeroed();
            u.color = [i as f32, 1.0, 2.0, 3.0];
            let place = pages.put(&device, &queue, &u);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: place.binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &out,
                            offset: i * 256,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            });
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&out, 0, &read, 0, N * 256);
        queue.submit([encoder.finish()]);
        read.slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = read.slice(..).get_mapped_range();
        for i in 0..N as usize {
            let got: [f32; 4] = bytemuck::pod_read_unaligned(&bytes[i * 256..i * 256 + 16]);
            assert_eq!(got, [i as f32, 1.0, 2.0, 3.0]);
        }
    }
}
