use super::*;
use std::time::{Duration, Instant};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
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

/// The tiles whose ground is drawn.
fn drawn(scene: &Scene) -> hashbrown::HashSet<(i32, i32)> {
    scene
        .instances
        .iter()
        .filter(|i| i.visible && i.render_phase == RenderPhase::Terrain)
        .map(|i| tiles::tile_of(&(i.origin + DVec3::new(1.0, 1.0, 0.0))))
        .collect()
}

/// A map of twelve empty tiles.
fn small_map(name: &str) -> (Folder, Arc<World>, Vec<(i32, i32)>) {
    let folder =
        Folder(std::env::temp_dir().join(format!("openomsi-{name}-{}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    let mut global = "[name]\nSeason\n".to_string();
    let all: Vec<(i32, i32)> = (0..4).flat_map(|x| (0..3).map(move |y| (x, y))).collect();
    for (x, y) in &all {
        global += &format!("[map]\n{x}\n{y}\ntile_{x}_{y}.map\n");
        std::fs::write(
            folder.0.join(format!("tile_{x}_{y}.map")),
            "[version]\n14\n",
        )
        .unwrap();
    }
    std::fs::write(folder.0.join("global.cfg"), global).unwrap();
    let world = World::open(&folder.0, &folder.0.join("global.cfg"), 20261101).unwrap();
    (folder, Arc::new(world), all)
}

#[test]
fn a_change_of_season_leaves_no_hole_in_the_map() {
    let (_folder, world, all) = small_map("season-reload");
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let at = [DVec3::new(150.0, 150.0, 0.0)];
    let mut streamer = tiles::Streamer::new(world.clone(), &at, 1200.0, false, 2, || ());
    let mut run = |streamer: &mut tiles::Streamer, until: usize, whole: bool| {
        let began = Instant::now();
        while streamer.loaded_total < until {
            streamer.update(&renderer, &mut scene, &at, Duration::from_millis(5), None);
            if whole {
                assert_eq!(drawn(&scene).len(), all.len(), "a tile is not drawn");
            }
            assert!(began.elapsed() < Duration::from_secs(60), "never loaded");
            std::thread::sleep(Duration::from_millis(1));
        }
        drawn(&scene).len()
    };
    assert_eq!(run(&mut streamer, all.len(), false), all.len());
    streamer.reload(None);
    assert_eq!(run(&mut streamer, all.len() * 2, true), all.len());
    assert_eq!(streamer.unloaded_total, all.len());
    let ground = |s: &Scene| {
        let shown = s.instances.iter().filter(|i| i.visible);
        shown
            .filter(|i| i.render_phase == RenderPhase::Terrain)
            .count()
    };
    assert_eq!(ground(&scene), all.len(), "the old tiles are still drawn");
}

#[test]
fn a_tile_whose_loader_never_started_goes_once_out_of_view() {
    let (_folder, world, all) = small_map("season-unread");
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let near = [DVec3::new(150.0, 150.0, 0.0)];
    let mut streamer = tiles::Streamer::new(world.clone(), &near, 1200.0, false, 2, || ());
    let mut run = |at: &[DVec3], done: &dyn Fn(&tiles::Streamer) -> bool| {
        let began = Instant::now();
        while !done(&streamer) {
            streamer.update(&renderer, &mut scene, at, Duration::from_millis(5), None);
            assert!(began.elapsed() < Duration::from_secs(60), "never done");
            std::thread::sleep(Duration::from_millis(1));
        }
        drawn(&scene).len()
    };
    assert_eq!(run(&near, &|s| s.loaded_total == all.len()), all.len());
    world.retire_tile((0, 0), None);
    let far = [DVec3::new(60_000.0, 60_000.0, 0.0)];
    let left = run(&far, &|_| {
        world.loaded_tiles().is_empty() && world.leaving.lock().is_empty()
    });
    assert_eq!(left, 0, "the old tile is still drawn");
}

#[test]
fn a_tree_card_is_another_one_in_the_snow() {
    let summer = upload::tree_key("Tree.TGA", None);
    assert_eq!(summer, upload::tree_key("tree.tga", None));
    assert_ne!(summer, upload::tree_key("tree.tga", Some("WinterSnow")));
}

#[test]
fn a_tile_being_read_again_keeps_its_lamps_and_its_light_map() {
    let folder =
        Folder(std::env::temp_dir().join(format!("openomsi-season-lamps-{}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join("global.cfg"), "[name]\nSeason\n").unwrap();
    let world = World::open(&folder.0, &folder.0.join("global.cfg"), 20261101).unwrap();
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let key = (0, 0);
    let tile = |instance| TileState {
        night_slots: vec![(instance, 0, 0, 0)],
        ..Default::default()
    };
    world.tile_state.lock().insert(key, tile(1));
    let map = Arc::new(Image::solid([9; 4]));
    world.light_maps.lock().insert(key, map);
    let lit = || {
        world.refresh_tile_lists();
        let night = world.night_slots.lock();
        night.iter().map(|n| n.0).collect::<Vec<_>>()
    };
    world.retire_tile(key, None);
    assert_eq!(lit(), [1]);
    assert!(world.light_maps.lock().contains_key(&key));
    // the loader has read the new one, nothing of it is drawn yet
    world.tile_state.lock().insert(key, tile(2));
    assert_eq!(lit(), [1]);
    world.release_leaving(&renderer, &mut scene, key);
    assert_eq!(lit(), [2]);
    assert!(world.light_maps.lock().contains_key(&key));
    // a tile whose new self never came
    world.retire_tile(key, None);
    world.release_leaving(&renderer, &mut scene, key);
    assert!(lit().is_empty() && !world.light_maps.lock().contains_key(&key));
}
