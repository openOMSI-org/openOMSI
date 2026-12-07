//! Native D3D12 WARP: real mirror geometry/depth, query resolve and image readback.
use glam::{DVec3, Mat4, Vec2, Vec3};
use omsi_geometry::MeshData;
use omsi_render::{AlphaMode, Camera, Lighting, RenderOptions, Renderer, Scene, TextureId};

fn quad(x: f32, y: f32, width: f32) -> MeshData {
    MeshData {
        positions: vec![
            Vec3::new(x - width, y, 0.5),
            Vec3::new(x + width, y, 0.5),
            Vec3::new(x + width, y, 2.5),
            Vec3::new(x - width, y, 2.5),
        ],
        normals: vec![-Vec3::Y; 4],
        uvs: vec![Vec2::ZERO; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![(0, 6, 0)],
        one_sided: false,
    }
}

fn frame(
    r: &mut Renderer,
    s: &mut Scene,
    ids: &[TextureId],
    camera: &Camera,
    enabled: bool,
) -> (Vec<TextureId>, Vec<u8>) {
    let lighting = Lighting {
        enhanced: false,
        shadows: false,
        ..Default::default()
    };
    r.begin_mirror_visibility_frame(96, 64, enabled, &lighting);
    let hidden = r.occluded_mirror_textures(s, ids, camera, 1.5);
    let pixels = r
        .render_to_image(s, 96, 64, camera, &lighting)
        .expect("main frame and readback");
    (hidden, pixels)
}

#[test]
#[ignore = "requires Windows D3D12 WARP; run by the standard Release Windows tests"]
fn warp_mirrors_require_fresh_complete_geometry_proofs() {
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
        "WARP required: {info:?}"
    );
    println!("actual adapter: {info:?}");
    let mut r = pollster::block_on(Renderer::new_on(
        adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            shadow_size: 256,
            no_enhanced: true,
            ssao: false,
            reflections: false,
            volumetric_fog: false,
            ..Default::default()
        },
    ))
    .expect("native renderer");
    let validation = r.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = r.device.push_error_scope(wgpu::ErrorFilter::Internal);
    let mut s = r.new_scene();
    let tex = r.add_render_texture(&mut s, 32, 32);
    assert!(r.clear_texture(&s, tex, wgpu::Color::RED));
    let mirror = r.add_material(&mut s, Some(tex), AlphaMode::Opaque, [1.0; 4], true);
    let wall_mat = r.add_material(&mut s, None, AlphaMode::Opaque, [0.2, 0.7, 0.2, 1.0], true);
    let clear_mat = r.add_material(&mut s, None, AlphaMode::Blend, [1.0, 1.0, 1.0, 0.0], true);
    let mesh = r.add_mesh(&mut s, &quad(0.0, 6.0, 0.8));
    r.add_instance(&mut s, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mirror]);
    let wall_mesh = r.add_mesh(&mut s, &quad(0.0, 4.0, 1.2));
    let wall = r.add_instance(
        &mut s,
        wall_mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![wall_mat],
    );
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 1.5),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 70.0,
        near: 0.1,
        far: 200.0,
    };
    assert_eq!(
        r.options.render_scale, 0.0,
        "exercise automatic native scale"
    );
    assert_eq!(r.scene_size(96, 64), (96, 64));
    let (_, baseline) = frame(&mut r, &mut s, &[tex], &camera, false);
    let mut hidden_frames = 0;
    let mut refresh = false;
    for _ in 0..16 {
        let (hidden, pixels) = frame(&mut r, &mut s, &[tex], &camera, true);
        hidden_frames += usize::from(hidden.contains(&tex));
        refresh |= hidden.is_empty();
        assert_eq!(
            pixels, baseline,
            "queries must never change the picture or depth"
        );
    }
    assert!(
        r.mirror_visibility_counts().0 > 0,
        "geometry queries were not submitted"
    );
    assert!(hidden_frames > 0, "fully covered mirror was never culled");
    assert!(refresh, "periodic refresh must render normally");

    // Switching to an existing material does not upload instance transforms.
    // A previously hidden mirror must still become visible immediately.
    r.set_material(&mut s, wall, 0, clear_mat);
    for _ in 0..4 {
        assert!(frame(&mut r, &mut s, &[tex], &camera, true).0.is_empty());
    }
    r.set_material(&mut s, wall, 0, wall_mat);

    // A spatially scaled scene must use its raster depth and rounded aspect.
    // The 0.61 scale deliberately produces a different aspect than 96x64.
    r.options.render_scale = 0.61;
    r.options.fsr1 = true;
    assert_ne!(r.scene_size(96, 64), (96, 64));
    let (_, scaled_baseline) = frame(&mut r, &mut s, &[tex], &camera, false);
    let mut scaled_hidden = 0;
    for _ in 0..16 {
        let (hidden, pixels) = frame(&mut r, &mut s, &[tex], &camera, true);
        scaled_hidden += usize::from(hidden.contains(&tex));
        assert_eq!(pixels, scaled_baseline, "FSR query changes the picture");
    }
    assert!(scaled_hidden > 0, "scaled mirror was never culled");
    r.options.fsr1 = false;
    r.options.render_scale = 0.0;

    // A changed camera must reject a delayed result before drawing the new view.
    let moved = Camera { yaw: 2.0, ..camera };
    assert!(frame(&mut r, &mut s, &[tex], &moved, true).0.is_empty());
    // Moving occluder: pending instance writes must reject the old zero immediately.
    r.set_transform(
        &mut s,
        wall,
        DVec3::ZERO,
        Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0)),
    );
    for _ in 0..5 {
        assert!(
            frame(&mut r, &mut s, &[tex], &camera, true).0.is_empty(),
            "partially visible mirror"
        );
    }
    // A second visible surface using the same texture defeats the entire hidden proof.
    r.set_transform(&mut s, wall, DVec3::ZERO, Mat4::IDENTITY);
    let side = r.add_mesh(&mut s, &quad(2.4, 6.0, 0.4));
    r.add_instance(&mut s, side, DVec3::ZERO, Mat4::IDENTITY, vec![mirror]);
    for _ in 0..5 {
        assert!(
            frame(&mut r, &mut s, &[tex], &camera, true).0.is_empty(),
            "shared visible surface"
        );
    }
    r.set_params(&mut s, wall, &[], false, &[]);
    for _ in 0..4 {
        assert!(
            frame(&mut r, &mut s, &[tex], &camera, true).0.is_empty(),
            "visible/newly revealed mirror"
        );
    }
    assert!(
        frame(&mut r, &mut s, &[tex], &camera, false).0.is_empty(),
        "disabled/multiview fallback"
    );
    assert!(
        frame(&mut r, &mut s, &[usize::MAX], &camera, true)
            .0
            .is_empty(),
        "unknown texture"
    );
    assert!(
        pollster::block_on(internal.pop()).is_none(),
        "internal GPU error"
    );
    assert!(
        pollster::block_on(validation.pop()).is_none(),
        "GPU validation error"
    );
    assert!(r.device_lost().is_none(), "device loss");
    println!("query/skip counts: {:?}", r.mirror_visibility_counts());
}
