//! Exercise FXC's optimizer, which WGSL validation and HLSL generation cannot test.
use crate::*;

mod dirt;

#[test]
#[ignore = "requires a DX12 adapter and the Windows FXC compiler"]
fn enhanced_scene_compiles_with_optimized_fxc() {
    compile_scene_with_optimized_fxc("fs_enhanced", &[]);
}

/// The vanilla scene's fragment shader, with every pipeline constant `SceneBase::pipeline`
/// sets: FXC's optimizer overflowed its 32 MB stack on one of them (the game died at start
/// on DX12 without DXC, `renderer pipelines N has overflowed its stack`).
#[test]
#[ignore = "requires a DX12 adapter and the Windows FXC compiler"]
fn vanilla_scene_compiles_with_optimized_fxc() {
    for bits in 0..64u32 {
        let flag = |b: u32| if bits & (1 << b) != 0 { 1.0 } else { 0.0 };
        let constants = [
            ("ALPHA_TEST", flag(0)),
            ("ALPHA_TO_COVERAGE", flag(1)),
            ("TERRAIN_PAINT", flag(2)),
            ("DETAILED_TREES", flag(3)),
            ("RICH", flag(4)),
            ("DIRT", flag(5)),
        ];
        eprintln!("fs_main {constants:?}");
        compile_scene_with_optimized_fxc("fs_main", &constants);
    }
}

fn compile_scene_with_optimized_fxc(fs: &str, constants: &[(&str, f64)]) {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::DX12;
    // Debug instance flags disable FXC optimization and hide the stack overflow.
    descriptor.flags = wgpu::InstanceFlags::empty();
    descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    let instance = wgpu::Instance::new(descriptor);
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).expect("DX12 adapter");
    let (device, _) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("DX12 device");
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("enhanced FXC regression"),
        source: wgpu::ShaderSource::Wgsl(shaders::scene_shader_dx12(ArrayPath::Storage).into()),
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
    let buffers = [wgpu::VertexBufferLayout {
        array_stride: 32,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &attributes,
    }];
    let target = Some(wgpu::ColorTargetState {
        format: wgpu::TextureFormat::Rgba16Float,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    });
    let vs = if fs == "fs_enhanced" {
        "vs_enhanced_main"
    } else {
        "vs_main"
    };
    let _ = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("optimized scene FXC regression"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some(vs),
            buffers: &buffers,
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fs),
            targets: &[target.clone(), target],
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
        }),
        multiview_mask: None,
        cache: None,
    });
}

/// Pixel readback through the production renderer: indexed/instanced textured meshes,
/// a hidden instance, a translated instance and overlapping depth in all three modes.
/// Run in separate processes for each hot-shader A/B so global adapter state cannot leak.
#[test]
#[ignore = "requires Windows DX12 (hardware or WARP)"]
fn dx12_scene_pixels() {
    let _ = env_logger::try_init();
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::DX12;
    descriptor.flags = wgpu::InstanceFlags::empty(); // exercise optimized shader code
    descriptor.backend_options.dx12.shader_compiler = match std::env::var("DX12_AB_DXC") {
        Ok(dxc_path) => wgpu::Dx12Compiler::DynamicDxc { dxc_path },
        Err(_) => wgpu::Dx12Compiler::Fxc,
    };
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: true, // reproducible WARP on hosted Windows runners
        ..Default::default()
    }))
    .expect("DX12 WARP adapter");
    eprintln!("DX12 pixel adapter: {:?}", adapter.get_info());
    let source = shaders::scene_shader_dx12(ArrayPath::Storage);
    if let Some(start) = source.find("// DX12_AB=") {
        eprintln!("{}", source[start..].lines().next().unwrap());
    } else if std::env::var_os("OMSI_SHADER_HOT").is_some() {
        panic!("diagnostic shader override did not load");
    }
    let mut renderer = pollster::block_on(Renderer::new_on(
        adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            street_light: Some(false),
            ..Default::default()
        },
    ))
    .expect("DX12 pixel renderer");
    let mut scene = renderer.new_scene();
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-1.0, 0.0, -1.0),
                Vec3::new(1.0, 0.0, -1.0),
                Vec3::new(1.0, 0.0, 1.0),
                Vec3::new(-1.0, 0.0, 1.0),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::splat(0.5); 4],
            indices: vec![0, 1, 2, 0, 2, 3],
            ranges: vec![(0, 6, 0)],
            one_sided: false,
        },
    );
    let mut materials = Vec::new();
    for rgba in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
        let tex = renderer.add_texture(
            &mut scene,
            &omsi_texture::Image {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
                has_alpha: false,
            },
            false,
        );
        materials.push(renderer.add_material(
            &mut scene,
            Some(tex),
            AlphaMode::Opaque,
            [1.0; 4],
            true,
        ));
    }
    // Allocate a hidden instance first: draw-list indices must not become model indices.
    // Same-material instances exercise batching and base-instance offsets.
    let hidden = renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::new(0.0, 2.0, 0.0),
        Mat4::IDENTITY,
        vec![materials[2]],
    );
    scene.instances[hidden].visible = false;
    for x in [-2.0, 2.0] {
        renderer.add_instance(
            &mut scene,
            mesh,
            DVec3::new(x, 4.0, 0.0),
            Mat4::IDENTITY,
            vec![materials[0]],
        );
    }
    renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::new(0.0, 5.0, 0.0),
        Mat4::from_scale(Vec3::splat(3.0)),
        vec![materials[2]],
    );
    renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::new(0.0, 3.0, 0.0),
        Mat4::IDENTITY,
        vec![materials[1]],
    );
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 100.0,
    };
    for (name, classic, enhanced) in [
        ("vanilla", true, false),
        ("vanilla-plus", false, false),
        ("enhanced", false, true),
    ] {
        let lighting = Lighting {
            classic,
            enhanced,
            shadows: false,
            fog_density: 0.0,
            sun_dir: -Vec3::Y,
            ..Default::default()
        };
        let rgba = renderer
            .render_to_image(&mut scene, 96, 96, &camera, &lighting)
            .expect("pixel readback");
        if let Ok(dir) = std::env::var("DX12_AB_IMAGES") {
            std::fs::create_dir_all(&dir).unwrap();
            image::save_buffer(
                std::path::Path::new(&dir).join(format!("{name}.png")),
                &rgba,
                96,
                96,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        // Check spatial coverage, texture channels and front-to-back depth rather
        // than accepting a successful submission or an entirely grey picture.
        for (x, y, channel) in [(24, 48, 0), (72, 48, 0), (48, 48, 1), (48, 24, 2)] {
            let p = &rgba[(y * 96 + x) * 4..][..3];
            assert!(
                p[channel] > 40
                    && (0..3).all(|c| c == channel || p[channel] > p[c].saturating_add(25)),
                "{name} ({x},{y}) expected channel {channel}, got {p:?}"
            );
        }
    }
}
