use super::*;

const SIZE: u32 = 96;

fn renderer() -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            light_glow: true,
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
    r
}

fn camera() -> Camera {
    Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 100.0,
    }
}

fn night() -> Lighting {
    Lighting {
        enhanced: true,
        shadows: false,
        sun_dir: -Vec3::Z,
        sun_intensity: 0.0,
        fog_density: 0.0,
        night: 1.0,
        ..Default::default()
    }
}

/// A street lamp at `x`, 10 m ahead: the picture's edge is at 10.
fn lamp(x: f64) -> Corona {
    Corona {
        position: DVec3::new(x, 10.0, 0.0),
        size: 1.5,
        brightness: 2.0,
        ..Default::default()
    }
}

/// A wall over the whole picture, 5 m ahead and `nearer` m closer.
fn add_wall(r: &Renderer, scene: &mut Scene, nearer: f64) {
    let mesh = r.add_mesh(
        scene,
        &MeshData {
            positions: vec![
                Vec3::new(-20.0, 5.0, -20.0),
                Vec3::new(20.0, 5.0, -20.0),
                Vec3::new(20.0, 5.0, 20.0),
                Vec3::new(-20.0, 5.0, 20.0),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let grey = r.add_material(
        scene,
        None,
        AlphaMode::Opaque,
        [0.05, 0.05, 0.05, 1.0],
        true,
    );
    let at = DVec3::new(0.0, -nearer, 0.0);
    r.add_instance(scene, mesh, at, Mat4::IDENTITY, vec![grey]);
}

/// #5023: a lamp just outside the picture threw its whole glare in from behind a wall, and
/// lost it at once as it came in.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_lamp_outside_the_picture_is_tested_at_its_edge() {
    let mut r = renderer();
    let mut lit = |wall: bool, x: f64| {
        let mut scene = r.new_scene();
        if wall {
            add_wall(&r, &mut scene, 0.0);
        }
        let mut shot = |coronas| {
            scene.coronas = coronas;
            r.render_to_image(&mut scene, SIZE, SIZE, &camera(), &night())
                .unwrap()
        };
        let (dark, lamp) = (shot(vec![]), shot(vec![lamp(x)]));
        dark.iter()
            .zip(&lamp)
            .filter(|(a, b)| a.abs_diff(**b) > 3)
            .count()
    };
    for x in [9.8, 10.2] {
        assert!(
            lit(false, x) > 50,
            "no glare from a lamp in the open at {x}"
        );
        assert_eq!(lit(true, x), 0, "a glare through the wall at {x}");
    }
}

/// #5739: a warning lamp's glow showed through the steering wheel in front of it.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_dashboard_lamp_hides_behind_the_steering_wheel_but_not_its_own_glass() {
    let mut r = renderer();
    let mut lit = |wall: f64| {
        let mut scene = r.new_scene();
        add_wall(&r, &mut scene, 5.0 - wall);
        let mut shot = |coronas| {
            scene.coronas = coronas;
            r.render_to_image(&mut scene, SIZE, SIZE, &camera(), &night())
                .unwrap()
        };
        let lamp = Corona {
            position: DVec3::new(0.0, 0.8, 0.0),
            size: 0.4,
            brightness: 1.0,
            ..Default::default()
        };
        let (dark, lamp) = (shot(vec![]), shot(vec![lamp]));
        dark.iter()
            .zip(&lamp)
            .filter(|(a, b)| a.abs_diff(**b) > 3)
            .count()
    };
    assert_eq!(lit(0.65), 0, "through the steering wheel");
    assert!(lit(0.77) > 50, "behind its own glass");
}

/// #5048: the first eye alone took the sight test and drew its glares over the scene.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn both_eyes_draw_the_same_glare() {
    let mut r = renderer();
    let mut scene = r.new_scene();
    add_wall(&r, &mut scene, 0.0);
    scene.coronas = vec![lamp(0.0)];
    let texture = r.add_render_texture(&mut scene, SIZE, SIZE);
    let view = scene.textures[texture].view.clone();
    let cam = camera();
    let projection = Mat4::perspective_rh(cam.fov_deg.to_radians(), 1.0, cam.far, cam.near);
    let sight = |r: &Renderer| r.tone.glare_sight.as_ref().unwrap().group.is_some();
    r.render_to_image(&mut scene, SIZE, SIZE, &cam, &night())
        .unwrap();
    assert!(sight(&r), "the window's picture lost its sight test");
    for second in [false, true] {
        r.render_xr_eye(
            &mut scene,
            &view,
            SIZE,
            SIZE,
            &cam,
            &night(),
            projection,
            second,
        );
        assert!(!sight(&r), "second eye {second}: the sight test is on");
    }
    r.render_to_image(&mut scene, SIZE, SIZE, &cam, &night())
        .unwrap();
    assert!(sight(&r), "the window after the eyes");
}
