use super::*;

const SIZE: u32 = 128;

/// A vehicle's wall across the view at y 4, its faces turned towards `normal`, and the camera
/// at the origin looking at it.
fn wall_ahead(normal: Vec3) -> (Renderer, Scene, Camera) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    r.instant_exposure = true;
    let mut scene = r.new_scene();
    // (the classic pictures wet what reflects: a `[matl_envmap]`)
    let sky = r.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![90, 90, 90, 255],
            has_alpha: false,
        },
        false,
    );
    let paint = r.add_material_extra(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.5, 0.5, 0.5, 1.0],
        false,
        None,
        None,
        None,
        Some((sky, 0.5)),
        [0.0; 3],
        MaterialExtra::default(),
    );
    let wall = r.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-1.0, 4.0, -1.0),
                Vec3::new(1.0, 4.0, -1.0),
                Vec3::new(1.0, 4.0, 1.0),
                Vec3::new(-1.0, 4.0, 1.0),
            ],
            normals: vec![normal; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let wall = r.add_instance(&mut scene, wall, DVec3::ZERO, Mat4::IDENTITY, vec![paint]);
    r.set_roof(&mut scene, wall, Some(1.5));
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 25.0,
        near: 0.1,
        far: 100.0,
    };
    (r, scene, camera)
}

/// How many of the picture's pixels the rain changes under `lighting`.
fn wetted_pixels(
    (r, scene, camera): &mut (Renderer, Scene, Camera),
    lighting: impl Fn() -> Lighting,
) -> usize {
    let mut shot = |wetness: f32| {
        let lighting = Lighting {
            wetness,
            shadows: false,
            fog_density: 0.0,
            ..lighting()
        };
        r.render_to_image(scene, SIZE, SIZE, camera, &lighting)
            .unwrap()
    };
    let (dry, wet) = (shot(0.0), shot(1.0));
    dry.chunks_exact(4)
        .zip(wet.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count()
}

/// #5118: the rain's film and drops were drawn on the walls and seats of an articulated bus's
/// rear saloon, whose box only the falling rain and snow were tested against.
/// Its light by day is checked here as well.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn rain_wets_the_rear_sections_skin_but_not_its_saloon() {
    // (the wall faces the camera)
    let mut view = wall_ahead(-Vec3::Y);
    // how many of the wall's pixels the rain changes, with the rear section's box lying from
    // `box_y` on, 8 m long
    let mut wetted = |enhanced: bool, heading: f64, box_y: f32| {
        // (a section turned half round has its box the other way along its own axis)
        let along = if heading == 0.0 { 1.0 } else { -1.0 };
        wetted_pixels(&mut view, || Lighting {
            enhanced,
            inside: Some((
                DVec3::new(0.0, -20.0, 0.0),
                0.0,
                [2.5, 9.0, 3.0, 0.0, 0.0, 0.0],
            )),
            puddle_parts: vec![(
                DVec3::ZERO,
                heading,
                [2.5, 8.0, 3.0, 0.0, along * (box_y + 4.0), 0.0],
            )],
            ..Default::default()
        })
    };
    for enhanced in [false, true] {
        for heading in [0.0, 180.0] {
            let case = format!("enhanced {enhanced}, heading {heading}");
            let elsewhere = wetted(enhanced, heading, 30.0);
            assert!(elsewhere > 1000, "{case}: no rain on the wall: {elsewhere}");
            let saloon = wetted(enhanced, heading, 0.0);
            assert_eq!(saloon, 0, "{case}: rain in the saloon");
            let skin = wetted(enhanced, heading, 3.9);
            assert!(skin > 1000, "{case}: the outer skin stays dry: {skin}");
        }
    }
    // by day the windows light the rear saloon as they light the front one
    let (r, scene, camera) = &mut view;
    let mut lit = |front: bool, heading: f64| {
        let along = if heading == 0.0 { 4.0 } else { -4.0 };
        let section = (DVec3::ZERO, heading, [2.5, 8.0, 3.0, 0.0, along, 0.0]);
        let ahead = (
            DVec3::new(0.0, 20.0, 0.0),
            0.0,
            [2.5, 9.0, 3.0, 0.0, 0.0, 0.0],
        );
        let lighting = Lighting {
            enhanced: true,
            shadows: false,
            fog_density: 0.0,
            inside: Some(if front { section } else { ahead }),
            puddle_parts: vec![if front { ahead } else { section }],
            ..Default::default()
        };
        let shot = r
            .render_to_image(scene, SIZE, SIZE, camera, &lighting)
            .unwrap();
        let middle = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
        i32::from(shot[middle + 1])
    };
    for heading in [0.0, 180.0] {
        let (front, rear) = (lit(true, heading), lit(false, heading));
        assert!(
            (front - rear).abs() <= 1,
            "heading {heading}: front {front}, rear {rear}"
        );
    }
}

/// A window post or a handrail near the wall turns a side out through the bus's box as its
/// outer skin does: from aboard it was covered in drops.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn rain_leaves_what_faces_out_dry_when_seen_from_aboard() {
    // (the wall's faces look out through the bus's right side, 1.1 m from its middle)
    let mut view = wall_ahead(Vec3::new(0.8, -0.6, 0.0));
    let bus = [2.2, 12.0, 3.0, 0.0, 0.0, 0.0];
    let elsewhere = [2.5, 8.0, 3.0, 0.0, 0.0, 0.0];
    for enhanced in [false, true] {
        for rear in [false, true] {
            // the section the wall stands in, `y` along: the eye is in it at 0
            let mut wetted = |y: f64| {
                wetted_pixels(&mut view, || {
                    let here = (DVec3::new(0.0, y, 0.0), 0.0, bus);
                    let away = (DVec3::new(0.0, -40.0, 0.0), 0.0, elsewhere);
                    let (front, back) = if rear { (away, here) } else { (here, away) };
                    Lighting {
                        enhanced,
                        inside: Some(front),
                        puddle_parts: vec![back],
                        ..Default::default()
                    }
                })
            };
            let case = format!("enhanced {enhanced}, rear {rear}");
            let outside = wetted(7.0);
            assert!(outside > 100, "{case}: the outer skin stays dry: {outside}");
            assert_eq!(wetted(0.0), 0, "{case}: rain aboard");
        }
    }
}

/// Round a bend the driver sees one side of the rear section: the rain stays on that side alone.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_bent_buss_rear_section_is_wet_only_on_the_side_in_sight() {
    // the wall as a face turned out through a side of the rear section, that section's place
    // and heading, and how many pixels the rain changes seen from aboard and from the street
    let wetted = |enhanced: bool, normal: Vec3, x: f64, y: f64, heading: f64| {
        let mut view = wall_ahead(normal);
        view.2.fov_deg = 5.0;
        [0.0, -40.0].map(|front: f64| {
            wetted_pixels(&mut view, || Lighting {
                enhanced,
                inside: Some((
                    DVec3::new(0.0, front, 0.0),
                    0.0,
                    [2.5, 3.0, 3.0, 0.0, 0.0, 0.0],
                )),
                puddle_parts: vec![(
                    DVec3::new(x, y, 0.0),
                    heading,
                    [2.2, 8.0, 3.0, 0.0, 0.0, 0.0],
                )],
                ..Default::default()
            })
        })
    };
    for enhanced in [false, true] {
        // (the eye is past the right side, the wall stands in the left one)
        let [aboard, street] = wetted(enhanced, -Vec3::X, 1.149, 4.0, 34.2);
        assert!(street > 100, "enhanced {enhanced}: dry skin: {street}");
        assert_eq!(aboard, 0, "enhanced {enhanced}: rain on the side away");
        // (past the right side, looking along it)
        let [aboard, street] = wetted(enhanced, Vec3::X, -1.15, 4.0, 0.0);
        assert!(street > 100, "enhanced {enhanced}: dry skin: {street}");
        assert!(
            aboard > 100,
            "enhanced {enhanced}: the side in sight is dry"
        );
    }
}

/// The skin is out of sight from aboard alone (`skin_out_of_sight`).
#[test]
fn the_skin_is_out_of_sight_from_aboard_alone() {
    let bus = |heading: f64| Lighting {
        inside: Some((
            DVec3::new(100.0, 50.0, 0.0),
            0.0,
            [2.5, 10.0, 3.0, 0.0, 0.0, 1.5],
        )),
        puddle_parts: vec![(
            DVec3::new(100.0, 44.0, 0.0),
            heading,
            [2.5, 8.0, 3.0, 0.0, -4.0, 1.5],
        )],
        ..Default::default()
    };
    let seen = |x: f64, y: f64, z: f64, heading: f64| {
        crate::passes::skin_out_of_sight(DVec3::new(x, y, z), &bus(heading))
    };
    assert_eq!(seen(99.0, 54.0, 2.0, 0.0), [0.125; 2], "the driver");
    assert_eq!(seen(100.0, 38.0, 2.0, 0.0), [0.125; 2], "the rear seats");
    // (its camera stands inside a box wider than the body)
    assert_eq!(seen(98.8, 54.0, 2.0, 0.0), [0.0; 2], "an outside mirror");
    assert_eq!(seen(103.0, 54.0, 2.0, 0.0), [0.0; 2], "beside the bus");
    assert_eq!(seen(100.0, 60.0, 2.0, 0.0), [0.0; 2], "ahead of the bus");
    assert_eq!(seen(100.0, 50.0, 6.0, 0.0), [0.0; 2], "above the bus");
    // (round a bend the rear section shows its side through the front one's windows)
    assert_eq!(seen(99.0, 54.0, 2.0, 60.0), [0.125, 0.375], "bent");
    assert_eq!(seen(99.0, 54.0, 2.0, -60.0), [0.125, 0.25], "bent back");
}
