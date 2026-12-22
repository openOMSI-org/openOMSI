//! The sun on a tree made of crossed pictures.

use super::*;

/// One card of a tree does not cut a black wedge out of the other, and the crown's side away
/// from the sun stays the darker one.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn crossed_tree_cards_do_not_blacken_each_other() {
    let _neutral = crate::lighting::neutral_for_tests();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            fxaa: false,
            render_scale: 1.0,
            detailed_trees: true,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let leaves = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: [90, 120, 60, 255].repeat(16),
            has_alpha: true,
        },
        false,
    );
    let corner = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                corner(-0.5, 0.0, 0.0),
                corner(0.5, 0.0, 0.0),
                corner(0.5, 0.0, 1.0),
                corner(-0.5, 0.0, 1.0),
                corner(0.0, -0.5, 0.0),
                corner(0.0, 0.5, 0.0),
                corner(0.0, 0.5, 1.0),
                corner(0.0, -0.5, 1.0),
            ],
            normals: vec![Vec3::Z; 8],
            uvs: vec![glam::Vec2::splat(0.5); 8],
            ranges: vec![(0, 12, 0)],
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
            one_sided: false,
        },
    );
    let material = renderer.add_material_extra(
        &mut scene,
        Some(leaves),
        AlphaMode::Test,
        [1.0; 4],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        MaterialExtra {
            tree: true,
            ..Default::default()
        },
    );
    renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::ZERO,
        Mat4::from_scale(Vec3::new(6.0, 6.0, 8.0)),
        vec![material],
    );
    let lighting = Lighting {
        enhanced: true,
        classic: false,
        shadows: true,
        sun_dir: Vec3::new(-1.0, -1.0, 0.6).normalize(),
        sun_intensity: 1.0,
        fog_density: 0.0,
        ..Default::default()
    };
    let camera = Camera {
        position: DVec3::new(0.0, -20.0, 5.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 40.0,
        near: 0.1,
        far: 200.0,
    };
    let rgba = renderer
        .render_to_image(&mut scene, 128, 128, &camera, &lighting)
        .unwrap();
    let green = |x: usize| rgba[(64 * 128 + x) * 4 + 1] as f32;
    // 1.5 m either side of the trunk: 128 px are 14.6 m there
    let (sunny, shaded) = (green(64 - 13), green(64 + 13));
    eprintln!("sun side {sunny}, far side {shaded}");
    assert!(sunny > shaded + 5.0, "sun side {sunny}, far side {shaded}");
    assert!(shaded > 0.5 * sunny, "sun side {sunny}, far side {shaded}");
}
