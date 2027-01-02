//! Enhanced+'s ray tracing on whatever adapter this machine has (on Vulkan and
//! Direct3D 12 as well as on Metal): a small scene drawn for several frames must raise no
//! device error. CI runs it on Mesa's lavapipe (Vulkan, VK_KHR_ray_query) and on WARP
//! (Direct3D 12), where no graphics card is needed. (A test binary of its own: the switch
//! comes from the process's environment.)

use glam::{DVec3, Mat4, Vec2, Vec3};
use omsi_geometry::MeshData;
use omsi_render::{AlphaMode, Camera, Lighting, MaterialExtra, RenderOptions, Renderer};

fn box_mesh(c: Vec3, h: Vec3) -> MeshData {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let mut n = Vec3::ZERO;
            n[axis] = sign;
            let (u, v) = match axis {
                0 => (Vec3::Y, Vec3::Z),
                1 => (Vec3::Z, Vec3::X),
                _ => (Vec3::X, Vec3::Y),
            };
            let base = positions.len() as u32;
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                positions.push(c + n * h + u * h * a + v * h * b);
                normals.push(n);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    let count = indices.len() as u32;
    MeshData {
        uvs: vec![Vec2::ZERO; positions.len()],
        positions,
        normals,
        ranges: vec![(0, count, 0)],
        indices,
        one_sided: false,
    }
}

#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn ray_traced_frames_raise_no_device_error() {
    let _ = env_logger::builder()
        .is_test(false)
        .filter_level(log::LevelFilter::Warn)
        .try_init();
    println!("creating the renderer");
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: true,
            shadow_size: 1024,
            fxaa: true,
            render_scale: 1.0,
            ray_tracing: true,
            no_enhanced: false,
            ..Default::default()
        },
    ))
    .expect("renderer");
    println!(
        "adapter: {} {:?}",
        renderer.adapter_name,
        renderer.device.features()
    );
    let traced = renderer
        .device
        .features()
        .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
        && omsi_cfg::flags::OMSI_NO_RT.live_os().is_none();
    println!("ray queries: {traced}");
    let mut scene = renderer.new_scene();
    let ground = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, 0.0, -0.5), Vec3::new(60.0, 60.0, 0.5)),
    );
    let wall = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(4.0, 12.0, 2.0), Vec3::new(3.0, 0.5, 2.0)),
    );
    let pole = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(-3.0, 8.0, 3.0), Vec3::new(0.2, 0.2, 3.0)),
    );
    let grey = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.5, 0.5, 0.5, 1.0],
        false,
    );
    let red = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.8, 0.2, 0.1, 1.0],
        false,
    );
    renderer.add_instance(&mut scene, ground, DVec3::ZERO, Mat4::IDENTITY, vec![grey]);
    renderer.add_instance(&mut scene, wall, DVec3::ZERO, Mat4::IDENTITY, vec![red]);
    renderer.add_instance(&mut scene, pole, DVec3::ZERO, Mat4::IDENTITY, vec![grey]);
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 2.0),
        yaw: 0.0,
        pitch: -5.0,
        roll: 0.0,
        fov_deg: 70.0,
        near: 0.1,
        far: 1000.0,
    };
    let lighting = Lighting {
        enhanced: true,
        shadows: true,
        wetness: 0.6,
        sun_dir: Vec3::new(0.4, -0.6, 0.7).normalize(),
        ..Default::default()
    };
    let scopes = [
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Internal),
    ];
    let mut last = Vec::new();
    for frame in 0..6 {
        let t = std::time::Instant::now();
        last = renderer
            .render_to_image(&mut scene, 320, 180, &camera, &lighting)
            .expect("frame");
        println!(
            "frame {frame}: {:.0} ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
    }
    let mut errors = Vec::new();
    for s in scopes.into_iter().rev() {
        if let Some(e) = pollster::block_on(s.pop()) {
            errors.push(e.to_string());
        }
    }
    // the picture is drawn at all (the wall and the ground, not one flat colour)
    let lum: Vec<u32> = last
        .chunks(4)
        .map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32)
        .collect();
    let (lo, hi) = (
        lum.iter().min().copied().unwrap_or(0),
        lum.iter().max().copied().unwrap_or(0),
    );
    println!("picture luminance {lo}..{hi}");
    save_picture("rt_smoke", 320, 180, &last);
    assert!(
        errors.is_empty(),
        "device errors:\n{}",
        errors.join("\n---\n")
    );
    assert!(hi > lo + 30, "a flat picture: {lo}..{hi}");
}

/// A scene shaped like a map's: thousands of instances (more than the first top-level
/// structure holds), hundreds of textures, cut-out and blended slots, a mesh of many slots,
/// multisampling, a moving camera, a mesh whose vertices change.
#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn a_map_sized_scene_traces_without_device_errors() {
    let _ = env_logger::builder()
        .is_test(false)
        .filter_level(log::LevelFilter::Warn)
        .try_init();
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 4,
            ssao: true,
            shadow_size: 2048,
            fxaa: true,
            render_scale: 1.0,
            ray_tracing: true,
            no_enhanced: false,
            ..Default::default()
        },
    ))
    .expect("renderer");
    println!("adapter: {}", renderer.adapter_name);
    let mut scene = renderer.new_scene();
    let mut textures = Vec::new();
    for t in 0..300u32 {
        let mut rgba = vec![0u8; 32 * 32 * 4];
        for (i, p) in rgba.chunks_mut(4).enumerate() {
            let v = ((i as u32 * 7 + t * 13) % 255) as u8;
            p.copy_from_slice(&[
                v,
                255 - v,
                (t % 255) as u8,
                if (i / 4) % 3 == 0 { 0 } else { 255 },
            ]);
        }
        textures.push(renderer.add_texture(
            &mut scene,
            &omsi_texture::Image {
                width: 32,
                height: 32,
                rgba,
                has_alpha: true,
            },
            true,
        ));
    }
    let mut materials = Vec::new();
    for (k, t) in textures.iter().enumerate() {
        let alpha = match k % 3 {
            0 => AlphaMode::Opaque,
            1 => AlphaMode::Test,
            _ => AlphaMode::Blend,
        };
        materials.push(renderer.add_material(&mut scene, Some(*t), alpha, [1.0; 4], false));
    }
    // meshes of one to three slots, and one of 70
    let mut meshes = Vec::new();
    for k in 0..400usize {
        let mut m = box_mesh(
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.5 + (k % 7) as f32 * 0.3, 0.5, 1.0 + (k % 5) as f32 * 0.4),
        );
        let slots = 1 + k % 3;
        let per = (m.indices.len() / 3 / slots) as u32 * 3;
        m.ranges = (0..slots)
            .map(|s| {
                (
                    s as u32 * per,
                    if s + 1 == slots {
                        m.indices.len() as u32 - s as u32 * per
                    } else {
                        per
                    },
                    s as u32,
                )
            })
            .collect();
        meshes.push((renderer.add_mesh(&mut scene, &m), slots));
    }
    let mut many = box_mesh(Vec3::ZERO, Vec3::splat(1.0));
    let base: Vec<u32> = many.indices.clone();
    let n0 = many.positions.len() as u32;
    let (p0, nn) = (many.positions.clone(), many.normals.clone());
    for s in 1..70u32 {
        many.positions
            .extend(p0.iter().map(|p| *p + Vec3::new(s as f32 * 0.1, 0.0, 0.0)));
        many.normals.extend(nn.iter());
        many.indices.extend(base.iter().map(|i| i + s * n0));
    }
    many.uvs = vec![Vec2::ZERO; many.positions.len()];
    many.ranges = (0..70u32).map(|s| (s * 36, 36, s)).collect();
    let many_id = renderer.add_mesh(&mut scene, &many);
    renderer.add_instance(
        &mut scene,
        many_id,
        DVec3::new(5.0, 20.0, 0.0),
        Mat4::IDENTITY,
        (0..70).map(|s| materials[s % materials.len()]).collect(),
    );
    let ground = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, 0.0, -0.5), Vec3::new(400.0, 400.0, 0.5)),
    );
    renderer.add_instance(
        &mut scene,
        ground,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![materials[0]],
    );
    let mut count = 0;
    for x in -50i32..50 {
        for y in -50..50 {
            let k = ((x * 31 + y * 17).rem_euclid(400)) as usize;
            let (mesh, slots) = meshes[k];
            let mats = (0..slots)
                .map(|s| materials[(k * 3 + s) % materials.len()])
                .collect();
            renderer.add_instance(
                &mut scene,
                mesh,
                DVec3::new(x as f64 * 6.0, y as f64 * 6.0, 0.0),
                Mat4::from_rotation_z((k as f32) * 0.3),
                mats,
            );
            count += 1;
        }
    }
    println!("{count} instances");
    let lighting = Lighting {
        enhanced: true,
        shadows: true,
        wetness: 0.5,
        sun_dir: Vec3::new(0.4, -0.6, 0.7).normalize(),
        ..Default::default()
    };
    let scopes = [
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Internal),
    ];
    for frame in 0..8 {
        let camera = Camera {
            position: DVec3::new(frame as f64 * 20.0, -30.0 + frame as f64 * 5.0, 3.0),
            yaw: frame as f32 * 20.0,
            pitch: -5.0,
            roll: 0.0,
            fov_deg: 70.0,
            near: 0.1,
            far: 1500.0,
        };
        if frame == 4 {
            let moved: Vec<Vec3> = many.positions.iter().map(|p| *p + Vec3::Z * 0.5).collect();
            renderer.update_mesh(&mut scene, many_id, &moved, &many.normals, &many.uvs);
        }
        let t = std::time::Instant::now();
        renderer
            .render_to_image(&mut scene, 480, 270, &camera, &lighting)
            .expect("frame");
        println!(
            "frame {frame}: {:.0} ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
    }
    let mut errors = Vec::new();
    for s in scopes.into_iter().rev() {
        if let Some(e) = pollster::block_on(s.pop()) {
            errors.push(e.to_string());
        }
    }
    assert!(
        errors.is_empty(),
        "device errors:\n{}",
        errors.join("\n---\n")
    );
}

#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn rt_gi_frames_raise_no_device_error() {
    let _ = env_logger::builder()
        .is_test(false)
        .filter_level(log::LevelFilter::Warn)
        .try_init();
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: true,
            shadow_size: 1024,
            fxaa: true,
            render_scale: 1.0,
            ray_tracing: true,
            rt_gi: true,
            no_enhanced: false,
            ..Default::default()
        },
    ))
    .expect("renderer");
    println!("adapter: {}", renderer.adapter_name);
    let mut scene = renderer.new_scene();
    let ground = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, 0.0, -0.5), Vec3::new(60.0, 60.0, 0.5)),
    );
    let wall = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(4.0, 12.0, 2.0), Vec3::new(3.0, 0.5, 2.0)),
    );
    let roof = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, 10.0, 3.8), Vec3::new(6.0, 4.0, 0.2)),
    );
    let grey = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.5, 0.5, 0.5, 1.0],
        false,
    );
    let red = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.85, 0.2, 0.1, 1.0],
        false,
    );
    renderer.add_instance(&mut scene, ground, DVec3::ZERO, Mat4::IDENTITY, vec![grey]);
    renderer.add_instance(&mut scene, wall, DVec3::ZERO, Mat4::IDENTITY, vec![red]);
    renderer.add_instance(&mut scene, roof, DVec3::ZERO, Mat4::IDENTITY, vec![grey]);
    let lighting = Lighting {
        enhanced: true,
        shadows: true,
        wetness: 0.4,
        sun_dir: Vec3::new(0.4, -0.6, 0.7).normalize(),
        ..Default::default()
    };
    let scopes = [
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Internal),
    ];
    let mut last = Vec::new();
    for frame in 0..20 {
        let camera = Camera {
            position: DVec3::new((frame as f64) * 0.15, 0.0, 2.0),
            yaw: (frame as f32) * 1.2,
            pitch: -4.0,
            roll: 0.0,
            fov_deg: 70.0,
            near: 0.1,
            far: 1000.0,
        };
        let t = std::time::Instant::now();
        last = renderer
            .render_to_image(&mut scene, 640, 360, &camera, &lighting)
            .expect("frame");
        println!(
            "rt_gi frame {frame}: {:.1} ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
    }
    let mut errors = Vec::new();
    for s in scopes.into_iter().rev() {
        if let Some(e) = pollster::block_on(s.pop()) {
            errors.push(e.to_string());
        }
    }
    save_picture("rt_gi_smoke", 640, 360, &last);
    assert!(
        errors.is_empty(),
        "device errors:\n{}",
        errors.join("\n---\n")
    );
}

/// A solid body drawn blended (`[matl_alpha] 2`, most AI cars) in front of a chrome box it
/// hides entirely: the box's traced reflection must not show through it.
#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn a_solid_blended_body_hides_the_reflection_behind_it() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    for msaa in [1, 4] {
        let mut renderer = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa,
                ssao: true,
                shadow_size: 1024,
                fxaa: false,
                render_scale: 1.0,
                ray_tracing: true,
                no_enhanced: false,
                ..Default::default()
            },
        ))
        .expect("renderer");
        let mut picture = |body_alpha: AlphaMode, chrome_box: bool| {
            let mut scene = renderer.new_scene();
            let white = renderer.add_texture(
                &mut scene,
                &omsi_texture::Image {
                    width: 1,
                    height: 1,
                    rgba: vec![255; 4],
                    has_alpha: false,
                },
                false,
            );
            let paint = renderer.add_material(
                &mut scene,
                Some(white),
                body_alpha,
                [0.2, 0.2, 0.2, 1.0],
                false,
            );
            let chrome = renderer.add_material_extra(
                &mut scene,
                Some(white),
                AlphaMode::Opaque,
                [1.0; 4],
                false,
                None,
                None,
                None,
                Some((white, 1.0)),
                [0.0; 3],
                MaterialExtra {
                    metal_ok: true,
                    ..Default::default()
                },
            );
            let mesh = renderer.add_mesh(
                &mut scene,
                &box_mesh(Vec3::new(0.0, 6.0, 2.0), Vec3::new(2.0, 0.5, 2.0)),
            );
            // (what the chrome mirrors, out of the picture: the test's sky is black)
            let lit =
                renderer.add_material(&mut scene, Some(white), AlphaMode::Opaque, [1.0; 4], true);
            let ceiling = renderer.add_mesh(
                &mut scene,
                &box_mesh(Vec3::new(0.0, 8.0, 30.0), Vec3::new(8.0, 8.0, 0.5)),
            );
            renderer.add_instance(&mut scene, ceiling, DVec3::ZERO, Mat4::IDENTITY, vec![lit]);
            renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![paint]);
            if chrome_box {
                let mesh =
                    renderer.add_mesh(&mut scene, &box_mesh(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0)));
                // (tilted, so that it mirrors the ceiling over the body)
                renderer.add_instance(
                    &mut scene,
                    mesh,
                    DVec3::new(0.0, 12.0, 2.0),
                    Mat4::from_rotation_x(-0.7),
                    vec![chrome],
                );
            }
            let camera = Camera {
                position: DVec3::new(0.0, 0.0, 2.0),
                yaw: 0.0,
                pitch: 0.0,
                roll: 0.0,
                fov_deg: 60.0,
                near: 0.1,
                far: 1000.0,
            };
            let lighting = Lighting {
                enhanced: true,
                sun_dir: Vec3::new(0.4, -0.6, 0.7).normalize(),
                ..Default::default()
            };
            let mut last = Vec::new();
            for _ in 0..6 {
                last = renderer
                    .render_to_image(&mut scene, 160, 160, &camera, &lighting)
                    .expect("frame");
            }
            last
        };
        let centre = |rgba: &[u8]| {
            let at = (80 * 160 + 80) * 4;
            [rgba[at] as i32, rgba[at + 1] as i32, rgba[at + 2] as i32]
        };
        let apart = |a: [i32; 3], b: [i32; 3]| (0..3).map(|c| (a[c] - b[c]).abs()).max().unwrap();
        for (name, alpha) in [("opaque", AlphaMode::Opaque), ("blend", AlphaMode::Blend)] {
            let alone = picture(alpha, false);
            let hiding = picture(alpha, true);
            save_picture(&format!("rt_hidden_{name}_msaa{msaa}"), 160, 160, &hiding);
            let (a, b) = (centre(&alone), centre(&hiding));
            println!("msaa {msaa} {name}: alone {a:?}, hiding the chrome {b:?}");
            assert!(
                apart(a, b) <= 3,
                "msaa {msaa}: the chrome shows through the {name} body: {a:?} / {b:?}"
            );
        }
    }
}

/// Verify `cs_gi_temporal`'s 10 x 10 workgroup tile + barrier and `cs_denoise`'s 90-degree
/// crease continuation under odd/non-multiple-of-workgroup resolutions (`333 x 187`, quarter
/// `84 x 47`) and continuous camera motion across frames.
#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn rt_gi_workgroup_tile_handles_odd_resolution_and_camera_motion() {
    let _ = env_logger::builder()
        .is_test(false)
        .filter_level(log::LevelFilter::Warn)
        .try_init();
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: true,
            shadow_size: 1024,
            fxaa: true,
            render_scale: 1.0,
            ray_tracing: true,
            rt_gi: true,
            no_enhanced: false,
            ..Default::default()
        },
    ))
    .expect("renderer");
    let mut scene = renderer.new_scene();
    let ground = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, 0.0, -0.5), Vec3::new(60.0, 60.0, 0.5)),
    );
    let wall = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(4.0, 12.0, 2.0), Vec3::new(3.0, 0.5, 2.0)),
    );
    let grey = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.5, 0.5, 0.5, 1.0],
        false,
    );
    let red = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.8, 0.2, 0.1, 1.0],
        false,
    );
    renderer.add_instance(&mut scene, ground, DVec3::ZERO, Mat4::IDENTITY, vec![grey]);
    renderer.add_instance(&mut scene, wall, DVec3::ZERO, Mat4::IDENTITY, vec![red]);

    let lighting = Lighting {
        enhanced: true,
        shadows: true,
        wetness: 0.4,
        sun_dir: Vec3::new(0.4, -0.6, 0.7).normalize(),
        ..Default::default()
    };
    let scopes = [
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Internal),
    ];

    let mut last = Vec::new();
    for frame in 0..8 {
        let f = frame as f64;
        let camera = Camera {
            position: DVec3::new(-1.5 + f * 0.4, f * 0.3, 2.0),
            yaw: -12.0 + (frame as f32) * 3.5,
            pitch: -6.0 + ((frame % 3) as f32 - 1.0) * 1.5,
            roll: 0.0,
            fov_deg: 70.0,
            near: 0.1,
            far: 1000.0,
        };
        last = renderer
            .render_to_image(&mut scene, 333, 187, &camera, &lighting)
            .expect("odd-resolution frame");
    }
    let mut errors = Vec::new();
    for s in scopes.into_iter().rev() {
        if let Some(e) = pollster::block_on(s.pop()) {
            errors.push(e.to_string());
        }
    }
    let lum: Vec<u32> = last
        .chunks(4)
        .map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32)
        .collect();
    let (lo, hi) = (
        lum.iter().min().copied().unwrap_or(0),
        lum.iter().max().copied().unwrap_or(0),
    );
    println!("odd-resolution (333x187) moving camera luminance {lo}..{hi}");
    assert!(
        errors.is_empty(),
        "device errors:\n{}",
        errors.join("\n---\n")
    );
    assert!(hi > lo + 30, "a flat picture: {lo}..{hi}");
}

/// A mesh with more than 64 material ranges must still trace ranges at index >= 64
/// (previously silently truncated by the 64-bit range bitmask).
#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn rt_mesh_above_64_ranges_casts_shadow() {
    let measure_ratio = |with_mesh: bool| {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let mut renderer = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 1,
                ssao: false,
                shadow_size: 512,
                fxaa: false,
                render_scale: 1.0,
                ray_tracing: true,
                no_enhanced: false,
                ..Default::default()
            },
        ))
        .expect("renderer");
        assert!(
            renderer
                .device
                .features()
                .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY),
            "test needs a ray-tracing adapter"
        );
        let mut scene = renderer.new_scene();
        let floor_mat = renderer.add_material(
            &mut scene,
            None,
            AlphaMode::Opaque,
            [0.85, 0.85, 0.85, 1.0],
            false,
        );
        let dark_mat = renderer.add_material(
            &mut scene,
            None,
            AlphaMode::Opaque,
            [0.15, 0.15, 0.15, 1.0],
            false,
        );
        let floor = renderer.add_mesh(
            &mut scene,
            &box_mesh(Vec3::new(0.0, 0.0, -0.5), Vec3::new(30.0, 30.0, 0.5)),
        );
        renderer.add_instance(
            &mut scene,
            floor,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![floor_mat],
        );

        if with_mesh {
            let mut mesh = MeshData {
                positions: Vec::new(),
                normals: Vec::new(),
                uvs: Vec::new(),
                indices: Vec::new(),
                ranges: Vec::new(),
                one_sided: false,
            };
            for r in 0..70u32 {
                // Ranges 0..64 sit off to the side; range 68 is a canopy casting a shadow
                // onto the center floor patch while leaving the left floor patch sunlit.
                let b = if r == 68 {
                    box_mesh(Vec3::new(0.0, 4.0, 5.0), Vec3::new(2.2, 2.2, 0.25))
                } else {
                    box_mesh(
                        Vec3::new(20.0 + r as f32 * 0.15, 0.0, 1.0),
                        Vec3::splat(0.1),
                    )
                };
                let base_v = mesh.positions.len() as u32;
                let first_i = mesh.indices.len() as u32;
                mesh.positions.extend_from_slice(&b.positions);
                mesh.normals.extend_from_slice(&b.normals);
                mesh.uvs.extend_from_slice(&b.uvs);
                mesh.indices.extend(b.indices.iter().map(|&i| i + base_v));
                mesh.ranges.push((first_i, b.indices.len() as u32, r));
            }
            let mesh_id = renderer.add_mesh(&mut scene, &mesh);
            renderer.add_instance(
                &mut scene,
                mesh_id,
                DVec3::ZERO,
                Mat4::IDENTITY,
                vec![dark_mat; 70],
            );
        }

        let camera = Camera {
            position: DVec3::new(0.0, -4.0, 4.0),
            yaw: 0.0,
            pitch: -26.0,
            roll: 0.0,
            fov_deg: 65.0,
            near: 0.1,
            far: 500.0,
        };
        let lighting = Lighting {
            enhanced: true,
            shadows: true,
            sun_dir: Vec3::new(0.0, 0.0, 1.0),
            ..Default::default()
        };
        let mut last = Vec::new();
        for _ in 0..4 {
            last = renderer
                .render_to_image(&mut scene, 160, 160, &camera, &lighting)
                .expect("frame");
        }
        let patch_luma = |x0: usize, x1: usize, y0: usize, y1: usize| {
            let mut sum = 0.0f64;
            let mut n = 0u64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * 160 + x) * 4;
                    sum += 0.2126 * last[i] as f64
                        + 0.7152 * last[i + 1] as f64
                        + 0.0722 * last[i + 2] as f64;
                    n += 1;
                }
            }
            sum / n as f64
        };
        let center = patch_luma(70, 90, 80, 100);
        let side = patch_luma(10, 30, 80, 100);
        (center, side, center / side.max(1.0))
    };

    let (no_c, no_s, no_r) = measure_ratio(false);
    let (sh_c, sh_s, sh_r) = measure_ratio(true);
    println!(
        "range 68 shadow test: without=(center={no_c:.2}, side={no_s:.2}, ratio={no_r:.3}), with=(center={sh_c:.2}, side={sh_s:.2}, ratio={sh_r:.3})"
    );
    assert!(
        sh_r < no_r * 0.80,
        "range 68 (>64 cap) did not cast an RT shadow: without ratio={no_r:.3}, with ratio={sh_r:.3}"
    );
}

/// Deterministic GPU verification of directional L1-SH RTGI bounce modulation:
/// a dark enclosed room lit solely by an unlit bright wall on +X illuminates a flat floor
/// (`n0 = +Z`). Comparing normal maps on the exact same floor plane proves that:
/// - a flat normal map matches the unmapped surface (`ref_l` normalization preserves flat faces),
/// - a normal map tilted toward the +X bounce wall renders strictly brighter than flat,
/// - a normal map tilted away (-X) from the bounce wall renders strictly darker than flat.
#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn rt_gi_directional_sh_brightens_normal_facing_bounce_and_preserves_flat() {
    let _ = env_logger::builder()
        .is_test(false)
        .filter_level(log::LevelFilter::Warn)
        .try_init();
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: true,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            ray_tracing: true,
            rt_gi: true,
            no_enhanced: false,
            ..Default::default()
        },
    ))
    .expect("renderer");
    if !renderer
        .device
        .features()
        .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
        || omsi_cfg::flags::OMSI_NO_RT.live_os().is_some()
    {
        println!("skipping: adapter lacks EXPERIMENTAL_RAY_QUERY");
        return;
    }

    let mut scene = renderer.new_scene();
    // Floor at z = 0 with u along +X (east), v along -Y (north -> south), matching pbr_maps.rs.
    let floor = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-6.0, 6.0, 0.0),
                Vec3::new(6.0, 6.0, 0.0),
                Vec3::new(6.0, -6.0, 0.0),
                Vec3::new(-6.0, -6.0, 0.0),
            ],
            normals: vec![Vec3::Z; 4],
            uvs: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(1.0, 0.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(0.0, 1.0),
            ],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    // Zenith sun (0, 0, 1) makes sky irradiance 100% symmetric between +X and -X.
    // A 45-degree tilted white reflector wall on +X (unoccluded by the roof canopy) catches full
    // direct zenith sunlight and bounces strong directional GI from +X onto the shaded floor at
    // (0, 0, 0), while dark walls on -X/+Y/-Y and a roof canopy over x in [-3.5, +0.9] keep the
    // floor in shadow with minimal sky leakage.
    let bright_wall_mesh =
        renderer.add_mesh(&mut scene, &box_mesh(Vec3::ZERO, Vec3::new(0.2, 5.0, 2.2)));
    let dark_west_mesh = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(-2.2, 0.0, 1.3), Vec3::new(0.3, 5.0, 1.5)),
    );
    let dark_north_mesh = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, 3.5, 1.3), Vec3::new(4.0, 0.3, 1.5)),
    );
    let dark_south_mesh = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, -3.5, 1.3), Vec3::new(4.0, 0.3, 1.5)),
    );
    let roof_mesh = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(-1.3, 0.0, 2.6), Vec3::new(2.2, 5.0, 0.15)),
    );
    let white_tex = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: [255, 255, 255, 255].repeat(16),
            has_alpha: false,
        },
        false,
    );
    let bright_mat = renderer.add_material(
        &mut scene,
        Some(white_tex),
        AlphaMode::Opaque,
        [1.0; 4],
        false,
    );
    let dark_mat = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.01, 0.01, 0.01, 1.0],
        false,
    );
    // Tilt the +X wall outward at the top (+45 deg around Y) so its -X face tilts upward toward
    // the zenith sun (normal ~ (-0.707, 0, +0.707)) and illuminates (0, 0, 0) from +X.
    renderer.add_instance(
        &mut scene,
        bright_wall_mesh,
        DVec3::new(2.2, 0.0, 1.4),
        Mat4::from_rotation_y(std::f32::consts::FRAC_PI_4),
        vec![bright_mat],
    );
    for wall in [dark_west_mesh, dark_north_mesh, dark_south_mesh, roof_mesh] {
        renderer.add_instance(
            &mut scene,
            wall,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![dark_mat],
        );
    }

    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 2.1),
        yaw: 0.0,
        pitch: -89.9,
        roll: 0.0,
        fov_deg: 50.0,
        near: 0.1,
        far: 100.0,
    };
    let lighting = Lighting {
        enhanced: true,
        shadows: true,
        sun_dir: Vec3::Z,
        sun_intensity: 1.0,
        fog_density: 0.0,
        ..Default::default()
    };

    let scopes = [
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory),
        renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Internal),
    ];

    let mut measure = |tn: Option<[u8; 3]>| -> f32 {
        let tex = renderer.add_texture(
            &mut scene,
            &omsi_texture::Image {
                width: 4,
                height: 4,
                rgba: [180, 180, 180, 255].repeat(16),
                has_alpha: false,
            },
            false,
        );
        renderer.add_pbr_maps(
            &mut scene,
            tex,
            &omsi_texture::pbr::PbrImages {
                normal: tn.map(|n| omsi_texture::Image {
                    width: 4,
                    height: 4,
                    rgba: [n[0], n[1], n[2], 255].repeat(16),
                    has_alpha: false,
                }),
                orm: Some(omsi_texture::Image {
                    width: 4,
                    height: 4,
                    rgba: [255, 255, 0, 255].repeat(16),
                    has_alpha: false,
                }),
                flags: [if tn.is_some() { 1.0 } else { 0.0 }, 1.0, 1.0, 1.0],
            },
        );
        let mat = renderer.add_material(&mut scene, Some(tex), AlphaMode::Opaque, [1.0; 4], false);
        let inst = renderer.add_instance(&mut scene, floor, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
        let mut last = Vec::new();
        for _ in 0..16 {
            last = renderer
                .render_to_image(&mut scene, 160, 160, &camera, &lighting)
                .expect("frame");
        }
        renderer.remove_instance(&mut scene, inst);
        let mut sum = [0.0f32; 3];
        let mut count = 0.0f32;
        for y in 72..88 {
            for x in 72..88 {
                let k = (y * 160 + x) * 4;
                sum[0] += last[k] as f32;
                sum[1] += last[k + 1] as f32;
                sum[2] += last[k + 2] as f32;
                count += 1.0;
            }
        }
        let rgb = [sum[0] / count, sum[1] / count, sum[2] / count];
        (rgb[0] + rgb[1] + rgb[2]) / 3.0
    };

    // Warm up GI history inside the sealed room before comparing materials.
    let _ = measure(None);
    let plain = measure(None);
    let flat = measure(Some([128, 128, 255]));
    // High R leans the normal toward +u (+X, facing the bright wall); low R leans toward -X.
    let facing = measure(Some([235, 128, 190]));
    let away = measure(Some([20, 128, 190]));

    let mut errors = Vec::new();
    for s in scopes.into_iter().rev() {
        if let Some(e) = pollster::block_on(s.pop()) {
            errors.push(e.to_string());
        }
    }
    println!(
        "rt_gi directional SH: plain={plain:.2}, flat={flat:.2}, facing(+X)={facing:.2}, away(-X)={away:.2}"
    );
    assert!(
        errors.is_empty(),
        "device errors:\n{}",
        errors.join("\n---\n")
    );
    assert!(
        (flat - plain).abs() <= 4.0,
        "reference-normal normalization must preserve flat surface: flat={flat:.2}, plain={plain:.2}"
    );
    assert!(
        facing > flat + 1.5,
        "normal facing the +X bounce wall must brighten: facing={facing:.2}, flat={flat:.2}"
    );
    assert!(
        flat > away + 2.5,
        "normal facing away (-X) from the bounce wall must darken: flat={flat:.2}, away={away:.2}"
    );
    assert!(
        facing > away + 5.0,
        "facing (+X) must clearly exceed away (-X): facing={facing:.2}, away={away:.2}"
    );
}

/// Transparent cut-out cards (`AlphaMode::Test`, such as overhanging tree crowns or fences)
/// sitting between the camera and a reflective vehicle must never sample `t_scene` at the
/// screen-space gap (`sc.x == 2.0`) — doing so copied the vehicle's own yellow body behind
/// the card into its own reflection. Stacking more than 4 transparent cards also verifies
/// that reflection rays pass cleanly through dense foliage to the solid backdrop behind them.
#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn cutout_cards_between_camera_and_mirror_do_not_cause_self_reflection() {
    let _ = env_logger::builder()
        .is_test(false)
        .filter_level(log::LevelFilter::Warn)
        .try_init();
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 512,
            fxaa: false,
            render_scale: 1.0,
            ray_tracing: true,
            no_enhanced: false,
            ..Default::default()
        },
    ))
    .expect("renderer");
    if !renderer
        .device
        .features()
        .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
        || omsi_cfg::flags::OMSI_NO_RT.live_os().is_some()
    {
        println!("skipping: adapter lacks EXPERIMENTAL_RAY_QUERY");
        return;
    }

    let mut scene = renderer.new_scene();
    let white = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
            has_alpha: false,
        },
        false,
    );
    // Cut-out texture with an opaque border and a fully transparent interior (like a tree card).
    let mut cutout_rgba = vec![0u8; 16 * 16 * 4];
    for y in 0..16 {
        for x in 0..16 {
            let i = (y * 16 + x) * 4;
            let border = x == 0 || x == 15 || y == 0 || y == 15;
            cutout_rgba[i..i + 4].copy_from_slice(if border {
                &[40, 120, 40, 255]
            } else {
                &[255, 0, 255, 0]
            });
        }
    }
    let cutout_tex = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 16,
            height: 16,
            rgba: cutout_rgba,
            has_alpha: true,
        },
        true,
    );
    let cutout_mat = renderer.add_material(
        &mut scene,
        Some(cutout_tex),
        AlphaMode::Test,
        [1.0; 4],
        false,
    );
    // Bright unlit yellow body behind the cut-out cards (stands in for the yellow bus body).
    let yellow_body = renderer.add_material(
        &mut scene,
        Some(white),
        AlphaMode::Opaque,
        [1.0, 0.9, 0.05, 1.0],
        true,
    );
    // Bright unlit blue backdrop behind the camera: what the mirror must actually reflect.
    let blue_backdrop = renderer.add_material(
        &mut scene,
        Some(white),
        AlphaMode::Opaque,
        [0.05, 0.25, 1.0, 1.0],
        true,
    );
    let mirror_mat = renderer.add_material_extra(
        &mut scene,
        Some(white),
        AlphaMode::Opaque,
        [1.0; 4],
        false,
        None,
        None,
        None,
        Some((white, 1.0)),
        [0.0; 3],
        MaterialExtra {
            metal_ok: true,
            ..Default::default()
        },
    );

    let quad = |half_x: f32, half_z: f32| MeshData {
        positions: vec![
            Vec3::new(-half_x, 0.0, -half_z),
            Vec3::new(half_x, 0.0, -half_z),
            Vec3::new(half_x, 0.0, half_z),
            Vec3::new(-half_x, 0.0, half_z),
        ],
        normals: vec![-Vec3::Y; 4],
        uvs: vec![
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 0.0),
        ],
        ranges: vec![(0, 6, 0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };

    // Yellow body behind the mirror and to its sides so camera rays through the cut-out cards
    // see bright yellow in `t_scene` at depth 10.0 (`sc.x == 2.0`).
    let body_mesh = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, 10.5, 2.0), Vec3::new(8.0, 0.5, 6.0)),
    );
    renderer.add_instance(
        &mut scene,
        body_mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![yellow_body],
    );

    // Solid blue backdrop behind the camera at y = -12.
    let backdrop_mesh = renderer.add_mesh(
        &mut scene,
        &box_mesh(Vec3::new(0.0, -12.0, 2.0), Vec3::new(30.0, 0.5, 16.0)),
    );
    renderer.add_instance(
        &mut scene,
        backdrop_mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![blue_backdrop],
    );

    // Small mirror tilted around Z so its centre ray reflects towards (+X, -Y), hitting the
    // transparent interior of all 6 cut-out cards at screen coordinates over the yellow body,
    // and then reaching the blue backdrop behind the camera.
    let mirror_mesh = renderer.add_mesh(&mut scene, &quad(0.7, 0.7));
    renderer.add_instance(
        &mut scene,
        mirror_mesh,
        DVec3::new(0.0, 9.5, 2.0),
        Mat4::from_rotation_z(0.25),
        vec![mirror_mat],
    );

    // 6 stacked transparent cut-out cards between the camera and the mirror.
    let card_mesh = renderer.add_mesh(&mut scene, &quad(8.0, 6.0));
    for k in 0..6 {
        renderer.add_instance(
            &mut scene,
            card_mesh,
            DVec3::new(0.0, 6.0 - k as f64 * 0.4, 2.0),
            Mat4::IDENTITY,
            vec![cutout_mat],
        );
    }

    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 2.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 1000.0,
    };
    let lighting = Lighting {
        enhanced: true,
        shadows: false,
        sun_dir: Vec3::new(0.4, -0.6, 0.7).normalize(),
        fog_density: 0.0,
        ..Default::default()
    };

    let mut last = Vec::new();
    for _ in 0..8 {
        last = renderer
            .render_to_image(&mut scene, 160, 160, &camera, &lighting)
            .expect("frame");
    }
    save_picture("rt_cutout_no_self_reflect", 160, 160, &last);

    let mut sum = [0.0f32; 3];
    let mut count = 0.0f32;
    for y in 74..86 {
        for x in 74..86 {
            let k = (y * 160 + x) * 4;
            sum[0] += last[k] as f32;
            sum[1] += last[k + 1] as f32;
            sum[2] += last[k + 2] as f32;
            count += 1.0;
        }
    }
    let [r, g, b] = [sum[0] / count, sum[1] / count, sum[2] / count];
    println!("cutout mirror centre rgb: ({r:.1}, {g:.1}, {b:.1})");
    assert!(
        b > r + 40.0 && b > g + 20.0 && b > 80.0,
        "mirror reflected yellow body (self-reflection) or sky instead of blue backdrop through transparent cut-out cards: rgb=({r:.1}, {g:.1}, {b:.1})"
    );
}

/// The haze between the camera and a house that hides a low sun lies in the house's shadow,
/// with traced shadows as with the shadow maps alone (#5913).
#[test]
#[ignore = "needs a GPU adapter (rt_check.yml)"]
fn a_low_sun_does_not_light_the_haze_through_a_house() {
    let before_the_house = |ray_tracing: bool| {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let mut renderer = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 1,
                shadow_size: 1024,
                render_scale: 1.0,
                ray_tracing,
                volumetric_fog: true,
                ..Default::default()
            },
        ))
        .expect("renderer");
        let traces = wgpu::Features::EXPERIMENTAL_RAY_QUERY;
        if ray_tracing && !renderer.device.features().contains(traces) {
            return None;
        }
        let mut scene = renderer.new_scene();
        let house = renderer.add_mesh(
            &mut scene,
            &box_mesh(Vec3::new(0.0, 50.0, 10.0), Vec3::new(60.0, 5.0, 20.0)),
        );
        let dark = [0.05, 0.05, 0.05, 1.0];
        let dark = renderer.add_material(&mut scene, None, AlphaMode::Opaque, dark, false);
        renderer.add_instance(&mut scene, house, DVec3::ZERO, Mat4::IDENTITY, vec![dark]);
        let camera = Camera {
            position: DVec3::new(0.0, 0.0, 2.0),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 50.0,
            near: 0.1,
            far: 1000.0,
        };
        let lighting = Lighting {
            enhanced: true,
            fog_density: 0.00005,
            sun_dir: Vec3::new(0.0, 0.995, 0.1),
            ..Default::default()
        };
        let mut picture = Vec::new();
        for _ in 0..8 {
            picture = renderer
                .render_to_image(&mut scene, 64, 64, &camera, &lighting)
                .unwrap();
        }
        let at = (32 * 64 + 32) * 4;
        Some([picture[at], picture[at + 1], picture[at + 2]])
    };
    let Some(traced) = before_the_house(true) else {
        println!("skipping: adapter lacks EXPERIMENTAL_RAY_QUERY");
        return;
    };
    let mapped = before_the_house(false).unwrap();
    println!("traced {traced:?}, mapped {mapped:?}");
    let off = (0..3).map(|k| traced[k].abs_diff(mapped[k])).max().unwrap();
    assert!(off < 12, "{traced:?} traced, {mapped:?} with the maps");
}

/// RENDER_SMOKE_PNG=<folder>: the last frame written there as PNG (CI keeps it, to compare
/// the backends and the two renderers by eye)
fn save_picture(name: &str, w: u32, h: u32, rgba: &[u8]) {
    let Some(dir) = std::env::var_os("RENDER_SMOKE_PNG") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{name}.png"));
    match image::RgbaImage::from_raw(w, h, rgba.to_vec()).map(|img| img.save(&path)) {
        Some(Ok(())) => println!("picture written to {}", path.display()),
        other => println!("no picture written to {}: {other:?}", path.display()),
    }
}
