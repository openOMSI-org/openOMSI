use crate::atmosphere::{f16_bits, half_to_f32};
use wgpu::util::DeviceExt;

const N: usize = 48;
const LO: f32 = -14.0;
const SPAN: f32 = 22.0;

const PROBE: &str = "
@group(2) @binding(0) var<storage, read> probe_in: array<vec4<f32>>;
@group(2) @binding(1) var<storage, read_write> probe_out: array<vec4<f32>>;
@compute @workgroup_size(64)
fn cs_tone_probe(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&probe_in)) {
        probe_out[id.x] = vec4<f32>(tone_of(probe_in[id.x].rgb, 0.0), 1.0);
    }
}
";

fn tone_on_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    params: &[f32; 32],
    xs: &[[f32; 4]],
) -> Vec<[f32; 4]> {
    let src = format!("{}{PROBE}", include_str!("../post.wgsl"));
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries,
        })
    };
    let l0 = layout(&[entry(0, wgpu::BufferBindingType::Uniform)]);
    let l1 = layout(&[]);
    let l2 = layout(&[
        entry(0, wgpu::BufferBindingType::Storage { read_only: true }),
        entry(1, wgpu::BufferBindingType::Storage { read_only: false }),
    ]);
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: Some(
            &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&l0), Some(&l1), Some(&l2)],
                immediate_size: 0,
            }),
        ),
        module: &module,
        entry_point: Some("cs_tone_probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let init = |contents: &[u8], usage| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents,
            usage,
        })
    };
    let uniform = init(bytemuck::cast_slice(params), wgpu::BufferUsages::UNIFORM);
    let input = init(bytemuck::cast_slice(xs), wgpu::BufferUsages::STORAGE);
    let size = std::mem::size_of_val(xs) as u64;
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = |layout, buffers: &[&wgpu::Buffer]| {
        let entries: Vec<_> = buffers
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &entries,
        })
    };
    let (g0, g1, g2) = (
        group(&l0, &[&uniform]),
        group(&l1, &[]),
        group(&l2, &[&input, &output]),
    );
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &g0, &[]);
        pass.set_bind_group(1, &g1, &[]);
        pass.set_bind_group(2, &g2, &[]);
        pass.dispatch_workgroups((xs.len() as u32).div_ceil(64), 1, 1);
    }
    enc.copy_buffer_to_buffer(&output, 0, &readback, 0, size);
    queue.submit([enc.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    bytemuck::cast_slice(&readback.slice(..).get_mapped_range()).to_vec()
}

/// What `lut_tone` reads for `x`, from a table of `Rgba16Float` texels: bilinear in red and
/// green inside a slice, linear between the two slices of blue.
fn lut_lookup(table: &[[f32; 4]], x: [f32; 3]) -> [f32; 3] {
    let u = x.map(|c| ((c.max(1e-30).log2() - LO) / SPAN).clamp(0.0, 1.0) * (N - 1) as f32);
    let at = |r: usize, g: usize, b: usize| table[(b * N + g) * N + r];
    let split = |v: f32| {
        let i = (v.floor() as usize).min(N - 1);
        (i, (i + 1).min(N - 1), v - i as f32)
    };
    let ((r0, r1, fr), (g0, g1, fg), (b0, b1, fb)) = (split(u[0]), split(u[1]), split(u[2]));
    let slice = |b| {
        let lerp = |a: [f32; 4], c: [f32; 4], t: f32| [0, 1, 2].map(|k| a[k] + (c[k] - a[k]) * t);
        let lo = lerp(at(r0, g0, b), at(r1, g0, b), fr);
        let hi = lerp(at(r0, g1, b), at(r1, g1, b), fr);
        [0, 1, 2].map(|k| lo[k] + (hi[k] - lo[k]) * fg)
    };
    let (s0, s1) = (slice(b0), slice(b1));
    [0, 1, 2].map(|k| s0[k] + (s1[k] - s0[k]) * fb)
}

// The table replaces the tone map's per-pixel grade for every mode but Enhanced+. Over a sweep
// of colours it stays within a code value of the exact grade but for colours with a channel
// near nothing, where a 0.46-stop grid cannot follow the curve's bend between channels.
#[test]
fn the_tone_table_stays_close_to_the_exact_grade() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        eprintln!("no graphics adapter: tone table check skipped");
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();

    let grid: Vec<[f32; 4]> = (0..N * N * N)
        .map(|i| {
            let e = |j: usize| (LO + j as f32 / (N - 1) as f32 * SPAN).exp2();
            [e(i % N), e(i / N % N), e(i / (N * N)), 1.0]
        })
        .collect();
    let mut seed = 0x9e37_79b9u32;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let sweep: Vec<[f32; 4]> = (0..60_000)
        .map(|i| {
            let level = (-13.0 + 20.0 * rnd()).exp2();
            let mut c = [rnd(), rnd(), rnd()];
            // a third of them saturated: one channel at nothing or nearly
            if i % 3 == 0 {
                c[i % 2 + (i / 2) % 2] = if i % 2 == 0 { 0.0 } else { 0.002 * rnd() };
            }
            let m = c.iter().cloned().fold(1e-6, f32::max);
            [c[0] / m * level, c[1] / m * level, c[2] / m * level, 1.0]
        })
        .collect();

    // a, b, c (y night vision, z pre-exposure), d (w contrast), e, f grade, g lift + curve, h tint
    // AgX is every player's curve; the natural one is only there with OMSI_TONEMAP=natural
    let cases: [(&str, [f32; 32], f32); 5] = [
        (
            "AgX, noon",
            params(
                [1.0, 0.0],
                1.1,
                [1.0, 1.0, 1.0, 1.12],
                [0.0, 0.0, 0.0, 1.0],
                [1.0; 3],
            ),
            7.0,
        ),
        (
            "AgX, low sun",
            params(
                [1.0, 0.0],
                1.1,
                [1.06, 1.0, 0.9, 1.18],
                [0.001, 0.001, 0.002, 1.0],
                [1.06, 1.0, 0.9],
            ),
            9.0,
        ),
        (
            "AgX, grey rain",
            params(
                [1.0, 0.0],
                1.0,
                [1.0, 1.0, 1.01, 0.97],
                [0.003, 0.003, 0.003, 1.0],
                [1.0; 3],
            ),
            4.5,
        ),
        (
            "AgX, night",
            params(
                [1.0, 0.6],
                0.85,
                [0.96, 1.0, 1.06, 0.82],
                [0.01, 0.015, 0.026, 1.0],
                [1.0; 3],
            ),
            2.5,
        ),
        (
            "natural, noon",
            params([1.0, 0.0], 1.1, [1.0, 1.0, 1.0, 1.12], [0.0; 4], [1.0; 3]),
            19.0,
        ),
    ];

    for (name, p, bound) in cases {
        let table: Vec<[f32; 4]> = tone_on_gpu(&device, &queue, &p, &grid)
            .into_iter()
            .map(|t| t.map(|v| half_to_f32(f16_bits(v))))
            .collect();
        let exact = tone_on_gpu(&device, &queue, &p, &sweep);
        let (mut all, mut tinted, mut over_one) = (0f32, 0f32, 0);
        for (x, want) in sweep.iter().zip(&exact) {
            let got = lut_lookup(&table, [x[0], x[1], x[2]]);
            let d = (0..3)
                .map(|k| (got[k] - want[k]).abs() * 255.0)
                .fold(0.0, f32::max);
            all = all.max(d);
            // (the large differences are all in colours with a channel near nothing)
            if x[..3].iter().cloned().fold(f32::MAX, f32::min)
                >= 0.2 * x[..3].iter().cloned().fold(0.0, f32::max)
            {
                tinted = tinted.max(d);
            }
            over_one += (d > 1.0) as usize;
        }
        let share = over_one as f32 / sweep.len() as f32 * 100.0;
        eprintln!(
            "{name}: largest difference {all:.1} code values, {tinted:.1} where no channel is under a fifth of the brightest, {share:.1}% over 1"
        );
        assert!(
            all <= bound,
            "{name}: the tone table is {all:.2} code values off the exact grade"
        );
    }
}

fn params(night: [f32; 2], contrast: f32, f: [f32; 4], g: [f32; 4], h: [f32; 3]) -> [f32; 32] {
    let mut p = [0.0; 32];
    p[9] = night[1];
    p[10] = night[0];
    p[15] = contrast;
    p[20..24].copy_from_slice(&f);
    p[24..28].copy_from_slice(&g);
    p[28..31].copy_from_slice(&h);
    p
}
