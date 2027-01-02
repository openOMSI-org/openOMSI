use super::*;

mod on_opengl;
mod rear_section;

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
    changed_by_rain_on(&instance, msaa, enhanced, screen_alpha, false)
}

/// `mirror`: the scene is drawn into a mirror, and the picture shows that.
fn changed_by_rain_on(
    instance: &wgpu::Instance,
    msaa: u32,
    enhanced: bool,
    screen_alpha: f32,
    mirror: bool,
) -> (usize, usize) {
    let mut r = pollster::block_on(Renderer::new_with(
        instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            no_enhanced: !enhanced,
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
    let reflected = r.add_render_texture(&mut scene, SIZE as u32, SIZE as u32);
    let glass = r.add_material(
        &mut scene,
        Some(reflected),
        AlphaMode::Opaque,
        [1.0; 4],
        true,
    );
    let mut pane = quad(0.58, 1.0);
    pane.uvs = [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)]
        .map(glam::Vec2::from)
        .to_vec();
    let pane = r.add_mesh(&mut scene, &pane);
    let before_mirror = DVec3::new(0.0, 500.0, 0.0);
    r.add_instance(&mut scene, pane, before_mirror, Mat4::IDENTITY, vec![glass]);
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
        let mut camera = camera;
        if mirror {
            r.render_to_texture(&mut scene, reflected, &camera, &lighting, 1.0);
            camera.position = before_mirror;
        }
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

/// The snow's own light on a windscreen seen from the cab, the defroster at `defrost` and the
/// cabin's lamps at `lamps`.
fn light_of_a_snowed_pane(enhanced: bool, defrost: f32, lamps: f32) -> u64 {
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
    // (before a black wall, not the picture's own sky)
    let black = [0.0, 0.0, 0.0, 1.0];
    let wall = r.add_material(&mut scene, None, AlphaMode::Opaque, black, false);
    for (half, y, material) in [(8.0, 6.0, wall), (1.0, 0.6, snow)] {
        let mesh = r.add_mesh(&mut scene, &quad(half, y));
        let placed = r.add_instance(
            &mut scene,
            mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
        if material == snow {
            scene.instances[placed].interior = lamps;
        }
    }
    let mut bare = r.new_scene();
    let wall = r.add_material(&mut bare, None, AlphaMode::Opaque, black, false);
    let mesh = r.add_mesh(&mut bare, &quad(8.0, 6.0));
    r.add_instance(&mut bare, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![wall]);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let mut light = |scene: &mut Scene| {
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
            .render_to_image(scene, SIZE as u32, SIZE as u32, &camera, &lighting)
            .unwrap();
        // (the middle of the pane, without the alpha)
        let middle = SIZE / 4..SIZE * 3 / 4;
        middle
            .clone()
            .flat_map(|y| middle.clone().map(move |x| 4 * (y * SIZE + x)))
            .map(|at| image[at..at + 3].iter().map(|&v| v as u64).sum::<u64>())
            .sum::<u64>()
    };
    // (what the wall alone shows is not the snow's)
    let none = light(&mut bare);
    light(&mut scene).saturating_sub(none)
}

/// #4965: the classic pictures laid the snow on the windscreen as if the heater were off, and
/// the enhanced one kept two thirds of it with the heater on.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_defroster_thins_the_snow_in_every_picture() {
    for enhanced in [false, true] {
        let cold = light_of_a_snowed_pane(enhanced, 0.0, 0.0);
        let warm = light_of_a_snowed_pane(enhanced, 1.0, 0.0);
        assert!(
            warm * 2 < cold,
            "enhanced {enhanced}: {cold} cold, {warm} warm"
        );
    }
}

/// #4965: with the cab lights on, the snow was a white wall.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_cabins_lamps_do_not_light_the_snow_on_a_pane() {
    for enhanced in [false, true] {
        let dark = light_of_a_snowed_pane(enhanced, 0.0, 0.0);
        let lit = light_of_a_snowed_pane(enhanced, 0.0, 0.9);
        assert!(dark > 0, "enhanced {enhanced}: no snow");
        assert_eq!(dark, lit, "enhanced {enhanced}");
    }
}

/// #4965: the frost on a pane was drawn at its own white whatever the light, and stood in the
/// windows like a lit screen at night.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn frost_is_dark_where_the_night_is() {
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
    // (before a black wall, not the picture's own sky)
    let black = [0.0, 0.0, 0.0, 1.0];
    let wall = r.add_material(&mut scene, None, AlphaMode::Opaque, black, false);
    for (half, y, material) in [(8.0, 6.0, wall), (1.0, 0.6, film)] {
        let mesh = r.add_mesh(&mut scene, &quad(half, y));
        r.add_instance(
            &mut scene,
            mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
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
    for enhanced in [false, true] {
        let mut middle = |daylight: f32| {
            let lighting = Lighting {
                enhanced,
                shadows: false,
                fog_density: 0.0,
                sun_dir: Vec3::new(0.0, 0.5, if daylight > 0.5 { 0.8 } else { -0.8 }).normalize(),
                sun_intensity: daylight,
                sun_color: Vec3::splat(daylight),
                ambient: Vec3::splat(0.6 * daylight),
                sky_color: Vec3::new(0.25, 0.4, 0.65) * daylight,
                secondary: Vec3::splat(0.15 * daylight),
                fog_color: Vec3::splat(0.6 * daylight),
                night: 1.0 - daylight,
                glass_frost: 1.0,
                animation_time: Some(10.0),
                inside: Some((DVec3::ZERO, 0.0, [8.0, 8.0, 8.0, 0.0, 0.0, 0.0])),
                ..Default::default()
            };
            let image = r
                .render_to_image(&mut scene, SIZE as u32, SIZE as u32, &camera, &lighting)
                .unwrap();
            image[4 * (SIZE / 2 * SIZE + SIZE / 2) + 1]
        };
        let (day, night) = (middle(1.0), middle(0.01));
        // (the classic picture has no exposure to lift it: ice in the sun is white there)
        let white = if enhanced { 120 } else { 215 };
        assert!(day > white, "enhanced {enhanced}: {day} by day");
        assert!(night < 60, "enhanced {enhanced}: {night} at night");
    }
}

#[test]
fn windshield_imperfections_are_off_at_zero_and_keep_their_seed() {
    assert_eq!(
        crate::passes::windshield_imperfections_uniform(0.0, 42),
        0.0
    );
    assert_eq!(
        crate::passes::windshield_imperfections_uniform(1.0, 42),
        43.0
    );
    assert_eq!(
        crate::passes::windshield_imperfections_uniform(1.0, 1024),
        1.0
    );
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn windshield_imperfections_render_on_front_pane_and_skip_when_off() {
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
    let black = [0.0, 0.0, 0.0, 1.0];
    let wall = r.add_material(&mut scene, None, AlphaMode::Opaque, black, false);
    let wall_mesh = r.add_mesh(&mut scene, &quad(8.0, 8.0));
    r.add_instance(
        &mut scene,
        wall_mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![wall],
    );
    let film_mesh = r.add_mesh(&mut scene, &quad(1.6, 3.0));
    let film_inst = r.add_instance(
        &mut scene,
        film_mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![film],
    );
    scene.instances[film_inst].ordered = true;
    scene.instances[film_inst].slot_alpha = vec![0.0];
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
        let mut render = |amount: f32, pane: bool| {
            scene.instances[film_inst].visible = pane;
            let lighting = Lighting {
                enhanced,
                shadows: false,
                fog_density: 0.0,
                sun_dir: Vec3::new(0.0, 0.5, 0.8).normalize(),
                sun_intensity: 1.0,
                sun_color: Vec3::ONE,
                ambient: Vec3::splat(0.6),
                sky_color: Vec3::new(0.25, 0.4, 0.65),
                secondary: Vec3::splat(0.15),
                fog_color: Vec3::splat(0.6),
                night: 0.0,
                windshield_imperfections: amount,
                windshield_imperfections_seed: 7,
                animation_time: Some(10.0),
                inside: Some((DVec3::ZERO, 0.0, [2.6, 8.0, 3.0, 0.0, 0.0, 0.0])),
                ..Default::default()
            };
            r.render_to_image(&mut scene, SIZE as u32, SIZE as u32, &camera, &lighting)
                .unwrap()
        };
        let off = render(0.0, true);
        assert_eq!(
            off,
            render(0.0, false),
            "enhanced {enhanced}: off costs the pane"
        );
        let on = render(1.0, true);
        let changed = off
            .chunks_exact(4)
            .zip(on.chunks_exact(4))
            .filter(|(a, b)| a[0] != b[0] || a[1] != b[1] || a[2] != b[2])
            .count();
        assert!(
            changed > 0,
            "enhanced {enhanced}: no visible windshield imperfections"
        );
    }
}
