use super::*;

/// The sun's glow in the classic picture (lighting/sun_glow.rs): drawn over the scene while
/// the sun is in sight, gone while a wall stands between the eye and the sun - and the
/// wall's own pixels beside the sun take the glow too, as Omsi.exe draws it with the depth
/// test off. `OMSI_SUN_GLOW_SHOT=<dir>` writes the pictures there (PPM), with the stock
/// licht.bmp and light_effect1.bmp from `OMSI_ROOT` when it is given.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_sun_glow_shows_while_the_sun_is_in_sight() {
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 70.0,
        near: 0.1,
        far: 5000.0,
    };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 4,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            no_enhanced: true,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    assert!(renderer.sun_sight.is_some(), "occlusion queries");
    let px = |c: [u8; 4]| omsi_texture::Image {
        width: 1,
        height: 1,
        rgba: c.to_vec(),
        has_alpha: false,
    };
    // the stock pictures when the game's folder is given
    let (mut glow_tex, mut star_tex) = (0u16, 0u16);
    if let Some(root) = std::env::var_os("OMSI_ROOT") {
        let root = std::path::PathBuf::from(root);
        for (id, name, slot) in [
            (1u16, "licht.bmp", &mut glow_tex),
            (2u16, "light_effect1.bmp", &mut star_tex),
        ] {
            if let Ok(img) = omsi_texture::decode_file(&root.join("Texture").join(name)) {
                renderer.set_corona_texture(id, &img);
                *slot = id;
            }
        }
    }
    // a dark wall 30 m ahead, its left edge at x = `left`
    let wall_mesh = |left: f32| MeshData {
        positions: vec![
            Vec3::new(left, 30.0, -40.0),
            Vec3::new(left + 200.0, 30.0, -40.0),
            Vec3::new(left + 200.0, 30.0, 40.0),
            Vec3::new(left, 30.0, 40.0),
        ],
        normals: vec![-Vec3::Y; 4],
        uvs: vec![glam::Vec2::ZERO; 4],
        ranges: vec![(0, 6, 0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    // the sun straight ahead, a little up; its two sprites as the scene lays them out
    let sun_dir = Vec3::new(0.0, 1.0, 0.08).normalize();
    let k = 0.9;
    let glow = Corona {
        position: camera.position + sun_dir.as_dvec3() * 10.0,
        size: 1.5 * k * 0.5,
        color: [1.0, 0.95, 0.85],
        brightness: 15.0 * k,
        rotating: 2,
        z_offset: 0.0,
        flags: SUN_GLOW_FLAG,
        texture: glow_tex,
        ..Default::default()
    };
    let star = Corona {
        size: 1.5 * k * 1.25,
        flags: SUN_GLOW_FLAG | 8,
        texture: star_tex,
        ..glow
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        night: 0.1,
        sun_dir,
        ..Default::default()
    };
    let shots = std::env::var_os("OMSI_SUN_GLOW_SHOT").map(std::path::PathBuf::from);
    let (w, h) = (320u32, 200u32);
    let at = |rgba: &[u8], x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        rgba[i] as u32 + rgba[i + 1] as u32 + rgba[i + 2] as u32
    };
    // the sun's place on the screen: straight ahead, a little over the middle
    let (sx, sy) = (
        w / 2,
        h / 2 - (0.08f32.atan().tan() / 35f32.to_radians().tan() * h as f32 * 0.5) as u32,
    );
    let mut results = Vec::new();
    // (the last two: the view turned down, the sun some ten degrees over the picture's edge,
    // where a bus's roof hides it - #5058)
    for (name, left, pitch) in [
        ("open", 2.0f32, 0.0f32),
        ("hidden", -100.0, 0.0),
        ("half", 0.0, 0.0),
        ("over the picture, hidden", -100.0, -40.0),
        ("over the picture, open", 2.0, -40.0),
    ] {
        let camera = Camera { pitch, ..camera };
        let mut scene = renderer.new_scene();
        let sky = renderer.add_texture(&mut scene, &px([60, 110, 200, 255]), false);
        renderer.set_sky_textures_vanilla(&mut scene, [sky; 3], None, None, None);
        let grey = renderer.add_material(
            &mut scene,
            None,
            AlphaMode::Opaque,
            [0.15, 0.15, 0.15, 1.0],
            true,
        );
        let wall = renderer.add_mesh(&mut scene, &wall_mesh(left));
        renderer.add_instance(&mut scene, wall, DVec3::ZERO, Mat4::IDENTITY, vec![grey]);
        scene.coronas = vec![glow, star];
        // (the sight is read back a frame or two after it is counted)
        let mut rgba = Vec::new();
        for _ in 0..6 {
            rgba = renderer
                .render_to_image(&mut scene, w, h, &camera, &lighting)
                .unwrap();
            let _ = renderer.device.poll(wgpu::PollType::Poll);
        }
        let seen = renderer.sun_sight.as_ref().unwrap().seen;
        if let Some(dir) = &shots {
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for p in rgba.chunks_exact(4) {
                ppm.extend_from_slice(&p[..3]);
            }
            std::fs::write(dir.join(format!("sun_glow_{name}.ppm")), ppm).unwrap();
        }
        results.push((name, seen, at(&rgba, sx, sy), at(&rgba, sx + 20, sy)));
    }
    eprintln!("(name, seen, at the sun, 20 px right): {results:?}");
    let (_, open_seen, open_sun, open_wall) = results[0];
    let (_, hidden_seen, hidden_sun, _) = results[1];
    assert!(open_seen > 0.9, "the sun in sight: {results:?}");
    assert!(hidden_seen < 0.05, "the sun behind the wall: {results:?}");
    assert!(
        open_sun > hidden_sun + 150,
        "the glow at the sun: {results:?}"
    );
    // (the wall beside the sun is lit by the glow drawn over it)
    assert!(
        open_wall > 3 * 38 + 60,
        "the glow over the wall: {results:?}"
    );
    // (wgpu's occlusion queries say whether any sample passed, not how many: half the sun
    // in sight is the sun in sight, as Omsi.exe's one line to it)
    let (_, half_seen, _, _) = results[2];
    assert!(
        half_seen > 0.25,
        "half the sun behind the wall's edge: {results:?}"
    );
    assert!(results[3].1 < 0.05, "the glow came through: {results:?}");
    assert!(results[4].1 > 0.25, "the glow went: {results:?}");
}
