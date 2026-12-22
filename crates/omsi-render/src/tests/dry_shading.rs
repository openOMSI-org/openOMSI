//! The dry weather's shading (pipelines/dry.rs) draws the picture the full one draws.

use super::*;
use crate::pipelines::dry::{Look, dry_frame};

#[test]
fn only_a_frame_without_rain_or_snow_is_dry() {
    let dry = Lighting {
        classic: true,
        wetness: 0.0,
        condensation: [0.0; 4],
        snow: 0.0,
        road_snow: None,
        ..Default::default()
    };
    let looks = |l: &Lighting| [dry_frame(l, false), dry_frame(l, true)];
    assert_eq!(looks(&dry), [Some(Look::Classic), Some(Look::Enhanced)]);
    let but = |change: fn(&mut Lighting)| {
        let mut l = dry.clone();
        change(&mut l);
        looks(&l).map(|look| look.is_some())
    };
    assert_eq!(but(|l| l.wetness = 0.001), [false; 2]);
    // (misted panes are drawn by the `WEATHER_GLASS` slots, dry or not)
    assert_eq!(but(|l| l.condensation[1] = 0.1), [true; 2]);
    // the classic picture draws no snow of its own, a plain one that is not classic does
    assert_eq!(but(|l| l.snow = 0.1), [true, false]);
    assert_eq!(but(|l| l.road_snow = Some(0.0)), [true, false]);
    let mut plain = dry.clone();
    plain.classic = false;
    assert_eq!(dry_frame(&plain, false), Some(Look::Plain));
    plain.snow = 0.1;
    assert_eq!(dry_frame(&plain, false), None);
}

fn picture(look: Look, dry: bool) -> (Vec<u8>, bool) {
    let enhanced = look == Look::Enhanced;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            min_obj_size: 0.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    renderer.instant_exposure = true;
    let mut scene = renderer.new_scene();
    let texels: Vec<u8> = (0..64u32)
        .flat_map(|i| {
            let v = (i * 37 % 200 + 30) as u8;
            [v, 255 - v, v / 2 + 60, if i % 3 == 0 { 40 } else { 230 }]
        })
        .collect();
    let texture = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 8,
            height: 8,
            rgba: texels,
            has_alpha: true,
        },
        false,
    );
    let mut materials = Vec::new();
    for alpha in [AlphaMode::Opaque, AlphaMode::Test, AlphaMode::Blend] {
        for (night, light, env) in [
            (None, None, None),
            (Some(texture), None, None),
            (None, Some(texture), None),
            (None, None, Some((texture, 0.4))),
        ] {
            materials.push(renderer.add_material_extra(
                &mut scene,
                Some(texture),
                alpha,
                [0.9, 0.8, 0.7, 0.8],
                false,
                None,
                night,
                light,
                env,
                [0.1, 0.05, 0.0],
                MaterialExtra::default(),
            ));
        }
    }
    for (k, material) in materials.into_iter().enumerate() {
        let (x, z) = ((k % 4) as f32 * 2.0 - 4.0, (k / 4) as f32 * 2.0 - 3.0);
        let mesh = renderer.add_mesh(
            &mut scene,
            &MeshData {
                positions: vec![
                    Vec3::new(x, 5.0, z),
                    Vec3::new(x + 1.9, 5.5, z),
                    Vec3::new(x + 1.9, 7.0, z + 1.9),
                    Vec3::new(x, 6.5, z + 1.9),
                ],
                normals: vec![Vec3::new(0.2, -0.8, 0.5).normalize(); 4],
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
        renderer.add_instance(
            &mut scene,
            mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
    }
    let lighting = Lighting {
        classic: look == Look::Classic,
        enhanced,
        wetness: 0.0,
        snow: 0.0,
        road_snow: None,
        fog_density: 0.03,
        ..Default::default()
    };
    if dry {
        let full = if enhanced {
            renderer.hdr_pass.as_ref().unwrap()
        } else {
            &renderer.pass
        };
        let set = renderer.dry_shading.as_ref().expect("a dry set");
        set.make_now(&renderer.device, full, look);
    }
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 75.0,
        near: 0.1,
        far: 100.0,
    };
    let rgba = renderer
        .render_to_image(&mut scene, 128, 128, &camera, &lighting)
        .unwrap();
    let recorded = renderer.history.main_bundles.borrow();
    (rgba, recorded.as_ref().is_some_and(|b| b.dry()))
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn dry_shading_draws_the_full_shadings_picture() {
    for look in [Look::Classic, Look::Plain, Look::Enhanced] {
        let (full, was_dry) = picture(look, false);
        assert!(!was_dry);
        let (dry, was_dry) = picture(look, true);
        assert!(was_dry, "the dry set drew nothing ({look:?})");
        let colours: std::collections::HashSet<&[u8]> = full.chunks(4).collect();
        assert!(colours.len() > 50, "an empty picture proves nothing");
        let most = full.iter().zip(&dry).map(|(a, b)| a.abs_diff(*b)).max();
        let differ = full.iter().zip(&dry).filter(|(a, b)| a != b).count();
        eprintln!("{look:?}: at most {most:?} apart, {differ} values differ");
        // (one code value: the compilers contract the fog's mix differently)
        assert!(most <= Some(1));
    }
}
