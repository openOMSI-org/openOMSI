//! A far tile put up and driven up to, through the upload and the budget a drive uses.
use super::*;

const SIDE: u32 = 1024;

fn blocks(side: u32) -> TextureData {
    let levels = (0..omsi_texture::gpu::mip_count(side, side))
        .map(|l| {
            let n = (side >> l).max(1).div_ceil(4) as usize;
            vec![0x55; n * n * 8]
        })
        .collect();
    TextureData {
        width: side,
        height: side,
        format: omsi_texture::PixelFormat::Bc1,
        levels,
        has_alpha: false,
        gpu_mips: false,
    }
}

/// The same picture as a DXT1 file with its levels, for the worker that reads it again.
fn write_dds(path: &Path, t: &TextureData) {
    let mut h = [0u32; 32];
    h[0] = u32::from_le_bytes(*b"DDS ");
    (h[1], h[2], h[3], h[4]) = (124, 0xA1007, t.height, t.width);
    (h[5], h[7]) = (t.levels[0].len() as u32, t.levels.len() as u32);
    (h[19], h[20], h[21]) = (32, 4, u32::from_le_bytes(*b"DXT1"));
    h[27] = 0x40_1008;
    let mut out: Vec<u8> = h.iter().flat_map(|v| v.to_le_bytes()).collect();
    t.levels.iter().for_each(|l| out.extend_from_slice(l));
    std::fs::write(path, out).unwrap();
}

/// A house of one triangle `size` metres large, with its picture.
fn write_house(fixture: &Fixture, size: f32) -> TextureData {
    std::fs::write(
        fixture.0.join("house.sco"),
        "[friendlyname]\nHouse\n[mesh]\nhouse.x\n",
    )
    .unwrap();
    let mesh = format!(
        r#"xof 0303txt 0032
        Mesh house {{
            3; 0;0;2;, {size};0;2;, 0;{size};2;;
            1; 3;0,1,2;;
            MeshTextureCoords {{3;0;0;,1;0;,0;1;;}}
            MeshMaterialList {{1;1;0;; Material {{1;1;1;1;;0;0;0;0;;0;0;0;; TextureFilename {{"House.dds";}} }}}}
        }}"#
    );
    std::fs::write(fixture.0.join("house.x"), mesh).unwrap();
    let picture = blocks(SIDE);
    write_dds(&fixture.0.join("House.dds"), &picture);
    picture
}

struct Drive {
    _fixture: Fixture,
    world: World,
    renderer: Renderer,
    scene: Scene,
    path: PathBuf,
}

impl Drive {
    /// Tile (4, 0) with one object `size` metres large, put up from `away` metres.
    fn new(size: f32, away: f64) -> Self {
        let (fixture, world) = Fixture::world();
        let picture = write_house(&fixture, size);
        let object = world.object_type("house.sco").unwrap();
        let renderer = renderer();
        let mut scene = renderer.new_scene();
        world.set_texture_budget(500_000_000);
        world.set_texture_memory_saver(false);
        let found = omsi_texture::find_texture("House.dds", &[fixture.0.as_path()]).unwrap();
        let mut upload = world.begin_upload(prepared(object, found.clone(), picture));
        world.hold_far_textures(&mut upload, away);
        while !world.upload_step(&renderer, &mut scene, &mut upload, None) {}
        while !world.place_step(&renderer, &mut scene, &mut upload, None) {}
        world.commit_upload(upload, &mut LoadStats::default());
        Self {
            _fixture: fixture,
            world,
            renderer,
            scene,
            path: found,
        }
    }

    fn side(&self) -> u32 {
        let id = self.world.gpu.lock().textures[&self.path].id;
        self.scene.texture_size_of(id).unwrap().0
    }

    /// The budget's look and the upgrades of a few frames, a second later, from `x`.
    fn look(&mut self, x: f64) {
        self.world.budget_checked.lock().far = FarLook::default();
        self.look_on(x);
    }

    /// The same, where it had looked before.
    fn look_on(&mut self, x: f64) {
        let before = std::time::Instant::now() - std::time::Duration::from_secs(2);
        if let Some(at) = &mut self.world.budget_checked.lock().far.at {
            *at = before;
        }
        let centers = [DVec3::new(x, 150.0, 0.0)];
        self.world
            .update_texture_budget(&self.renderer, &mut self.scene, &centers, true);
        self.world
            .apply_texture_upgrades(&self.renderer, &mut self.scene, None);
        let t = std::time::Instant::now();
        while !self.world.upgrades_pending.lock().is_empty() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.world
                .apply_texture_upgrades(&self.renderer, &mut self.scene, None);
        }
    }
}

fn prepared(object: Arc<ObjectType>, path: PathBuf, picture: TextureData) -> Prepared {
    Prepared {
        tx: 4,
        ty: 0,
        terrain: None,
        steep: None,
        paint_masks: Vec::new(),
        paint: Vec::new(),
        water: None,
        ground_splines: Vec::new(),
        splines: Vec::new(),
        objects: vec![PlacedObject {
            ot: object,
            pos: DVec3::new(1350.0, 150.0, 0.0),
            xf: Mat4::IDENTITY,
            lamp: None,
            map_id: 1,
            key: 1,
            controller: None,
            strings: Vec::new(),
            warped: None,
            var_parent: None,
            parked: false,
            editable: false,
            script: None,
            layer: Default::default(),
        }],
        trees: Vec::new(),
        origin: DVec3::new(1200.0, 0.0, 0.0),
        light_map: None,
        cut: None,
        images: Arc::new(HashMap::from_iter([(path, Arc::new(picture))])),
    }
}

#[test]
fn a_textures_cfg_is_read_before_its_object_goes_up() {
    let (fixture, world) = Fixture::world();
    let picture = write_house(&fixture, 12.0);
    let cfg = fixture.0.join("House.cfg");
    std::fs::write(&cfg, "[terrainmapping]\n").unwrap();
    let object = world.object_type("house.sco").unwrap();
    let dirs = world.object_texture_dirs(&object);
    let dirs: Vec<&Path> = dirs.iter().map(|d| d.as_path()).collect();
    world.decode_wanted_textures(&mut [prepared(object, fixture.0.join("House.dds"), picture)]);
    std::fs::remove_file(&cfg).unwrap();
    assert!(world.textures.cfg("House.dds", &dirs).terrain_mapping);
}

/// Tile (4, 0) is 1050 m from x = 150 and 300 m from x = 900.
#[test]
fn a_far_houses_texture_goes_up_light_and_is_whole_again_before_the_bus_is_there() {
    let mut d = Drive::new(12.0, 1050.0);
    assert_eq!(d.side(), 256);
    let bytes = d.renderer.texture_bytes(&d.scene);
    // the budget leaves it alone while it is far, however often it looks
    d.look(150.0);
    d.look(200.0);
    assert_eq!(d.side(), 256);
    assert_eq!(d.renderer.texture_bytes(&d.scene), bytes);
    d.look(900.0);
    assert_eq!(d.side(), SIDE);
    assert_eq!(
        d.world.gpu.lock().textures[&d.path].far,
        FarHold::No,
        "nothing left to bring back"
    );
}

/// The lasting blur of #3888: the card's count over its bound, so that no room ever shows.
/// From 150 m to 400 m it waits for room, nearer it does not.
#[test]
fn a_held_texture_comes_back_beside_the_bus_on_a_full_card_too() {
    let mut d = Drive::new(12.0, 1050.0);
    d.world.set_texture_budget(1);
    d.world.set_video_memory_limit(1);
    d.look(900.0);
    assert_eq!(d.side(), 256);
    d.look(1100.0);
    assert_eq!(d.side(), SIDE);
    // the card has room again
    let mut d = Drive::new(12.0, 1050.0);
    d.world.set_video_memory_limit(1);
    d.look(900.0);
    assert_eq!(d.side(), 256);
    d.world.set_video_memory_limit(0);
    d.look(900.0);
    assert_eq!(d.side(), SIDE);
}

/// A whole texture 300 m away: only a full card takes from it.
#[test]
fn a_full_card_takes_from_a_hundred_and_fifty_metres_on() {
    let mut d = Drive::new(12.0, 300.0);
    d.look(900.0);
    assert_eq!(d.side(), SIDE);
    d.world.set_video_memory_limit(1);
    d.look(1100.0);
    assert_eq!(d.side(), SIDE, "100 m");
    d.look(900.0);
    assert_eq!(d.side(), 256, "300 m");
}

#[test]
fn near_tiles_and_large_things_keep_every_level() {
    assert_eq!(Drive::new(12.0, 300.0).side(), SIDE, "a near tile");
    assert_eq!(Drive::new(400.0, 1050.0).side(), SIDE, "a backdrop");
    // 85 m across: 512 texels would be six a metre
    assert_eq!(Drive::new(60.0, 1050.0).side(), SIDE, "a hall");
}

/// The rule itself: at most two levels, no side under 256, eight texels a metre.
#[test]
fn only_levels_nobody_sees_from_there_are_left_out() {
    assert_eq!(unseen_levels(&blocks(2048), 10.0), 2);
    assert_eq!(unseen_levels(&blocks(2048), 100.0), 1);
    assert_eq!(unseen_levels(&blocks(2048), 200.0), 0);
    assert_eq!(unseen_levels(&blocks(512), 1.0), 1);
    assert_eq!(unseen_levels(&blocks(256), 1.0), 0);
    assert_eq!(unseen_levels(&blocks(2048), f32::INFINITY), 0);
    assert_eq!(unseen_levels(&data(1024), 1.0), 0, "one level only");
}

/// A texture no placed tile uses (its tile still going up) waits, but not for good.
#[test]
fn a_held_texture_nobody_claims_comes_back() {
    let mut d = Drive::new(12.0, 1050.0);
    d.world.tile_state.lock().clear();
    d.look(150.0);
    assert_eq!(d.side(), 256);
    let long_ago = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(11))
        .unwrap();
    d.world.gpu.lock().textures.get_mut(&d.path).unwrap().far = FarHold::Held(long_ago);
    d.look(150.0);
    assert_eq!(d.side(), SIDE);
}

/// A zoom shows a house 1050 m away as from 217 m, on the side the camera looks to.
#[test]
fn a_zoomed_camera_sees_far_houses_whole() {
    let mut d = Drive::new(12.0, 1050.0);
    let east = Some(((1.0, 0.0), 60.0));
    d.world.set_camera_view(east);
    d.look(150.0);
    assert_eq!(d.side(), 256);
    d.world.set_camera_view(Some(((-1.0, 0.0), 8.0)));
    d.look_on(150.0);
    assert_eq!(d.side(), 256, "nobody looks there");
    d.world.set_camera_view(Some(((1.0, 0.0), 8.0)));
    d.look_on(150.0);
    assert_eq!(d.side(), SIDE);
    // it stays while the camera is held on it, and is let go of after
    let long_ago = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(21))
        .unwrap();
    let wait = |d: &Drive| {
        d.world.gpu.lock().textures.get_mut(&d.path).unwrap().away = Some(long_ago);
    };
    wait(&d);
    d.look(150.0);
    assert_eq!(d.side(), SIDE);
    d.world.set_camera_view(east);
    wait(&d);
    d.look(150.0);
    assert_eq!(d.side(), 256);
}

/// Driven past and left behind: whole at first, lighter after a while, whole on the way back.
#[test]
fn a_texture_the_bus_left_behind_is_let_go_of_and_comes_back() {
    let mut d = Drive::new(12.0, 300.0);
    let whole = d.renderer.texture_bytes(&d.scene);
    let since = |d: &Drive| d.world.gpu.lock().textures[&d.path].away;
    d.look(150.0);
    assert_eq!(d.side(), SIDE, "not at once");
    assert!(since(&d).is_some());
    // near again before the time is up: it starts anew
    d.look(900.0);
    assert!(since(&d).is_none());
    d.look(150.0);
    let long_ago = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(21))
        .unwrap();
    d.world.gpu.lock().textures.get_mut(&d.path).unwrap().away = Some(long_ago);
    d.look(150.0);
    assert_eq!(d.side(), 256);
    assert!(d.renderer.texture_bytes(&d.scene) < whole);
    d.look(150.0);
    assert_eq!(d.side(), 256);
    d.look(900.0);
    assert_eq!(d.side(), SIDE);
}

/// Held back textures are most of a map's: the budget's whole look at them all once a second
/// took 6 ms of a frame for nothing.
#[test]
fn a_held_texture_is_no_work_for_the_budget_until_it_is_due() {
    let mut d = Drive::new(12.0, 1050.0);
    let work =
        |d: &Drive| texture_budget_snapshot(&d.world.gpu.lock(), std::time::Instant::now(), None).1;
    d.look(150.0);
    assert!(!work(&d));
    // a tile farther off uses the same house: the nearest one says when it is due
    let house = d.world.tile_state.lock()[&(4, 0)].gpu.types.clone();
    for x in [-9, 9, 12] {
        let mut tiles = d.world.tile_state.lock();
        tiles.entry((x, 0)).or_default().gpu.types = house.clone();
    }
    let centers = [DVec3::new(900.0, 150.0, 0.0)];
    d.world.budget_checked.lock().far = FarLook::default();
    d.world
        .tend_far_textures(&d.renderer, &mut d.scene, &centers);
    assert!(work(&d));
    d.look(900.0);
    assert_eq!(d.side(), SIDE);
}
