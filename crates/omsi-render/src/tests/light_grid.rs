use super::*;

#[test]
fn a_light_takes_only_the_grid_cells_its_range_reaches() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), false, false);
    assert_eq!(grid[2], 0.0, "empty grid must bypass shader lookups");
    let at = DVec3::new(
        grid[0] as f64 + 10.5 * 25.0,
        grid[1] as f64 + 10.5 * 25.0,
        5.0,
    );
    scene.lights = vec![PointLight {
        position: at,
        radius: 40.0,
        color: [1.0; 3],
        mode: LightMode::Both,
        ..Default::default()
    }];
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), false, false);
    let side = grid[3] as usize;
    let lit: Vec<(usize, usize)> = (0..side * side)
        .filter(|&c| scene.grid_counts[c] > 0)
        .map(|c| (c % side, c / side))
        .collect();
    assert_eq!(grid[2], 25.0, "adding a light reactivates the grid");
    assert_eq!(lit.len(), 21);
    assert!(
        lit.contains(&(12, 10))
            && lit.contains(&(11, 12))
            && !lit.contains(&(12, 12))
            && !lit.contains(&(8, 8))
    );
    scene.lights.clear();
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), false, false);
    assert_eq!(grid[2], 0.0, "removing the last light disables the grid");
    assert!(scene.grid_filled.is_empty());
    assert!(scene.grid_scratch.iter().all(|&id| id == u32::MAX));
}

/// A light-mapped road takes no light from the map's lamps, so the classic shader stops at the
/// first one in a cell. Spots and headlight stand-ins must be ahead of them, even when the
/// scene lists them last (#3723).
#[test]
fn lights_that_shine_on_light_mapped_roads_are_listed_first() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), false, false);
    let at = DVec3::new(
        grid[0] as f64 + 10.5 * 25.0,
        grid[1] as f64 + 10.5 * 25.0,
        5.0,
    );
    // Distinguishable colours tell which light a cell's GPU index actually names: the
    // indices are renumbered as the lights are uploaded, in the order they are walked.
    scene.lights = vec![
        PointLight {
            position: at,
            radius: 40.0,
            color: [0.1, 0.0, 0.0], // a map lamp (housed)
            housed: true,
            mode: LightMode::Vanilla,
            ..Default::default()
        },
        PointLight {
            position: at,
            radius: 40.0,
            color: [0.2, 0.0, 0.0], // a vehicle spot
            direction: Vec3::Y,
            d3d_spot: Some(D3dSpot {
                range: 100.0,
                source: at,
                player: false,
            }),
            ..Default::default()
        },
        PointLight {
            position: at,
            radius: 40.0,
            color: [0.3, 0.0, 0.0], // a classic headlight stand-in
            mode: LightMode::Vanilla,
            ..Default::default()
        },
    ];
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), false, false);
    let side = grid[3] as usize;
    let cell = 10 * side + 10;
    let base = cell * LIGHT_CELL_CAP;
    assert_eq!(scene.grid_counts[cell], 3);
    let stride = std::mem::size_of::<GpuPointLight>();
    let color_at = std::mem::offset_of!(GpuPointLight, color);
    let red = |idx: usize| {
        let at = idx * stride + color_at;
        f32::from_le_bytes(scene.last_lights[at..at + 4].try_into().unwrap())
    };
    // the spot and the headlight stand-in were listed after the map lamp in the scene, but
    // the cell walks them first, in their camera-distance order
    assert_eq!(red(scene.grid_scratch[base] as usize), 0.2);
    assert_eq!(red(scene.grid_scratch[base + 1] as usize), 0.3);
    assert_eq!(red(scene.grid_scratch[base + 2] as usize), 0.1);
}

#[test]
fn full_cell_eviction_keeps_classic_road_lights_ahead_of_map_lamps() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), false, false);
    let at = DVec3::new(
        grid[0] as f64 + 10.5 * 25.0,
        grid[1] as f64 + 10.5 * 25.0,
        5.0,
    );
    // Fill a vanilla cell (cap 8): first 4 classic_road_lights get f32::MAX, the next 4 get
    // normal strength. Give the 5th (index 4) the lowest intensity so a bright map lamp
    // evicts index 4 in place while indices 5..8 survive.
    scene.lights = (0..VANILLA_CELL_CAP)
        .map(|i| PointLight {
            position: at,
            radius: 40.0,
            intensity: if i == VANILLA_CELL_CAP / 2 { 0.1 } else { 1.0 },
            color: [0.2, 0.0, 0.0],
            mode: LightMode::Vanilla,
            ..Default::default()
        })
        .collect();
    scene.lights.push(PointLight {
        position: at,
        radius: 40.0,
        intensity: 100.0,
        color: [0.9, 0.0, 0.0],
        housed: true,
        mode: LightMode::Vanilla,
        ..Default::default()
    });
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), false, false);
    let side = grid[3] as usize;
    let cell = 10 * side + 10;
    let base = cell * LIGHT_CELL_CAP;
    assert_eq!(scene.grid_counts[cell], VANILLA_CELL_CAP as u8);
    let stride = std::mem::size_of::<GpuPointLight>();
    let color_at = std::mem::offset_of!(GpuPointLight, color);
    let red = |idx: usize| {
        let at = idx * stride + color_at;
        f32::from_le_bytes(scene.last_lights[at..at + 4].try_into().unwrap())
    };
    let reds: Vec<f32> = (0..VANILLA_CELL_CAP)
        .map(|k| red(scene.grid_scratch[base + k] as usize))
        .collect();
    assert_eq!(reds[VANILLA_CELL_CAP - 1], 0.9);
    assert!(reds[..VANILLA_CELL_CAP - 1].iter().all(|&r| r == 0.2));
}

/// A headlamp lights no surface behind it or far to its side, but the air there is still seen
/// through its beam: those cells list it last, marked, and the surfaces' shading stops there.
#[test]
fn a_headlamp_outside_its_beam_is_listed_for_the_air_only() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), true, false);
    let at = DVec3::new(
        grid[0] as f64 + 10.5 * 25.0,
        grid[1] as f64 + 10.5 * 25.0,
        1.0,
    );
    let headlamp = PointLight {
        position: at,
        radius: 60.0,
        color: [1.0; 3],
        intensity: 600.0,
        direction: Vec3::Y,
        beam: 1.0,
        mode: LightMode::Enhanced,
        ..Default::default()
    };
    let street_lamp = PointLight {
        position: at,
        radius: 60.0,
        color: [1.0; 3],
        housed: true,
        ..Default::default()
    };
    scene.lights = vec![headlamp, street_lamp];
    let (grid, _) = renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), true, false);
    let side = grid[3] as usize;
    let entries = |x: usize, y: usize| {
        let base = (y * side + x) * LIGHT_CELL_CAP;
        scene.grid_scratch[base..base + 3].to_vec()
    };
    let (beam, street, none) = (0, 1, u32::MAX);
    let air = beam | crate::lighting::AIR_ONLY;
    for (x, y) in [(10, 10), (10, 12), (11, 11), (11, 10)] {
        assert_eq!(entries(x, y), [beam, street, none], "{x} {y}");
    }
    for (x, y) in [(10, 9), (12, 10), (8, 10), (11, 9)] {
        assert_eq!(entries(x, y), [street, air, none], "{x} {y}");
    }
    // The plain shader knows no mark.
    scene.lights[0].mode = LightMode::Both;
    renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), false, false);
    let listed = scene.grid_scratch.iter().filter(|&&g| g != none);
    assert!(listed.clone().any(|&g| g == beam) && listed.clone().all(|&g| g <= street));
}

/// By day a headlamp's cells end where its light no longer shows; at night it keeps its range.
/// What lies behind the lamp or past that range takes the shading without lamps.
#[test]
fn daylight_shortens_a_headlamps_reach() {
    let lamp = PointLight {
        position: DVec3::ZERO,
        radius: 60.0,
        color: [1.0; 3],
        intensity: 600.0,
        direction: Vec3::Y,
        beam: 1.0,
        mode: LightMode::Enhanced,
        ..Default::default()
    };
    let reach = |exposure| crate::lighting::shown_radius(&lamp, exposure);
    assert_eq!(reach(100.0), 60.0);
    assert!(reach(0.1) < 15.0 && reach(0.1) > 5.0);
    let street = PointLight { beam: 0.0, ..lamp };
    assert_eq!(crate::lighting::shown_radius(&street, 0.1), 60.0);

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
    scene.lights = vec![lamp];
    renderer.prepare_lights(&mut scene, &LightEye::at(Vec3::ZERO), true, false);
    let reaches = |y, r| lamp_reaches(&scene, Vec3::new(0.0, y, 0.0), r, Lit::Scenery);
    assert!(reaches(30.0, 1.0) && reaches(65.0, 6.0) && reaches(-2.0, 3.0));
    assert!(!reaches(65.0, 4.0) && !reaches(-5.0, 3.0));
    let at = |x, z, r| lamp_reaches(&scene, Vec3::new(x, 20.0, z), r, Lit::Scenery);
    assert!(at(19.0, 0.0, 0.5) && at(-24.0, 0.0, 3.0) && !at(24.0, 0.0, 2.0));
    assert!(at(0.0, 3.0, 3.0) && !at(0.0, 5.0, 3.0));
}

/// By day a headlamp that shines towards the camera lights the road alone, for its glints; one
/// seen from behind lights what stands close in front of it, and vehicles further on. At night
/// it lights all.
#[test]
fn daylight_drowns_a_headlamps_light() {
    let lamp = PointLight {
        position: DVec3::ZERO,
        radius: 60.0,
        color: [1.0; 3],
        intensity: 300.0,
        direction: Vec3::Y,
        beam: 1.0,
        mode: LightMode::Enhanced,
        ..Default::default()
    };
    let draws = [
        (10.0, Lit::Ground),
        (38.0, Lit::Scenery),
        (10.0, Lit::Road),
        (-2.0, Lit::Vehicle),
        (38.0, Lit::Vehicle),
        (10.0, Lit::Scenery),
    ];
    let lit = |camera_y, exposure| {
        let camera = Vec3::new(0.0, camera_y, 1.0);
        let l = LampReach::new(&lamp, Vec3::ZERO, 40.0, camera, Some(exposure));
        draws.map(|(y, on)| l.lights(Vec3::new(0.0, y, 0.0), 5.0, on))
    };
    assert_eq!(lit(-3.0, 2.0), [false, false, false, false, true, true]);
    assert_eq!(lit(30.0, 2.0), [false, false, true, false, false, false]);
    assert_eq!(lit(-3.0, 100.0), [true; 6]);
}

/// A street lamp of the classic picture alone was taken for a headlight stand-in: the bus's
/// body kept it out of the cab, and it lit light-mapped roads a second time.
#[test]
fn a_housed_vanilla_lamp_is_the_maps_and_not_a_headlight() {
    let point = |housed, mode| {
        let l = PointLight {
            radius: 12.0,
            housed,
            mode,
            ..Default::default()
        };
        gpu_light(&l, Vec3::ZERO).dir
    };
    assert_eq!(
        point(true, LightMode::Vanilla),
        point(true, LightMode::Both)
    );
    assert_eq!(point(false, LightMode::Vanilla)[0], 1.0);
}
