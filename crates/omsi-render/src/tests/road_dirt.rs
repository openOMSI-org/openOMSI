use super::*;

/// The middle pixel of a vehicle's side - a grey panel at the end of a vehicle's box, facing
/// out of it towards the camera - in daylight, with `dust` of road dust on the vehicle (0:
/// none handed to the renderer), in the classic or the Vanilla+ picture.
fn side_pixel(classic: bool, dust: f32) -> [u8; 3] {
    let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            no_enhanced: true,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let grey = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![200, 200, 200, 255],
            has_alpha: false,
        },
        false,
    );
    let mat = renderer.add_material_extra(
        &mut scene,
        Some(grey),
        AlphaMode::Opaque,
        [1.0; 4],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        MaterialExtra::default(),
    );
    let half = 1.0;
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-half, 4.0, 0.0),
                Vec3::new(half, 4.0, 0.0),
                Vec3::new(half, 4.0, 2.0 * half),
                Vec3::new(-half, 4.0, 2.0 * half),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let i = renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
    // (a vehicle's part: the road dirt is laid on vehicles alone)
    renderer.set_roof(&mut scene, i, Some(3.0));
    // the vehicle's box runs from the panel (its rear end) 10 m on, 2.5 m wide and 3 m high
    renderer.set_vehicle_dirt(&[VehicleDirt {
        origin: DVec3::new(0.0, 9.0, 0.0),
        right: Vec3::X,
        forward: Vec3::Y,
        min: Vec3::new(-1.25, -5.0, 0.0),
        max: Vec3::new(1.25, 5.0, 3.0),
        axles: [3.0, -3.0, 0.0, 0.0],
        axle_count: 2,
        wheel_radius: 0.5,
        half_track: 1.1,
        dust,
        ..Default::default()
    }]);
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 1.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let lighting = Lighting {
        classic,
        enhanced: false,
        shadows: false,
        fog_density: 0.0,
        night: 0.0,
        sun_dir: Vec3::new(0.0, -1.0, 0.6).normalize(),
        sun_intensity: 1.0,
        ambient: Vec3::splat(0.45),
        ..Default::default()
    };
    let rgba = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    let c = &rgba[(32 * 64 + 32) * 4..][..3];
    [c[0], c[1], c[2]]
}

/// The road dirt is laid on in Vanilla and Vanilla+ as in Enhanced: a dusty vehicle's side is
/// darker and browner than a clean one's (it was drawn by Enhanced alone, and the plain
/// pictures showed every bus clean of it).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_plain_pictures_lay_the_road_dirt_on() {
    for classic in [false, true] {
        let clean = side_pixel(classic, 0.0);
        let dusty = side_pixel(classic, 1.0);
        let sum = |c: [u8; 3]| c.iter().map(|&x| x as u32).sum::<u32>();
        assert!(
            sum(dusty) + 30 < sum(clean),
            "classic {classic}: dusty {dusty:?} against clean {clean:?}"
        );
        assert!(
            dusty[0] > dusty[2],
            "classic {classic}: the dust is brown, {dusty:?}"
        );
        // (and nothing laid on when no vehicle is dirty: the clean side is plain grey)
        assert!(
            clean[0].abs_diff(clean[2]) <= 2,
            "classic {classic}: {clean:?}"
        );
    }
}
