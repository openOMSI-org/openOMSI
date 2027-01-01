//! The dry weather's shading (pipelines/dry.rs) draws the picture the full one draws.

use super::*;
use crate::pipelines::dry::{Look, Weather, dry_frame, rainy_frame, snowy_frame};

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

#[test]
fn only_rain_without_snow_takes_the_rains_shading() {
    let rain = Lighting {
        classic: true,
        wetness: 0.4,
        ..Default::default()
    };
    assert_eq!(rainy_frame(&rain, false), Some(Look::Classic));
    assert_eq!(rainy_frame(&rain, true), Some(Look::Enhanced));
    let mut plain = rain.clone();
    plain.classic = false;
    assert_eq!(rainy_frame(&plain, false), Some(Look::Plain));
    plain.snow = 0.1;
    assert_eq!(rainy_frame(&plain, false), None);
    assert_eq!(rainy_frame(&plain, true), None);
    let mut dry = rain.clone();
    dry.wetness = 0.0;
    assert_eq!(rainy_frame(&dry, false), None);
}

#[test]
fn only_snow_without_rain_takes_the_snows_shading() {
    let snow = |snow: f32, wetness: f32| Lighting {
        snow,
        wetness,
        road_snow: Some(0.5),
        ..Default::default()
    };
    let looks = |l: &Lighting| [snowy_frame(l, false), snowy_frame(l, true)];
    let both = [Some(Look::Plain), Some(Look::Enhanced)];
    assert_eq!(looks(&snow(0.4, 0.0)), both);
    // (a full cover takes no wetness, a thin one does)
    assert_eq!(looks(&snow(1.0, 0.4)), both);
    assert_eq!(looks(&snow(0.4, 0.4)), [None; 2]);
    let mut other = snow(0.0, 0.0);
    other.road_snow = None;
    assert_eq!(looks(&other), [None; 2]);
    // (the classic picture draws no snow of its own)
    let mut classic = snow(1.0, 0.0);
    classic.classic = true;
    assert_eq!(snowy_frame(&classic, false), None);
}

fn renderer() -> Renderer {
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
    renderer
}

/// The test scene, and whether draws took the second set (asked for with `second`).
fn picture(
    renderer: &mut Renderer,
    look: Look,
    wetness: f32,
    snow: f32,
    second: bool,
) -> (Vec<u8>, bool) {
    let enhanced = look == Look::Enhanced;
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
        // (a road, which the rain wets)
        materials.push(renderer.add_material_extra(
            &mut scene,
            Some(texture),
            alpha,
            [0.5, 0.5, 0.5, 0.8],
            false,
            None,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                moisture: 1.0,
                ..Default::default()
            },
        ));
    }
    // (blended, but no glass: a plain layer, a masked body, a layer that writes no depth)
    let mask = Some((texture, true));
    for (mask, no_z_write) in [(None, false), (mask, false), (None, true)] {
        let layer = renderer.add_material_extra(
            &mut scene,
            Some(texture),
            AlphaMode::Blend,
            [0.9, 0.8, 0.7, 0.8],
            false,
            mask,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                no_z_write,
                ..Default::default()
            },
        );
        let uniform = &scene.materials[layer].uniform;
        assert!(simple_pane(uniform) && !clear_glass(uniform));
        materials.push(layer);
    }
    // (the panes of a bus: a reflection, a mask; both take the `PANE` shading)
    for (mask, env) in [(None, Some((texture, 0.4))), (mask, None)] {
        let pane = renderer.add_material_extra(
            &mut scene,
            Some(texture),
            AlphaMode::Blend,
            [0.9, 0.8, 0.7, 0.8],
            false,
            mask,
            None,
            None,
            env,
            [0.0; 3],
            MaterialExtra {
                glass: true,
                no_z_write: true,
                specular: [0.6, 0.6, 0.6, 20.0],
                ..Default::default()
            },
        );
        let uniform = &scene.materials[pane].uniform;
        assert!(simple_pane(uniform) && clear_glass(uniform));
        materials.push(pane);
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
    // (a lamp that reaches some of them)
    scene.lights = vec![PointLight {
        position: DVec3::new(-3.0, 4.0, -2.0),
        radius: 3.0,
        color: [1.0; 3],
        intensity: 400.0,
        mode: LightMode::Both,
        ..Default::default()
    }];
    let lighting = Lighting {
        classic: look == Look::Classic,
        enhanced,
        wetness,
        snow,
        road_snow: None,
        fog_density: 0.03,
        // (soaked: the player's own bus, whose panes take the `PANE` shading in the rain too)
        inside: (wetness > 0.8).then_some((DVec3::ZERO, 0.0, [40.0, 40.0, 40.0, 0.0, 0.0, 0.0])),
        ..Default::default()
    };
    if second {
        let full = if enhanced {
            renderer.hdr_pass.as_ref().unwrap()
        } else {
            &renderer.pass
        };
        let set = renderer.dry_shading.as_ref().expect("a dry set");
        if snow > 0.0 {
            set.make_snowy_now(&renderer.device, full, look);
        } else if wetness > 0.0 {
            let reflections = renderer
                .reflection_pass
                .as_ref()
                .and_then(|r| r.get(&renderer.device));
            set.make_rainy_now(&renderer.device, full, look, false);
            if let Some(full) = reflections {
                set.make_rainy_now(&renderer.device, full, look, true);
            }
        } else {
            set.make_now(&renderer.device, full, look);
        }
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
    if second && (enhanced || (wetness, snow) == (0.0, 0.0)) {
        let seen = recorded.as_ref().map(|b| b.unlit());
        assert_eq!(seen, Some([true; 2]), "both kinds of surface are there");
    }
    let taken = recorded.as_ref().is_some_and(|b| match b.weather() {
        Weather::Rain => enhanced || b.rain_free(),
        weather => weather != Weather::Any,
    });
    (rgba, taken)
}

#[test]
fn only_a_day_without_other_lights_takes_the_simple_shading() {
    let day = Lighting::default();
    assert!(simple_frame(&day, &[]));
    let but = |change: fn(&mut Lighting)| {
        let mut l = day.clone();
        change(&mut l);
        simple_frame(&l, &[])
    };
    assert!(!but(|l| l.night = 0.01));
    assert!(!but(|l| l.night_maps = Some(0.01)));
    assert!(!but(|l| l.rain_lights = 0.1));
    let mut headlight = PointLight {
        intensity: 1.0,
        mode: LightMode::Vanilla,
        d3d_spot: Some(D3dSpot {
            range: 100.0,
            source: DVec3::ZERO,
            player: true,
        }),
        ..Default::default()
    };
    assert!(!simple_frame(&day, &[headlight]));
    headlight.intensity = 0.0;
    assert!(simple_frame(&day, &[headlight]));
}

#[test]
fn a_material_with_a_light_of_its_own_is_not_simple() {
    let none = <MaterialUniform as bytemuck::Zeroable>::zeroed();
    assert!(simple_material(&none));
    let but = |change: fn(&mut MaterialUniform)| {
        let mut u = none;
        change(&mut u);
        simple_material(&u)
    };
    assert!(but(|u| u.extra[3] = 1.0), "a night map is dark by day");
    assert!(!but(|u| u.extra[3] = 2.0), "a switched one is not");
    assert!(!but(|u| u.params2[0] = 1.0));
    assert!(but(|u| (u.params2[0], u.extra[0]) = (1.0, 1.0)), "terrain");
    assert!(!but(|u| u.params2[3] = 16.0));
    assert!(!but(|u| u.glow[0] = 0.5));
    assert!(!but(|u| u.emission[3] = 1.0));
}

#[test]
fn a_lit_saloon_and_a_grainy_ground_keep_the_full_shading() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let renderer = pollster::block_on(Renderer::new_with(
        &wgpu::Instance::new(descriptor),
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions::default(),
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0)],
            ..Default::default()
        },
    );
    let at = (DVec3::ZERO, Mat4::IDENTITY);
    let wall = renderer.add_instance(&mut scene, mesh, at.0, at.1, vec![0]);
    let road = renderer.add_surface_instance(&mut scene, mesh, at.0, at.1, vec![0]);
    let simple = |scene: &Scene, i: usize, grain: bool| {
        unlit_code(scene, i, &scene.instances[i], UnlitSet::Simple { grain }) == PIPE_UNLIT
    };
    assert!(simple(&scene, wall, true) && simple(&scene, road, false));
    assert!(!simple(&scene, road, true), "the road's grain");

    // a passenger in a lit bus, then a part of the saloon with lamps of its own
    renderer.set_interior(&mut scene, wall, 0.5);
    assert!(!simple(&scene, wall, false));
    let first = renderer.alloc_interior_lights(&mut scene, 2);
    renderer.set_interior_lamps(&mut scene, wall, first, 2);
    let lamp = |intensity| PointLight {
        intensity,
        ..Default::default()
    };
    renderer.set_interior_light(&mut scene, first, lamp(0.0));
    renderer.set_interior_light(&mut scene, first + 1, lamp(1.0));
    assert!(!simple(&scene, wall, false), "one of its lamps is on");
    renderer.set_interior_light(&mut scene, first + 1, lamp(0.0));
    assert!(simple(&scene, wall, false), "all off");
}

#[test]
fn a_cut_out_is_drawn_after_the_walls_without_lamps() {
    let wall = pipe_code(PIPE_OPAQUE, true, false, true, false) | PIPE_UNLIT;
    let poster = pipe_code(PIPE_ALPHA_TEST, true, false, true, false);
    assert!(pipe_rank(wall) < pipe_rank(poster));
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn dry_shading_draws_the_full_shadings_classic_picture() {
    draws_the_full_picture(Look::Classic, &[(0.0, 0.0), (0.7, 0.0), (0.9, 0.0)]);
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn dry_shading_draws_the_full_shadings_plain_picture() {
    let weathers = [(0.0, 0.0), (0.7, 0.0), (0.9, 0.0), (0.0, 0.6), (0.7, 1.0)];
    draws_the_full_picture(Look::Plain, &weathers);
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn dry_shading_draws_the_full_shadings_enhanced_picture() {
    let weathers = [(0.0, 0.0), (0.7, 0.0), (0.0, 0.6), (0.7, 1.0)];
    draws_the_full_picture(Look::Enhanced, &weathers);
}

fn draws_the_full_picture(look: Look, weathers: &[(f32, f32)]) {
    let series = |second: bool| {
        let mut kept = None;
        let draw = |&(wetness, snow): &(f32, f32)| {
            if look == Look::Enhanced {
                kept = None; // The time since the picture before shows in an enhanced one.
            }
            let renderer = kept.get_or_insert_with(renderer);
            if !second {
                renderer.dry_shading = None;
            }
            picture(renderer, look, wetness, snow, second)
        };
        weathers.iter().map(draw).collect::<Vec<_>>()
    };
    let pictures = series(false).into_iter().zip(series(true));
    for (&(wetness, snow), ((full, full_was_dry), (dry, was_dry))) in weathers.iter().zip(pictures)
    {
        assert!(!full_was_dry);
        assert!(
            was_dry,
            "the dry set drew nothing ({look:?}, {wetness}, {snow})"
        );
        let colours: std::collections::HashSet<&[u8]> = full.chunks(4).collect();
        assert!(colours.len() > 50, "an empty picture proves nothing");
        let most = full.iter().zip(&dry).map(|(a, b)| a.abs_diff(*b)).max();
        let differ = full.iter().zip(&dry).filter(|(a, b)| a != b).count();
        eprintln!("{look:?} {wetness} {snow}: at most {most:?} apart, {differ} values differ");
        // (the compilers contract the fog's mix differently, and a pixel on a drop's rim)
        assert!(most <= Some(1) || differ < 10);
    }
}
