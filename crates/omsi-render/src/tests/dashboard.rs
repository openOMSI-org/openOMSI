use super::*;

const SIZE: (u32, u32) = (600, 300);

fn renderer(render_scale: f32) -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            light: true,
            render_scale,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

/// From the seat of a bus: a wall of the body, an instrument with a fine pattern 1 m ahead
/// and, if asked for, another wall before it.
fn cab(r: &Renderer, hidden: bool) -> Scene {
    let mut scene = r.new_scene();
    let mut part = |half: f32, y: f64, texture: bool, color: [f32; 4]| {
        let h = half;
        let mesh = r.add_mesh(
            &mut scene,
            &MeshData {
                positions: [(-h, -h), (h, -h), (h, h), (-h, h)]
                    .map(|(x, z)| Vec3::new(x, y as f32, z))
                    .to_vec(),
                normals: vec![-Vec3::Y; 4],
                uvs: [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)]
                    .map(glam::Vec2::from)
                    .to_vec(),
                ranges: vec![(0, 6, 0)],
                indices: vec![0, 1, 2, 0, 2, 3],
                one_sided: false,
            },
        );
        let texture = texture.then(|| {
            let (side, cell) = (64, 4);
            let rgba = (0..side * side)
                .flat_map(|i| {
                    let on = (i % side / cell + i / side / cell) % 2 == 0;
                    [if on { 255 } else { 0 }; 3].into_iter().chain([255])
                })
                .collect();
            let image = omsi_texture::Image {
                width: side,
                height: side,
                rgba,
                has_alpha: false,
            };
            r.add_texture(&mut scene, &image, false)
        });
        let material = r.add_material(&mut scene, texture, AlphaMode::Opaque, color, false);
        r.add_instance(
            &mut scene,
            mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
    };
    part(2.5, 1.3, false, [0.5, 0.4, 0.3, 1.0]);
    part(0.3, 1.0, true, [1.0; 4]);
    if hidden {
        part(2.5, 0.8, false, [0.3, 0.4, 0.5, 1.0]);
    }
    scene
}

fn picture(render_scale: f32, hidden: bool, driver_view: bool) -> Vec<u8> {
    let mut r = renderer(render_scale);
    let mut scene = cab(&r, hidden);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.05,
        far: 200.0,
    };
    let lighting = Lighting {
        inside: Some((DVec3::ZERO, 0.0, [3.0, 8.0, 3.0, 0.0, 0.0, 0.0])),
        driver_view,
        ..Lighting::default()
    };
    r.render_to_image(&mut scene, SIZE.0, SIZE.1, &camera, &lighting)
        .unwrap()
}

fn difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| (*x as f64 - *y as f64).abs())
        .sum();
    sum / a.len() as f64
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_instruments_stay_sharp_in_a_scaled_picture() {
    let whole = picture(1.0, false, false);
    assert!(picture(1.0, false, true) == whole, "nothing to sharpen");
    let blurred = difference(&picture(0.35, false, false), &whole);
    let sharp = difference(&picture(0.35, false, true), &whole);
    assert!(blurred > 3.0, "{blurred}");
    assert!(sharp < blurred / 4.0, "{sharp}, {blurred} before");

    let before = picture(0.35, true, false);
    let after = difference(&picture(0.35, true, true), &before);
    assert!(after < 0.1, "seen through what stands before it: {after}");
}
