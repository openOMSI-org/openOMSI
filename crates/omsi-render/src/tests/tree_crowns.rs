use super::*;

const SIZE: u32 = 120;

fn renderer() -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            detailed_trees: true,
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

/// The lower half of a detailed tree's crown stood black under a high sun, cut off from the
/// lit half along a hard line: the normal pointing down from the crown's centre cancelled out
/// against the leaves' own.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_detailed_trees_crown_has_no_black_underside() {
    let mut r = renderer();
    let mut scene = r.new_scene();
    let heights = [0.0, 2.5, 4.0, 5.5, 7.0, 8.5, 10.0f32];
    let positions: Vec<Vec3> = heights
        .iter()
        .flat_map(|&z| [Vec3::new(-3.0, 0.0, z), Vec3::new(3.0, 0.0, z)])
        .collect();
    let indices: Vec<u32> = (0..heights.len() as u32 - 1)
        .map(|k| k * 2)
        .flat_map(|a| [a, a + 1, a + 3, a, a + 3, a + 2])
        .collect();
    let mesh = MeshData {
        normals: vec![Vec3::Z; positions.len()],
        uvs: vec![glam::Vec2::ZERO; positions.len()],
        ranges: vec![(0, indices.len() as u32, 0)],
        positions,
        indices,
        one_sided: false,
    };
    let mesh = r.add_mesh(&mut scene, &mesh);
    let extra = MaterialExtra {
        sway: Some([2.5, 10.0, 1.0]),
        ..Default::default()
    };
    let leaves = r.add_material_extra(
        &mut scene,
        None,
        AlphaMode::Test,
        [0.5, 0.5, 0.5, 1.0],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        extra,
    );
    r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![leaves]);
    let camera = Camera {
        position: DVec3::new(0.0, -10.0, 5.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 53.0,
        near: 0.1,
        far: 100.0,
    };
    let noon = Lighting {
        shadows: false,
        sun_dir: Vec3::new(0.3, -0.5, 0.8).normalize(),
        fog_density: 0.0,
        ..Default::default()
    };
    let picture = r
        .render_to_image(&mut scene, SIZE, SIZE, &camera, &noon)
        .unwrap();
    let rows: Vec<u8> = (12..88)
        .map(|y| picture[((y * SIZE + SIZE / 2 + 12) * 4 + 1) as usize])
        .collect();
    let (low, high) = (rows.iter().min().unwrap(), rows.iter().max().unwrap());
    assert!(
        *low as f32 > 0.6 * *high as f32,
        "the crown from top to bottom: {rows:?}"
    );
}

/// How much of a leaf wall along a road covers each column from the picture's middle, where
/// it is seen side-on, to its right edge.
fn leaf_wall_covers(extra: MaterialExtra) -> Vec<f32> {
    let mut r = renderer();
    let mut scene = r.new_scene();
    let mesh = r.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(5.0, 0.0, -20.0),
                Vec3::new(5.0, 80.0, -20.0),
                Vec3::new(5.0, 80.0, 20.0),
                Vec3::new(5.0, 0.0, 20.0),
            ],
            normals: vec![Vec3::Z; 4],
            uvs: [[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [0.0, 4.0]]
                .map(glam::Vec2::from)
                .to_vec(),
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let leaves = r.add_material_extra(
        &mut scene,
        None,
        AlphaMode::Test,
        [1.0, 0.0, 0.0, 1.0],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        extra,
    );
    r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![leaves]);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 200.0,
    };
    let picture = r
        .render_to_image(&mut scene, SIZE, SIZE, &camera, &Lighting::default())
        .unwrap();
    // (the leaves are plain red; from the middle of the picture to its right edge)
    (SIZE / 2..SIZE)
        .map(|x| {
            let red = (4..SIZE / 2 - 4).filter(|y| {
                let p = ((y * SIZE + x) * 4) as usize;
                picture[p] / 2 > picture[p + 1]
            });
            red.count() as f32 / (SIZE / 2 - 8) as f32
        })
        .collect()
}

/// The leaf pictures along a road were cut off at one angle to the view: a straight edge
/// through them, a few metres ahead of the bus and moving with it.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn leaves_seen_side_on_thin_out_without_an_edge() {
    let covered = leaf_wall_covers(MaterialExtra {
        tree: true,
        ..Default::default()
    });
    let edge = covered.windows(2).map(|w| w[1] - w[0]).fold(0.0, f32::max);
    assert!(covered[2] < 0.05, "leaves edge-on: {covered:?}");
    assert!(covered[SIZE as usize / 2 - 1] > 0.95, "{covered:?}");
    assert!(edge < 0.6, "an edge through the leaves: {covered:?}");
}

/// A row of tall bushes or a hedge has no other picture to stand in for its long side: with
/// *Detailed trees* on it was gone ahead of the bus and came as the bus drew level (#4940).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn leaves_that_stand_one_way_stay_when_seen_side_on() {
    let covered = leaf_wall_covers(MaterialExtra {
        sway: Some([1.0, 5.0, 1.0]),
        one_way_leaves: true,
        ..Default::default()
    });
    // (nearer the middle the wall's top is in the picture, further off)
    assert!(covered[14..].iter().all(|c| *c > 0.95), "{covered:?}");
}

/// One card of a tree does not cut a black wedge out of the other, and the crown's side away
/// from the sun stays the darker one.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn crossed_tree_cards_do_not_blacken_each_other() {
    let _neutral = crate::lighting::neutral_for_tests();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            fxaa: false,
            render_scale: 1.0,
            detailed_trees: true,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let leaves = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: [90, 120, 60, 255].repeat(16),
            has_alpha: true,
        },
        false,
    );
    let corner = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                corner(-0.5, 0.0, 0.0),
                corner(0.5, 0.0, 0.0),
                corner(0.5, 0.0, 1.0),
                corner(-0.5, 0.0, 1.0),
                corner(0.0, -0.5, 0.0),
                corner(0.0, 0.5, 0.0),
                corner(0.0, 0.5, 1.0),
                corner(0.0, -0.5, 1.0),
            ],
            normals: vec![Vec3::Z; 8],
            uvs: vec![glam::Vec2::splat(0.5); 8],
            ranges: vec![(0, 12, 0)],
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
            one_sided: false,
        },
    );
    let material = renderer.add_material_extra(
        &mut scene,
        Some(leaves),
        AlphaMode::Test,
        [1.0; 4],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        MaterialExtra {
            tree: true,
            ..Default::default()
        },
    );
    renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::ZERO,
        Mat4::from_scale(Vec3::new(6.0, 6.0, 8.0)),
        vec![material],
    );
    let lighting = Lighting {
        enhanced: true,
        classic: false,
        shadows: true,
        sun_dir: Vec3::new(-1.0, -1.0, 0.6).normalize(),
        sun_intensity: 1.0,
        fog_density: 0.0,
        ..Default::default()
    };
    let camera = Camera {
        position: DVec3::new(0.0, -20.0, 5.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 40.0,
        near: 0.1,
        far: 200.0,
    };
    let rgba = renderer
        .render_to_image(&mut scene, 128, 128, &camera, &lighting)
        .unwrap();
    let green = |x: usize| rgba[(64 * 128 + x) * 4 + 1] as f32;
    // 1.5 m either side of the trunk: 128 px are 14.6 m there
    let (sunny, shaded) = (green(64 - 13), green(64 + 13));
    eprintln!("sun side {sunny}, far side {shaded}");
    assert!(sunny > shaded + 5.0, "sun side {sunny}, far side {shaded}");
    assert!(shaded > 0.5 * sunny, "sun side {sunny}, far side {shaded}");
}

/// How dark the ground is under a tree's shadow, its leaves' normals `up` long.
fn ground_light(detailed_trees: bool, up: f32) -> f32 {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            detailed_trees,
            msaa: 1,
            ssao: false,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = r.new_scene();
    let quad = |corners: [Vec3; 4], up: f32| MeshData {
        positions: corners.to_vec(),
        normals: vec![Vec3::Z * up; 4],
        uvs: [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]
            .map(glam::Vec2::from)
            .to_vec(),
        ranges: vec![(0, 6, 0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let ground = [(-40.0, -40.0), (40.0, -40.0), (40.0, 40.0), (-40.0, 40.0)]
        .map(|(x, y)| Vec3::new(x, y, 0.0));
    let ground = r.add_mesh(&mut scene, &quad(ground, 1.0));
    let grey = r.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.5, 0.5, 0.5, 1.0],
        false,
    );
    r.add_instance(&mut scene, ground, DVec3::ZERO, Mat4::IDENTITY, vec![grey]);
    let card =
        [(-5.0, 2.0), (5.0, 2.0), (5.0, 12.0), (-5.0, 12.0)].map(|(x, z)| Vec3::new(x, 0.0, z));
    let card = r.add_mesh(&mut scene, &quad(card, up));
    let leaves = r.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: [90, 120, 60, 255].repeat(16),
            has_alpha: true,
        },
        false,
    );
    let extra = MaterialExtra {
        tree: true,
        ..Default::default()
    };
    let leaves = r.add_material_extra(
        &mut scene,
        Some(leaves),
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
    r.add_instance(&mut scene, card, DVec3::ZERO, Mat4::IDENTITY, vec![leaves]);
    let camera = Camera {
        position: DVec3::new(0.0, 7.0, 1.7),
        yaw: 0.0,
        pitch: -80.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let sun = Lighting {
        shadows: true,
        sun_dir: Vec3::new(0.0, -1.0, 1.0).normalize(),
        sun_intensity: 1.0,
        fog_density: 0.0,
        ..Default::default()
    };
    let picture = r
        .render_to_image(&mut scene, SIZE, SIZE, &camera, &sun)
        .unwrap();
    let green: u32 = picture.chunks_exact(4).map(|p| p[1] as u32).sum();
    green as f32 / (SIZE * SIZE) as f32
}

/// The birch of a winter picture had half its leaves and the shadow of all of them.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_crown_thinned_by_the_winter_casts_a_thinned_shadow() {
    let _neutral = crate::lighting::neutral_for_tests();
    let (summer, winter) = (ground_light(true, 1.0), ground_light(true, 1.2));
    let (plain, plain_winter) = (ground_light(false, 1.0), ground_light(false, 1.2));
    eprintln!("detailed {summer} {winter}, without {plain} {plain_winter}");
    assert!(winter > summer * 1.1, "summer {summer}, winter {winter}");
    assert!((plain_winter - plain).abs() < 1.0, "{plain} {plain_winter}");
}

/// A tuft slid from its place in the tree's picture to its place in the crown as the bus came
/// near: the whole crown melted from one shape into the other.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_tuft_comes_at_its_own_place() {
    let mut r = renderer();
    let mut scene = r.new_scene();
    let corners = [
        [0.0, 0.0],
        [-0.1, -0.1],
        [0.1, -0.1],
        [0.1, 0.1],
        [-0.1, 0.1],
    ];
    let mesh = MeshData {
        positions: vec![Vec3::new(0.3, 0.0, 0.7); 5],
        normals: (corners.iter().enumerate())
            .map(|(i, c)| Vec3::new(c[0], c[1], if i == 0 { 3.0 } else { 2.0 }))
            .collect(),
        uvs: (corners.iter())
            .map(|c| glam::Vec2::new(0.1 + c[0], 0.3 - c[1]))
            .collect(),
        ranges: vec![(0, 12, 0)],
        indices: vec![0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1],
        one_sided: false,
    };
    let mesh = r.add_mesh(&mut scene, &mesh);
    let extra = MaterialExtra {
        tree: true,
        ..Default::default()
    };
    let leaves = r.add_material_extra(
        &mut scene,
        None,
        AlphaMode::Test,
        [1.0, 0.0, 0.0, 1.0],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        extra,
    );
    let tree = Mat4::from_scale(Vec3::splat(10.0));
    r.add_instance(&mut scene, mesh, DVec3::ZERO, tree, vec![leaves]);
    let mut leaves_at = |distance: f64| {
        let camera = Camera {
            position: DVec3::new(0.0, -distance, 7.0),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 53.0,
            near: 0.1,
            far: 100.0,
        };
        let picture = r
            .render_to_image(&mut scene, SIZE, SIZE, &camera, &Lighting::default())
            .unwrap();
        let metre = SIZE as f64 / distance;
        let across: Vec<f64> = (0..SIZE * SIZE)
            .filter(|p| picture[(p * 4) as usize] / 2 > picture[(p * 4 + 1) as usize])
            .map(|p| ((p % SIZE) as f64 + 0.5 - SIZE as f64 / 2.0) / metre)
            .collect();
        let middle = across.iter().sum::<f64>() / across.len().max(1) as f64;
        (across.len(), middle)
    };
    for distance in (12..=80).step_by(4) {
        let (leaves, middle) = leaves_at(distance as f64);
        assert!(
            (leaves == 0 && distance > 50) || (middle - 3.0).abs() < 0.8,
            "{distance} m off the tuft is at {middle}, {leaves} pixels"
        );
    }
    assert!(leaves_at(12.0).0 > 50, "it is there close by");
    assert_eq!(leaves_at(82.0).0, 0, "and gone far off");
}

/// Under a snow cover that builds up, a tree stood white from its crown to its roots.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn an_upright_leaf_card_is_only_dusted_with_snow() {
    let green = |mode: AlphaMode, snow: f32| {
        let mut r = renderer();
        let mut scene = r.new_scene();
        let card = MeshData {
            positions: vec![
                Vec3::new(-9.0, 0.0, -9.0),
                Vec3::new(9.0, 0.0, -9.0),
                Vec3::new(9.0, 0.0, 9.0),
                Vec3::new(-9.0, 0.0, 9.0),
            ],
            normals: vec![Vec3::Z; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        };
        let card = r.add_mesh(&mut scene, &card);
        let leaves = r.add_material_extra(
            &mut scene,
            None,
            mode,
            [0.05, 0.05, 0.05, 1.0],
            false,
            None,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra::default(),
        );
        r.add_instance(&mut scene, card, DVec3::ZERO, Mat4::IDENTITY, vec![leaves]);
        let camera = Camera {
            position: DVec3::new(0.0, -10.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 53.0,
            near: 0.1,
            far: 100.0,
        };
        let noon = Lighting {
            shadows: false,
            sun_dir: Vec3::new(0.3, -0.5, 0.8).normalize(),
            fog_density: 0.0,
            snow,
            ..Default::default()
        };
        let picture = r
            .render_to_image(&mut scene, SIZE, SIZE, &camera, &noon)
            .unwrap();
        f32::from(picture[((SIZE / 2 * SIZE + SIZE / 2) * 4 + 1) as usize]) / 255.0
    };
    let bare = green(AlphaMode::Test, 0.0);
    let dusted = green(AlphaMode::Test, 1.0);
    let covered = green(AlphaMode::Opaque, 1.0);
    assert!(
        bare + 0.02 < dusted && dusted < 0.8 * covered,
        "bare {bare}, dusted {dusted}, covered {covered}"
    );
}
