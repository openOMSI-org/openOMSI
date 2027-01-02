/// The fog composite's four filtered reads (`gathered_air_light`) hold all sixteen half-size
/// rays with the weights of its B-spline: one lit ray at the edge still lights the pixel.
#[test]
fn the_fog_gathers_four_reads_hold_all_sixteen_rays() {
    let spline = |a: f32| {
        let a = a.abs();
        if a < 1.0 {
            (4.0 - 6.0 * a * a + 3.0 * a * a * a) / 6.0
        } else {
            (2.0 - a).max(0.0).powi(3) / 6.0
        }
    };
    for step in 1..64 {
        let f = step as f32 / 64.0;
        let near = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
        let far = f * f * f / 6.0;
        let w0 = (1.0 - f).powi(3) / 6.0 + near;
        let w1 = 1.0 - w0;
        // (texels -1 to 2, their centres half a texel on)
        let mut weights = [0.0f32; 4];
        for (at, w) in [(-0.5 + near / w0, w0), (1.5 + far / w1, w1)] {
            let left = (at - 0.5).floor();
            let share = at - 0.5 - left;
            weights[(left + 1.0) as usize] += w * (1.0 - share);
            weights[(left + 2.0) as usize] += w * share;
        }
        for (k, w) in weights.into_iter().enumerate() {
            let want = spline(k as f32 - 1.0 - f);
            assert!(
                w > 0.0 && (w - want).abs() < 1e-5,
                "{f} {k}: {w} for {want}"
            );
        }
    }
    let src = include_str!("../fog_lamps.wgsl");
    for line in [
        "let w0 = g * g * g / 6.0 + near;",
        "vec2<f32>(base) - 0.5 + near / w0",
        "vec2<f32>(base) + 1.5 + far / w1",
    ] {
        assert!(src.contains(line), "{line}");
    }
}

/// A dark wall `ahead` metres before a camera at `place` and `top` high, 64 x 64 pixels.
fn wall_in_the_air(
    volumetric_fog: bool,
    place: glam::DVec3,
    (ahead, top): (f32, f32),
    pane: bool,
    lighting: &crate::Lighting,
) -> Vec<u8> {
    use super::*;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            render_scale: 1.0,
            volumetric_fog,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let mut upright = |ahead: f32, top: f32, mode: AlphaMode, color: [f32; 4]| {
        let mesh = renderer.add_mesh(
            &mut scene,
            &MeshData {
                positions: vec![
                    Vec3::new(-400.0, ahead, -50.0),
                    Vec3::new(400.0, ahead, -50.0),
                    Vec3::new(400.0, ahead, top),
                    Vec3::new(-400.0, ahead, top),
                ],
                normals: vec![-Vec3::Y; 4],
                uvs: vec![glam::Vec2::ZERO; 4],
                ranges: vec![(0, 6, 0)],
                indices: vec![0, 1, 2, 0, 2, 3],
                one_sided: false,
            },
        );
        let extra = MaterialExtra {
            no_z_write: mode == AlphaMode::Blend,
            ..Default::default()
        };
        let material = renderer.add_material_extra(
            &mut scene, None, mode, color, false, None, None, None, None, [0.0; 3], extra,
        );
        renderer.add_instance(&mut scene, mesh, place, Mat4::IDENTITY, vec![material]);
    };
    upright(ahead, top, AlphaMode::Opaque, [0.05, 0.05, 0.05, 1.0]);
    if pane {
        upright(1.0, 50.0, AlphaMode::Blend, [0.0, 0.0, 0.0, 0.15]);
    }
    let camera = Camera {
        position: place + glam::DVec3::new(0.0, 0.0, 2.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 50.0,
        near: 0.1,
        far: 1000.0,
    };
    renderer
        .render_to_image(&mut scene, 64, 64, &camera, lighting)
        .unwrap()
}

/// The ground haze of a clear morning is there with the sun behind the camera too.
#[test]
#[ignore = "requires a graphics adapter"]
fn the_volumetric_fog_does_not_depend_on_where_the_camera_looks() {
    let morning = crate::Lighting {
        enhanced: true,
        fog_density: 0.00005,
        sun_dir: glam::Vec3::new(0.0, -0.995, 0.1),
        ..Default::default()
    };
    let at = (32 * 64 + 32) * 4;
    let [on, off] = [true, false]
        .map(|vol| wall_in_the_air(vol, glam::DVec3::ZERO, (300.0, 400.0), false, &morning));
    let step = (0..3)
        .map(|k| on[at + k].abs_diff(off[at + k]))
        .max()
        .unwrap();
    assert!(
        step > 8,
        "{:?} with, {:?} without",
        &on[at..at + 3],
        &off[at..at + 3]
    );
}

/// A tinted pane darkens the air behind it: the exchange must not multiply that up.
#[test]
#[ignore = "requires a graphics adapter"]
fn a_thick_fog_has_no_black_holes_behind_a_pane() {
    let fog = crate::Lighting {
        enhanced: true,
        fog_density: 2.3 / 75.0,
        fog_base: Some(0.0),
        sun_dir: glam::Vec3::new(0.0, -0.94, 0.34),
        ..Default::default()
    };
    let darkest = |vol| {
        let place = glam::DVec3::new(65.0, 65.0, 0.0);
        let picture = wall_in_the_air(vol, place, (170.0, 20.0), true, &fog);
        picture.chunks_exact(4).map(|p| p[1]).min().unwrap()
    };
    let (on, off) = (darkest(true), darkest(false));
    assert!(on as f32 > off as f32 * 0.8, "{on} with, {off} without");
}

/// The march is paid for only where its haze shows: round a low sun.
#[test]
fn there_is_ground_haze_round_a_low_sun_only() {
    let haze = |altitude: f32| {
        let (z, x) = altitude.to_radians().sin_cos();
        crate::vol_fog::ground_haze(&crate::Lighting {
            sun_dir: glam::Vec3::new(x, 0.0, z),
            ..Default::default()
        })
    };
    assert!(haze(3.0) > 0.003, "{}", haze(3.0));
    assert_eq!(haze(50.0), 0.0);
    // (the sun of a whole December day stands below 14 degrees in Berlin)
    assert_eq!(haze(12.5), 0.0);
    assert!(haze(9.4) < 0.0008, "{}", haze(9.4));
    assert_eq!(haze(-12.0), 0.0);
}

#[test]
fn the_marched_air_is_drawn_only_where_it_shows() {
    use crate::vol_fog::shown;
    // a clear noon, a summer day's 2 km of visibility, a 75 m fog, a clear sunrise
    assert_eq!(shown(0.0, 0.0), 0.0);
    assert_eq!(shown(0.0, 2.3 / 2000.0), 0.0);
    assert_eq!(shown(0.0, 2.3 / 75.0), 1.0);
    assert_eq!(shown(0.003, 0.0), 1.0);
}

#[test]
fn the_occlusion_stops_where_the_fog_hides_it() {
    use crate::passes::occlusion_reach;
    assert_eq!(occlusion_reach(0.0), 450.0);
    assert_eq!(occlusion_reach(2.3 / 2000.0), 450.0);
    assert!((160.0..170.0).contains(&occlusion_reach(2.3 / 75.0)));
}
