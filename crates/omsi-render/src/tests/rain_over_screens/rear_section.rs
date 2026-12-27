use super::*;

const SIZE: u32 = 128;

/// #5118: the rain's film and drops were drawn on the walls and seats of an articulated bus's
/// rear saloon, whose box only the falling rain and snow were tested against.
/// Its light by day is checked here as well.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn rain_wets_the_rear_sections_skin_but_not_its_saloon() {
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
    // a wall across the bus at y 4, facing the camera at the origin
    let wall = r.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-1.0, 4.0, -1.0),
                Vec3::new(1.0, 4.0, -1.0),
                Vec3::new(1.0, 4.0, 1.0),
                Vec3::new(-1.0, 4.0, 1.0),
            ],
            normals: vec![-Vec3::Y; 4],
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
    // how many of the wall's pixels the rain changes, with the rear section's box lying from
    // `box_y` on, 8 m long
    let mut wetted = |enhanced: bool, heading: f64, box_y: f32| {
        // (a section turned half round has its box the other way along its own axis)
        let along = if heading == 0.0 { 1.0 } else { -1.0 };
        let mut shot = |wetness: f32| {
            let lighting = Lighting {
                enhanced,
                wetness,
                shadows: false,
                fog_density: 0.0,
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
            };
            r.render_to_image(&mut scene, SIZE, SIZE, &camera, &lighting)
                .unwrap()
        };
        let (dry, wet) = (shot(0.0), shot(1.0));
        dry.chunks_exact(4)
            .zip(wet.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count()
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
            .render_to_image(&mut scene, SIZE, SIZE, &camera, &lighting)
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
