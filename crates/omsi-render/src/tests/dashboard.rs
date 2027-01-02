use super::*;

const SIZE: (u32, u32) = (600, 300);

fn renderer(render_scale: f32) -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            light: true,
            render_scale,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

#[derive(Clone, Copy)]
enum Before {
    Nothing,
    Person,
    Wall,
    /// Somebody behind the wall, in a bus drawn in model order.
    Aboard,
    /// A shining part of a bus drawn in model order, as large as a window.
    Rails,
}

/// From the seat of a bus: a wall of the body, an instrument with a fine pattern 1 m ahead
/// and, if asked for, somebody or another wall before it.
fn cab(r: &Renderer, before: Before) -> Scene {
    let mut scene = r.new_scene();
    let mut part = |origin: DVec3, half: f32, y: f64, texture: bool, color: [f32; 4]| {
        let h = half;
        let mesh = r.add_mesh(
            &mut scene,
            &MeshData {
                positions: [(-h, -h), (h, -h), (h, h), (-h, h)]
                    .map(|(x, z)| Vec3::new(x, y as f32, z))
                    .to_vec(),
                normals: vec![-Vec3::Y; 4],
                uvs: [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)]
                    .map(glam::Vec2::from)
                    .to_vec(),
                ranges: vec![(0, 6, 0)],
                indices: vec![0, 1, 2, 0, 2, 3],
                one_sided: false,
            },
        );
        let texture = texture.then(|| {
            let (side, cell) = (64, 2);
            let rgba = (0..side * side)
                .flat_map(|i| {
                    let on = (i % side / cell + i / side / cell) % 2 == 0;
                    [if on { 255 } else { 0 }; 3].into_iter().chain([255])
                })
                .collect();
            let image = omsi_texture::Image {
                width: side,
                height: side,
                rgba,
                has_alpha: false,
            };
            r.add_texture(&mut scene, &image, false)
        });
        let material = r.add_material(&mut scene, texture, AlphaMode::Opaque, color, false);
        r.add_instance(&mut scene, mesh, origin, Mat4::IDENTITY, vec![material]);
    };
    let bus = DVec3::ZERO;
    part(bus, 2.5, 1.3, false, [0.5, 0.4, 0.3, 1.0]);
    part(bus, 0.3, 1.0, true, [1.0; 4]);
    match before {
        Before::Nothing => {}
        Before::Person => part(DVec3::X * 0.2, 0.2, 0.8, false, [0.7, 0.4, 0.5, 1.0]),
        Before::Wall => part(bus, 2.5, 0.8, false, [0.3, 0.4, 0.5, 1.0]),
        Before::Aboard => {
            part(DVec3::X * 0.2, 0.5, 1.6, false, [0.7, 0.4, 0.5, 1.0]);
            r.set_ordered(&mut scene, 0, true);
            r.set_ordered(&mut scene, 1, true);
        }
        Before::Rails => {
            part(bus, 2.5, 0.8, false, [0.8, 0.7, 0.1, 1.0]);
            (0..3).for_each(|i| r.set_ordered(&mut scene, i, true));
            let rails = &mut scene.materials[2];
            rails.uniform.params2[1] = 0.2;
            rails.plain = crate::frame_plan::plain_looks(&rails.uniform);
        }
    }
    scene
}

fn picture(render_scale: f32, before: Before, driver_view: bool) -> Vec<u8> {
    picture_from(0.0, render_scale, before, driver_view)
}

fn picture_from(y: f64, render_scale: f32, before: Before, driver_view: bool) -> Vec<u8> {
    let mut r = renderer(render_scale);
    let mut scene = cab(&r, before);
    let camera = Camera {
        position: DVec3::Y * y,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.05,
        far: 200.0,
    };
    let lighting = Lighting {
        inside: Some((DVec3::ZERO, 0.0, [3.0, 8.0, 3.0, 0.0, 0.0, 0.0])),
        driver_view,
        ..Lighting::default()
    };
    r.render_to_image(&mut scene, SIZE.0, SIZE.1, &camera, &lighting)
        .unwrap()
}

fn difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| (*x as f64 - *y as f64).abs())
        .sum();
    sum / a.len() as f64
}

/// How much each pixel differs from the one beside it.
fn detail(p: &[u8]) -> f64 {
    difference(p, &p[4..])
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_instruments_stay_sharp_in_a_scaled_picture() {
    for before in [Before::Nothing, Before::Person] {
        let whole = picture(1.0, before, false);
        assert!(picture(1.0, before, true) == whole, "nothing to sharpen");
        let (blurred, sharp) = (picture(0.35, before, false), picture(0.35, before, true));
        let kept = |p: &[u8]| detail(p) / detail(&whole);
        assert!(kept(&blurred) < 0.85, "{}", kept(&blurred));
        assert!(kept(&sharp) > 0.95, "{}", kept(&sharp));
        let shade = difference(&sharp, &whole);
        assert!(shade < 1.0, "another shade: {shade}");
    }

    let shown = detail(&picture(0.35, Before::Nothing, true));
    let hidden = detail(&picture(0.35, Before::Wall, true));
    assert!(
        hidden < shown / 20.0,
        "seen through a wall: {hidden}, {shown}"
    );
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn shining_rails_stay_before_the_wall_behind_them() {
    let [whole, sharp] = [false, true].map(|driver| picture(0.35, Before::Rails, driver));
    let shade = difference(&sharp, &whole);
    assert!(shade < 1.0, "the wall is drawn over them: {shade}");
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn nobody_aboard_shows_through_the_bus_from_a_camera_flown_out_of_it() {
    let from_outside = |driver_view| picture_from(-6.0, 0.5, Before::Aboard, driver_view);
    assert!(from_outside(true) == from_outside(false));
}

/// By day the cab's materials without lights of their own take the shading without their code.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_cab_looks_the_same_without_the_code_of_lights_it_lacks() {
    use crate::pipelines::dry::Look;
    let draw = |simple: bool| {
        let mut r = renderer(0.4);
        let mut scene = cab(&r, Before::Person);
        let day = UnlitSet::Simple { grain: true };
        assert_eq!(cab_code(day, &scene.materials[0]), PIPE_UNLIT);
        assert_eq!(cab_code(UnlitSet::None, &scene.materials[0]), 0);
        scene.materials[0].uniform.extra[3] = 1.0;
        assert_eq!(cab_code(day, &scene.materials[0]), 0, "a night map");
        scene.materials[0].uniform.extra[3] = 0.0;
        if simple {
            let dry = r.dry_shading.as_ref().unwrap();
            for look in [Look::Classic, Look::Plain] {
                dry.make_now(&r.device, &r.pass, look);
            }
        }
        let lighting = Lighting {
            inside: Some((DVec3::ZERO, 0.0, [3.0, 8.0, 3.0, 0.0, 0.0, 0.0])),
            driver_view: true,
            ..Lighting::default()
        };
        let camera = Camera {
            position: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.05,
            far: 200.0,
        };
        r.render_to_image(&mut scene, SIZE.0, SIZE.1, &camera, &lighting)
            .unwrap()
    };
    let (full, simple) = (draw(false), draw(true));
    let most = full.iter().zip(&simple).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(most <= Some(1), "{most:?}");
}

/// At night the cab takes the light map at the bus's place, as the rest of the bus does (#5870).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_cab_is_as_bright_as_the_light_map_at_night() {
    let draw = |driver_view: bool| {
        let mut r = renderer(0.35);
        let mut scene = cab(&r, Before::Nothing);
        (0..2).for_each(|i| r.set_roof(&mut scene, i, Some(3.0)));
        let map = Arc::new(omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![200, 160, 120, 255],
            has_alpha: false,
        });
        for slot in 0..LM_ATLAS_TILES * LM_ATLAS_TILES {
            let tile = (slot % LM_ATLAS_TILES, slot / LM_ATLAS_TILES);
            r.set_light_map_tile(tile, Some(&map));
        }
        r.set_light_map_place(-750.0, -750.0, 1500.0);
        let lighting = Lighting {
            inside: Some((DVec3::ZERO, 0.0, [3.0, 8.0, 3.0, 0.0, 0.0, 0.0])),
            driver_view,
            classic: true,
            sun_intensity: 0.0,
            ambient: Vec3::ZERO,
            secondary: Vec3::ZERO,
            night: 1.0,
            ..Lighting::default()
        };
        let camera = Camera {
            position: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.05,
            far: 200.0,
        };
        r.render_to_image(&mut scene, SIZE.0, SIZE.1, &camera, &lighting)
            .unwrap()
    };
    let (small, sharp) = (draw(false), draw(true));
    let brightest = sharp.chunks(4).map(|p| p[0]).max();
    assert!(brightest > Some(100), "dark: {brightest:?}");
    // (a pixel of the wall, beside the instrument)
    let wall = (SIZE.1 / 2 * SIZE.0 + SIZE.0 / 10) as usize * 4;
    for (a, b) in small[wall..wall + 3].iter().zip(&sharp[wall..]) {
        assert!(a.abs_diff(*b) <= 2, "another shade: {a} and {b}");
    }
}

#[test]
fn light_mode_keeps_enough_lines_on_a_small_screen() {
    assert_eq!(light_min_scale(2392, 1080), LIGHT_MIN_SCALE);
    assert_eq!(light_min_scale(1600, 720), 0.4);
    assert_eq!(light_min_scale(720, 1600), 0.4);
    assert_eq!(light_min_scale(320, 200), 1.0);
}
