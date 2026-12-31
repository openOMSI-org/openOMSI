use super::*;

const SIZE: u32 = 96;

fn renderer() -> Renderer {
    renderer_with(false)
}

fn renderer_with(ray_tracing: bool) -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            light_glow: true,
            ray_tracing,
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

/// An upright quad `y` metres ahead, from `x0` to `x1`.
fn quad([x0, x1]: [f32; 2], y: f32) -> MeshData {
    MeshData {
        positions: vec![
            Vec3::new(x0, y, -20.0),
            Vec3::new(x1, y, -20.0),
            Vec3::new(x1, y, 20.0),
            Vec3::new(x0, y, 20.0),
        ],
        normals: vec![-Vec3::Y; 4],
        uvs: vec![glam::Vec2::ZERO; 4],
        ranges: vec![(0, 6, 0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    }
}

const GREY: [f32; 4] = [0.05, 0.05, 0.05, 1.0];

/// A wall over the whole picture, 5 m ahead and `nearer` m closer.
fn add_wall(r: &Renderer, scene: &mut Scene, nearer: f64) {
    let mesh = r.add_mesh(scene, &quad([-20.0, 20.0], 5.0));
    let grey = r.add_material(scene, None, AlphaMode::Opaque, GREY, true);
    let at = DVec3::new(0.0, -nearer, 0.0);
    r.add_instance(scene, mesh, at, Mat4::IDENTITY, vec![grey]);
}

/// A bus over the left half of the picture, 5 m ahead, that lists a pane which writes depth
/// (at the picture's left edge) before its body.
fn add_bus(r: &Renderer, scene: &mut Scene) {
    let glass = r.add_material(scene, None, AlphaMode::Blend, [0.1, 0.1, 0.1, 0.3], true);
    let grey = r.add_material(scene, None, AlphaMode::Opaque, GREY, true);
    for (mesh, material) in [
        (quad([-4.9, -4.6], 4.9), glass),
        (quad([-20.0, 0.0], 5.0), grey),
    ] {
        let mesh = r.add_mesh(scene, &mesh);
        let i = r.add_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![material]);
        scene.instances[i].ordered = true;
    }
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

/// Without multisampling the body is not in the depth the main pass shares (#2059), and the
/// glare of a lamp behind the bus was drawn over it.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn no_glare_through_a_body_listed_after_a_pane() {
    glare_behind_a_bus(renderer());
}

/// The same from the depth the rays start from.
#[test]
#[ignore = "requires a graphics adapter with ray queries; run with --ignored on a GPU host"]
fn no_glare_through_a_body_listed_after_a_pane_with_ray_tracing() {
    let r = renderer_with(true);
    if r.rt.is_none() {
        eprintln!("no ray queries on this adapter: nothing to test");
        return;
    }
    glare_behind_a_bus(r);
}

fn glare_behind_a_bus(mut r: Renderer) {
    let mut scene = r.new_scene();
    add_bus(&r, &mut scene);
    let mut shot = |r: &mut Renderer, coronas| {
        scene.coronas = coronas;
        r.render_to_image(&mut scene, SIZE, SIZE, &camera(), &night())
            .unwrap()
    };
    let dark = shot(&mut r, vec![]);
    let mut lit = |x: f64| {
        dark.iter()
            .zip(&shot(&mut r, vec![lamp(x)]))
            .filter(|(a, b)| a.abs_diff(**b) > 3)
            .count()
    };
    assert!(lit(5.0) > 50, "no glare from a lamp beside the bus");
    assert_eq!(lit(-5.0), 0, "a glare through the bus");
}

/// The same lamp must not dazzle either (`view_lamp_light`).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_lamp_behind_a_body_listed_after_a_pane_does_not_dazzle() {
    let mut r = renderer();
    let mut scene = r.new_scene();
    add_bus(&r, &mut scene);
    let at = [-5.0, 5.0].map(|x| lamp(x).position);
    scene.coronas = [-5.0, 5.0].map(lamp).to_vec();
    scene.lights = at
        .map(|position| PointLight {
            position,
            radius: 20.0,
            core: 10.0,
            intensity: 1.0,
            ..Default::default()
        })
        .to_vec();
    for _ in 0..2 {
        r.render_to_image(&mut scene, SIZE, SIZE, &camera(), &night())
            .unwrap();
    }
    let sight = r.tone.lamp_sight.as_ref().unwrap();
    assert!(sight.seen(at[1]) > 0.9, "the lamp beside the bus is hidden");
    assert!(sight.seen(at[0]) < 0.1, "the lamp behind the bus dazzles");
}

/// The parts the shared prepass left out are drawn once more only for a glare that can show.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_left_out_parts_are_drawn_only_for_a_glare_that_shows() {
    let mut r = renderer();
    let mut scene = r.new_scene();
    add_bus(&r, &mut scene);
    let street = lamp(-5.0);
    let facing = |direction| Corona {
        direction,
        cone_cos: 0.5,
        inner_cos: 0.8,
        ..street
    };
    let car = Corona {
        vehicle_lamp: true,
        ..street
    };
    let off = Corona {
        brightness: 0.0,
        ..street
    };
    let before = Corona {
        position: DVec3::new(-1.5, 3.0, 0.0),
        ..street
    };
    let clear = night();
    let wet = Lighting {
        fog_density: 0.01,
        ..night()
    };
    for (name, corona, lighting, drawn) in [
        ("a street lamp", Some(street), &clear, true),
        ("no lamp", None, &clear, false),
        ("a lamp that is off", Some(off), &clear, false),
        ("a car's lamp", Some(car), &clear, false),
        ("a street lamp in fog", Some(street), &wet, false),
        ("just off the screen", Some(lamp(-12.0)), &clear, true),
        ("far off the screen", Some(lamp(-60.0)), &clear, false),
        ("half behind the bus", Some(lamp(0.0)), &clear, true),
        ("beside the bus", Some(lamp(5.0)), &clear, false),
        (
            "beside the bus, off the screen",
            Some(lamp(12.0)),
            &clear,
            false,
        ),
        ("before the bus", Some(before), &clear, false),
        (
            "behind the eye",
            Some(Corona {
                position: -street.position,
                ..street
            }),
            &clear,
            false,
        ),
        ("facing the eye", Some(facing(-Vec3::Y)), &clear, true),
        ("facing away", Some(facing(Vec3::Y)), &clear, false),
    ] {
        r.targets.sight_depth = None;
        scene.coronas = corona.into_iter().collect();
        r.render_to_image(&mut scene, SIZE, SIZE, &camera(), lighting)
            .unwrap();
        assert_eq!(r.targets.sight_depth.is_some(), drawn, "{name}");
    }
}
