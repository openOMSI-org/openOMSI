use super::*;

struct Fixture(PathBuf);

impl Fixture {
    fn world() -> (Self, World) {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "openomsi-texture-budget-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("global.cfg"),
            "[name]\nTexture budget regression\n",
        )
        .unwrap();
        let world = World::open(&path, &path.join("global.cfg"), 20261101).unwrap();
        (Self(path), world)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let (Ok(path), Ok(root)) = (self.0.canonicalize(), std::env::temp_dir().canonicalize()) {
            if path.starts_with(&root) && path != root {
                let _ = std::fs::remove_dir_all(path);
            }
        }
    }
}

fn renderer() -> Renderer {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        omsi_render::RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            ..Default::default()
        },
    ))
    .unwrap()
}

fn data(side: u32) -> TextureData {
    TextureData::from_image(Image {
        width: side,
        height: side,
        rgba: [200, 40, 20, 255].repeat((side * side) as usize),
        has_alpha: false,
    })
}

fn scenery(
    world: &World,
    renderer: &Renderer,
    scene: &mut Scene,
    name: &str,
    tile: (i32, i32),
) -> (PathBuf, TextureId) {
    let path = world.root.join(name);
    let picture = data(1024);
    let id = renderer.add_texture_data(scene, &picture);
    world
        .gpu
        .lock()
        .textures
        .insert(path.clone(), TexEntry::uploaded(id, &picture, scene));
    world
        .tile_state
        .lock()
        .entry(tile)
        .or_default()
        .gpu
        .shared_textures
        .push(path.clone());
    (path, id)
}

#[test]
fn texture_budget_shrinks_far_scenery_before_near_scenery() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (_, near) = scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    let (_, far) = scenery(&world, &renderer, &mut scene, "far.png", (4, 0));
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(8_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(near), Some((1024, 1024)));
    assert_eq!(scene.texture_size_of(far), Some((512, 512)));
    assert!(world.gpu.lock().wants_restore.is_empty());
    world.set_texture_budget(500_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(near), Some((256, 256)));
    assert!(scene.texture_bytes_of(far) > 0);
    assert!(renderer.texture_bytes(&scene) <= 500_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert!(world.gpu.lock().wants_restore.is_empty());
}

#[test]
fn with_the_memory_saver_off_only_a_full_card_takes_from_the_far_scenery() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (near_path, near) = scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    let (far_path, far) = scenery(&world, &renderer, &mut scene, "far.png", (4, 0));
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(500_000);
    world.set_texture_memory_saver(false);
    assert_eq!(
        world.update_texture_budget(&renderer, &mut scene, &centers, true),
        0,
        "the texture budget alone takes nothing"
    );
    assert!(world.textures_over_budget());
    // (the card is looked at in steps of 32 MiB)
    renderer.add_texture_data(&mut scene, &data(4096));
    world.set_video_memory_limit(1);
    assert_eq!(
        world.update_texture_budget(&renderer, &mut scene, &centers, true),
        1
    );
    assert_eq!(scene.texture_size_of(near), Some((1024, 1024)));
    assert_eq!(scene.texture_size_of(far), Some((256, 256)));

    // the player drives to the far one: it goes back whole although the card is still full
    let there = [DVec3::new(4.5 * tile_size(), 150.0, 0.0)];
    world.update_texture_budget(&renderer, &mut scene, &there, true);
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![far_path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((far_path, Arc::new(data(1024)), None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(far), Some((1024, 1024)));
    assert!(scene.texture_size_of(near).is_some_and(|(w, _)| w < 1024));

    // room again: what stayed far comes back too
    world.set_video_memory_limit(0);
    world.update_texture_budget(&renderer, &mut scene, &there, true);
    assert_eq!(world.gpu.lock().wants_restore, vec![near_path]);
}

#[test]
fn with_the_memory_saver_off_a_full_card_spares_the_vehicles_nearby() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let mesh = renderer.add_mesh(&mut scene, &Default::default());
    let mut vehicle = |name: &str, x: f64| {
        let path = world.root.join(name);
        let id = renderer.add_texture_data(&mut scene, &data(4096));
        world.vehicle_textures.lock().insert(path.clone(), (id, 1));
        let m = renderer.add_material(&mut scene, Some(id), AlphaMode::Opaque, [1.0; 4], false);
        let at = DVec3::new(x, 0.0, 0.0);
        let i = renderer.add_instance(&mut scene, mesh, at, Mat4::IDENTITY, vec![m]);
        (path, id, i)
    };
    let (_, near, _) = vehicle("near-bus.png", 100.0);
    let (path, far, instance) = vehicle("far-bus.png", 400.0);
    let centers = [DVec3::ZERO];
    world.set_texture_budget(100_000_000);
    world.set_video_memory_limit(1);
    world.set_texture_memory_saver(false);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(near), Some((4096, 4096)));
    assert_eq!(scene.texture_size_of(far), Some((2048, 2048)));

    scene.instances[instance].origin.x = 120.0;
    for e in world.gpu.lock().vehicle_restores.values_mut() {
        e.retry_after = std::time::Instant::now();
    }
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((path, Arc::new(data(4096)), None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(far), Some((4096, 4096)));
    assert!(world.gpu.lock().vehicle_restores.is_empty());
}

#[test]
fn turning_the_memory_saver_off_brings_reduced_textures_back_whole() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "far.png", (4, 0));
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(500_000);
    world.set_video_memory_limit(1);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert!(scene.texture_size_of(id).is_some_and(|(w, _)| w < 1024));
    assert!(world.gpu.lock().wants_restore.is_empty());
    world.set_video_memory_limit(0);
    world.set_texture_memory_saver(false);
    assert_eq!(
        world.update_texture_budget(&renderer, &mut scene, &centers, true),
        1
    );
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((path.clone(), Arc::new(data(1024)), None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((1024, 1024)));
    assert_eq!(world.gpu.lock().textures[&path].dropped, 0);
    assert_eq!(
        world.update_texture_budget(&renderer, &mut scene, &centers, true),
        0
    );
}

#[test]
fn a_real_out_of_memory_error_cuts_the_budget_even_with_textures_kept_whole() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (_, far) = scenery(&world, &renderer, &mut scene, "far.png", (4, 0));
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(1_000_000_000);
    world.set_texture_memory_saver(false);
    crate::memory_recovery::cut_after_out_of_memory(&world, 500_000);
    assert_eq!(world.texture_budget_bytes(), 500_000);
    assert!(!world.keeps_textures_whole());
    assert!(world.update_texture_budget(&renderer, &mut scene, &centers, true) > 0);
    assert!(scene.texture_size_of(far).is_some_and(|(w, _)| w < 1024));
}

#[test]
fn with_textures_kept_whole_an_upgrade_without_hard_room_waits() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "half.png", (0, 0));
    let original = Arc::new(data(1024));
    assert!(renderer.drop_top_levels(&mut scene, id, 1));
    world
        .gpu
        .lock()
        .textures
        .get_mut(&path)
        .unwrap()
        .record_upload(&original, &scene);
    world.set_texture_budget(500_000);
    world.set_video_memory_limit(1);
    world.set_texture_memory_saver(false);
    world
        .upgrades_done
        .lock()
        .push((path.clone(), original, None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((512, 512)));
}

#[test]
fn texture_budget_reserves_pending_restores_and_rechecks_finished_work() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (a, first) = scenery(&world, &renderer, &mut scene, "a.png", (1, 0));
    let (b, second) = scenery(&world, &renderer, &mut scene, "b.png", (1, 0));
    let original = Arc::new(data(1024));
    for (path, id) in [(&a, first), (&b, second)] {
        assert!(renderer.drop_top_levels(&mut scene, id, 2));
        world
            .gpu
            .lock()
            .textures
            .get_mut(path)
            .unwrap()
            .record_upload(&original, &scene);
    }
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(8_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    let queued = std::mem::take(&mut world.gpu.lock().wants_restore);
    assert_eq!(queued.len(), 1, "only one full image fits");
    world.upgrades_pending.lock().insert(queued[0].clone());
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert!(
        world.gpu.lock().wants_restore.is_empty(),
        "the same room cannot be spent twice"
    );
    let id = world.gpu.lock().textures[&queued[0]].id;
    world.set_texture_budget(700_000);
    world
        .upgrades_done
        .lock()
        .push((queued[0].clone(), original.clone(), None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((256, 256)));
    assert_eq!(world.gpu.lock().textures[&queued[0]].dropped, 2);
    world.set_texture_budget(100_000_000);
    world
        .upgrades_done
        .lock()
        .push((queued[0].clone(), original, None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((1024, 1024)));
    assert_eq!(world.gpu.lock().textures[&queued[0]].dropped, 0);
}

#[test]
fn texture_budget_recovers_a_placeholder_without_room_for_the_full_source() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "lost.png", (1, 0));
    let original = Arc::new(data(1024));
    renderer.free_texture(&mut scene, id);
    world
        .gpu
        .lock()
        .textures
        .get_mut(&path)
        .unwrap()
        .record_upload(&original, &scene);
    world.set_texture_budget(1_000_000);
    world.update_texture_budget(
        &renderer,
        &mut scene,
        &[DVec3::new(150.0, 150.0, 0.0)],
        true,
    );
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((path.clone(), original, None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert!(scene.texture_bytes_of(id) > 0);
    assert_eq!(scene.texture_size_of(id), Some((256, 256)));
    assert_eq!(world.gpu.lock().textures[&path].dropped, 2);
}

#[test]
fn texture_restore_headroom_accounts_for_the_rest_of_the_card() {
    let card = omsi_render::GpuMemory {
        textures: 100,
        meshes: 200,
        other: 600,
        budget: Some(1000),
        measured: true,
    };
    assert_eq!(texture_restore_room(1000, 100, 0, card), 0);
    assert_eq!(texture_restore_room(1000, 100, 700, card), 0);
    let free = omsi_render::GpuMemory {
        textures: 100,
        ..Default::default()
    };
    assert_eq!(texture_restore_room(1000, 100, 0, free), 750);
    assert_eq!(card_restore_room(0, free), u64::MAX);
    assert_eq!(budget_level_drop(4096, 13, 256, 1000, 999), 4);
    assert_eq!(budget_level_drop(256, 9, 256, 1000, 999), 0);
}

#[test]
fn a_fleet_texture_gives_way_down_to_1024_pixels() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let picture = TextureData::from_image(Image {
        width: 2048,
        height: 128,
        rgba: [200, 40, 20, 255].repeat(2048 * 128),
        has_alpha: false,
    });
    let id = renderer.add_texture_data(&mut scene, &picture);
    world
        .vehicle_textures
        .lock()
        .insert(world.root.join("fleet.png"), (id, 1));
    let centers = [DVec3::ZERO];
    world.set_texture_budget(50_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(id), Some((1024, 64)));
    world.set_texture_budget(1);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(id), Some((1024, 64)));
}

#[test]
fn a_failed_restore_waits_then_retries_even_when_the_camera_is_still() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "retry.png", (0, 0));
    assert!(renderer.drop_top_levels(&mut scene, id, 2));
    {
        let mut gpu = world.gpu.lock();
        let entry = gpu.textures.get_mut(&path).unwrap();
        entry.record_upload(&data(1024), &scene);
        entry.retry_after = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
    }
    world.set_texture_budget(100_000_000);
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    assert_eq!(
        world.update_texture_budget(&renderer, &mut scene, &centers, true),
        0
    );
    assert!(world.gpu.lock().wants_restore.is_empty());
    world
        .gpu
        .lock()
        .textures
        .get_mut(&path)
        .unwrap()
        .retry_after = Some(std::time::Instant::now());
    world.budget_checked.lock().checked = None;
    assert_eq!(
        world.update_texture_budget(&renderer, &mut scene, &centers, false),
        1
    );
    assert_eq!(world.gpu.lock().wants_restore, vec![path]);
}

#[test]
fn an_idle_look_is_kept_until_something_changes() {
    let mut m = BudgetMemo::default();
    let c = [DVec3::new(10.0, 20.0, 5.0)];
    let limit = 1000;
    assert!(!m.unchanged(1, 900, limit, 0, &c), "nothing remembered yet");
    m.remember(1, 900, limit, 0, &c, true);
    assert!(m.unchanged(1, 900, limit, 0, &c));
    // a little way on, or up a hill: the same distances for the budget's purposes
    assert!(m.unchanged(1, 900, limit, 0, &[DVec3::new(30.0, 20.0, 50.0)]));
    assert!(
        !m.unchanged(1, 900, limit, 0, &[DVec3::new(40.0, 20.0, 5.0)]),
        "moved 30 m"
    );
    assert!(!m.unchanged(2, 900, limit, 0, &c), "the tiles changed");
    assert!(
        !m.unchanged(1, 900, limit, 0, &[c[0], c[0]]),
        "another center"
    );
    // a texture compressed meanwhile: a little less or more, still nothing to do
    assert!(m.unchanged(1, 895, limit, 0, &c));
    assert!(m.unchanged(1, 990, limit, 0, &c));
    assert!(!m.unchanged(1, 1001, limit, 0, &c), "over the budget");
    assert!(
        !m.unchanged(1, 900, 600, 0, &c),
        "a lower budget must run even while standing still"
    );
    assert!(
        !m.unchanged(1, 880, limit, 0, &c),
        "room for a texture to come back"
    );
    assert!(m.unchanged(1, 900, limit, 64 << 20, &c));
    assert!(
        !m.unchanged(1, 900, limit, 100 << 20, &c),
        "the card has room again"
    );
    m.remember(1, 900, limit, 0, &c, false);
    assert!(
        !m.unchanged(1, 900, limit, 0, &c),
        "a look that did something looks again"
    );
}

#[test]
fn near_scenery_comes_back_at_once_while_the_card_has_room() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    let original = Arc::new(data(1024));
    assert!(renderer.drop_top_levels(&mut scene, id, 2));
    world
        .gpu
        .lock()
        .textures
        .get_mut(&path)
        .unwrap()
        .record_upload(&original, &scene);
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(400_000);
    world.set_video_memory_limit(1);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert!(world.gpu.lock().wants_restore.is_empty());
    world.set_video_memory_limit(0);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((path.clone(), original, None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((1024, 1024)));
    assert_eq!(world.gpu.lock().textures[&path].dropped, 0);
}

#[test]
fn all_the_scenery_round_a_player_put_down_there_comes_back_in_the_next_frames() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (_, id) = scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    for i in 0..60 {
        let held = TexEntry {
            dropped: 2,
            far: FarHold::Due,
            ..whole(id)
        };
        let path = PathBuf::from(format!("{i}.dds"));
        world.gpu.lock().textures.insert(path, held);
    }
    world.set_texture_budget(4_000_000_000);
    world.set_texture_memory_saver(false);
    let here = [DVec3::new(150.0, 150.0, 0.0)];
    world.update_texture_budget(&renderer, &mut scene, &here, true);
    for queued in [24, 24, 12] {
        // (not looked through again before the workers have taken them)
        for _ in 0..2 {
            assert_eq!(world.gpu.lock().wants_restore.len(), queued);
            world.update_texture_budget(&renderer, &mut scene, &here, false);
        }
        let taken = std::mem::take(&mut world.gpu.lock().wants_restore);
        world.upgrades_pending.lock().extend(taken);
        world.update_texture_budget(&renderer, &mut scene, &here, false);
    }
    assert!(world.gpu.lock().wants_restore.is_empty());
    assert!(!world.budget_checked.lock().near_left);
}

#[test]
fn a_retry_due_before_the_last_look_lets_the_budget_rest() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "far.png", (10, 0));
    assert!(renderer.drop_top_levels(&mut scene, id, 2));
    let ago = |s| {
        std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(s))
            .unwrap()
    };
    {
        let mut gpu = world.gpu.lock();
        let e = gpu.textures.get_mut(&path).unwrap();
        e.record_upload(&data(1024), &scene);
        e.retry_after = Some(ago(10));
    }
    world.set_texture_budget(100_000_000);
    let here = [DVec3::new(150.0, 150.0, 0.0)];
    let moved = [DVec3::new(160.0, 150.0, 0.0)];
    world.update_texture_budget(&renderer, &mut scene, &here, true);
    world.budget_checked.lock().checked = Some(ago(2));
    world.update_texture_budget(&renderer, &mut scene, &moved, false);
    assert_eq!(world.budget_checked.lock().centers, here.to_vec());
    world
        .gpu
        .lock()
        .textures
        .get_mut(&path)
        .unwrap()
        .retry_after = Some(ago(1));
    world.budget_checked.lock().checked = Some(ago(2));
    world.update_texture_budget(&renderer, &mut scene, &moved, false);
    assert_eq!(world.budget_checked.lock().centers, moved.to_vec());
}

#[test]
fn player_textures_keep_full_detail_while_ai_keeps_1024_floor() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let picture = data(2048);
    let player = renderer.add_texture_data(&mut scene, &picture);
    let ai = renderer.add_texture_data(&mut scene, &picture);
    let path = world.root.join("player.png");
    let ai_path = world.root.join("ai.png");
    world
        .vehicle_textures
        .lock()
        .insert(path.clone(), (player, 2));
    world
        .vehicle_textures
        .lock()
        .insert(ai_path.clone(), (ai, 1));
    world.player_textures.lock().insert(path.clone());
    world.set_texture_budget(1);
    for _ in 0..3 {
        world.update_texture_budget(&renderer, &mut scene, &[DVec3::ZERO], true);
    }
    assert_eq!(scene.texture_size_of(player), Some((2048, 2048)));
    assert_eq!(scene.texture_size_of(ai), Some((1024, 1024)));
    assert!(renderer.drop_top_levels(&mut scene, player, 1));
    let picture = Arc::new(picture);
    world.upgrades_done.lock().extend([
        (path.clone(), picture.clone(), None),
        (ai_path, picture.clone(), None),
    ]);
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(player), Some((2048, 2048)));
    assert_eq!(scene.texture_size_of(ai), Some((1024, 1024)));

    // Full player detail must not bypass the actual card allocation limit.
    assert!(renderer.drop_top_levels(&mut scene, player, 1));
    world.set_video_memory_limit(renderer.gpu_memory(&scene).total() + 1);
    world.upgrades_done.lock().push((path, picture, None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(player), Some((1024, 1024)));
}

fn video_limit_with_room_for(renderer: &Renderer, scene: &Scene, bytes: u64) -> u64 {
    let card = renderer.gpu_memory(scene);
    let limit = card.total() + bytes + (1 << 20);
    assert!(card_restore_room(limit, card) < bytes);
    limit
}

#[test]
fn only_a_card_past_its_hard_bound_takes_from_near_scenery() {
    const MIB: u64 = 1 << 20;
    let card = |total: u64, budget| omsi_render::GpuMemory {
        other: total * MIB,
        budget,
        measured: true,
        ..Default::default()
    };
    let budget = Some(8000 * MIB);
    assert_eq!(
        card_hard_over(card(7600, budget), 0, 400 * MIB, 32 * MIB),
        0
    );
    assert_eq!(
        card_hard_over(card(8100, budget), 0, 900 * MIB, 32 * MIB),
        96 * MIB
    );
    assert_eq!(
        card_hard_over(card(8100, None), 0, 900 * MIB, 32 * MIB),
        900 * MIB
    );
    assert_eq!(
        card_hard_over(card(7600, budget), 4000 * MIB, 3600 * MIB, 32 * MIB),
        3584 * MIB
    );
}

#[test]
fn near_scenery_comes_back_while_it_fits_under_the_card_bound() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    let original = Arc::new(data(1024));
    assert!(renderer.drop_top_levels(&mut scene, id, 2));
    world
        .gpu
        .lock()
        .textures
        .get_mut(&path)
        .unwrap()
        .record_upload(&original, &scene);
    let cost = texture_restore_cost(&world.gpu.lock().textures[&path]);
    world.set_texture_budget(100_000_000);
    world.set_video_memory_limit(video_limit_with_room_for(&renderer, &scene, cost));
    world.update_texture_budget(
        &renderer,
        &mut scene,
        &[DVec3::new(150.0, 150.0, 0.0)],
        true,
    );
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((path.clone(), original, None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((1024, 1024)));
}

#[test]
fn near_scenery_squeezed_over_the_texture_budget_comes_back_once_it_fits() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(500_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(id), Some((256, 256)));
    assert!(world.gpu.lock().textures[&path].squeezed);
    let cost = texture_restore_cost(&world.gpu.lock().textures[&path]);
    world.set_texture_budget(100_000_000);
    world.set_video_memory_limit(video_limit_with_room_for(&renderer, &scene, cost));
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((path.clone(), Arc::new(data(1024)), None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((1024, 1024)));
    assert!(!world.gpu.lock().textures[&path].squeezed);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(id), Some((1024, 1024)));
    assert!(world.gpu.lock().wants_restore.is_empty());
}
/// Road and building textures squeezed to 256 px while a map's first tiles took the budget
/// came back only into room under 85 % of it - which a budget kept full by the far tiles
/// never has: the far textures are made smaller only while the budget is over, so they kept
/// their detail and the ones in front of the bus stayed blurred for the rest of the drive
/// (#4002). The far ones give way for them now.
#[test]
fn far_scenery_gives_way_for_near_scenery_squeezed_while_the_budget_stays_full() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let ts = tile_size();
    let centers = [DVec3::new(ts - 10.0, ts / 2.0, 0.0)];
    // the bus's own tile and the one beside it, both near; one far away
    let (_, spike) = scenery(&world, &renderer, &mut scene, "spike.png", (0, 0));
    let (road, road_id) = scenery(&world, &renderer, &mut scene, "road.png", (1, 0));
    let (_, far) = scenery(&world, &renderer, &mut scene, "far.png", (8, 0));
    world.set_texture_budget(7_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(road_id), Some((256, 256)));
    assert!(world.gpu.lock().textures[&road].squeezed);
    // the first tile's texture goes, and two far tiles come in, whole
    {
        let mut gpu = world.gpu.lock();
        gpu.textures.retain(|_, e| e.id != spike && e.id != far);
    }
    renderer.free_texture(&mut scene, spike);
    renderer.free_texture(&mut scene, far);
    world.tile_state.lock().remove(&(8, 0));
    let (_, far1) = scenery(&world, &renderer, &mut scene, "far1.png", (8, 0));
    let (_, far2) = scenery(&world, &renderer, &mut scene, "far2.png", (9, 0));
    for _ in 0..3 {
        world.update_texture_budget(&renderer, &mut scene, &centers, true);
        let restores = std::mem::take(&mut world.gpu.lock().wants_restore);
        for p in restores {
            world
                .upgrades_done
                .lock()
                .push((p, Arc::new(data(1024)), None));
        }
        world.apply_texture_upgrades(&renderer, &mut scene, None);
    }
    assert_eq!(scene.texture_size_of(road_id), Some((1024, 1024)));
    let far_bytes = scene.texture_bytes_of(far1) + scene.texture_bytes_of(far2);
    assert!(
        far_bytes < scene.texture_bytes_of(road_id),
        "the far ones gave way"
    );
    assert!(renderer.texture_bytes(&scene) <= 7_000_000);
}

#[test]
fn a_squeezed_restore_cut_short_by_a_fuller_budget_stays_squeezed() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(500_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    world.set_texture_budget(100_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world.set_texture_budget(2_000_000);
    world
        .upgrades_done
        .lock()
        .push((path.clone(), Arc::new(data(1024)), None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((512, 512)));
    assert!(world.gpu.lock().textures[&path].squeezed);
}

/// The fleet lets go of the vehicle sets nobody draws sooner while the textures are over
/// their budget (`textures_over_budget`, as the budget's last look found it).
#[test]
fn over_budget_is_what_the_last_look_found() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    assert!(!world.textures_over_budget(), "no look yet");
    world.set_texture_budget(100_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert!(!world.textures_over_budget());
    // (one near 1024 picture, which the budget does not take from: still over)
    world.set_texture_budget(100_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert!(world.textures_over_budget());
}

#[test]
fn a_budgeted_upgrade_does_not_allocate_the_same_or_a_smaller_picture() {
    let old = data(512);
    assert!(!texture_upgrade_worthwhile(
        (512, 512),
        old.gpu_bytes(),
        &data(256),
    ));
    assert!(!texture_upgrade_worthwhile(
        (512, 512),
        old.gpu_bytes(),
        &old,
    ));
    assert!(texture_upgrade_worthwhile(
        (512, 512),
        old.gpu_bytes(),
        &data(1024),
    ));
    assert!(texture_upgrade_worthwhile(
        (512, 512),
        old.gpu_bytes() * 2,
        &old,
    ));
}

#[test]
fn texture_upgrade_backpressure_preserves_requests_and_serves_both_queues() {
    let mut regular = (0..40)
        .map(|i| PathBuf::from(format!("regular-{i}")))
        .collect::<Vec<_>>();
    let mut freetex = vec![PathBuf::from("free")];
    let mut restores = (0..40)
        .map(|i| PathBuf::from(format!("restore-{i}")))
        .collect::<Vec<_>>();
    let (batch, selected_restores) =
        texture_upgrade_batch(&mut regular, &mut freetex, &mut restores, 0);
    assert!(batch.is_empty() && selected_restores.is_empty());
    let (batch, selected_restores) =
        texture_upgrade_batch(&mut regular, &mut freetex, &mut restores, 32);
    assert_eq!(batch.len(), 32);
    assert_eq!(selected_restores.len(), 16);
    assert_eq!(regular.len() + freetex.len() + restores.len(), 49);
    let (batch, _) = texture_upgrade_batch(&mut regular, &mut freetex, &mut restores, 64);
    assert_eq!(batch.len(), 49);
    assert!(regular.is_empty() && freetex.is_empty() && restores.is_empty());
}

#[test]
fn near_texture_queues_restore_when_the_full_texture_would_not_fit() {
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let original = data(1024);
    let id = renderer.add_texture_data(&mut scene, &original);
    let mut entry = TexEntry::uploaded(id, &original, &scene);
    assert!(renderer.drop_top_levels(&mut scene, id, 2));
    entry.record_upload(&original, &scene);
    assert_eq!(entry.dropped, 2);

    let bytes = entry.bytes;
    let room = bytes * 4 + 4096;
    assert!(room < entry.full_bytes);

    let path = PathBuf::from("near-cached.dds");
    let entries = vec![(2.0, path.clone())];
    let pending = hashbrown::HashSet::new();
    let mut gpu = GpuCache::default();
    gpu.textures.insert(path.clone(), entry);
    let now = std::time::Instant::now();
    assert_eq!(
        queue_near_restores(
            &mut gpu,
            &pending,
            &entries,
            150.0,
            (bytes * 4 + 4095, u64::MAX),
            now,
        ),
        (0, true),
        "a new allocation must fit before attempting even a partial restore",
    );
    assert_eq!(gpu.textures[&path].retry_after, None);
    assert_eq!(
        queue_near_restores(&mut gpu, &pending, &entries, 150.0, (room, u64::MAX), now).0,
        1,
        "a partial restore may be queued as soon as capacity returns",
    );
    assert_eq!(gpu.wants_restore, [path.clone()]);
    assert!(gpu.textures[&path].near_restore);
}

#[test]
fn emergency_squeezed_near_texture_needs_budget_for_an_intermediate_mip() {
    let path = PathBuf::from("squeezed.dds");
    let mut gpu = GpuCache::default();
    gpu.textures.insert(
        path.clone(),
        TexEntry {
            id: 0,
            alpha: false,
            users: 1,
            texels: 1024 * 1024,
            bytes: 350_000,
            full_bytes: 5_500_000,
            format: omsi_texture::PixelFormat::Rgba8,
            dropped: 2,
            retry_after: None,
            tries: Default::default(),
            squeezed: true,
            near_restore: false,
            far: FarHold::No,
            away: None,
        },
    );
    let entries = [(0.0, path.clone())];
    let pending = hashbrown::HashSet::new();
    let next = 350_000 * 4 + 4096;
    assert_eq!(
        queue_near_restores(
            &mut gpu,
            &pending,
            &entries,
            150.0,
            (next, next - 350_000 - 1),
            std::time::Instant::now(),
        ),
        (0, true),
        "squeezed textures must still obey their own texture budget",
    );
    assert_eq!(
        queue_near_restores(
            &mut gpu,
            &pending,
            &entries,
            150.0,
            (next, next - 350_000),
            std::time::Instant::now(),
        )
        .0,
        1,
    );
}

#[test]
fn blocked_near_restores_recheck_small_changes_in_card_room() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "near.png", (0, 0));
    assert!(renderer.drop_top_levels(&mut scene, id, 2));
    let full_bytes = {
        let mut gpu = world.gpu.lock();
        let entry = gpu.textures.get_mut(&path).unwrap();
        entry.record_upload(&data(1024), &scene);
        entry.full_bytes
    };
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    let total = renderer.gpu_memory(&scene).total();
    world.set_texture_budget(400_000);
    world.set_video_memory_limit(total + 1);
    let before_scan = std::time::Instant::now();
    assert_eq!(
        world.update_texture_budget(&renderer, &mut scene, &centers, true),
        0
    );
    {
        let mut memo = world.budget_checked.lock();
        let deadline = memo
            .near_retry_at
            .expect("blocked restore must schedule a scan");
        assert!(deadline >= before_scan + std::time::Duration::from_secs(2));
        let now = std::time::Instant::now();
        memo.checked = Some(now - std::time::Duration::from_secs(3));
        memo.near_retry_at = Some(now);
    }
    world.set_video_memory_limit(total + full_bytes);
    assert_eq!(
        world.update_texture_budget(&renderer, &mut scene, &centers, false),
        1
    );
    assert_eq!(world.gpu.lock().wants_restore, [path]);
}

#[test]
fn temporary_half_size_upload_is_retried_when_the_full_source_does_not_fit() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "temporary.png", (0, 0));
    assert!(renderer.drop_top_levels(&mut scene, id, 1));
    world
        .gpu
        .lock()
        .textures
        .insert(path.clone(), TexEntry::uploaded(id, &data(512), &scene));
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(2_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    world
        .upgrades_done
        .lock()
        .push((path.clone(), Arc::new(data(1024)), None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((512, 512)));
    {
        let mut gpu = world.gpu.lock();
        let e = gpu.textures.get_mut(&path).unwrap();
        assert_eq!(e.dropped, 1);
        assert!(e.retry_after.is_some());
        e.retry_after = Some(std::time::Instant::now());
    }
    world.set_texture_budget(100_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((path.clone(), Arc::new(data(1024)), None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((1024, 1024)));
    assert_eq!(world.gpu.lock().textures[&path].dropped, 0);
}

#[test]
fn reduced_vehicle_texture_recovers_without_respawning() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let path = world.root.join("vehicle.png");
    let original = Arc::new(data(2048));
    let id = renderer.add_texture_data(&mut scene, &original);
    world.vehicle_textures.lock().insert(path.clone(), (id, 1));
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    world.set_texture_budget(8_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(scene.texture_size_of(id), Some((1024, 1024)));
    {
        let mut gpu = world.gpu.lock();
        let e = gpu.vehicle_restores.get_mut(&path).unwrap();
        assert_eq!(e.size, (2048, 2048));
        e.retry_after = std::time::Instant::now();
    }
    world.set_texture_budget(100_000_000);
    world.update_texture_budget(&renderer, &mut scene, &centers, true);
    assert_eq!(
        std::mem::take(&mut world.gpu.lock().wants_restore),
        vec![path.clone()]
    );
    world
        .upgrades_done
        .lock()
        .push((path.clone(), original, None));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert_eq!(scene.texture_size_of(id), Some((2048, 2048)));
    assert!(!world.gpu.lock().vehicle_restores.contains_key(&path));
}

/// A restore that fails is parked after `MAX_RESTORE_FAILURES` failures in a row; one that
/// only waits for room backs off the same way but is never parked for it, so a card under
/// steady pressure does not give up the detail of what it will have room for later.
#[test]
fn failures_park_a_restore_and_waiting_for_room_does_not() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let reduced = |name: &str, scene: &mut Scene| {
        let (path, id) = scenery(&world, &renderer, scene, name, (0, 0));
        assert!(renderer.drop_top_levels(scene, id, 1));
        world
            .gpu
            .lock()
            .textures
            .get_mut(&path)
            .unwrap()
            .record_upload(&data(1024), scene);
        path
    };
    let failing = reduced("retry-limit.png", &mut scene);
    let waiting = reduced("no-room.png", &mut scene);
    let rooms = (1 << 30, 1 << 30);
    for count in 1..=MAX_RESTORE_FAILURES {
        world.defer_texture_restore(&failing, RestoreMiss::Failed, rooms);
        let gpu = world.gpu.lock();
        let e = &gpu.textures[&failing];
        assert_eq!(e.tries.failures, count);
        assert_eq!(e.retry_after.is_some(), count < MAX_RESTORE_FAILURES);
        assert_eq!(e.tries.parked(), count == MAX_RESTORE_FAILURES);
    }
    for _ in 0..3 * MAX_RESTORE_FAILURES {
        world.defer_texture_restore(&waiting, RestoreMiss::Wait, rooms);
    }
    {
        let gpu = world.gpu.lock();
        let e = &gpu.textures[&waiting];
        assert!(!e.tries.parked());
        let wait = e.retry_after.unwrap() - std::time::Instant::now();
        assert!(
            wait <= restore_backoff(u8::MAX) && wait > restore_backoff(4),
            "{wait:?}"
        );
    }
    let waits: Vec<u64> = (1..=6).map(|n| restore_backoff(n).as_secs()).collect();
    assert_eq!(waits, [5, 10, 20, 40, 60, 60]);
    let mut gpu = world.gpu.lock();
    assert_eq!(
        queue_near_restores(
            &mut gpu,
            &hashbrown::HashSet::new(),
            &[(0.0, failing)],
            150.0,
            (u64::MAX, u64::MAX),
            std::time::Instant::now(),
        )
        .0,
        0
    );
}

#[test]
fn failed_restore_decode_clears_in_flight_state_and_keeps_retry() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "retry.png", (0, 0));
    assert!(renderer.drop_top_levels(&mut scene, id, 1));
    {
        let mut gpu = world.gpu.lock();
        let e = gpu.textures.get_mut(&path).unwrap();
        e.record_upload(&data(1024), &scene);
        e.near_restore = true;
    }
    world.upgrades_pending.lock().insert(path.clone());
    world.upgrades_done.lock().push((
        path.clone(),
        Arc::new(TextureData {
            width: 0,
            height: 0,
            format: omsi_texture::PixelFormat::Rgba8,
            levels: Vec::new(),
            has_alpha: false,
            gpu_mips: false,
        }),
        None,
    ));
    world.apply_texture_upgrades(&renderer, &mut scene, None);
    assert!(!world.upgrades_pending.lock().contains(&path));
    let gpu = world.gpu.lock();
    assert!(!gpu.textures[&path].near_restore);
    assert!(gpu.textures[&path].retry_after.is_some());
    assert_eq!(scene.texture_size_of(id), Some((512, 512)));
}

#[test]
fn releasing_a_vehicle_texture_removes_its_queued_restore() {
    let mut gpu = GpuCache::default();
    let path = PathBuf::from("vehicle.png");
    gpu.track_vehicle_restore(&path, 0, (2048, 2048), 20_000_000);
    gpu.wants_restore.push(path.clone());
    gpu.forget_vehicle_restore(&path);
    assert!(!gpu.vehicle_restores.contains_key(&path));
    assert!(gpu.wants_restore.is_empty());
}

#[test]
fn a_parked_restore_comes_back_when_room_grows_from_where_it_parked() {
    let mib = |n: u64| n << 20;
    let mut tries = RestoreTries::default();
    for _ in 0..MAX_RESTORE_FAILURES {
        tries.missed(RestoreMiss::Failed, (mib(100), mib(100)));
    }
    assert!(tries.parked());
    assert_eq!(tries.parked_at, (mib(100), mib(100)));
    // less than a step over where it parked, either room: still parked
    assert!(!tries.unpark((mib(100) + ROOM_STEP - 1, mib(40))));
    assert!(!tries.unpark((mib(10), mib(100) + ROOM_STEP - 1)));
    // a step in the texture budget's room is enough
    assert!(tries.unpark((mib(10), mib(100) + ROOM_STEP)));
    assert!(!tries.parked() && tries.failures == 0 && tries.waits == 0);
    for _ in 0..MAX_RESTORE_FAILURES {
        tries.missed(RestoreMiss::Failed, (u64::MAX, mib(100)));
    }
    assert!(!tries.unpark((u64::MAX, mib(100))));
    assert!(tries.unpark((u64::MAX, mib(100) + ROOM_STEP)));
    let mut gpu = GpuCache::default();
    let path = PathBuf::from("parked.png");
    gpu.track_vehicle_restore(&path, 0, (2048, 2048), 20_000_000);
    let now = std::time::Instant::now();
    let e = gpu.vehicle_restores.get_mut(&path).unwrap();
    for _ in 0..MAX_RESTORE_FAILURES {
        e.tries.missed(RestoreMiss::Failed, (mib(100), mib(100)));
    }
    assert!(
        !unpark_restores(&mut gpu, false, (u64::MAX, u64::MAX), now),
        "none known parked"
    );
    assert!(!unpark_restores(&mut gpu, true, (mib(100), mib(100)), now));
    assert!(unpark_restores(
        &mut gpu,
        true,
        (mib(100) + ROOM_STEP, 0),
        now
    ));
    let e = &gpu.vehicle_restores[&path];
    assert!(!e.tries.parked() && e.retry_after <= now);
}

/// Through the whole budget pass, as the game runs it once a second (`BudgetPass::Timed`):
/// a parked near texture is passed by while nothing changes, stays parked when the room
/// grows by less than a step, and is queued again once the texture budget's room has grown
/// by a step - whatever the early exits of the pass and its "unchanged" memo do.
#[test]
fn a_parked_restore_comes_back_through_the_timed_budget_pass() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let (path, id) = scenery(&world, &renderer, &mut scene, "parked-near.png", (0, 0));
    assert!(renderer.drop_top_levels(&mut scene, id, 1));
    world
        .gpu
        .lock()
        .textures
        .get_mut(&path)
        .unwrap()
        .record_upload(&data(1024), &scene);
    let centers = [DVec3::new(150.0, 150.0, 0.0)];
    let budget = 8_000_000;
    world.set_texture_budget(budget);
    let timed = |scene: &mut Scene| {
        // (the timed pass looks once a second: as if a second had gone by)
        world.budget_checked.lock().checked = None;
        world.update_texture_budget(&renderer, scene, &centers, false);
    };
    let texture_room_now = |scene: &Scene| {
        let usage = world
            .gpu
            .lock()
            .textures
            .values()
            .map(|e| e.bytes)
            .sum::<u64>()
            + texture_overdraft(renderer.texture_bytes(scene));
        texture_room(world.texture_budget_bytes(), usage)
    };
    {
        let card = card_restore_room(
            world
                .video_memory_limit
                .load(std::sync::atomic::Ordering::Relaxed),
            renderer.gpu_memory(&scene),
        );
        let rooms = (card, texture_room_now(&scene));
        let mut gpu = world.gpu.lock();
        let e = gpu.textures.get_mut(&path).unwrap();
        for _ in 0..MAX_RESTORE_FAILURES {
            let now = std::time::Instant::now();
            e.retry_after = e.tries.missed(RestoreMiss::Failed, rooms).map(|d| now + d);
        }
        assert!(e.tries.parked() && e.retry_after.is_none());
    }
    let queued = |world: &World| world.gpu.lock().wants_restore.contains(&path);
    timed(&mut scene);
    timed(&mut scene);
    assert!(!queued(&world), "parked: nothing changed");
    assert!(world.gpu.lock().textures[&path].tries.parked());
    world.set_texture_budget(budget + ROOM_STEP / 2);
    timed(&mut scene);
    assert!(!queued(&world), "half a step: still parked");
    assert!(world.gpu.lock().textures[&path].tries.parked());
    // (the room is 85 % of the budget: two steps of budget are more than one of room)
    world.set_texture_budget(budget + 2 * ROOM_STEP);
    timed(&mut scene);
    assert!(
        !world.gpu.lock().textures[&path].tries.parked(),
        "a step: unparked"
    );
    assert!(queued(&world), "and queued in the same pass");
}

#[test]
fn upgrade_uploads_per_frame_follow_the_texture_budget() {
    let mib = |n: u64| n << 20;
    assert_eq!(upgrade_upload_cap(0), mib(64));
    assert_eq!(upgrade_upload_cap(mib(256)), mib(16));
    assert_eq!(upgrade_upload_cap(mib(1024)), mib(32));
    assert_eq!(upgrade_upload_cap(mib(1923)), mib(1923) / 32);
    assert_eq!(upgrade_upload_cap(mib(8192)), mib(64));
}

#[test]
fn a_vehicle_texture_halved_at_load_waits_for_its_upgrade_not_a_restore() {
    let mut gpu = GpuCache::default();
    let path = PathBuf::from("bus-halved.png");
    gpu.track_vehicle_restore(&path, 0, (2048, 2048), 20_000_000);
    gpu.vehicle_restores.get_mut(&path).unwrap().retry_after = std::time::Instant::now();
    gpu.wants_upgrade.push(path.clone());
    let renderer = renderer();
    let scene = renderer.new_scene();
    let none = hashbrown::HashSet::new();
    let queue = |gpu: &mut GpuCache, pending: &hashbrown::HashSet<PathBuf>| {
        queue_vehicle_restores(
            gpu,
            &scene,
            pending,
            &none,
            (u64::MAX, u64::MAX),
            std::time::Instant::now(),
        )
    };
    assert_eq!(queue(&mut gpu, &none), (0, false));
    assert!(awaiting_upgrade(
        &queued_upgrades(&gpu.wants_upgrade),
        &none,
        &path
    ));
    gpu.wants_upgrade.clear();
    let mut pending = hashbrown::HashSet::new();
    pending.insert(path.clone());
    assert_eq!(queue(&mut gpu, &pending), (0, false));
    // the upgrade has landed without bringing it back: the restore goes on
    assert_eq!(queue(&mut gpu, &none).0, 1);
}

fn whole(id: TextureId) -> TexEntry {
    TexEntry {
        id,
        alpha: false,
        users: 1,
        texels: 1024 * 1024,
        bytes: 5_500_000,
        full_bytes: 5_500_000,
        format: omsi_texture::PixelFormat::Rgba8,
        dropped: 0,
        retry_after: None,
        tries: Default::default(),
        squeezed: false,
        near_restore: false,
        far: FarHold::No,
        away: None,
    }
}

#[test]
fn a_tile_on_its_way_in_ranks_its_textures_by_its_own_distance() {
    let (placed, unplaced) = (PathBuf::from("placed.dds"), PathBuf::from("unplaced.dds"));
    let mut gpu = GpuCache::default();
    gpu.textures.insert(placed.clone(), whole(0));
    gpu.textures.insert(unplaced.clone(), whole(1));
    let mut states = HashMap::new();
    let mut far = TileState::default();
    far.gpu.shared_textures.push(placed.clone());
    states.insert((0, 10), far);
    let bus = [DVec3::new(tile_size() / 2.0, tile_size() / 2.0, 0.0)];
    let rank = |incoming| {
        let (entries, _) = texture_budget_entries(states.iter(), &gpu, &bus, incoming);
        let of = |p: &PathBuf| entries.iter().find(|e| e.1 == *p).unwrap().0;
        (of(&placed), of(&unplaced))
    };
    let (far, unknown) = rank(None);
    assert!(far > 2000.0 && unknown == f64::MAX);
    assert_eq!(rank(Some((0, 0))), (far, 0.0), "the bus stands in it");
    let (_, nearer) = rank(Some((0, 2)));
    assert!(nearer > 0.0 && nearer < far, "{nearer}");
}

#[test]
fn what_is_just_behind_the_camera_is_near_all_the_same() {
    let house = PathBuf::from("house.dds");
    let mut gpu = GpuCache::default();
    gpu.camera_forward = Some((1.0, 0.0));
    let mut states = HashMap::new();
    let mut tile = TileState::default();
    tile.gpu.shared_textures.push(house.clone());
    states.insert((-1, 0), tile);
    gpu.textures.insert(house, whole(0));
    let away = |x: f64| {
        let at = [DVec3::new(x, 150.0, 0.0)];
        texture_budget_entries(states.iter(), &gpu, &at, None).0[0].0
    };
    assert_eq!(away(100.0), 100.0, "seen in the mirrors");
    assert_eq!(away(200.0), 1000.0, "behind and far");
}

#[path = "far_texture_tests.rs"]
mod far_texture_tests;

#[test]
fn the_chosen_view_distance_is_there_from_the_start() {
    let (_fixture, mut world) = Fixture::world();
    let row = |x: i32| (-5..=5).map(move |y| (x, y));
    for (x, y) in (-5..=5).flat_map(row) {
        let file = format!("tile_{x}_{y}.map");
        std::fs::write(world.map_dir.join(&file), "").unwrap();
        world.global.tiles.push(omsi_map::MapTileRef {
            x,
            y,
            file,
            ..Default::default()
        });
    }
    let world = Arc::new(world);
    let streamer = |distance, least, tiles| {
        let at = [DVec3::new(150.0, 150.0, 0.0)];
        let start = tiles::start_neighbours(tiles);
        tiles::Streamer::new(world.clone(), &at, distance, least, start, || ())
    };
    let waits = |s: &tiles::Streamer| s.initial_progress().unwrap().1;
    let start = |distance, least, tiles| {
        let s = streamer(distance, least, tiles);
        (s.neighbours(), waits(&s))
    };
    assert_eq!(
        start(1200.0, false, 0),
        (3, 25),
        "the third ring comes in the drive"
    );
    assert_eq!(start(2500.0, false, 0), (7, 25));
    assert_eq!(start(600.0, false, 0), (2, 25));
    assert_eq!(start(300.0, false, 0), (1, 9));
    assert_eq!(start(1200.0, true, 0), (1, 9));

    assert_eq!(start(1200.0, false, 49), (3, 49));
    assert_eq!(start(2500.0, false, 81), (7, 81));
    assert_eq!(start(1200.0, false, 225), (3, 49), "no more than the view");
    assert_eq!(start(1200.0, true, 225), (1, 9));

    let mut s = streamer(1200.0, false, 49);
    s.shorten_start(Some(0.1));
    assert_eq!(waits(&s), 49);
    s.shorten_start(Some(0.9));
    assert_eq!(waits(&s), 25, "a nearly full card ends the wait");

    let load = |xs: std::ops::RangeInclusive<i32>| {
        for key in xs.flat_map(|x| (-3..=3).map(move |y| (x, y))) {
            world.tile_state.lock().entry(key).or_default();
        }
    };
    load(-3..=0);
    let mut s = streamer(1200.0, false, 49);
    s.shorten_start(Some(0.9));
    assert_eq!(s.initial_progress(), Some((15, 25)), "those loaded count");
    load(1..=2);
    let mut s = streamer(1200.0, false, 49);
    s.shorten_start(Some(0.9));
    assert_eq!(s.initial_progress(), None, "all there: the drive starts");
}

#[test]
fn the_tiles_kept_beyond_the_square_give_way_at_the_limit() {
    let (_fixture, world) = Fixture::world();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    // (more than one centre can leave: several did)
    for key in (-5..=5).flat_map(|x| (-5..=5).map(move |y| (x, y))) {
        world.tile_state.lock().entry(key).or_default();
    }
    let world = Arc::new(world);
    let at = [DVec3::new(150.0, 150.0, 0.0)];
    let mut s = tiles::Streamer::new(world.clone(), &at, 1200.0, false, 2, || ());
    let budget = std::time::Duration::from_secs(60);
    s.update(&renderer, &mut scene, &at, budget, None);
    let left = world.loaded_tiles();
    assert_eq!(left.len(), tiles::most_kept(3));
    let square = left.iter().filter(|t| t.0.abs() <= 3 && t.1.abs() <= 3);
    assert_eq!(square.count(), 49);
}
