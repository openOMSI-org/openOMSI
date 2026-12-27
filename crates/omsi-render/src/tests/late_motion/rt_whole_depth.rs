use super::*;

/// #3809: without multisampling (always so with DLSS, FSR 3 and MetalFX) the prepass leaves out
/// what a model draws after its first pane that writes depth. The rays still start from it: the
/// seat drawn after the pane, and seen beside it, has its own traced sun, not that of the wall
/// 17 m behind it.
#[test]
#[ignore = "requires a graphics adapter with ray queries; run with --ignored on a GPU host"]
fn rays_start_from_what_the_shared_prepass_left_out() {
    let (w, h) = (128, 128);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let options = RenderOptions {
        msaa: 1,
        shadow_size: 512,
        fxaa: false,
        render_scale: 1.0,
        ray_tracing: true,
        ..Default::default()
    };
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        options,
    ))
    .expect("test renderer");
    if r.rt.is_none() {
        eprintln!("no ray queries on this adapter: nothing to test");
        return;
    }
    let mut scene = r.new_scene();
    let grey = [0.5, 0.5, 0.5, 1.0];
    let grey = r.add_material(&mut scene, None, AlphaMode::Opaque, grey, true);
    let glass = [0.8, 0.9, 1.0, 0.3];
    let glass = r.add_material(&mut scene, None, AlphaMode::Blend, glass, true);
    // (upright quads facing the camera: `side` metres wide and high each way, `y` metres ahead of it)
    let mut add = |y: f32, side: f32, material, ordered| {
        let mesh = r.add_mesh(
            &mut scene,
            &MeshData {
                positions: vec![
                    Vec3::new(-side, y, 1.5 - side),
                    Vec3::new(side, y, 1.5 - side),
                    Vec3::new(side, y, 1.5 + side),
                    Vec3::new(-side, y, 1.5 + side),
                ],
                normals: vec![-Vec3::Y; 4],
                uvs: vec![glam::Vec2::ZERO; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
                ranges: vec![(0, 6, 0)],
                ..Default::default()
            },
        );
        let i = r.add_instance(
            &mut scene,
            mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
        scene.instances[i].ordered = ordered;
    };
    // the bus: a small window first, then a seat that shows all round it; the wall is scenery
    add(2.0, 0.3, glass, true);
    add(3.0, 1.0, grey, true);
    add(20.0, 30.0, grey, false);
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 1.5),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 200.0,
    };
    let lighting = Lighting {
        enhanced: true,
        fog_density: 0.0,
        ..Default::default()
    };
    for _ in 0..3 {
        r.render_to_image(&mut scene, w, h, &camera, &lighting)
            .unwrap();
    }
    // (r the occlusion, g the distance it was traced at, b the sun)
    let traced = r.rt.as_ref().unwrap().lighting_texture().expect("targets");
    let px = r.read_texture(traced, wgpu::TextureAspect::All).unwrap();
    let at = |x: u32, y: u32, channel: usize| half(&px[((y * w + x) as usize * 4 + channel) * 2..]);
    let beside = w / 2 + 26;
    let seat = at(beside, h / 2, 1);
    assert!((seat - 3.0).abs() < 0.1, "traced {seat} m away, not at 3 m");
    assert!(at(beside, h / 2, 2) >= 0.0, "the sun was not traced there");
    let wall = at(4, h / 2, 1);
    assert!(
        (wall - 20.0).abs() < 0.5,
        "traced {wall} m away, not at 20 m"
    );
}
