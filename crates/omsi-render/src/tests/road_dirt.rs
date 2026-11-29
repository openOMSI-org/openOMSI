use super::*;

/// A vehicle's side - a grey panel at the end of a vehicle's box, facing out of it towards the
/// camera - in daylight, as the classic or the Vanilla+ picture sees it, its vehicle given no
/// dirt yet (`set_dust`).
fn side_scene(classic: bool) -> (Renderer, Scene, Camera, Lighting) {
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
    (renderer, scene, camera, lighting)
}

/// `dust` of road dust on the vehicle of `side_scene` (0: none handed to the renderer).
fn set_dust(renderer: &Renderer, dust: f32) {
    // the vehicle's box runs from the panel (its rear end) 10 m on, 2.5 m wide and 3 m high
    if dust == 0.0 {
        renderer.set_vehicle_dirt(&[]);
        return;
    }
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
}

/// The middle pixel of a 64 x 64 picture's RGBA.
fn middle(rgba: &[u8]) -> [u8; 3] {
    let c = &rgba[(32 * 64 + 32) * 4..][..3];
    [c[0], c[1], c[2]]
}

/// The middle pixel of `side_scene`'s window picture with `dust` on the vehicle.
fn side_pixel(classic: bool, dust: f32) -> [u8; 3] {
    let (mut renderer, mut scene, camera, lighting) = side_scene(classic);
    set_dust(&renderer, dust);
    let rgba = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    middle(&rgba)
}

/// The middle pixel of `side_scene` as a mirror's picture shows it (a render texture, drawn
/// without the window's overlays).
fn mirror_pixel(
    renderer: &mut Renderer,
    scene: &mut Scene,
    camera: &Camera,
    lighting: &Lighting,
) -> [u8; 3] {
    let mirror = renderer.add_render_texture(scene, 64, 64);
    renderer.render_to_texture(scene, mirror, camera, lighting, 1.0);
    let texture = &scene.textures.get(mirror).unwrap().texture;
    middle(
        &renderer
            .read_texture(texture, wgpu::TextureAspect::All)
            .unwrap(),
    )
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

/// A mirror lays on the road dirt of its own frame. It draws without the window's overlays, so
/// it is not the frame's lead view, and the plain pictures wrote the dirt for the lead view
/// alone: a mirror drawn before the window's first frame showed a dusty bus clean, and one
/// drawn after the list changed showed the last frame's dirt (at the last frame's origin).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_plain_mirror_lays_on_this_frames_road_dirt() {
    let sum = |c: [u8; 3]| c.iter().map(|&x| x as u32).sum::<u32>();
    for classic in [false, true] {
        let clean = {
            let (mut renderer, mut scene, camera, lighting) = side_scene(classic);
            set_dust(&renderer, 0.0);
            mirror_pixel(&mut renderer, &mut scene, &camera, &lighting)
        };
        // a mirror before any window picture: the dust is there
        let (mut renderer, mut scene, camera, lighting) = side_scene(classic);
        set_dust(&renderer, 1.0);
        let first = mirror_pixel(&mut renderer, &mut scene, &camera, &lighting);
        assert!(
            sum(first) + 30 < sum(clean),
            "classic {classic}: first mirror {first:?} against clean {clean:?}"
        );
        // the window drew it dusty, then the vehicle was washed: the mirror shows it clean
        let _ = renderer.render_to_image(&mut scene, 64, 64, &camera, &lighting);
        set_dust(&renderer, 0.0);
        let washed = mirror_pixel(&mut renderer, &mut scene, &camera, &lighting);
        assert!(
            sum(washed).abs_diff(sum(clean)) <= 6,
            "classic {classic}: washed mirror {washed:?} against clean {clean:?}"
        );
    }
}
