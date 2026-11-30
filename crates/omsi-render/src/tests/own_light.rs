use super::*;

/// The middle pixel of an orange panel seen face on by night (`night` 1) or in the shade of a
/// day, its material given `extra` (and a white mask in the light map's slot, where a
/// `[matl_glow]` reads it), in the classic or the Vanilla+ picture.
fn panel_pixel(classic: bool, night: f32, extra: MaterialExtra) -> [u8; 3] {
    let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            no_enhanced: true,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let one = |renderer: &mut Renderer, scene: &mut Scene, rgba: [u8; 4]| {
        renderer.add_texture(
            scene,
            &omsi_texture::Image {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
                has_alpha: false,
            },
            false,
        )
    };
    let face = one(&mut renderer, &mut scene, [200, 120, 40, 255]);
    let mask = (extra.glow > 0.0).then(|| one(&mut renderer, &mut scene, [255, 255, 255, 255]));
    let mat = renderer.add_material_extra(
        &mut scene,
        Some(face),
        AlphaMode::Opaque,
        [1.0; 4],
        false,
        None,
        None,
        mask,
        None,
        [0.0; 3],
        extra,
    );
    let half = 2.0;
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            wire_wind: Vec::new(),
            positions: vec![
                Vec3::new(-half, 4.0, -half),
                Vec3::new(half, 4.0, -half),
                Vec3::new(half, 4.0, half),
                Vec3::new(-half, 4.0, half),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let i = renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
    renderer.set_slot_light(&mut scene, i, &[1.0]);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let lighting = Lighting {
        classic,
        enhanced: false,
        shadows: false,
        fog_density: 0.0,
        night,
        sun_dir: Vec3::new(0.0, 1.0, 0.5).normalize(),
        sun_intensity: 1.0 - night,
        ambient: Vec3::splat(0.05 + 0.4 * (1.0 - night)),
        ..Default::default()
    };
    let rgba = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    let c = &rgba[(32 * 64 + 32) * 4..][..3];
    [c[0], c[1], c[2]]
}

/// A mod's own lights (`[matl_glow]`, `[matl_emissive]`) shine in Vanilla and Vanilla+ as in
/// Enhanced: at night the panel shows its colour, where without them it stood dark (the plain
/// pictures skipped both keywords), and a `[matl_basecolor]` tints it there too.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_plain_pictures_draw_a_mods_own_light() {
    for classic in [false, true] {
        let dark = panel_pixel(classic, 1.0, MaterialExtra::default());
        let glow = panel_pixel(
            classic,
            1.0,
            MaterialExtra {
                glow: 1.5,
                ..Default::default()
            },
        );
        let emissive = panel_pixel(
            classic,
            1.0,
            MaterialExtra {
                emission: Some(EmissionLight {
                    color: [1.0, 1.0, 1.0],
                    scale: 1.0,
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        assert!(dark[0] < 80, "classic {classic}: unlit at night {dark:?}");
        for (what, c) in [("glow", glow), ("emissive", emissive)] {
            // (the texture's own colour, 200 120 40, at full)
            assert!(
                c[0] > 190 && c[1] > 105 && c[2] < 90,
                "classic {classic}: {what} {c:?} against unlit {dark:?}"
            );
        }
    }
}

/// A `[matl_basecolor]` colours the slot in Vanilla and Vanilla+ as in Enhanced (the plain
/// pictures left it out: a model coloured by the factor alone stood white there).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_plain_pictures_take_the_base_colour() {
    for classic in [false, true] {
        let plain = panel_pixel(classic, 0.0, MaterialExtra::default());
        let green = panel_pixel(
            classic,
            0.0,
            MaterialExtra {
                pbr: PbrFactors {
                    base_color: Some([0.0, 1.0, 0.0]),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        assert!(plain[0] > 60, "classic {classic}: {plain:?}");
        assert!(
            green[0] < 5 && green[1].abs_diff(plain[1]) <= 3,
            "classic {classic}: {green:?} against {plain:?}"
        );
    }
}
