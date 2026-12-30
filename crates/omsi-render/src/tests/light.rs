use super::*;

#[test]
fn the_wide_correction_is_for_the_day_and_a_night_keeps_the_old_metering() {
    let m = meter_tuning();
    // by day (the light model's pre-exposure under half a stop): a tunnel's darkness is made
    // up, most of it, over the whole reach
    assert_eq!(
        shortfall_adaptation(-1.0, m[3], m[0]),
        (m[3], METER_SHORTFALL_GAIN)
    );
    // by night (past a pre-exposure of seven) the brightening is gone and the old share of
    // the shortfall is back: the light model's exposure is the eye's adaptation there
    assert_eq!(shortfall_adaptation(8.0, m[3], m[0]), (0.0, m[0]));
    // through the dusk it gives way smoothly, never above the day's reach, and the old
    // gentle reach (1.6 EV) is all there is by the time the sky is dark
    let mut last = (f32::MAX, f32::MAX);
    for k in 0..=40 {
        let (reach, gain) = shortfall_adaptation(k as f32 * 0.25, m[3], m[0]);
        assert!(
            reach <= last.0 + 1e-6 && gain <= last.1 + 1e-6 && reach <= m[3],
            "{k}: {reach} {gain}"
        );
        last = (reach, gain);
    }
    assert!(shortfall_adaptation(3.0, m[3], m[0]).0 <= 1.6 + 1e-6);
}

#[test]
fn only_the_night_is_lifted() {
    let ln = std::f32::consts::LN_2;
    assert_eq!(night_lift(0.0), 0.0);
    assert_eq!(night_lift(4.0 * ln), 0.0);
    assert_eq!(night_lift(9.0 * ln), 1.4);
}

#[test]
fn a_display_keeps_its_brightness_under_the_night_lift() {
    for log2_pre in [0.0, 5.0, 6.0, 9.0] {
        let log_pre = log2_pre * std::f32::consts::LN_2;
        let lift = night_lift(log_pre);
        for metered in [-1.0f32, -0.3, 0.0, 0.4, 1.6] {
            let shown = undo_metering(metered + lift, log_pre) * lift.exp2();
            assert!((shown - (-metered).exp2().clamp(0.7, 1.6)).abs() < 1e-5);
        }
    }
}

/// A port of ssao.wgsl `bounce_pack` / `bounce_unpack` (which the scene shader repeats): the
/// colour of the bounced light survives the two channels to five bits, and its luminance
/// exactly.
#[test]
fn the_bounced_light_packs_and_unpacks() {
    const RANGE: f32 = 2.0;
    let pack = |e: [f32; 3]| {
        let y = 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
        if y < 1e-6 {
            return (0.0, 0.0);
        }
        let u = (e[0] / y / RANGE).clamp(0.0, 1.0);
        let v = (e[2] / y / RANGE).clamp(0.0, 1.0);
        (y, (u * 31.0).round() * 32.0 + (v * 31.0).round())
    };
    let unpack = |(y, a): (f32, f32)| {
        let iu = (a / 32.0 + 0.001).floor();
        let iv = a - iu * 32.0;
        let r = iu / 31.0 * RANGE * y;
        let b = iv / 31.0 * RANGE * y;
        [r, ((y - 0.2126 * r - 0.0722 * b) / 0.7152).max(0.0), b]
    };
    for e in [
        [1.0, 1.0, 1.0],
        [0.9, 0.5, 0.2],
        [0.05, 0.4, 0.6],
        [0.5, 0.2, 0.1],
        [0.0, 0.0, 0.0],
    ] {
        let d = unpack(pack(e));
        let (y, yd) = (
            0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2],
            0.2126 * d[0] + 0.7152 * d[1] + 0.0722 * d[2],
        );
        assert!((y - yd).abs() <= 1e-4 + y * 0.02, "{e:?} -> {d:?}");
        for k in 0..3 {
            assert!(
                (e[k] - d[k]).abs() <= 0.08 * RANGE * y.max(0.01) + 1e-4,
                "{e:?} -> {d:?}"
            );
        }
    }
    // the same constant stands in both shaders
    assert!(include_str!("../ssao.wgsl").contains("const BOUNCE_RANGE: f32 = 2.0;"));
    assert!(
        include_str!("../shaders/scene/02_bindings.wgsl").contains("let r = iu / 31.0 * 2.0 * y;")
    );
}

/// The blur of the bounced light (ssao.wgsl `fs_blur`): it weighs half on the window's rim and
/// nothing past it, or a single hit stands in the picture as a square (#5511), and each of the
/// sixteen rotations of the 4x4 pattern weighs the same, or the pattern stands as a grid.
#[test]
fn the_bounced_lights_blur_leaves_no_square_and_no_grid() {
    let src = include_str!("../ssao.wgsl");
    let bounce = &src[src.find("let gtol =").expect("the bounce's blur")..];
    let number = |before: &str| -> i32 {
        let at = bounce
            .find(before)
            .unwrap_or_else(|| panic!("no `{before}`"))
            + before.len();
        let end = bounce[at..].find([';', ',', ' ', ')']).unwrap();
        bounce[at..at + end].parse().unwrap()
    };
    let (lo, hi) = (number("var x = "), number("x <= "));
    assert_eq!((lo, hi), (number("var y = "), number("y <= ")));
    let flat = number("f32(min(");
    let top = number(&format!("f32(min({flat}, "));
    assert!(bounce.contains(&format!(
        "f32(min({flat}, {top} - abs(x)) * min({flat}, {top} - abs(y)))"
    )));
    let tent = |k: i32| flat.min(top - k.abs());
    assert_eq!((2 * tent(lo), 2 * tent(hi)), (flat, flat));
    // one step past the window the weight is nothing: it is never cut off
    assert_eq!((tent(lo - 1), tent(hi + 1)), (0, 0));
    let mut share = [0; 4];
    for k in lo..=hi {
        assert!(tent(k) > 0);
        share[k.rem_euclid(4) as usize] += tent(k);
    }
    assert_eq!(share, [share[0]; 4]);
}

#[test]
fn the_bounce_history_is_dropped_after_a_cut() {
    use glam::{DVec3, Mat4, Vec3};
    let vp = Mat4::perspective_rh(1.0, 1.7, 0.1, 1000.0);
    let view = Mat4::look_to_rh(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
    let prev = Some((vp * view, DVec3::ZERO, (1280, 720), Vec3::ZERO, Vec3::NEG_Z));
    let valid = |prev, pos: Vec3, fwd: Vec3, size, dt| {
        bounce_history(prev, view, DVec3::ZERO, size, pos, fwd, dt).1
    };
    assert_eq!(
        valid(
            prev,
            Vec3::new(0.1, 0.0, 0.0),
            Vec3::NEG_Z,
            (1280, 720),
            1.0 / 60.0
        ),
        1.0
    );
    // another view (the cab to the outside), a jump, another size, a pause, a turn
    assert_eq!(
        valid(
            prev,
            Vec3::new(0.0, 0.0, -300.0),
            Vec3::NEG_Z,
            (1280, 720),
            0.016
        ),
        0.0
    );
    assert_eq!(valid(prev, Vec3::ZERO, Vec3::Z, (1280, 720), 0.016), 0.0);
    assert_eq!(
        valid(prev, Vec3::ZERO, Vec3::NEG_Z, (1920, 1080), 0.016),
        0.0
    );
    assert_eq!(valid(prev, Vec3::ZERO, Vec3::NEG_Z, (1280, 720), 2.0), 0.0);
    assert_eq!(
        valid(None, Vec3::ZERO, Vec3::NEG_Z, (1280, 720), 0.016),
        0.0
    );
    // a standing camera maps every point to itself
    let (m, ok) = bounce_history(
        prev,
        view,
        DVec3::ZERO,
        (1280, 720),
        Vec3::ZERO,
        Vec3::NEG_Z,
        0.016,
    );
    assert_eq!(ok, 1.0);
    let c = Mat4::from_cols_array_2d(&m) * glam::Vec4::new(1.0, 2.0, -10.0, 1.0);
    let d = (vp * view) * glam::Vec4::new(1.0, 2.0, -10.0, 1.0);
    assert!((c - d).length() < 1e-3);
}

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
