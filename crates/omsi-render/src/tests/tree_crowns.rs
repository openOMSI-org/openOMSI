use super::*;

/// The lower half of a detailed tree's crown stood black under a high sun, cut off from the
/// lit half along a hard line: the normal pointing down from the crown's centre cancelled out
/// against the leaves' own.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_detailed_trees_crown_has_no_black_underside() {
    const SIZE: u32 = 120;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            detailed_trees: true,
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = r.new_scene();
    let heights = [0.0, 2.5, 4.0, 5.5, 7.0, 8.5, 10.0f32];
    let positions: Vec<Vec3> = heights
        .iter()
        .flat_map(|&z| [Vec3::new(-3.0, 0.0, z), Vec3::new(3.0, 0.0, z)])
        .collect();
    let indices: Vec<u32> = (0..heights.len() as u32 - 1)
        .map(|k| k * 2)
        .flat_map(|a| [a, a + 1, a + 3, a, a + 3, a + 2])
        .collect();
    let mesh = MeshData {
        normals: vec![Vec3::Z; positions.len()],
        uvs: vec![glam::Vec2::ZERO; positions.len()],
        ranges: vec![(0, indices.len() as u32, 0)],
        positions,
        indices,
        one_sided: false,
    };
    let mesh = r.add_mesh(&mut scene, &mesh);
    let extra = MaterialExtra {
        sway: Some([2.5, 10.0, 1.0]),
        ..Default::default()
    };
    let leaves = r.add_material_extra(
        &mut scene,
        None,
        AlphaMode::Test,
        [0.5, 0.5, 0.5, 1.0],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        extra,
    );
    r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![leaves]);
    let camera = Camera {
        position: DVec3::new(0.0, -10.0, 5.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 53.0,
        near: 0.1,
        far: 100.0,
    };
    let noon = Lighting {
        shadows: false,
        sun_dir: Vec3::new(0.3, -0.5, 0.8).normalize(),
        fog_density: 0.0,
        ..Default::default()
    };
    let picture = r
        .render_to_image(&mut scene, SIZE, SIZE, &camera, &noon)
        .unwrap();
    let rows: Vec<u8> = (12..88)
        .map(|y| picture[((y * SIZE + SIZE / 2 + 12) * 4 + 1) as usize])
        .collect();
    let (low, high) = (rows.iter().min().unwrap(), rows.iter().max().unwrap());
    assert!(
        *low as f32 > 0.6 * *high as f32,
        "the crown from top to bottom: {rows:?}"
    );
}
