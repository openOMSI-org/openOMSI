use super::*;

fn quad(x: [f32; 2], y: f32, z: [f32; 2]) -> MeshData {
    MeshData {
        positions: vec![
            Vec3::new(x[0], y, z[0]),
            Vec3::new(x[1], y, z[0]),
            Vec3::new(x[1], y, z[1]),
            Vec3::new(x[0], y, z[1]),
        ],
        normals: vec![-Vec3::Y; 4],
        uvs: vec![glam::Vec2::ZERO; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![(0, 6, 0)],
        ..Default::default()
    }
}

/// A model's parts after its first pane are not in the depth prepass: the edges of what
/// stands behind them (a shaded ledge against a far wall) once drew thin black lines on them.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn an_edge_behind_a_part_listed_after_a_pane_does_not_show_on_it() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: true,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut spread = |panel: bool| {
        let mut scene = renderer.new_scene();
        let grey = [0.5, 0.5, 0.5, 1.0];
        let solid = renderer.add_material(&mut scene, None, AlphaMode::Opaque, grey, false);
        let glass = renderer.add_material(&mut scene, None, AlphaMode::Blend, grey, false);
        let mut add = |data, material, ordered| {
            let mesh = renderer.add_mesh(&mut scene, &data);
            let i = renderer.add_instance(
                &mut scene,
                mesh,
                DVec3::ZERO,
                Mat4::IDENTITY,
                vec![material],
            );
            renderer.set_ordered(&mut scene, i, ordered);
        };
        add(quad([-20.0, 20.0], 6.0, [-20.0, 20.0]), solid, false);
        add(quad([-3.0, 3.0], 1.2, [-0.1, 0.013]), solid, false);
        add(quad([-3.0, 3.0], 0.9, [-3.0, -0.04]), solid, false);
        if panel {
            add(quad([0.6, 0.65], 0.7, [0.6, 0.65]), glass, true);
            add(quad([-0.4, 0.4], 0.8, [-0.4, 0.4]), solid, true);
        }
        let camera = Camera {
            position: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 90.0,
            near: 0.1,
            far: 1000.0,
        };
        let lighting = Lighting {
            enhanced: false,
            shadows: false,
            fog_density: 0.0,
            sun_color: Vec3::ZERO,
            ambient: Vec3::ONE,
            ..Default::default()
        };
        let rgba = renderer
            .render_to_image(&mut scene, 256, 256, &camera, &lighting)
            .unwrap();
        let middle = (80..176).flat_map(|y| (80..176).map(move |x| (y * 256 + x) * 4 + 1));
        let (lo, hi) = middle.fold((255, 0), |(lo, hi), i| (rgba[i].min(lo), rgba[i].max(hi)));
        hi - lo
    };
    let bare = spread(false);
    assert!(bare > 20, "the ledge behind is shaded: {bare}");
    let covered = spread(true);
    assert!(covered <= 2, "it shows on the panel: {covered}");
}
