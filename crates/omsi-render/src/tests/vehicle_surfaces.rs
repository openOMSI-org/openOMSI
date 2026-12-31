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
            // (in the sun the cabin's windows light it nearly as the street is)
            sun_intensity: 0.0,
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

/// Five plates of paint beside each other, under a lamp at night or in the sun by day: the
/// first plain, the others with a `[matl_envmap]` whose share is their texture's alpha
/// (`[matl_transmap]`), as most mod bodies have it.
const SHARES: [u8; 5] = [255, 60, 128, 200, 255];

fn plates(renderer: &mut Renderer) -> Scene {
    let mut scene = renderer.new_scene();
    let picture = |scene: &mut Scene, rgba: [u8; 4]| {
        let image = omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: rgba.to_vec(),
            has_alpha: rgba[3] < 255,
        };
        renderer.add_texture(scene, &image, false)
    };
    let sky = picture(&mut scene, [140, 150, 160, 255]);
    for (k, alpha) in SHARES.into_iter().enumerate() {
        let (left, right) = (1.0 - 0.4 * k as f32, 0.6 - 0.4 * k as f32);
        let mesh = renderer.add_mesh(
            &mut scene,
            &MeshData {
                positions: vec![
                    Vec3::new(1.1, left, -0.9),
                    Vec3::new(1.1, right, -0.9),
                    Vec3::new(1.1, right, 0.9),
                    Vec3::new(1.1, left, 0.9),
                ],
                normals: vec![-Vec3::X; 4],
                uvs: vec![glam::Vec2::ZERO; 4],
                ranges: vec![(0, 6, 0)],
                indices: vec![0, 1, 2, 0, 2, 3],
                one_sided: false,
            },
        );
        let paint = picture(&mut scene, [220, 120, 40, alpha]);
        let material = renderer.add_material_extra(
            &mut scene,
            Some(paint),
            AlphaMode::Opaque,
            [1.0; 4],
            false,
            None,
            None,
            None,
            (k > 0).then_some((sky, 1.0)),
            [0.0; 3],
            MaterialExtra {
                transmap_declared: true,
                // (a flat side panel passes for a chrome trim)
                metal_ok: true,
                ..Default::default()
            },
        );
        renderer.add_instance(
            &mut scene,
            mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
    }
    scene
}

/// The paint of a body that mirrors by its texture's alpha is lit by the lamps at night: the
/// original's reflection goes with the daylight. Taken in full, the body was a mirror of the
/// dark, and black beside its own wheels.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn paint_that_mirrors_is_no_black_mirror_at_night() {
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
    let mut scene = plates(&mut renderer);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 90.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 100.0,
    };
    for enhanced in [false, true] {
        for day in [0.0, 0.3, 1.0] {
            let lighting = Lighting {
                enhanced,
                shadows: false,
                fog_density: 0.0,
                night: 1.0 - day,
                sun_dir: Vec3::new(-0.6, 0.5, day - 0.5).normalize(),
                sun_intensity: day,
                sun_color: Vec3::splat(day),
                ambient: Vec3::splat(0.4 * day),
                ..Default::default()
            };
            scene.lights.clear();
            if day < 0.5 {
                scene.lights.push(PointLight {
                    position: DVec3::new(-0.5, 0.0, 0.5),
                    radius: 20.0,
                    ..Default::default()
                });
            }
            let rgba = renderer
                .render_to_image(&mut scene, 110, 110, &camera, &lighting)
                .unwrap();
            let shown: [[u8; 3]; 5] = std::array::from_fn(|k| {
                let c = &rgba[(40 * 110 + 15 + 20 * k) * 4..][..3];
                [c[0], c[1], c[2]]
            });
            println!("enhanced {enhanced} day {day}: {shown:?}");
            if enhanced && day < 0.5 {
                let [plain, mirrors] = [shown[0], shown[4]].map(|c| c[0]);
                assert!(mirrors > plain / 2, "{mirrors} against {plain}");
            }
        }
    }
}
