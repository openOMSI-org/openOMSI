//! Tests of the puddle reflections.

use super::*;

#[test]
fn reflection_preserves_clearance_at_any_height_grade_and_floating_origin() {
    for height in [-125.0, 0.09, 12.0, 501.0] {
        for normal in [Vec3::Z, Vec3::new(0.1, -0.04, 1.0).normalize()] {
            let ground = DVec3::new(-2165.0, 736.0, height);
            let origin = DVec3::new(-2200.0, 700.0, (height / 100.0).floor() * 100.0);
            let plane = reflection_plane(ground, normal, origin);
            let point = (ground - origin).as_vec3() + normal * 0.4;
            let reflected = point - 2.0 * normal * (normal.dot(point) - plane.w);
            assert!((normal.dot(point) - plane.w - 0.4).abs() < 1e-4);
            assert!((normal.dot(reflected) - plane.w + 0.4).abs() < 1e-4);
            assert!(((point + reflected) * 0.5 - (ground - origin).as_vec3()).length() < 1e-4);
        }
    }
}

#[test]
#[ignore = "requires a graphics adapter; checks transparent window reflection depth"]
fn glass_hit_depth_preserves_receiver_depth_across_resizes() {
    let mut r = test_renderer(4, false);
    let mut scene = r.new_scene();
    let back = test_material(
        &r,
        &mut scene,
        [1.0; 4],
        false,
        1.0,
        MaterialExtra::default(),
    );
    let pane = test_material(
        &r,
        &mut scene,
        [0.5, 0.5, 0.5, 0.15],
        false,
        0.0,
        MaterialExtra {
            glass: true,
            ..Default::default()
        },
    );
    for (y, half, material) in [(10.0, 10.0, back), (5.0, 2.0, pane)] {
        test_quad(
            &r,
            &mut scene,
            [
                [-half, y, -half],
                [half, y, -half],
                [half, y, half],
                [-half, y, half],
            ],
            -Vec3::Y,
            material,
        );
    }
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 100.0,
    };
    let mut lighting = Lighting {
        enhanced: true,
        wetness: 1.0,
        shadows: false,
        ..Default::default()
    };
    fn depth_at_centre(r: &Renderer, texture: &wgpu::Texture, size: u32) -> f32 {
        let bytes = r
            .read_texture(texture, wgpu::TextureAspect::DepthOnly)
            .unwrap();
        let offset = ((size / 2 * size + size / 2) * 4) as usize;
        f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
    }
    for inside in [false, true] {
        lighting.inside = inside.then_some((DVec3::ZERO, 0.0, [12.0, 12.0, 12.0, 0.0, 0.0, 0.0]));
        for size in [64, 48, 64] {
            r.render_to_image(&mut scene, size, size, &camera, &lighting)
                .unwrap();
            let targets = r.targets.hdr_targets[&(size, size)]
                .puddles
                .as_ref()
                .unwrap();
            assert_eq!(
                targets.source_depth,
                *r.targets.ao.as_ref().unwrap().depth_view.texture()
            );
            // Read both textures below through an immutable renderer borrow.
            let receiver = depth_at_centre(&r, &targets.source_depth, size);
            let hit = depth_at_centre(&r, &targets.hit_depth, size);
            let reversed = |z: f32| {
                let (n, f) = (camera.near, camera.depth_far());
                n * (f - z) / (z * (f - n))
            };
            assert!(
                (receiver - reversed(10.0)).abs() < 1e-5,
                "opaque receiver: {receiver}"
            );
            let expected_hit = if inside { receiver } else { reversed(5.0) };
            assert!((hit - expected_hit).abs() < 1e-5, "glass hit: {hit}");
        }
    }
}

fn test_renderer(msaa: u32, no_enhanced: bool) -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa,
            no_enhanced,
            ssao: false,
            fxaa: false,
            shadow_size: 1024,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

fn test_material(
    r: &Renderer,
    scene: &mut Scene,
    colour: [f32; 4],
    unlit: bool,
    moisture: f32,
    extra: MaterialExtra,
) -> MaterialId {
    let alpha = if extra.glass || extra.rain_film {
        AlphaMode::Blend
    } else {
        AlphaMode::Opaque
    };
    r.add_material_inner(
        scene, None, alpha, colour, unlit, None, None, None, None, None, [0.0; 3], moisture, extra,
    )
}

fn test_quad(
    r: &Renderer,
    scene: &mut Scene,
    positions: [[f32; 3]; 4],
    normal: Vec3,
    material: MaterialId,
) -> usize {
    let mesh = r.add_mesh(
        scene,
        &MeshData {
            positions: positions.map(Vec3::from).to_vec(),
            normals: vec![normal; 4],
            uvs: vec![
                glam::Vec2::ZERO,
                glam::Vec2::X,
                glam::Vec2::ONE,
                glam::Vec2::Y,
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            ranges: vec![(0, 6, 0)],
            one_sided: false,
        },
    );
    r.add_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![material])
}

fn refraction_source(r: &Renderer, enhanced: bool) -> Vec<f32> {
    let texture = r.targets.glass_picture.as_ref().unwrap().texture();
    let bytes = r.read_texture(texture, wgpu::TextureAspect::All).unwrap();
    if texture.format() != HDR_FORMAT {
        return bytes.into_iter().map(|v| v as f32 / 255.0).collect();
    }
    let pre = if enhanced {
        r.tone.exposure.unwrap().exp()
    } else {
        1.0
    };
    bytes
        .chunks_exact(2)
        .enumerate()
        .map(|(i, b)| {
            atmosphere::half_to_f32(u16::from_le_bytes(b.try_into().unwrap()))
                / if i % 4 == 3 { 1.0 } else { pre }
        })
        .collect()
}

fn image_difference(a: &[u8], b: &[u8]) -> u64 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u64).sum()
}

#[test]
fn a_game_opened_without_enhanced_still_traces_its_puddles() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            no_enhanced: true,
            ssao: false,
            shadow_size: 256,
            ..Default::default()
        },
    ))
    .unwrap();
    assert!(r.tone.probe.is_none());
    let mut scene = r.new_scene();
    let road = test_material(
        &r,
        &mut scene,
        [0.25, 0.25, 0.25, 1.0],
        false,
        1.0,
        MaterialExtra::default(),
    );
    test_quad(
        &r,
        &mut scene,
        [
            [-20.0, 0.0, 0.0],
            [20.0, 0.0, 0.0],
            [20.0, 30.0, 0.0],
            [-20.0, 30.0, 0.0],
        ],
        Vec3::Z,
        road,
    );
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 2.0),
        yaw: 0.0,
        pitch: -10.0,
        roll: 0.0,
        fov_deg: 70.0,
        near: 0.1,
        far: 100.0,
    };
    for classic in [true, false] {
        r.targets.hdr_targets.clear();
        let lighting = Lighting {
            classic,
            wetness: 1.0,
            shadows: false,
            ..Default::default()
        };
        r.render_to_image(&mut scene, 64, 64, &camera, &lighting)
            .unwrap();
        assert!(
            r.targets.hdr_targets[&(64, 64)].puddles.is_some(),
            "no reflections, classic={classic}"
        );
    }
}

#[test]
#[ignore = "requires a graphics adapter; renders wet roads through bus glass"]
fn wet_scene_reflections_survive_bus_glass_in_every_graphics_mode() {
    for (msaa, no_enhanced) in [(1, true), (4, true), (1, false), (4, false)] {
        let mut r = test_renderer(msaa, no_enhanced);
        let mut scene = r.new_scene();
        let road = test_material(
            &r,
            &mut scene,
            [0.25, 0.25, 0.25, 1.0],
            false,
            1.0,
            MaterialExtra::default(),
        );
        let red = test_material(
            &r,
            &mut scene,
            [1.0, 0.01, 0.01, 1.0],
            true,
            0.0,
            MaterialExtra::default(),
        );
        let pane = test_material(
            &r,
            &mut scene,
            [0.25, 0.3, 0.35, 0.15],
            false,
            0.0,
            MaterialExtra {
                glass: true,
                ..Default::default()
            },
        );
        let film = test_material(
            &r,
            &mut scene,
            [1.0; 4],
            false,
            0.0,
            MaterialExtra {
                rain_film: true,
                no_z_write: true,
                ..Default::default()
            },
        );
        test_quad(
            &r,
            &mut scene,
            [
                [-20.0, 0.0, 0.0],
                [20.0, 0.0, 0.0],
                [20.0, 30.0, 0.0],
                [-20.0, 30.0, 0.0],
            ],
            Vec3::Z,
            road,
        );
        test_quad(
            &r,
            &mut scene,
            [
                [-3.0, 10.0, 0.0],
                [3.0, 10.0, 0.0],
                [3.0, 10.0, 5.0],
                [-3.0, 10.0, 5.0],
            ],
            -Vec3::Y,
            red,
        );
        let window = test_quad(
            &r,
            &mut scene,
            [
                [-3.0, 1.0, -1.0],
                [3.0, 1.0, -1.0],
                [3.0, 1.0, 6.0],
                [-3.0, 1.0, 6.0],
            ],
            -Vec3::Y,
            pane,
        );
        let rain = test_quad(
            &r,
            &mut scene,
            [
                [-3.0, 0.99, -1.0],
                [3.0, 0.99, -1.0],
                [3.0, 0.99, 6.0],
                [-3.0, 0.99, 6.0],
            ],
            -Vec3::Y,
            film,
        );
        let camera = Camera {
            position: DVec3::new(0.0, 0.0, 2.0),
            yaw: 0.0,
            pitch: -10.0,
            roll: 0.0,
            fov_deg: 70.0,
            near: 0.1,
            far: 100.0,
        };
        for (enhanced, classic) in [(false, true), (false, false), (true, false)] {
            if enhanced && no_enhanced {
                continue;
            }
            let lighting = Lighting {
                enhanced,
                classic,
                wetness: 1.0,
                rain: 0.8,
                shadows: false,
                inside: Some((camera.position, 0.0, [4.0, 4.0, 4.0, 0.0, 0.0, 0.0])),
                ..Default::default()
            };
            let mut reflection = Vec::new();
            for glass in 0..3 {
                r.set_params(&mut scene, window, &[], glass > 0, &[]);
                r.set_params(&mut scene, rain, &[], glass == 2, &[]);
                r.options.reflections = false;
                let without = r
                    .render_to_image(&mut scene, 128, 128, &camera, &lighting)
                    .unwrap();
                r.options.reflections = true;
                let with = r
                    .render_to_image(&mut scene, 128, 128, &camera, &lighting)
                    .unwrap();
                // Only the road: the red wall is above this region.
                let red_change: i64 = with[128 * 70 * 4..]
                    .chunks_exact(4)
                    .zip(without[128 * 70 * 4..].chunks_exact(4))
                    .map(|(a, b)| (a[0] as i64 - a[1] as i64) - (b[0] as i64 - b[1] as i64))
                    .sum();
                assert!(
                    red_change > 1000,
                    "missing reflection: {red_change}; MSAA={msaa}, no_enhanced={no_enhanced}, enhanced={enhanced}, classic={classic}, glass={glass}"
                );
                reflection.push(red_change);
            }
            assert!(
                reflection[1..].iter().all(|v| *v > reflection[0] / 4),
                "glass hid the reflection: {reflection:?}"
            );

            // The road stays still while drops move. Settle the sky after changing weather.
            let steady = Lighting {
                rain: 0.0,
                ..lighting
            };
            r.set_params(&mut scene, window, &[], true, &[]);
            // (a trace of water: a dry film leaves the picture behind the glass as it was)
            r.set_params(&mut scene, rain, &[0.004], true, &[]);
            for _ in 0..3 {
                r.render_to_image(&mut scene, 128, 128, &camera, &steady)
                    .unwrap();
            }
            let clean = r
                .render_to_image(&mut scene, 128, 128, &camera, &steady)
                .unwrap();
            let behind = refraction_source(&r, enhanced);
            r.set_params(&mut scene, rain, &[1.0], true, &[]);
            for _ in 0..4 {
                let wet = r
                    .render_to_image(&mut scene, 128, 128, &camera, &steady)
                    .unwrap();
                assert!(
                    image_difference(&wet, &clean) > 300,
                    "rain film was not exercised"
                );
                let current = refraction_source(&r, enhanced);
                let drift = current
                    .iter()
                    .zip(&behind)
                    .map(|(a, b)| (a - b).abs())
                    .sum::<f32>()
                    / current.len() as f32;
                assert!(
                    drift < 0.002,
                    "rain/wiper feedback: {drift}; MSAA={msaa}, enhanced={enhanced}, classic={classic}"
                );
            }
            r.set_params(&mut scene, rain, &[0.0], true, &[]);
            let wiped = r
                .render_to_image(&mut scene, 128, 128, &camera, &steady)
                .unwrap();
            assert!(
                image_difference(&wiped, &clean) < 128 * 128,
                "wiper left old film colour"
            );

            if classic {
                r.set_params(&mut scene, window, &[], false, &[]);
                let fog = Lighting {
                    fog_color: Vec3::splat(0.5),
                    fog_density: 20.0,
                    inside: None,
                    ..steady
                };
                let picture = r
                    .render_to_image(&mut scene, 128, 128, &camera, &fog)
                    .unwrap();
                let pixel = &picture[(80 * 128 + 64) * 4..][..3];
                assert!(
                    pixel.iter().all(|v| (126..=129).contains(v)),
                    "double-encoded Vanilla fog: {pixel:?}"
                );
            }
        }
    }
}

#[test]
fn reflection_depth_uses_panes_not_rain_decals_or_terrain() {
    let mut pane = <MaterialUniform as bytemuck::Zeroable>::zeroed();
    pane.params[0] = 2.0;
    pane.bump[2] = 1.0;
    pane.emissive[3] = 1.0;
    assert!(reflection_glass(&pane));
    for (field, value) in [(0, 2.0), (1, 1.0), (2, 1.0), (3, 1.0)] {
        let mut other = pane;
        match field {
            0 => other.emissive[3] = value,
            1 => other.bump[3] = value,
            2 => other.extra[0] = value,
            _ => other.params[1] = value,
        }
        assert!(!reflection_glass(&other));
    }
    pane.emissive[3] = 0.0;
    assert!(!reflection_glass(&pane));
    pane.params2[1] = 0.4;
    assert!(reflection_glass(&pane));
    pane.bump[2] = 0.0;
    assert!(!reflection_glass(&pane));
}

#[test]
fn ray_budget_stays_bounded_at_large_and_odd_sizes() {
    for (w, h) in [
        (1, 1),
        (1279, 719),
        (1920, 1080),
        (3840, 2160),
        (7680, 4320),
        (2160, 3840),
    ] {
        let (tw, th) = trace_size(w, h, false);
        assert!(tw >= 1 && th >= 1 && tw <= w && th <= h);
        assert!(tw * th <= MAX_TRACE_PIXELS as u32);
        if w >= 2 && h >= 2 {
            assert!(tw <= w / 2 && th <= h / 2);
        }
        // the low quality: at most a quarter of the picture each way and of the budget
        let (lw, lh) = trace_size(w, h, true);
        assert!(lw >= 1 && lh >= 1 && lw <= tw && lh <= th);
        assert!(lw * lh <= MAX_TRACE_PIXELS_LOW as u32);
        if w >= 4 && h >= 4 {
            assert!(lw <= w / 4 && lh <= h / 4);
        }
    }
}

/// Where `fs_trace` looks for a wet pixel around a ray's centre, one way (the shader's
/// sum, in i32): at most 3 looks, spread over the `span` pixels the ray stands for.
fn probe_taps(span: i32) -> Vec<i32> {
    let span = span.clamp(1, 8);
    let taps = span.min(3);
    (0..taps)
        .map(|x| ((2 * x + 1) * span) / (2 * taps) - span / 2)
        .collect()
}

/// The looks for a wet pixel: the same 2x2 at half size as before, at most 3x3 spread
/// over the pixels otherwise - so the looks per frame do not grow with the picture, and
/// Low stays below High.
#[test]
fn the_wet_probe_is_bounded_and_spread() {
    assert_eq!(probe_taps(2), [-1, 0]);
    assert_eq!(probe_taps(4), [-2, 0, 1]);
    assert_eq!(probe_taps(8), [-3, 0, 2]);
    for span in 1..=8 {
        let t = probe_taps(span);
        assert!(
            t.len() <= 3 && t.iter().all(|&o| o >= -(span / 2) && o < span - span / 2),
            "{span}: {t:?}"
        );
    }
    for (w, h) in [(1920, 1080), (2560, 1440), (3840, 2160)] {
        let looks = |low: bool| {
            let (tw, th) = trace_size(w, h, low);
            let n = probe_taps(footprint(w, h, low) as i32).len() as u64;
            tw as u64 * th as u64 * n * n
        };
        assert!(
            looks(true) < looks(false),
            "{w}x{h}: low {} high {}",
            looks(true),
            looks(false)
        );
        assert!(looks(false) <= MAX_TRACE_PIXELS as u64 * 9);
    }
}

/// The pixels a ray stands for: 2 each way at half size, 4 on Low - and more past the
/// budget.
#[test]
fn a_ray_looks_at_all_its_pixels() {
    assert_eq!(footprint(1920, 1080, false), 2.0);
    assert_eq!(footprint(1920, 1080, true), 4.0);
    assert_eq!(footprint(3840, 2160, false), 4.0);
    assert_eq!(footprint(3840, 2160, true), 8.0);
    for (w, h) in [(1, 1), (1279, 719), (2160, 3840), (7680, 4320)] {
        for low in [false, true] {
            let (tw, th) = trace_size(w, h, low);
            let f = footprint(w, h, low);
            assert!(f >= 1.0 && f <= 8.0);
            // (the pixels looked at cover the picture, up to the 8x8 cap)
            assert!(
                (tw as f32 * f >= w as f32 && th as f32 * f >= h as f32) || f == 8.0,
                "{w}x{h} {low}"
            );
        }
    }
}

#[test]
fn vehicle_capture_splits_shared_batches_without_drawing_ai_entries() {
    let batch = Batch {
        pipe: 7,
        mesh: 3,
        first: 12,
        count: 24,
        material: 4,
        instances: 0..6,
    };
    let own = [11, 12, 13, 14].into_iter().collect();
    let selected = selected_entry_batches(&[batch], &[11, 12, 32, 13, 45, 14], &own);
    assert_eq!(
        selected
            .iter()
            .map(|b| b.instances.clone())
            .collect::<Vec<_>>(),
        vec![0..2, 3..4, 5..6]
    );
    assert!(
        selected
            .iter()
            .all(|b| (b.pipe, b.mesh, b.first, b.count, b.material) == (7, 3, 12, 24, 4))
    );
}

/// A road wet through under a grey sky, seen flat: the pools mirror it and lie nearly as
/// bright as the wet asphalt between them. At half its brightness they were stains of oil.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn pools_seen_flat_are_no_dark_stains() {
    let mut r = test_renderer(1, false);
    let mut scene = r.new_scene();
    let plain = MaterialExtra::default();
    let road = test_material(&r, &mut scene, [0.45, 0.45, 0.45, 1.0], false, 1.0, plain);
    test_quad(
        &r,
        &mut scene,
        [
            [-60.0, 0.0, 0.0],
            [60.0, 0.0, 0.0],
            [60.0, 90.0, 0.0],
            [-60.0, 90.0, 0.0],
        ],
        Vec3::Z,
        road,
    );
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 2.0),
        yaw: 0.0,
        pitch: -8.0,
        roll: 0.0,
        fov_deg: 20.0,
        near: 0.1,
        far: 200.0,
    };
    let lighting = Lighting {
        enhanced: true,
        wetness: 1.0,
        sun_dir: Vec3::new(0.0, -0.3, 0.9).normalize(),
        overcast: 1.0,
        cloud_density: 1.0,
        shadows: false,
        detail: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let rgba = r
        .render_to_image(&mut scene, 256, 256, &camera, &lighting)
        .unwrap();
    let mut row: Vec<u8> = (0..256).map(|x| rgba[(128 * 256 + x) * 4 + 1]).collect();
    row.sort_unstable();
    let (pool, road) = (row[2], row[128]);
    println!("pool {pool}, wet road {road}");
    assert!(
        pool < road && pool as f32 > road as f32 * 0.65,
        "a pool mirrors the sky: {pool}, the wet road {road}"
    );
}

/// The stock cars' body and windows are one blended material whose transmap says where it is
/// glass. There it mirrors a few per cent, as a pane does, not a third as the paint path did.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_see_through_part_of_a_painted_body_is_glass() {
    let mut r = test_renderer(1, false);
    let mut scene = r.new_scene();
    let mut texture = |rgba: [u8; 4]| {
        let image = omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: rgba.repeat(16),
            has_alpha: true,
        };
        r.add_texture(&mut scene, &image, false)
    };
    let (paint, sky) = (texture([220, 220, 220, 96]), texture([200, 200, 200, 255]));
    let (clear, solid) = (texture([0, 0, 0, 96]), texture([0, 0, 0, 255]));
    let mut shown = |transmap| {
        let car = r.add_material_env(
            &mut scene,
            Some(paint),
            AlphaMode::Blend,
            [1.0; 4],
            false,
            Some((transmap, true)),
            None,
            None,
            Some((sky, 1.0)),
        );
        let black = MaterialExtra::default();
        let black = test_material(&r, &mut scene, [0.0, 0.0, 0.0, 1.0], true, 0.0, black);
        let wall = |y: f32| {
            [
                [-9.0, y, -9.0],
                [9.0, y, -9.0],
                [9.0, y, 9.0],
                [-9.0, y, 9.0],
            ]
        };
        let behind = test_quad(&r, &mut scene, wall(6.0), -Vec3::Y, black);
        let front = test_quad(&r, &mut scene, wall(5.0), -Vec3::Y, car);
        let camera = Camera {
            position: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 40.0,
            near: 0.1,
            far: 100.0,
        };
        let lighting = Lighting {
            enhanced: true,
            sun_dir: Vec3::new(0.3, -0.6, 0.7).normalize(),
            shadows: false,
            detail: false,
            fog_density: 0.0,
            ..Default::default()
        };
        let rgba = r
            .render_to_image(&mut scene, 32, 32, &camera, &lighting)
            .unwrap();
        r.remove_instance(&mut scene, front);
        r.remove_instance(&mut scene, behind);
        rgba[(16 * 32 + 16) * 4 + 1]
    };
    let (window, body) = (shown(clear), shown(solid));
    println!("window {window}, body {body}");
    assert!(
        (window as f32) < body as f32 * 0.68,
        "the window lets the dark behind it through: {window}, the body {body}"
    );
}

#[test]
fn every_draw_of_a_vehicle_has_its_own_kind_of_pipeline_in_a_puddle() {
    for code in (0..PIPE_KINDS * 16).chain(PIPE_UNLIT..PIPE_UNLIT + PIPE_KINDS * 16) {
        let slot = capture_slot(code);
        assert!(slot < PIPE_KINDS as usize * 2, "{code}");
        assert_eq!(slot / 2, pipe_kind(code) as usize);
        assert_eq!(slot % 2 == 1, code & 2 != 0);
    }
}
