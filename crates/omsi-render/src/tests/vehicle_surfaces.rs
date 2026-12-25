//! The Enhanced light on a vehicle's panes and lining, on the GPU.

use super::*;

/// The middle pixel of a wall 1.1 m east of the camera, at the middle of a vehicle's box.
fn wall_pixel(rgba: [u8; 4], pane: bool, vehicle: bool, lighting: Lighting) -> [u8; 3] {
    let _neutral = crate::lighting::neutral_for_tests();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    renderer.instant_exposure = true;
    let mut scene = renderer.new_scene();
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(1.1, 0.9, -0.9),
                Vec3::new(1.1, -0.9, -0.9),
                Vec3::new(1.1, -0.9, 0.9),
                Vec3::new(1.1, 0.9, 0.9),
            ],
            normals: vec![-Vec3::X; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let texture = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: rgba.to_vec(),
            has_alpha: rgba[3] < 255,
        },
        false,
    );
    let material = renderer.add_material_extra(
        &mut scene,
        Some(texture),
        if pane {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        },
        [1.0; 4],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        MaterialExtra {
            glass: pane,
            ..Default::default()
        },
    );
    let id = renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![material],
    );
    renderer.set_roof(&mut scene, id, vehicle.then_some(3.0));
    if lighting.night > 0.5 {
        scene.lights.push(PointLight {
            position: DVec3::new(-0.5, 0.0, 0.5),
            radius: 20.0,
            ..Default::default()
        });
    }
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 90.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let rgba = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    let c = &rgba[(32 * 64 + 32) * 4..][..3];
    [c[0], c[1], c[2]]
}

/// The lining a little past the vehicle's box takes the cabin's light, not the street's: the
/// box's planes drew a dark band across walls and ceilings (#2361).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_lining_past_the_box_is_lit_as_the_cabin() {
    let lit = |width: f32, vehicle: bool| {
        let lighting = Lighting {
            enhanced: true,
            shadows: false,
            fog_density: 0.0,
            inside: Some((DVec3::ZERO, 0.0, [width, 8.0, 4.0, 0.0, 0.0, 0.0])),
            ..Default::default()
        };
        wall_pixel([200, 200, 200, 255], false, vehicle, lighting)[0]
    };
    let (narrow, wide, street) = (lit(2.0, true), lit(2.6, true), lit(2.0, false));
    assert!(narrow.abs_diff(wide) <= 3, "{narrow} against {wide}");
    assert!(street.abs_diff(wide) > 5, "{street} against {wide}");
}

/// Paint and stickers on a pane are lit as the body is, not black at night (#4882).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn paint_on_a_pane_is_lit_as_the_body_at_night() {
    let lit = |rgba: [u8; 4], pane: bool| {
        let lighting = Lighting {
            enhanced: true,
            shadows: false,
            fog_density: 0.0,
            night: 1.0,
            sun_dir: Vec3::new(0.0, 1.0, -0.6).normalize(),
            sun_intensity: 0.0,
            ambient: Vec3::ZERO,
            ..Default::default()
        };
        wall_pixel(rgba, pane, true, lighting)[0]
    };
    let body = lit([220, 120, 40, 255], false);
    let paint = lit([220, 120, 40, 254], true);
    assert!(
        body > 20 && paint.abs_diff(body) < 20,
        "{paint} against {body}"
    );
}
