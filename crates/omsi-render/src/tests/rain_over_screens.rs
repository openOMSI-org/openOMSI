use super::*;

const SIZE: usize = 256;

fn quad(half: f32, y: f32) -> MeshData {
    MeshData {
        positions: vec![
            Vec3::new(-half, y, -half),
            Vec3::new(half, y, -half),
            Vec3::new(half, y, half),
            Vec3::new(-half, y, half),
        ],
        normals: vec![-Vec3::Y; 4],
        uvs: vec![glam::Vec2::ZERO; 4],
        ranges: vec![(0, 6, 0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    }
}

fn changed_by_rain(msaa: u32, enhanced: bool, screen_alpha: f32) -> (usize, usize) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    r.instant_exposure = true;
    let mut scene = r.new_scene();
    let wall = r.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 2,
            height: 1,
            rgba: vec![255, 255, 255, 255, 0, 0, 0, 255],
            has_alpha: false,
        },
        false,
    );
    let wall = r.add_material(&mut scene, Some(wall), AlphaMode::Opaque, [1.0; 4], true);
    let screen = r.add_material(
        &mut scene,
        None,
        AlphaMode::Blend,
        [0.2, 0.6, 0.9, screen_alpha],
        true,
    );
    let film = r.add_material_extra(
        &mut scene,
        None,
        AlphaMode::Blend,
        [1.0; 4],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        MaterialExtra {
            rain_film: true,
            no_z_write: true,
            ..Default::default()
        },
    );
    let mut backdrop = quad(8.0, 6.0);
    backdrop.uvs = vec![
        glam::Vec2::ZERO,
        glam::Vec2::new(12.0, 0.0),
        glam::Vec2::new(12.0, 0.0),
        glam::Vec2::ZERO,
    ];
    let mut film_at = 0;
    for (mesh, material) in [
        (backdrop, wall),
        (quad(0.12, 0.5), screen),
        (quad(1.0, 0.6), film),
    ] {
        let mesh = r.add_mesh(&mut scene, &mesh);
        film_at = r.add_instance(
            &mut scene,
            mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
        r.set_ordered(&mut scene, film_at, true);
    }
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
        enhanced,
        shadows: false,
        fog_density: 0.0,
        wetness: 1.0,
        rain: 0.8,
        inside: Some((DVec3::ZERO, 0.0, [8.0, 8.0, 8.0, 0.0, 0.0, 0.0])),
        ..Default::default()
    };
    let mut shot = |shown: bool| {
        r.set_params(&mut scene, film_at, &[], shown, &[]);
        r.render_to_image(&mut scene, SIZE as u32, SIZE as u32, &camera, &lighting)
            .unwrap()
    };
    let (dry, wet) = (shot(false), shot(true));
    let (mut on_screen, mut beside) = (0, 0);
    for (k, (a, b)) in dry.chunks_exact(4).zip(wet.chunks_exact(4)).enumerate() {
        if a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 8) {
            continue;
        }
        let off = (k % SIZE)
            .abs_diff(SIZE / 2)
            .max((k / SIZE).abs_diff(SIZE / 2));
        if off < 50 {
            on_screen += 1;
        } else if off > 60 {
            beside += 1;
        }
    }
    (on_screen, beside)
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn rain_on_the_pane_stays_behind_a_solid_blended_screen() {
    for (msaa, enhanced) in [(1, false), (4, false), (1, true), (4, true)] {
        let (on_screen, beside) = changed_by_rain(msaa, enhanced, 1.0);
        assert!(beside > 100, "msaa {msaa}, enhanced {enhanced}: no drops");
        assert_eq!(on_screen, 0, "msaa {msaa}, enhanced {enhanced}");
    }
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn rain_on_the_pane_is_seen_through_a_see_through_layer() {
    let (on_screen, beside) = changed_by_rain(4, false, 0.3);
    assert!(on_screen > 100 && beside > 100, "{on_screen}, {beside}");
}

/// #4965: the classic pictures laid the snow on the windscreen as if the heater were off.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_defroster_thins_the_snow_in_every_picture() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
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
    r.instant_exposure = true;
    let mut scene = r.new_scene();
    let film = r.add_material_extra(
        &mut scene,
        None,
        AlphaMode::Blend,
        [1.0; 4],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        MaterialExtra {
            rain_film: true,
            no_z_write: true,
            ..Default::default()
        },
    );
    let texel = |rgba: [u8; 4]| omsi_texture::Image {
        width: 128,
        height: 128,
        rgba: rgba.repeat(128 * 128),
        has_alpha: true,
    };
    // (the depth of 0 and a cover of 1, as window_wipers.rs lays them)
    let mask = r.add_data_texture(&mut scene, &texel([128, 0, 255, 132]));
    let drops = r.add_data_texture(&mut scene, &texel([0; 4]));
    let bounds = [-1.0, -1.0, 0.5, 0.5];
    let snow = r
        .add_window_wetness_material(&mut scene, film, mask, drops, bounds, true)
        .unwrap();
    let mesh = r.add_mesh(&mut scene, &quad(1.0, 0.6));
    r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![snow]);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    for enhanced in [false, true] {
        let mut light = |defrost: f32| {
            let lighting = Lighting {
                enhanced,
                shadows: false,
                fog_density: 0.0,
                sky_color: Vec3::ZERO,
                condensation: [0.0, 0.0, 0.0, defrost * 0.85],
                glass_defrost: defrost,
                animation_time: Some(10.0),
                inside: Some((DVec3::ZERO, 0.0, [8.0, 8.0, 8.0, 0.0, 0.0, 0.0])),
                ..Default::default()
            };
            let image = r
                .render_to_image(&mut scene, SIZE as u32, SIZE as u32, &camera, &lighting)
                .unwrap();
            image.iter().map(|&v| v as u64).sum::<u64>()
        };
        let (cold, warm) = (light(0.0), light(1.0));
        assert!(warm < cold, "enhanced {enhanced}: {cold} cold, {warm} warm");
    }
}

/// A classic picture with a film on the panes is drawn into the scene's target although it
/// already has the window's size: copied from there, it is the picture the filter gave.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_picture_at_the_windows_size_is_copied_as_the_filter_gave_it() {
    let shot = |msaa: u32, classic: bool, rain: f32, frost: f32, hud: bool, filtered: bool| {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut r = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa,
                ssao: false,
                shadow_size: 1024,
                fxaa: false,
                render_scale: 1.0,
                ..Default::default()
            },
        ))
        .expect("test renderer");
        r.instant_exposure = true;
        if filtered {
            r.scale.same_pipeline = r.scale.upscale_pipeline.clone();
        }
        let mut scene = r.new_scene();
        let texels: Vec<u8> = (0..64u32)
            .flat_map(|i| {
                let v = (i * 37 % 200 + 30) as u8;
                [v, 255 - v, v / 2 + 60, 255]
            })
            .collect();
        let wall = r.add_texture(
            &mut scene,
            &omsi_texture::Image {
                width: 8,
                height: 8,
                rgba: texels,
                has_alpha: false,
            },
            false,
        );
        if hud {
            scene.overlays.push((wall, [20.0, 30.0, 90.0, 70.0]));
        }
        let wall = r.add_material(&mut scene, Some(wall), AlphaMode::Opaque, [1.0; 4], true);
        let film = r.add_material_extra(
            &mut scene,
            None,
            AlphaMode::Blend,
            [1.0; 4],
            false,
            None,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                rain_film: true,
                no_z_write: true,
                ..Default::default()
            },
        );
        let mut backdrop = quad(8.0, 6.0);
        backdrop.uvs = vec![
            glam::Vec2::ZERO,
            glam::Vec2::new(3.0, 0.0),
            glam::Vec2::new(3.0, 3.0),
            glam::Vec2::new(0.0, 3.0),
        ];
        for (mesh, material) in [(backdrop, wall), (quad(1.0, 0.6), film)] {
            let mesh = r.add_mesh(&mut scene, &mesh);
            let at = r.add_instance(
                &mut scene,
                mesh,
                DVec3::ZERO,
                Mat4::IDENTITY,
                vec![material],
            );
            r.set_ordered(&mut scene, at, true);
        }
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
            shadows: false,
            fog_density: 0.0,
            wetness: if rain > 0.0 { 1.0 } else { 0.0 },
            rain,
            glass_frost: frost,
            animation_time: Some(10.0),
            inside: Some((DVec3::ZERO, 0.0, [8.0, 8.0, 8.0, 0.0, 0.0, 0.0])),
            ..Default::default()
        };
        let size = SIZE as u32;
        let image = r
            .render_to_image(&mut scene, size, size, &camera, &lighting)
            .unwrap();
        assert!(
            r.targets.scale_targets.contains_key(&(size, size)),
            "the picture did not go through the scene's target"
        );
        image
    };
    for (msaa, classic, rain, frost, hud) in [
        (1, true, 0.8, 0.0, false),
        (2, false, 0.8, 0.0, true),
        (1, false, 0.0, 0.6, false),
        (4, true, 0.0, 0.6, true),
    ] {
        let copied = shot(msaa, classic, rain, frost, hud, false);
        let filtered = shot(msaa, classic, rain, frost, hud, true);
        let colours: std::collections::HashSet<&[u8]> = copied.chunks(4).collect();
        assert!(colours.len() > 50, "an empty picture proves nothing");
        let differ = copied.iter().zip(&filtered).filter(|(a, b)| a != b).count();
        assert_eq!(
            differ, 0,
            "msaa {msaa}, classic {classic}, rain {rain}, frost {frost}, hud {hud}"
        );
    }
}
