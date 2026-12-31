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

#[test]
fn a_change_of_season_leaves_no_hole_in_the_map() {
    let folder =
        Folder(std::env::temp_dir().join(format!("openomsi-season-reload-{}", std::process::id())));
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
    let world = Arc::new(world);
    let renderer = renderer();
    let mut scene = renderer.new_scene();
    let at = [DVec3::new(150.0, 150.0, 0.0)];
    let mut streamer = tiles::Streamer::new(world.clone(), &at, 1200.0, false, || ());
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
fn a_tree_card_is_another_one_in_the_snow() {
    let summer = upload::tree_key("Tree.TGA", None);
    assert_eq!(summer, upload::tree_key("tree.tga", None));
    assert_ne!(summer, upload::tree_key("tree.tga", Some("WinterSnow")));
}
