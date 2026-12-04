//! Real D3D12/WARP frames across classic/Enhanced rebuilds; no fallback counts as success.
use glam::{DVec3, Mat4, Vec2, Vec3};
use omsi_geometry::MeshData;
use omsi_render::{AlphaMode, Camera, LightMode, Lighting, PointLight, RenderOptions, Renderer};

#[test]
#[ignore = "requires Windows D3D12 WARP; adaptive-graphics.yml"]
fn warp_frames_keep_shared_options_across_mode_rebuilds() {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: true,
        ..Default::default()
    }))
    .expect("D3D12 WARP adapter");
    let info = adapter.get_info();
    assert_eq!(info.backend, wgpu::Backend::Dx12);
    assert_eq!(
        info.device_type,
        wgpu::DeviceType::Cpu,
        "expected WARP: {info:?}"
    );
    println!("actual adapter: {info:?}");
    let base = RenderOptions {
        msaa: 1,
        shadow_size: 256,
        no_enhanced: false,
        ssao: true,
        reflections: true,
        volumetric_fog: false,
        ..Default::default()
    };
    let mut renderer = pollster::block_on(Renderer::new_on(
        adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        base,
    ))
    .expect("WARP renderer");
    let mut scene = renderer.new_scene();
    let quad = MeshData {
        positions: vec![
            Vec3::new(-2.0, 6.0, 0.0),
            Vec3::new(2.0, 6.0, 0.0),
            Vec3::new(2.0, 6.0, 3.0),
            Vec3::new(-2.0, 6.0, 3.0),
        ],
        normals: vec![-Vec3::Y; 4],
        uvs: vec![Vec2::ZERO; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![(0, 6, 0)],
        one_sided: false,
    };
    let mesh = renderer.add_mesh(&mut scene, &quad);
    let red = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.8, 0.1, 0.05, 1.0],
        false,
    );
    renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![red]);
    scene.lights.push(PointLight {
        position: DVec3::new(0.0, 2.0, 3.0),
        radius: 12.0,
        intensity: 20.0,
        color: [1.0; 3],
        mode: LightMode::Enhanced,
        ..Default::default()
    });
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 1.5),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 70.0,
        near: 0.1,
        far: 200.0,
    };
    let cases = [
        (
            "vanilla",
            RenderOptions {
                no_enhanced: true,
                ssao: false,
                ..base
            },
        ),
        (
            "vanilla-plus",
            RenderOptions {
                no_enhanced: true,
                ssao: true,
                ..base
            },
        ),
        ("enhanced", base),
        (
            "vanilla-plus-fsr1",
            RenderOptions {
                no_enhanced: true,
                ssao: true,
                fsr1: true,
                render_scale: 0.75,
                ..base
            },
        ),
    ];
    for (name, options) in cases {
        renderer.rebuild_with(&mut scene, options);
        assert_eq!(
            renderer.options.shadow_size, 256,
            "{name}: requested shadow resolution changed"
        );
        assert_eq!(
            renderer.options.fsr1, options.fsr1,
            "{name}: upscaler initialization fell back"
        );
        let lighting = Lighting {
            enhanced: !options.no_enhanced,
            shadows: true,
            wetness: 0.7,
            sun_dir: Vec3::new(0.4, -0.6, 0.7).normalize(),
            ..Default::default()
        };
        let validation = renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let internal = renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Internal);
        let mut pixels = Vec::new();
        for _ in 0..3 {
            pixels = renderer
                .render_to_image(&mut scene, 96, 64, &camera, &lighting)
                .expect(name);
        }
        assert!(
            pollster::block_on(internal.pop()).is_none(),
            "{name}: internal GPU error"
        );
        assert!(
            pollster::block_on(validation.pop()).is_none(),
            "{name}: GPU validation error"
        );
        assert!(renderer.device_lost().is_none(), "{name}: device loss");
        assert_eq!(
            renderer.options.fsr1, options.fsr1,
            "{name}: upscaler frame fell back"
        );
        assert_eq!(pixels.len(), 96 * 64 * 4);
        let first = &pixels[..4];
        assert!(
            pixels.chunks_exact(4).any(|p| p != first),
            "{name}: empty/flat image"
        );
        if let Some(dir) = std::env::var_os("ADAPTIVE_TEST_OUTPUT") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            image::save_buffer(
                dir.join(format!("{name}.png")),
                &pixels,
                96,
                64,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        println!(
            "{name}: frames/readback passed, timings {:?}",
            renderer.gpu_pass_times()
        );
    }
}
