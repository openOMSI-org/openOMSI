use super::*;

/// The slab's shadow on the ground, `distance` metres in front of the camera.
fn picture(shadow_size: u32, enhanced: bool, distance: f64) -> Vec<u8> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = r.new_scene();
    let grey = r.add_material(&mut scene, None, AlphaMode::Opaque, [0.6; 4], false);
    for (half, z) in [(200.0, 0.0), (1.5, 3.0)] {
        let square = MeshData {
            positions: [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| Vec3::new(x * half, y * half, z))
                .to_vec(),
            normals: vec![Vec3::Z; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        };
        let mesh = r.add_mesh(&mut scene, &square);
        r.add_instance(
            &mut scene,
            mesh,
            DVec3::new(0.0, distance, 0.0),
            Mat4::IDENTITY,
            vec![grey],
        );
    }
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 2.0),
        yaw: 0.0,
        pitch: -10.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 1000.0,
    };
    let lighting = Lighting {
        enhanced,
        shadows: true,
        fog_density: 0.0,
        sun_dir: Vec3::new(0.3, 0.2, 0.9).normalize(),
        ..Default::default()
    };
    r.render_to_image(&mut scene, 256, 256, &camera, &lighting)
        .unwrap()
}

/// Above 2048 the close map is smaller than the near one beside it. Run it with
/// OMSI_PHONE_SHADOWS too: the phones' filter looks both up on its own.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_shadow_stands_at_the_same_place_at_every_shadow_size() {
    for enhanced in [false, true] {
        for distance in [6.0, 30.0] {
            let usual = picture(2048, enhanced, distance);
            // (the ground from the horizon down: 30 m off it is above the middle)
            let (low, high) = usual[100 * 256 * 4..]
                .chunks_exact(4)
                .fold((255, 0), |(l, h), p| (p[1].min(l), p[1].max(h)));
            assert!(high - low > 15, "no shadow at {distance} m: {low} {high}");
            let large = picture(4096, enhanced, distance);
            let moved = (usual.chunks_exact(4).zip(large.chunks_exact(4)))
                .filter(|(a, b)| a[1].abs_diff(b[1]) > 15)
                .count();
            assert!(
                moved < 60,
                "enhanced {enhanced}, {distance} m: {moved} pixels differ"
            );
        }
    }
}
