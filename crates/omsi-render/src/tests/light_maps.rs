use super::*;

/// The middle pixel of a display - a coloured texture with a white `[matl_lightmap]`, its
/// light on - seen face on in the shade of a day (ambient light only), and by night, in the
/// classic, the Vanilla+ and the Enhanced picture.
fn display_pixel(night: f32, classic: bool, enhanced: bool) -> [u8; 3] {
    lit_pixel(night, classic, enhanced, false, None, true)
}

/// The same white light map on a surface that is not a display (a roller blind's lamp).
fn surface_pixel(night: f32, classic: bool, enhanced: bool) -> [u8; 3] {
    lit_pixel(night, classic, enhanced, false, None, false)
}

fn lit_pixel(
    night: f32,
    classic: bool,
    enhanced: bool,
    switched_night_map: bool,
    inside: Option<(DVec3, f64, [f32; 6])>,
    display: bool,
) -> [u8; 3] {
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
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let one = |renderer: &mut Renderer, scene: &mut Scene, rgba: [u8; 4]| {
        renderer.add_texture(
            scene,
            &omsi_texture::Image {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
                has_alpha: false,
            },
            false,
        )
    };
    let face = one(&mut renderer, &mut scene, [60, 170, 220, 255]);
    let white = one(&mut renderer, &mut scene, [255, 255, 255, 255]);
    let mat = if switched_night_map {
        let dim = one(&mut renderer, &mut scene, [40, 40, 40, 255]);
        renderer.add_material_extra(
            &mut scene,
            Some(face),
            AlphaMode::Opaque,
            [1.0; 4],
            false,
            None,
            Some(dim),
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                night_switched: true,
                ..Default::default()
            },
        )
    } else {
        renderer.add_material_extra(
            &mut scene,
            Some(face),
            AlphaMode::Opaque,
            [1.0; 4],
            false,
            None,
            None,
            Some(white),
            None,
            [0.0; 3],
            MaterialExtra {
                display,
                ..Default::default()
            },
        )
    };
    let half = 2.0;
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-half, 4.0, -half),
                Vec3::new(half, 4.0, -half),
                Vec3::new(half, 4.0, half),
                Vec3::new(-half, 4.0, half),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let i = renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
    renderer.set_slot_light(&mut scene, i, &[1.0]);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let day = 1.0 - night;
    let lighting = Lighting {
        classic,
        enhanced,
        shadows: false,
        fog_density: 0.0,
        night,
        // the sun behind the display: its face in the shade, lit by the sky alone
        sun_dir: Vec3::new(0.0, 1.0, if switched_night_map { -0.5 } else { 0.5 }).normalize(),
        sun_intensity: day,
        ambient: Vec3::splat(0.05 + 0.4 * day),
        inside,
        ..Default::default()
    };
    let rgba = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    let c = &rgba[(32 * 64 + 32) * 4..][..3];
    [c[0], c[1], c[2]]
}

/// Omsi.exe lays a `[matl_lightmap]` onto the light with ADDSMOOTH (light + map x (1 -
/// light)): a white map lifts the display to its texture's own colour by day as by night.
/// Enhanced showed it by day at an eighth of that lift, a display in the cab's shade far
/// darker than in Vanilla+ (#2051).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_white_light_map_shows_the_display_by_day_as_by_night() {
    for night in [0.0, 1.0] {
        let plus = display_pixel(night, false, false);
        let enh = display_pixel(night, false, true);
        let sum = |c: [u8; 3]| c.iter().map(|&v| v as f32).sum::<f32>();
        assert!(
            sum(enh) > 0.75 * sum(plus),
            "night {night}: Enhanced {enh:?} against Vanilla+ {plus:?}"
        );
        // (its colour, not white)
        assert!(enh[2] > enh[0] + 40, "night {night}: {enh:?}");
    }
}

/// A light map on a roller blind's lamp is a surface's light, not a display: lifting it to
/// the texture's own brightness made the stationary MAN SL200's destination band white
/// (#3472), while a real display keeps the full lift of #2051.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_light_mapped_surface_keeps_its_lighting_by_day() {
    let surface = surface_pixel(0.0, false, true);
    let display = display_pixel(0.0, false, true);
    let sum = |c: [u8; 3]| c.iter().map(|&v| v as i32).sum::<i32>();
    assert!(
        sum(surface) + 60 < sum(display),
        "surface {surface:?} against display {display:?}"
    );
    assert!(
        surface.iter().all(|&c| c < 235),
        "the surface must not glow white: {surface:?}"
    );
}

/// A switched night map (a lit switch, a gauge) is held down only in the player's own cab
/// seen from the driver's place: another vehicle's, and the cab seen from outside, keep
/// their full glow.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn only_the_own_cab_dims_a_switched_night_map() {
    let sum = |inside| {
        lit_pixel(1.0, false, true, true, inside, false)
            .iter()
            .map(|&v| v as i32)
            .sum::<i32>()
    };
    let free = sum(None);
    let own_cab = sum(Some((DVec3::ZERO, 0.0, [6.0, 10.0, 6.0, 0.0, 0.0, 0.0])));
    let other_vehicle = sum(Some((
        DVec3::new(0.0, -3.0, 0.0),
        0.0,
        [6.0, 4.0, 6.0, 0.0, 0.0, 0.0],
    )));
    let from_outside = sum(Some((
        DVec3::new(0.0, 4.0, 0.0),
        0.0,
        [6.0, 2.0, 6.0, 0.0, 0.0, 0.0],
    )));
    assert!(
        (other_vehicle - free).abs() <= 3,
        "another vehicle {other_vehicle} against {free}"
    );
    assert!(
        own_cab + 10 < from_outside,
        "own cab {own_cab} against the cab from outside {from_outside}"
    );
}

/// A tile coming or going rewrote all 25 slots of the atlas: only the slots whose picture
/// changes are written, and a picture that moves to another slot is written there.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_light_map_atlas_writes_only_the_slots_that_change() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions::default(),
    ))
    .expect("test renderer");
    let n = LM_ATLAS_TILES;
    // (a row of tiles one longer than the atlas, to move it a tile east)
    let tiles: Vec<_> = (0..(n + 1) * n)
        .map(|i| {
            Arc::new(omsi_texture::Image {
                width: 1,
                height: 1,
                rgba: vec![i as u8, 0, 0, 255],
                has_alpha: false,
            })
        })
        .collect();
    let fill = |east: u32, gone: Option<u32>| -> Vec<u32> {
        (0..n * n)
            .filter(|slot| {
                let tile = slot / n * (n + 1) + slot % n + east;
                let picture = (gone != Some(tile)).then(|| &tiles[tile as usize]);
                r.set_light_map_tile((slot % n, slot / n), picture)
            })
            .collect()
    };
    let all: Vec<u32> = (0..n * n).collect();
    assert_eq!(fill(0, None), all, "a new atlas is filled whole");
    assert_eq!(fill(0, None), [0u32; 0], "nothing changed");
    assert_eq!(fill(0, Some(8)), [7], "a tile went: its slot is emptied");
    assert_eq!(fill(0, Some(8)), [0u32; 0], "an empty slot stays empty");
    assert_eq!(fill(0, None), [7], "the tile came back");
    assert_eq!(fill(1, None), all, "every slot holds its neighbour's tile");
}
