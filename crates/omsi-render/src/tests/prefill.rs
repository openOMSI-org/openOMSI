//! The depth the main pass lays before its colours changes no pixel of them.

use super::*;

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn msaa_depth_prepass_preserves_layered_surfaces() {
    layered_surfaces(true, 4);
    layered_surfaces(false, 4);
    layered_surfaces(false, 1);
}

/// Depth laid where the colours then cut the leaf out leaves a hole: trees, tufts, hedges and
/// fences, near and far, bare and through a pane, still and in the wind.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_depth_before_the_colours_leaves_no_holes_in_leaves_and_fences() {
    for msaa in [1, 4] {
        leaves_and_fences(msaa);
    }
}

fn leaves_and_fences(msaa: u32) {
    const SIZE: u32 = 192;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            detailed_trees: true,
            no_enhanced: true,
            msaa,
            ssao: false,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    if r.options.msaa != msaa {
        return;
    }
    let mut scene = r.new_scene();
    let speck = |x: u32, y: u32| (x * 7919 + y * 104_729 + x * y * 31) % 251;
    let leaf = |alpha: &dyn Fn(u32, u32) -> u8| omsi_texture::Image {
        width: 64,
        height: 64,
        rgba: (0..64 * 64)
            .flat_map(|i| [40, 160, 30, alpha(i % 64, i / 64)])
            .collect(),
        has_alpha: true,
    };
    let leaves = leaf(&|x, y| (speck(x / 3, y / 3) as u8).saturating_add(20));
    let wires = leaf(&|x, y| if x % 8 < 2 || y % 8 < 2 { 255 } else { 0 });
    let leaves = r.add_texture(&mut scene, &leaves, false);
    let grid = r.add_texture(&mut scene, &wires, false);
    let relief = r.add_texture(&mut scene, &wires, false);
    let heights = leaf(&|x, y| if (x / 5 + y / 5) % 2 == 0 { 255 } else { 0 });
    r.add_pbr_maps(
        &mut scene,
        relief,
        &omsi_texture::pbr::PbrImages {
            normal: None,
            orm: Some(heights),
            flags: [4.0, 0.0, 0.0, 0.0],
        },
    );
    // Two crossed cards, one unit high, and a tuft beside them (`add_tufts` in omsi-scene).
    let mut cards = MeshData {
        positions: vec![],
        normals: vec![],
        uvs: vec![],
        ranges: vec![(0, 24, 0)],
        indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
        one_sided: false,
    };
    for along in [Vec3::X, Vec3::Y] {
        for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            cards.positions.push(along * (u - 0.5) + Vec3::Z * v);
            cards.normals.push(along.cross(Vec3::Z));
            cards.uvs.push(glam::Vec2::new(u, 1.0 - v));
        }
    }
    for i in 0..5 {
        let c = [
            [0.0, 0.0],
            [-0.2, -0.2],
            [0.2, -0.2],
            [0.2, 0.2],
            [-0.2, 0.2],
        ][i];
        cards.positions.push(Vec3::new(0.2, -0.1, 0.6));
        let middle = if i == 0 { 3.0 } else { 2.0 };
        cards.normals.push(Vec3::new(c[0], c[1], middle));
        cards.uvs.push(glam::Vec2::new(0.5 + c[0], 0.5 - c[1]));
    }
    cards
        .indices
        .extend([8, 9, 10, 8, 10, 11, 8, 11, 12, 8, 12, 9]);
    let cards = r.add_mesh(&mut scene, &cards);
    let foliage = |sway, tree, tufted, one_way_leaves| MaterialExtra {
        sway,
        tree,
        tufted,
        one_way_leaves,
        ..Default::default()
    };
    let kinds = [
        (leaves, foliage(None, true, false, false)),
        (leaves, foliage(Some([0.2, 1.0, 1.0]), false, true, false)),
        (leaves, foliage(Some([1.0, 5.0, 1.0]), false, false, false)),
        (leaves, foliage(Some([1.0, 5.0, 1.0]), false, false, true)),
        (grid, MaterialExtra::default()),
        (relief, MaterialExtra::default()),
        (grid, MaterialExtra::default()),
    ];
    let on_a_surface = kinds.len() - 1;
    let mut plants = Vec::new();
    for (k, (texture, extra)) in kinds.into_iter().enumerate() {
        let material = r.add_material_extra(
            &mut scene,
            Some(texture),
            AlphaMode::Test,
            [1.0; 4],
            false,
            None,
            None,
            None,
            None,
            [0.0; 3],
            extra,
        );
        let turned = Mat4::from_rotation_z(0.4) * Mat4::from_scale(Vec3::splat(6.0));
        let i = r.add_instance(&mut scene, cards, DVec3::ZERO, turned, vec![material]);
        scene.instances[i].surface = k == on_a_surface;
        scene.instances[i].render_phase = RenderPhase::Normal;
        plants.push(i);
    }
    let square = |half: f32| MeshData {
        positions: [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, z)| Vec3::new(x * half, 0.0, z * half))
            .to_vec(),
        normals: vec![-Vec3::Y; 4],
        uvs: vec![glam::Vec2::ZERO; 4],
        ranges: vec![(0, 6, 0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let mut wall = |half, at, mode, colour| {
        let mesh = r.add_mesh(&mut scene, &square(half));
        let material = r.add_material(&mut scene, None, mode, colour, false);
        let i = r.add_instance(&mut scene, mesh, at, Mat4::IDENTITY, vec![material]);
        scene.instances[i].render_phase = RenderPhase::Normal;
        i
    };
    let red = [1.0, 0.1, 0.1, 1.0];
    let behind = wall(200.0, DVec3::Y * 9.0, AlphaMode::Opaque, red);
    let blue = [0.2, 0.3, 1.0, 0.3];
    let pane = wall(1.0, DVec3::ZERO, AlphaMode::Blend, blue);
    let mut wrong = Vec::new();
    let bluest = |picture: &[u8]| picture.chunks_exact(4).map(|p| p[2]).max().unwrap();
    for (k, &plant) in plants.iter().enumerate() {
        for &other in &plants {
            scene.instances[other].visible = other == plant;
            Renderer::mark_changed(&mut scene, other);
        }
        for distance in [5.0, 14.0, 40.0, 80.0] {
            for (glass, classic) in [(false, true), (true, true), (true, false)] {
                let eye = DVec3::new(0.0, -distance, 3.0);
                scene.instances[pane].visible = glass;
                r.set_transform(&mut scene, pane, eye + DVec3::Y, Mat4::IDENTITY);
                Renderer::mark_changed(&mut scene, pane);
                let camera = Camera {
                    position: eye,
                    yaw: 0.0,
                    pitch: 0.0,
                    roll: 0.0,
                    fov_deg: 50.0,
                    near: 0.1,
                    far: 400.0,
                };
                let lighting = Lighting {
                    classic,
                    shadows: false,
                    fog_density: 0.0,
                    ..Default::default()
                };
                let laid = r
                    .render_to_image(&mut scene, SIZE, SIZE, &camera, &lighting)
                    .unwrap();
                let pipelines = r.prepass_msaa_pipelines.take();
                assert!(pipelines.is_some());
                let bare = r
                    .render_to_image(&mut scene, SIZE, SIZE, &camera, &lighting)
                    .unwrap();
                r.prepass_msaa_pipelines = pipelines;
                let green = bare.chunks_exact(4).filter(|p| p[1] > p[0]).count();
                assert!(green > 200 || distance > 14.0, "kind {k}: {green} leaves");
                let off = (laid.chunks_exact(4).zip(bare.chunks_exact(4)))
                    .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2))
                    .count();
                if off > 0 {
                    wrong.push((k, distance, if glass { "pane" } else { "bare" }, off));
                }
                // In the wind no two pictures are the same: there a hole shows the sky's blue,
                // which neither the leaves nor the wall behind them have.
                if glass {
                    continue;
                }
                let windy = Lighting {
                    windy_trees: true,
                    wind: Vec3::new(6.0, 3.0, 0.0),
                    ..lighting
                };
                let blown = r
                    .render_to_image(&mut scene, SIZE, SIZE, &camera, &windy)
                    .unwrap();
                scene.instances[behind].visible = false;
                Renderer::mark_changed(&mut scene, behind);
                let open = r
                    .render_to_image(&mut scene, SIZE, SIZE, &camera, &windy)
                    .unwrap();
                scene.instances[behind].visible = true;
                Renderer::mark_changed(&mut scene, behind);
                let sky = bluest(&bare) + 8;
                assert!(bluest(&open) > sky, "the sky is told from the wall");
                let holes = blown.chunks_exact(4).filter(|p| p[2] > sky).count();
                if holes > 0 {
                    wrong.push((k, distance, "wind", holes));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{msaa}x, holes: {wrong:?}");
}

fn layered_surfaces(enhanced: bool, msaa: u32) {
    fn quad(renderer: &Renderer, scene: &mut Scene, z: f32, mat: MaterialId) -> usize {
        let mesh = renderer.add_mesh(
            scene,
            &MeshData {
                positions: vec![
                    Vec3::new(-4.0, -4.0, z),
                    Vec3::new(4.0, -4.0, z),
                    Vec3::new(4.0, 4.0, z),
                    Vec3::new(-4.0, 4.0, z),
                ],
                normals: vec![Vec3::Z; 4],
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
        renderer.add_surface_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat])
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa,
            ssao: true,
            fxaa: false,
            render_scale: 1.0,
            no_enhanced: !enhanced,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    if renderer.options.msaa != msaa {
        return; // This adapter cannot exercise a multisampled depth buffer.
    }
    assert!(renderer.prepass_msaa_pipelines.is_some());
    let mut scene = renderer.new_scene();
    let mask = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 7,
            height: 1,
            rgba: [0, 0, 112, 128, 160, 255, 255]
                .into_iter()
                .flat_map(|a| [255, 255, 255, a])
                .collect(),
            has_alpha: true,
        },
        false,
    );
    let base = renderer.add_terrain_material(&mut scene, None, None, None, 1.0, None, 1.0);
    let ground = quad(&renderer, &mut scene, 0.0, base);
    scene.instances[ground].render_phase = RenderPhase::Terrain;
    let paint =
        renderer.add_terrain_layer_material(&mut scene, None, mask, None, 1.0, None, 1.0, false);
    let layer = quad(&renderer, &mut scene, 0.0, paint);
    scene.instances[layer].ground_layer = true;
    scene.instances[layer].render_phase = RenderPhase::Terrain;
    let road_mat = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.0, 0.0, 1.0, 1.0],
        true,
    );
    let road = quad(&renderer, &mut scene, 0.02, road_mat);
    scene.instances[road].render_phase = RenderPhase::Spline;
    let cutout = renderer.add_material(
        &mut scene,
        Some(mask),
        AlphaMode::Test,
        [0.0, 1.0, 0.0, 1.0],
        false,
    );
    let fence = quad(&renderer, &mut scene, 0.3, cutout);
    scene.instances[fence].render_phase = RenderPhase::Normal;
    let blend = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Blend,
        [1.0, 0.0, 0.0, 0.25],
        false,
    );
    let pane = quad(&renderer, &mut scene, 0.5, blend);
    scene.instances[pane].render_phase = RenderPhase::Normal;
    // A small excavation in the corner activates the deferred prepass without
    // covering the road, cutout and glass samples checked below.
    let floor = quad(&renderer, &mut scene, -0.1, road_mat);
    scene.instances[floor].presurface = true;
    scene.instances[floor].transform = Mat4::from_translation(Vec3::new(7.0, 7.0, 0.0));
    let clear = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 0],
            has_alpha: true,
        },
        false,
    );
    let cover_material =
        renderer.add_material(&mut scene, Some(clear), AlphaMode::Blend, [1.0; 4], true);
    let cover = quad(&renderer, &mut scene, 0.1, cover_material);
    scene.instances[cover].presurface = true;
    scene.instances[cover].transform = Mat4::from_translation(Vec3::new(7.0, 7.0, 0.0));
    // Past the road's side: a pane that writes depth, and behind it a body drawn after it.
    // (Enhanced keeps those apart by the vehicle's own drawing order, which this scene has not.)
    let solid = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
            has_alpha: true,
        },
        false,
    );
    let body = renderer.add_material_ex(
        &mut scene,
        None,
        AlphaMode::Blend,
        [1.0; 4],
        true,
        Some((solid, true)),
    );
    let past = [(0.1, road_mat), (0.9, blend), (0.7, body)];
    for (z, material) in past.into_iter().filter(|_| !enhanced) {
        let i = quad(&renderer, &mut scene, z, material);
        scene.instances[i].render_phase = RenderPhase::Normal;
        scene.instances[i].transform = Mat4::from_translation(Vec3::new(-7.0, 7.0, 0.0));
        Renderer::mark_changed(&mut scene, i);
    }
    let camera = Camera {
        position: DVec3::new(0.0, -0.105, 6.0),
        yaw: 0.0,
        pitch: -89.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 100.0,
    };
    for (excavation, wetness) in [(false, 0.0), (false, 1.0), (true, 0.0), (true, 1.0)] {
        scene.instances[floor].visible = excavation;
        scene.instances[cover].visible = excavation;
        Renderer::mark_changed(&mut scene, floor);
        Renderer::mark_changed(&mut scene, cover);
        let lighting = Lighting {
            enhanced,
            shadows: false,
            fog_density: 0.0,
            wetness,
            ..Default::default()
        };
        let enabled = renderer
            .render_to_image(&mut scene, 64, 64, &camera, &lighting)
            .unwrap();
        let pipelines = renderer.prepass_msaa_pipelines.take().unwrap();
        let disabled = renderer
            .render_to_image(&mut scene, 64, 64, &camera, &lighting)
            .unwrap();
        renderer.prepass_msaa_pipelines = Some(pipelines);
        let delta = enabled
            .iter()
            .zip(&disabled)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(
            delta <= 2,
            "MSAA prepass changed layered surfaces by {delta}: enhanced {enhanced}, {msaa}x, excavation {excavation}, wetness {wetness}"
        );
        let pixel = |x: usize| &enabled[(32 * 64 + x) * 4..(32 * 64 + x) * 4 + 3];
        assert!(
            pixel(12)[2] > pixel(12)[1] + 30,
            "cutout hid the road: {:?}",
            pixel(12)
        );
        assert!(
            pixel(52)[1] > pixel(52)[2] + 30,
            "opaque cutout disappeared: {:?}",
            pixel(52)
        );
    }
}

#[test]
fn an_excavation_is_prefilled_at_1x_only_where_it_pays() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: true,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    renderer.profiling = true;
    let mut scene = renderer.new_scene();
    let material = renderer.add_material(&mut scene, None, AlphaMode::Opaque, [1.0; 4], true);
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-2.0, 4.0, -2.0),
                Vec3::new(2.0, 4.0, -2.0),
                Vec3::new(2.0, 4.0, 2.0),
                Vec3::new(-2.0, 4.0, 2.0),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            indices: vec![0, 1, 2, 0, 2, 3],
            ranges: vec![(0, 6, 0)],
            ..Default::default()
        },
    );
    let floor = renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![material],
    );
    scene.instances[floor].presurface = true;
    let glass_material = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Blend,
        [1.0, 1.0, 1.0, 0.25],
        true,
    );
    renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![glass_material],
    );
    renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![material],
    );
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 100.0,
    };
    let lighting = Lighting {
        enhanced: true,
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut prefilled = |renderer: &mut Renderer| {
        renderer.counts.borrow_mut().clear();
        renderer
            .render_to_image(&mut scene, 16, 16, &camera, &lighting)
            .unwrap();
        renderer
            .counts
            .borrow()
            .get("presurface prepass batches")
            .is_some_and(|n| *n > 0.0)
    };
    assert_eq!(prefilled(&mut renderer), cfg!(target_vendor = "apple"));
    renderer.single_prefill = crate::pipelines::scene::single_prefill(0x10de);
    assert!(prefilled(&mut renderer), "NVIDIA cards gain");
    renderer.single_prefill = crate::pipelines::scene::single_prefill(0x1002);
    assert_eq!(prefilled(&mut renderer), cfg!(target_vendor = "apple"));
}
