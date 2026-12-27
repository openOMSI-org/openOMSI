//! The PBR maps' directions on the GPU.

use super::*;

/// A PBR normal map tilts the surface the way its channels say: red towards +u, and green
/// towards +v for a Direct3D-style map (down the texture), towards -v for an OpenGL one.
/// Checked by the light of a low sun from either side of the tilt in Enhanced and
/// Vanilla+. Vanilla ignores the PBR normal map.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_normal_map_tilts_the_surface_the_way_its_channels_say() {
    for (enhanced, classic) in [(true, false), (false, false), (false, true)] {
        normal_map_tilts(enhanced, classic);
    }
}

/// Most scenery carries its 3D exporter's default specular (0.5, power 96). It must not make
/// a wall glossy: `matt` draws it as a slot with no specular, the vehicles keep theirs.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn scenery_with_the_exporters_specular_is_matt() {
    let _neutral = crate::lighting::neutral_for_tests();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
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
    renderer.instant_exposure = true;
    let mut scene = renderer.new_scene();
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-20.0, 20.0, 0.0),
                Vec3::new(20.0, 20.0, 0.0),
                Vec3::new(20.0, -20.0, 0.0),
                Vec3::new(-20.0, -20.0, 0.0),
            ],
            normals: vec![Vec3::Z; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let mut lit = |specular: [f32; 4], matt: bool| -> f32 {
        let m = renderer.add_material_extra(
            &mut scene,
            None,
            AlphaMode::Opaque,
            [0.3, 0.3, 0.3, 1.0],
            false,
            None,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                specular,
                matt,
                ..Default::default()
            },
        );
        let i = renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![m]);
        let lighting = Lighting {
            enhanced: true,
            shadows: false,
            sun_dir: Vec3::new(0.0, 1.0, 1.0).normalize(),
            sun_intensity: 1.0,
            fog_density: 0.0,
            ..Default::default()
        };
        // (looking north and down at 45 degrees, into the sun's glint)
        let camera = Camera {
            position: DVec3::new(0.0, -5.0, 5.0),
            yaw: 0.0,
            pitch: -45.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 200.0,
        };
        let rgba = renderer
            .render_to_image(&mut scene, 32, 32, &camera, &lighting)
            .unwrap();
        renderer.remove_instance(&mut scene, i);
        let k = (16 * 32 + 16) * 4;
        (rgba[k] as f32 + rgba[k + 1] as f32 + rgba[k + 2] as f32) / 3.0
    };
    let exporter = [0.5, 0.5, 0.5, 96.0];
    let (plain, scenery, vehicle) = (
        lit([0.0; 4], false),
        lit(exporter, true),
        lit(exporter, false),
    );
    println!("no specular {plain}, scenery {scenery}, vehicle {vehicle}");
    assert!((scenery - plain).abs() <= 1.0, "{scenery} against {plain}");
    assert!(vehicle > plain + 10.0, "{vehicle} against {plain}");
}

fn normal_map_tilts(enhanced: bool, classic: bool) {
    let mode = format!("enhanced {enhanced}, classic {classic}");
    let _neutral = crate::lighting::neutral_for_tests();
    let mut renderer = super::lamp_shadows::lamp_shadows_renderer();
    assert!(renderer.supports_bc());
    let mut scene = renderer.new_scene();
    let grey = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: [150, 150, 150, 255].repeat(16),
            has_alpha: false,
        },
        false,
    );
    // the ground: u along +x (east), v along -y (the texture's top to the north)
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-20.0, 20.0, 0.0),
                Vec3::new(20.0, 20.0, 0.0),
                Vec3::new(20.0, -20.0, 0.0),
                Vec3::new(-20.0, -20.0, 0.0),
            ],
            normals: vec![Vec3::Z; 4],
            uvs: vec![
                glam::Vec2::new(0.0, 0.0),
                glam::Vec2::new(1.0, 0.0),
                glam::Vec2::new(1.0, 1.0),
                glam::Vec2::new(0.0, 1.0),
            ],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let mut lit_as = |tn: [u8; 3], gl: bool, sun: Vec3, bc7: bool| -> f32 {
        let tex = renderer.add_texture(
            &mut scene,
            &omsi_texture::Image {
                width: 4,
                height: 4,
                rgba: [150, 150, 150, 255].repeat(16),
                has_alpha: false,
            },
            false,
        );
        let map = omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: [tn[0], tn[1], tn[2], 255].repeat(16),
            has_alpha: false,
        };
        let map = if bc7 {
            let o = omsi_texture::GpuOptions {
                bc: true,
                ..Default::default()
            };
            let dds = omsi_texture::dds::encode_map(&map);
            let t = omsi_texture::gpu::load_gpu_bytes(&dds, "x.dds".as_ref(), o);
            t.unwrap().0
        } else {
            omsi_texture::TextureData::from_image(map)
        };
        renderer.add_pbr_maps(
            &mut scene,
            tex,
            &omsi_texture::pbr::PbrImages {
                normal: Some(map),
                orm: None,
                flags: [if gl { 2.0 } else { 1.0 }, 0.0, 0.0, 0.0],
            },
        );
        let m = renderer.add_material(&mut scene, Some(tex), AlphaMode::Opaque, [1.0; 4], false);
        let i = renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![m]);
        let lighting = Lighting {
            enhanced,
            classic,
            shadows: false,
            sun_dir: sun.normalize(),
            sun_intensity: 1.0,
            fog_density: 0.0,
            ..Default::default()
        };
        let camera = Camera {
            position: DVec3::new(0.0, 0.0, 10.0),
            yaw: 0.0,
            pitch: -89.9,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 200.0,
        };
        let rgba = renderer
            .render_to_image(&mut scene, 32, 32, &camera, &lighting)
            .unwrap();
        renderer.remove_instance(&mut scene, i);
        let k = (16 * 32 + 16) * 4;
        (rgba[k] as f32 + rgba[k + 1] as f32 + rgba[k + 2] as f32) / 3.0
    };
    let _ = grey;
    // (a map that comes compressed bends the light as the same one uncompressed)
    let mut lit = |tn: [u8; 3], gl: bool, sun: Vec3| -> f32 {
        let (plain, bc7) = (lit_as(tn, gl, sun, false), lit_as(tn, gl, sun, true));
        assert!((plain - bc7).abs() <= 1.5, "{mode}: {plain}, as BC7 {bc7}");
        plain
    };
    if classic {
        let sun = Vec3::new(0.9, 0.0, 0.45);
        let a = lit([230, 128, 200], false, sun);
        let b = lit([25, 128, 200], false, sun);
        let c = lit([128, 230, 200], true, sun);
        assert!(
            (a - b).abs() <= 1.0 && (a - c).abs() <= 1.0,
            "Vanilla ignores PBR normal maps: {a}, {b}, {c}"
        );
        return;
    }
    // red high: the normal leans east
    let (east, west) = (
        lit([230, 128, 200], false, Vec3::new(0.9, 0.0, 0.45)),
        lit([230, 128, 200], false, Vec3::new(-0.9, 0.0, 0.45)),
    );
    assert!(
        east > west + 3.0,
        "{mode}: red leans to +u (east): {east} with the sun in the east, {west} in the west"
    );
    // green high, Direct3D: the normal leans down the texture, +v = south
    let (south, north) = (
        lit([128, 230, 200], false, Vec3::new(0.0, -0.9, 0.45)),
        lit([128, 230, 200], false, Vec3::new(0.0, 0.9, 0.45)),
    );
    assert!(
        south > north + 3.0,
        "{mode}: Direct3D green leans to +v (south): {south} south, {north} north"
    );
    // and an OpenGL map the other way
    let (south_gl, north_gl) = (
        lit([128, 230, 200], true, Vec3::new(0.0, -0.9, 0.45)),
        lit([128, 230, 200], true, Vec3::new(0.0, 0.9, 0.45)),
    );
    assert!(
        north_gl > south_gl + 3.0,
        "{mode}: OpenGL green leans to -v (north): {north_gl} north, {south_gl} south"
    );
}

/// The middle pixel of a grey floor seen at 45 degrees with the sun in its mirror
/// direction, its material given the PBR factors `pbr`, in the picture `enhanced`/`classic`.
fn mirror_pixel(enhanced: bool, classic: bool, pbr: PbrFactors) -> f32 {
    let _neutral = crate::lighting::neutral_for_tests();
    let mut renderer = super::lamp_shadows::lamp_shadows_renderer();
    let mut scene = renderer.new_scene();
    let tex = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: [140, 140, 140, 255].repeat(16),
            has_alpha: false,
        },
        false,
    );
    let mat = renderer.add_material_extra(
        &mut scene,
        Some(tex),
        AlphaMode::Opaque,
        [1.0; 4],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        MaterialExtra {
            pbr,
            ..Default::default()
        },
    );
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-20.0, 20.0, 0.0),
                Vec3::new(20.0, 20.0, 0.0),
                Vec3::new(20.0, -20.0, 0.0),
                Vec3::new(-20.0, -20.0, 0.0),
            ],
            normals: vec![Vec3::Z; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
    // (the camera south of the middle looking north and down; the sun north, as high)
    let lighting = Lighting {
        enhanced,
        classic,
        shadows: false,
        sun_dir: Vec3::new(0.0, 1.0, 1.0).normalize(),
        sun_intensity: 1.0,
        fog_density: 0.0,
        ..Default::default()
    };
    let camera = Camera {
        position: DVec3::new(0.0, -6.0, 6.0),
        yaw: 0.0,
        pitch: -45.0,
        roll: 0.0,
        fov_deg: 30.0,
        near: 0.1,
        far: 200.0,
    };
    let rgba = renderer
        .render_to_image(&mut scene, 32, 32, &camera, &lighting)
        .unwrap();
    let k = (16 * 32 + 16) * 4;
    (rgba[k] as f32 + rgba[k + 1] as f32 + rgba[k + 2] as f32) / 3.0
}

/// Vanilla+ reflects the sun using PBR factors; Vanilla ignores the factors and
/// retains its ordinary material lighting.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn pbr_factors_reflect_the_sun_in_the_plain_pictures() {
    for classic in [false, true] {
        let plain = mirror_pixel(false, classic, PbrFactors::default());
        let polished = mirror_pixel(
            false,
            classic,
            PbrFactors {
                metallic: Some(1.0),
                roughness: Some(0.15),
                ..Default::default()
            },
        );
        let matt = mirror_pixel(
            false,
            classic,
            PbrFactors {
                metallic: Some(0.0),
                roughness: Some(1.0),
                ..Default::default()
            },
        );
        if classic {
            assert!(
                (polished - plain).abs() <= 1.0 && (matt - plain).abs() <= 1.0,
                "Vanilla ignores PBR factors: plain {plain}, polished {polished}, matt {matt}"
            );
            continue;
        }
        assert!(
            polished > plain + 40.0,
            "classic {classic}: polished metal {polished} against plain {plain}"
        );
        assert!(
            (matt - plain).abs() < 25.0,
            "classic {classic}: a matt dielectric {matt} stays near plain {plain}"
        );
    }
}

#[test]
fn a_material_is_plain_only_without_pbr_inputs_or_glass() {
    let mut u: MaterialUniform = bytemuck::Zeroable::zeroed();
    assert!(!u.is_rich());
    let (factor, base_color) = PbrFactors::default().uniform();
    (u.pbr_factor, u.base_color) = (factor, base_color);
    assert!(!u.is_rich());
    assert!(!u.is_rich_in(true));
    for k in 0..4 {
        let mut maps = u;
        maps.pbr[k] = 1.0;
        assert!(maps.is_rich(), "map flag {k}");
        assert!(!maps.is_rich_in(true), "Vanilla ignores map flag {k}");
    }
    let mut factors = u;
    factors.base_color[3] = 2.0 + 4.0 + 8.0 + 16.0;
    assert!(factors.is_rich());
    assert!(!factors.is_rich_in(true));
    factors.base_color[3] += 1.0;
    assert!(
        factors.is_rich_in(true),
        "keep the diffuse base-colour factor"
    );
    for glass in [1.0, 2.0] {
        let mut pane = u;
        pane.emissive[3] = glass;
        assert!(pane.is_rich(), "pane {glass}");
        assert!(pane.is_rich_in(true), "Vanilla keeps pane {glass}");
    }
    let mut depth_disabled_pane = u;
    depth_disabled_pane.bump[2] = 1.0;
    assert!(!depth_disabled_pane.is_rich());
    depth_disabled_pane.params[0] = 2.0;
    assert!(!depth_disabled_pane.is_rich());
    depth_disabled_pane.params2[1] = 1.0;
    assert!(depth_disabled_pane.is_rich());
    let mut display = depth_disabled_pane;
    display.flags[0] = 1.0;
    assert!(!display.is_rich());
    let mut terrain = depth_disabled_pane;
    terrain.extra[0] = 1.0;
    assert!(!terrain.is_rich());
    for width in [-1.0, 1.0] {
        let mut tracked_pane = u;
        tracked_pane.wipe_bounds[2] = width;
        assert!(tracked_pane.is_rich());
    }
    let mut snow_pane = u;
    snow_pane.wipe_bounds[3] = -1.0;
    assert!(snow_pane.is_rich());
    let mut window = u;
    window.bump[2] = 1.0;
    assert!(!window.is_rich(), "an opaque named window is no pane");
    window.params[0] = 2.0;
    assert!(
        !window.is_rich(),
        "nor a blended one without envmap or transmap"
    );
    window.params[2] = 1.0;
    assert!(window.is_rich(), "a blended one with a transmap is");
    for factors in [
        PbrFactors {
            base_color: Some([1.0; 3]),
            ..Default::default()
        },
        PbrFactors {
            metallic: Some(0.0),
            ..Default::default()
        },
        PbrFactors {
            roughness: Some(1.0),
            ..Default::default()
        },
        PbrFactors {
            normal_strength: Some(1.0),
            ..Default::default()
        },
        PbrFactors {
            occlusion_strength: Some(1.0),
            ..Default::default()
        },
    ] {
        let mut set = u;
        (set.pbr_factor, set.base_color) = factors.uniform();
        assert!(set.is_rich(), "{factors:?}");
    }
}
