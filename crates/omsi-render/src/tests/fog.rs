/// The fog composite's gather (`gathered_air_light`) skips its weighted sum only when none of
/// the sixteen half-size rays of the tent holds light: an outer ray lit with the four
/// nearest dark still lights the pixel (the reviewer's case: f = 0.25, the ray one to the
/// left lit, every depth alike - the tent gives about 0.082).
#[test]
fn the_fog_gather_skips_only_when_all_sixteen_rays_are_dark() {
    // the tent of the shader, on the rays' light: (offset, light) -> the weighted mean
    let tent = |f: (f32, f32), light: &dyn Fn(i32, i32) -> f32| -> f32 {
        let (mut sum, mut wsum) = (0.0f32, 0.0f32);
        for k in 0..16 {
            let (ox, oy) = ((k & 3) - 1, (k >> 2) - 1);
            let bil = (1.0 - (ox as f32 - f.0).abs() * 0.5).max(0.0)
                * (1.0 - (oy as f32 - f.1).abs() * 0.5).max(0.0);
            let w = bil + 1e-3;
            sum += light(ox, oy) * w;
            wsum += w;
        }
        sum / wsum
    };
    let edge = tent((0.25, 0.25), &|x, y| {
        if (x, y) == (-1, 0) { 1.0 } else { 0.0 }
    });
    assert!((edge - 0.082).abs() < 0.01, "{edge}");
    assert_eq!(tent((0.25, 0.25), &|_, _| 0.0), 0.0);
    // the shader's four filtered reads, each between four texels, see all sixteen
    let mut seen = std::collections::BTreeSet::new();
    for k in 0..4 {
        let (cx, cy) = ((k & 1) * 2, (k >> 1) * 2);
        seen.extend([(-1, -1), (0, -1), (-1, 0), (0, 0)].map(|(x, y)| (cx + x, cy + y)));
    }
    let all: std::collections::BTreeSet<_> = (0..16).map(|k| ((k & 3) - 1, (k >> 2) - 1)).collect();
    assert_eq!(seen, all);
    let src = include_str!("../fog_lamps.wgsl");
    let gather = &src[src.find("fn gathered_air_light").unwrap()..];
    let scan = &gather[..gather.find("if (!lit)").unwrap()];
    assert_eq!(scan.matches("for (var k = 0; k < 4;").count(), 1);
    assert!(
        scan.contains("base + vec2<i32>(k & 1, k >> 1) * 2")
            && scan.contains("textureSampleLevel(t_fog, s_light, at4, 0.0)")
            && scan.contains("!= vec3<f32>(0.0)"),
        "{scan}"
    );
    assert!(
        !scan.contains("2e-4"),
        "no threshold: any light at all keeps the sum"
    );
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
