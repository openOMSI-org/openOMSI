//! The window's main-pass bundles are kept from one frame to the next part by part
//! (`record_main_bundles`). A part kept although what it draws changed would show last
//! frame's draws: each case here changes one thing, checks which parts were recorded again,
//! and compares the picture with one drawn without any kept bundle - on the same renderer
//! with its bundles dropped, and on a second renderer drawing the same scene for the first
//! time.

use super::*;

const SIDE: usize = 34;
const SIZE: u32 = 160;

fn renderer(instance: &wgpu::Instance) -> Renderer {
    pollster::block_on(Renderer::new_with(
        instance,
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
    .expect("test renderer")
}

/// What the cases change, in order (each case keeps the ones before it).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Nothing,
    Move,
    Add,
    Remove,
    Texture,
    Material,
    Hide,
    Lod,
    Mirror,
    MirrorSteady,
}

const CASES: [Change; 12] = [
    Change::Nothing,
    Change::Move,
    Change::Add,
    Change::Remove,
    Change::Texture,
    Change::Material,
    Change::Hide,
    Change::Lod,
    Change::Nothing,
    Change::Mirror,
    Change::Nothing,
    Change::MirrorSteady,
];

/// A wall of small quads, each with a material of its own (so a batch each, and the main
/// pass in several bundles), one of them textured.
struct Wall {
    scene: Scene,
    mesh: MeshId,
    texture: TextureId,
    spare: MaterialId,
    mirror: TextureId,
}

fn wall(r: &Renderer) -> Wall {
    material_wall(r, true)
}

fn material_wall(r: &Renderer, shared: bool) -> Wall {
    let mut scene = r.new_scene();
    let h = 0.42;
    let mesh = r.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-h, 0.0, -h),
                Vec3::new(h, 0.0, -h),
                Vec3::new(h, 0.0, h),
                Vec3::new(-h, 0.0, h),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let texture = r.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![255, 0, 0, 255],
            has_alpha: false,
        },
        false,
    );
    for k in 0..SIDE * SIDE {
        let (x, z) = (
            (k % SIDE) as f64 - SIDE as f64 / 2.0,
            (k / SIDE) as f64 - SIDE as f64 / 2.0,
        );
        let c = [
            (k % 7) as f32 / 6.0,
            (k % 11) as f32 / 10.0,
            (k % 13) as f32 / 12.0,
            1.0,
        ];
        if !shared {
            // Reference image with every binding at offset zero in its own buffer.
            scene.next_material_slot = None;
        }
        let material = if k == SIDE * SIDE / 2 {
            r.add_material(&mut scene, Some(texture), AlphaMode::Opaque, [1.0; 4], true)
        } else {
            r.add_material(&mut scene, None, AlphaMode::Opaque, c, true)
        };
        r.add_instance(
            &mut scene,
            mesh,
            DVec3::new(x, 22.0, z),
            Mat4::IDENTITY,
            vec![material],
        );
    }
    let spare = r.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [1.0, 1.0, 0.0, 1.0],
        true,
    );
    let mirror = r.add_render_texture(&mut scene, 64, 64);
    Wall {
        scene,
        mesh,
        texture,
        spare,
        mirror,
    }
}

/// Make `change` to the wall (the same on either renderer).
fn apply(r: &mut Renderer, w: &mut Wall, change: Change, camera: &Camera, lighting: &Lighting) {
    let s = &mut w.scene;
    match change {
        Change::Nothing => {}
        Change::Move => {
            let o = s.instances[5].origin;
            r.set_transform(s, 5, o + DVec3::new(0.0, 0.0, 0.5), Mat4::IDENTITY);
        }
        Change::Add => {
            let m = r.add_material(s, None, AlphaMode::Opaque, [0.0, 1.0, 1.0, 1.0], true);
            r.add_instance(
                s,
                w.mesh,
                DVec3::new(0.0, 21.0, 0.3),
                Mat4::IDENTITY,
                vec![m],
            );
        }
        Change::Remove => r.remove_instance(s, 3),
        Change::Texture => {
            let green = omsi_texture::Image {
                width: 1,
                height: 1,
                rgba: vec![0, 255, 0, 255],
                has_alpha: false,
            };
            r.replace_texture(s, w.texture, &omsi_texture::TextureData::from_image(green));
            r.rebind_textures(s, &[w.texture]);
        }
        Change::Material => r.set_material(s, 10, 0, w.spare),
        Change::Hide => {
            s.instances[20].visible = false;
            s.dirty = true;
        }
        Change::Lod => r.set_lod_range(s, 30, 1e9, f32::MAX),
        // a mirror's picture in between (it keeps no bundles of the window's)
        Change::Mirror => r.render_to_texture(s, w.mirror, camera, lighting, 1.0),
        // as in the game: every window frame follows a mirror's
        Change::MirrorSteady => {
            r.render_to_texture(s, w.mirror, camera, lighting, 1.0);
            r.render_to_image(s, SIZE, SIZE, camera, lighting).unwrap();
            r.render_to_texture(s, w.mirror, camera, lighting, 1.0);
        }
    }
}

fn picture(r: &mut Renderer, w: &mut Wall, camera: &Camera, lighting: &Lighting) -> Vec<u8> {
    r.render_to_image(&mut w.scene, SIZE, SIZE, camera, lighting)
        .unwrap()
}

fn settle(r: &mut Renderer, w: &mut Wall, camera: &Camera, lighting: &Lighting, parts: usize) {
    picture(r, w, camera, lighting);
    assert_eq!(
        r.history.bundle_stats.get(),
        (0, parts),
        "a repeated frame records nothing"
    );
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn kept_bundles_draw_what_a_fresh_recording_draws() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut kept = renderer(&instance);
    let mut fresh = renderer(&instance);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 200.0,
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut w = wall(&kept);
    // frame A: everything recorded
    let mut before = picture(&mut kept, &mut w, &camera, &lighting);
    let (recorded, reused) = kept.history.bundle_stats.get();
    assert_eq!(reused, 0);
    {
        let mut single = material_wall(&fresh, false);
        assert!(w.scene.materials.iter().any(|m| m.buf.offset != 0));
        assert!(
            before == picture(&mut fresh, &mut single, &camera, &lighting),
            "sharing a uniform buffer must preserve every material's colour"
        );
    }
    assert!(
        recorded >= 4,
        "the wall should take four bundles or more, got {recorded}"
    );
    let parts = recorded;
    settle(&mut kept, &mut w, &camera, &lighting, parts);
    for (n, &change) in CASES.iter().enumerate() {
        apply(&mut kept, &mut w, change, &camera, &lighting);
        let now = picture(&mut kept, &mut w, &camera, &lighting);
        let (recorded, reused) = kept.history.bundle_stats.get();
        assert_eq!(recorded + reused, parts, "{change:?}: parts");
        match change {
            // the same draws (a move is in the instances' buffer, not in the bundles)
            Change::Nothing | Change::Move | Change::Mirror | Change::MirrorSteady => {
                assert_eq!(recorded, 0, "{change:?}: nothing to record")
            }
            // one draw more or less, or another texture or material in one: its part again
            // (two where a draw leaves one for another), those before and after it kept
            _ => assert!(
                (1..=2).contains(&recorded),
                "{change:?}: only the changed part must be recorded again, not {recorded}"
            ),
        }
        if matches!(
            change,
            Change::Move
                | Change::Add
                | Change::Remove
                | Change::Texture
                | Change::Material
                | Change::Hide
                | Change::Lod
        ) {
            assert_ne!(now, before, "{change:?}: the change should show");
        }
        // the same frame recorded from scratch on this renderer
        *kept.history.main_bundles.borrow_mut() = None;
        let again = picture(&mut kept, &mut w, &camera, &lighting);
        assert_eq!(kept.history.bundle_stats.get().1, 0);
        assert!(
            now == again,
            "{change:?}: kept bundles drew something else than recorded ones"
        );
        settle(&mut kept, &mut w, &camera, &lighting, parts);
        // and the same scene drawn by another renderer for the first time
        let mut other = wall(&fresh);
        for &c in &CASES[..=n] {
            apply(&mut fresh, &mut other, c, &camera, &lighting);
        }
        *fresh.history.main_bundles.borrow_mut() = None;
        let first = picture(&mut fresh, &mut other, &camera, &lighting);
        assert!(
            now == first,
            "{change:?}: kept bundles drew something else than a fresh renderer"
        );
        before = now;
    }
    // another pass mode is never served the bundles of the last one
    let enhanced = Lighting {
        enhanced: true,
        ..lighting.clone()
    };
    picture(&mut kept, &mut w, &camera, &enhanced);
    assert_eq!(
        kept.history.bundle_stats.get().1,
        0,
        "the enhanced pass must not reuse the plain pass's bundles"
    );
    picture(&mut kept, &mut w, &camera, &lighting);
    assert_eq!(kept.history.bundle_stats.get().1, 0, "and back");
}

/// A mirror texture resized in place (the dynamic tiers) keeps its id: the slot gets
/// the new size under a new generation, its cached mirror bundles are dropped, a
/// material sampling it rebinds to the new texture, and both passes draw on without
/// a validation error - the old (frozen) texture would fail the second render here.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_resized_render_texture_redraws_at_the_new_size() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = renderer(&instance);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 200.0,
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut w = wall(&r);
    // a surface sampling the mirror picture, as a glass does
    let glass = r.add_material(
        &mut w.scene,
        Some(w.mirror),
        AlphaMode::Opaque,
        [1.0; 4],
        true,
    );
    r.add_instance(
        &mut w.scene,
        w.mesh,
        DVec3::new(0.0, 21.0, 0.3),
        Mat4::IDENTITY,
        vec![glass],
    );
    r.render_to_texture(&mut w.scene, w.mirror, &camera, &lighting, 1.0);
    let generation = w.scene.textures[w.mirror].generation;
    assert_eq!(r.render_texture_size(&w.scene, w.mirror), Some((64, 64)));
    // an id that is not a slot refuses, and the same size is a no-op
    assert!(!r.resize_render_texture(&mut w.scene, usize::MAX, 128));
    assert!(r.resize_render_texture(&mut w.scene, w.mirror, 64));
    assert_eq!(
        w.scene.textures[w.mirror].generation, generation,
        "a same-size resize must not churn the slot"
    );
    let scope = r.device.push_error_scope(wgpu::ErrorFilter::Validation);
    assert!(r.resize_render_texture(&mut w.scene, w.mirror, 128));
    assert_eq!(r.render_texture_size(&w.scene, w.mirror), Some((128, 128)));
    assert_ne!(
        w.scene.textures[w.mirror].generation, generation,
        "the resized slot is a new texture to every bind group made from it"
    );
    assert!(
        r.history
            .mirror_bundles
            .borrow()
            .iter()
            .all(|(id, _)| *id != w.mirror),
        "bundles recorded against the old texture must be dropped"
    );
    // the mirror pass into the resized texture and the main pass sampling it
    r.render_to_texture(&mut w.scene, w.mirror, &camera, &lighting, 1.0);
    picture(&mut r, &mut w, &camera, &lighting);
    r.device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .unwrap();
    let error = pollster::block_on(scope.pop());
    assert!(error.is_none(), "validation error after resize: {error:?}");
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_mirror_gone_keeps_nothing_of_its_scene() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = renderer(&instance);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 200.0,
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let kept = |r: &Renderer| r.history.mirror_bundles.borrow().len();

    let (mut old, mut w) = (wall(&r), wall(&r));
    r.render_to_texture(&mut old.scene, old.mirror, &camera, &lighting, 1.0);
    assert_eq!(kept(&r), 1);
    picture(&mut r, &mut w, &camera, &lighting);
    assert_eq!(kept(&r), 0, "the next map's picture drops the last map's");

    r.render_to_texture(&mut w.scene, w.mirror, &camera, &lighting, 1.0);
    assert_eq!(kept(&r), 1);
    r.free_texture(&mut w.scene, w.mirror);
    assert_eq!(kept(&r), 0, "a mirror given back drops its own");

    r.render_to_texture(&mut old.scene, old.mirror, &camera, &lighting, 1.0);
    picture(&mut r, &mut old, &camera, &lighting);
    assert!(kept(&r) == 1 && r.history.main_bundles.borrow().is_some());
    r.new_scene();
    assert!(kept(&r) == 0 && r.history.main_bundles.borrow().is_none());
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn cab_bundle_tracks_material_replacement_and_leaving_the_cab() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = renderer(&instance);
    let mut w = wall(&r);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 200.0,
    };
    let mut lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        inside: Some((DVec3::ZERO, 0.0, [2.0, 6.0, 3.0, 0.0, 0.0, 0.0])),
        ..Default::default()
    };
    let m = r.add_material(
        &mut w.scene,
        Some(w.texture),
        AlphaMode::Opaque,
        [1.0; 4],
        true,
    );
    let pane = r.add_instance(
        &mut w.scene,
        w.mesh,
        DVec3::ZERO,
        Mat4::from_translation(Vec3::Y),
        vec![m],
    );
    r.set_ordered(&mut w.scene, pane, true);
    let red = picture(&mut r, &mut w, &camera, &lighting);
    assert!(r.history.main_bundles.borrow().as_ref().unwrap().has_cab());
    assert_eq!(red, picture(&mut r, &mut w, &camera, &lighting));
    apply(&mut r, &mut w, Change::Texture, &camera, &lighting);
    let green = picture(&mut r, &mut w, &camera, &lighting);
    assert_ne!(red, green);
    r.history.main_bundles.borrow_mut().take();
    assert_eq!(green, picture(&mut r, &mut w, &camera, &lighting));
    lighting.inside = None;
    picture(&mut r, &mut w, &camera, &lighting);
    assert!(!r.history.main_bundles.borrow().as_ref().unwrap().has_cab());
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn meshes_with_long_and_short_indices_draw_side_by_side() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = renderer(&instance);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 200.0,
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    // two quads side by side; `skipped` unused vertices ahead of the second
    let mut shot = |skipped: usize| {
        let mut scene = r.new_scene();
        let mut quad = |x: f32, skipped: usize| {
            let n = skipped as u32;
            let mut positions = vec![Vec3::Y * 5.0; skipped];
            positions.extend([
                Vec3::new(x - 1.0, 5.0, -1.0),
                Vec3::new(x + 1.0, 5.0, -1.0),
                Vec3::new(x + 1.0, 5.0, 1.0),
                Vec3::new(x - 1.0, 5.0, 1.0),
            ]);
            let mesh = MeshData {
                normals: vec![-Vec3::Y; positions.len()],
                uvs: vec![glam::Vec2::ZERO; positions.len()],
                positions,
                ranges: vec![(0, 3, 0), (3, 3, 0)],
                indices: vec![n, n + 1, n + 2, n, n + 2, n + 3],
                one_sided: false,
            };
            let m = r.add_material(&mut scene, None, AlphaMode::Opaque, [1.0; 4], true);
            let id = r.add_mesh(&mut scene, &mesh);
            r.add_instance(&mut scene, id, DVec3::ZERO, Mat4::IDENTITY, vec![m]);
            scene.meshes[id].index_format
        };
        let formats = [quad(-1.5, 0), quad(1.5, skipped), quad(0.0, 3)];
        let picture = r
            .render_to_image(&mut scene, SIZE, SIZE, &camera, &lighting)
            .unwrap();
        (formats, picture)
    };
    let (short, a) = shot(0);
    let (mixed, b) = shot(70_000);
    let (u16_, u32_) = (wgpu::IndexFormat::Uint16, wgpu::IndexFormat::Uint32);
    assert_eq!((short, mixed), ([u16_; 3], [u16_, u32_, u16_]));
    assert!(a.chunks(4).any(|p| p != &a[..4]) && a == b);
}

/// The window's frames end on a thread of their own (`behind`): what changes between two of
/// them must not reach the frame still being sent.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn frames_ended_beside_the_next_one_show_what_frames_ended_in_turn_show() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 200.0,
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let film = |window: bool| -> Vec<Vec<u8>> {
        let mut r = renderer(&instance);
        let mut w = wall(&r);
        let shots: Vec<_> = CASES
            .iter()
            .map(|&change| {
                apply(&mut r, &mut w, change, &camera, &lighting);
                let shot = r.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("frame"),
                    size: wgpu::Extent3d {
                        width: SIZE,
                        height: SIZE,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let view = shot.create_view(&Default::default());
                if window {
                    r.render_window(&mut w.scene, &view, SIZE, SIZE, &camera, &lighting);
                    assert_eq!(r.end_behind, !gl_backend() && crate::behind::available());
                } else {
                    r.render(&mut w.scene, &view, SIZE, SIZE, &camera, &lighting);
                    assert!(!r.end_behind);
                }
                shot
            })
            .collect();
        shots
            .iter()
            .map(|t| r.read_texture(t, wgpu::TextureAspect::All).unwrap())
            .collect()
    };
    let (beside, in_turn) = (film(true), film(false));
    for ((change, a), b) in CASES.iter().zip(&beside).zip(&in_turn) {
        assert!(
            a == b,
            "{change:?}: the frame ended beside the next one differs"
        );
    }
    assert_ne!(
        in_turn[0],
        in_turn[CASES.len() - 1],
        "the changes should show"
    );
}
