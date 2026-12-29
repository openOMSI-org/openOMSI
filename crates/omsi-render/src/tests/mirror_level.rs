use super::*;

const GREYS: [u8; 5] = [30, 60, 120, 200, 235];

/// A picture of one grey that this renderer drew.
fn drawn(r: &Renderer, scene: &mut Scene, grey: u8) -> TextureId {
    let picture = r.add_render_texture(scene, 4, 4);
    let grey = ((grey as f64 / 255.0 + 0.055) / 1.055).powf(2.4);
    let grey = wgpu::Color {
        r: grey,
        g: grey,
        b: grey,
        a: 1.0,
    };
    r.clear_texture(scene, picture, grey);
    picture
}

/// `glass` on the `k`th of five upright strips side by side.
fn strip(r: &Renderer, scene: &mut Scene, k: usize, glass: MaterialId) {
    let x = k as f32 * 2.0 - 5.0;
    let mesh = r.add_mesh(
        scene,
        &MeshData {
            positions: vec![
                Vec3::new(x, 5.0, -5.0),
                Vec3::new(x + 2.0, 5.0, -5.0),
                Vec3::new(x + 2.0, 5.0, 5.0),
                Vec3::new(x, 5.0, 5.0),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    r.add_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![glass]);
}

fn renderer() -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            fxaa: false,
            shadow_size: 1024,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

const CAMERA: Camera = Camera {
    position: DVec3::ZERO,
    yaw: 0.0,
    pitch: 0.0,
    roll: 0.0,
    fov_deg: 90.0,
    near: 0.1,
    far: 100.0,
};

fn light(sun_up: f32, brightness: f32) -> Lighting {
    Lighting {
        enhanced: true,
        brightness,
        tone_mapping: 1.0,
        shadows: false,
        fog_density: 0.0,
        night: if sun_up < 0.0 { 1.0 } else { 0.0 },
        sun_dir: Vec3::new(0.0, 1.0, sun_up).normalize(),
        ..Default::default()
    }
}

/// What the five strips show once the metering's correction has reached them.
fn shown(r: &mut Renderer, scene: &mut Scene, lighting: &Lighting) -> [u8; 5] {
    let mut rgba = Vec::new();
    for _ in 0..20 {
        rgba = r
            .render_to_image(scene, 100, 100, &CAMERA, lighting)
            .unwrap();
    }
    std::array::from_fn(|k| rgba[(50 * 100 + 10 + k * 20) * 4 + 1])
}

/// A mirror's glass shows its picture as it was drawn, by day, at dusk and at night, dark and
/// bright, whatever the metering, the player's brightness and the glass's own grey are.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_mirror_shows_its_picture_as_it_was_drawn() {
    let mut r = renderer();
    let mut scene = r.new_scene();
    for (k, grey) in GREYS.into_iter().enumerate() {
        let picture = drawn(&r, &mut scene, grey);
        let colour = [0.5, 0.5, 0.5, 1.0];
        let glass = r.add_material(&mut scene, Some(picture), AlphaMode::Opaque, colour, true);
        strip(&r, &mut scene, k, glass);
    }
    let mut off = Vec::new();
    for (sun_up, brightness) in [(0.8f32, 1.0), (-0.08, 1.0), (-0.5, 1.0), (-0.5, 1.5)] {
        let shown = shown(&mut r, &mut scene, &light(sun_up, brightness));
        println!("sun {sun_up} brightness {brightness}: {GREYS:?} show as {shown:?}");
        for (grey, shown) in GREYS.into_iter().zip(shown) {
            if (shown as f32 - grey as f32).abs() > 4.0 + 0.06 * grey as f32 {
                off.push((sun_up, brightness, grey, shown));
            }
        }
    }
    assert!(off.is_empty(), "{off:?}");
}

/// A bus's own navigator is a picture the game draws too, but shows as every other screen:
/// here beside one whose picture was uploaded.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_screen_the_game_draws_is_no_mirror() {
    let mut r = renderer();
    let mut scene = r.new_scene();
    let uploaded = omsi_texture::Image {
        width: 1,
        height: 1,
        rgba: vec![200, 200, 200, 255],
        has_alpha: false,
    };
    let uploaded = r.add_texture(&mut scene, &uploaded, false);
    let navigator = drawn(&r, &mut scene, 200);
    for (k, picture) in [uploaded, navigator, uploaded, navigator, uploaded]
        .into_iter()
        .enumerate()
    {
        let screen = r.add_material_extra(
            &mut scene,
            Some(picture),
            AlphaMode::Opaque,
            [1.0; 4],
            true,
            None,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                screen: true,
                ..Default::default()
            },
        );
        strip(&r, &mut scene, k, screen);
    }
    // The five screens fill the frame. If the meter samples the glow mask,
    // every strip reads black and the grey display blows out to white.
    let mut daylight = 0;
    for (sun_up, lamps) in [(0.8, false), (0.8, true), (-0.5, true)] {
        let mut lighting = light(sun_up, 1.0);
        lighting.night_maps = Some(if lamps { 1.0 } else { 0.0 });
        let [a, b, ..] = shown(&mut r, &mut scene, &lighting);
        println!("sun {sun_up}, lamps {lamps}: uploaded {a}, drawn by the game {b}");
        assert!(a.abs_diff(b) <= 2, "sun {sun_up}: {a} and {b}");
        if !lamps {
            daylight = a;
            assert!((120..245).contains(&a), "grey display reads {a}");
        } else if sun_up > 0.0 {
            assert!(daylight.abs_diff(a) <= 2, "lamps dimmed a sunlit display");
        } else {
            assert!(a < daylight, "display stayed at daytime brightness");
        }
    }
}
