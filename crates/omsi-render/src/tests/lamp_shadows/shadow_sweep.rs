//! The casters left out of the shadow maps change nothing of what a moving camera sees.

use super::*;

/// Walls all round the camera's way under a low sun, seen from a bus that drives and turns.
fn drive(everything: bool, enhanced: bool) -> Vec<Vec<u8>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 2048,
            fxaa: false,
            render_scale: 1.0,
            // (the mirrors look the maps up all round the bus)
            mirror_shadows: everything,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = r.new_scene();
    let grey = r.add_material(&mut scene, None, AlphaMode::Opaque, [0.6; 4], false);
    let square = |x: Vec3, y: Vec3, normal| MeshData {
        positions: vec![-x, x, x + y, y - x],
        normals: vec![normal; 4],
        uvs: vec![glam::Vec2::ZERO; 4],
        ranges: vec![(0, 6, 0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let ground = square(Vec3::X * 300.0, Vec3::Y * 600.0, Vec3::Z);
    let ground = r.add_mesh(&mut scene, &ground);
    let at = DVec3::new(0.0, -300.0, 0.0);
    r.add_instance(&mut scene, ground, at, Mat4::IDENTITY, vec![grey]);
    let wall = r.add_mesh(&mut scene, &square(Vec3::X * 3.0, Vec3::Z * 12.0, Vec3::Y));
    for i in 0..60 {
        let (turn, away) = (i as f32 * 2.4, 6.0 + i as f32 * 2.0);
        let at = DVec3::new((turn.sin() * away) as f64, (turn.cos() * away) as f64, 0.0);
        let stands = Mat4::from_rotation_z(i as f32 * 0.7);
        r.add_instance(&mut scene, wall, at, stands, vec![grey]);
    }
    let lighting = Lighting {
        enhanced,
        shadows: true,
        fog_density: if enhanced { 0.002 } else { 0.0 },
        sun_dir: Vec3::new(0.7, -0.6, 0.18).normalize(),
        ..Default::default()
    };
    let mut yaw = 0.0;
    let pictures = (0..24)
        .map(|n| {
            yaw += [1.0, 4.0, 0.0, 35.0, 90.0, 0.0][n % 6];
            let camera = Camera {
                position: DVec3::new(0.0, n as f64 * 0.7, 2.5),
                yaw,
                pitch: -8.0,
                roll: 0.0,
                fov_deg: 60.0,
                near: 0.1,
                far: 1000.0,
            };
            r.render_to_image(&mut scene, 256, 144, &camera, &lighting)
                .unwrap()
        })
        .collect();
    assert_eq!(r.shadows.shadow_near_sweep.get().is_none(), everything);
    pictures
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn what_the_shadow_maps_leave_out_shades_nothing_a_moving_camera_sees() {
    for enhanced in [false, true] {
        let (all, swept) = (drive(true, enhanced), drive(false, enhanced));
        for (n, (a, b)) in all.iter().zip(&swept).enumerate() {
            let other = (a.chunks_exact(4).zip(b.chunks_exact(4)))
                .filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 6))
                .count();
            assert!(other < 4, "enhanced {enhanced}, frame {n}: {other} pixels");
        }
    }
}
