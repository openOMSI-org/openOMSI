//! Artificial road and scenery fixtures.
use super::*;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        // A counter besides the clock: the clock ticks in microseconds on macOS, and two
        // tests running side by side made the same folder in the same tick, wrote over each
        // other's files and deleted them under each other.
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "openomsi-crossing-field-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// .x coordinates are x across, z up, y along. Use separate stations so the
// uncovered entrance remains flat rather than interpolating a distant field lift.
fn strip(stations: &[(f32, f32)]) -> String {
    let vertices: Vec<_> = stations
        .iter()
        .flat_map(|&(y, z)| [-3.0, 3.0].map(|x| format!("{x};{z};{y};")))
        .collect();
    let faces: Vec<_> = (0..stations.len() - 1)
        .flat_map(|i| {
            let a = 2 * i;
            [
                format!("3;{a},{},{a_plus};", a + 2, a_plus = a + 1),
                format!("3;{},{},{};", a + 1, a + 2, a + 3),
            ]
        })
        .collect();
    format!(
        "xof 0303txt 0032\nMesh strip {{\n{};\n{};\n{};\n{};\n}}\n",
        vertices.len(),
        vertices.join(",\n"),
        faces.len(),
        faces.join(",\n")
    )
}

fn solid_bmp(red: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(2, 2, image::Rgb([red, 0, 0]))
        .write_to(&mut out, image::ImageFormat::Bmp)
        .unwrap();
    out.into_inner()
}

#[test]
fn only_scenery_that_can_switch_levels_loads_the_distant_meshes() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nDetail levels\n");
    fixture.write("near.x", &strip(&[(0.0, 0.0), (1.0, 0.1), (2.0, 0.0)]));
    fixture.write("far.x", &strip(&[(0.0, 0.0), (2.0, 0.0)]));
    let model = "[LOD]\n0.2\n[mesh]\nnear.x\n[LOD]\n0\n[mesh]\nfar.x\n";
    fixture.write("road.cfg", &format!("[rendertype]\nsurface\n{model}"));
    fixture.write("road.sco", "[model]\nroad.cfg\n");
    fixture.write("pole.sco", "[model]\nroad.cfg\n[rendertype]\n3\n");
    fixture.write("ground.sco", &format!("[surface]\n{model}"));
    fixture.write(
        "sign.sco",
        &model.replace("near.x", "near.x\n[visible]\non\n1"),
    );
    fixture.write("house.sco", model);
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    for name in [
        "ground.sco",
        "road.sco",
        "sign.sco",
        "pole.sco",
        "house.sco",
    ] {
        let ty = world.object_type(name).unwrap();
        assert_eq!(ty.meshes.len(), 1, "{name}");
        assert_eq!(ty.meshes[0].0.indices.len(), 12, "{name}");
        // Model metadata, including lights listed after a lower level, must survive.
        assert_eq!(ty.model.lods.len(), 2, "{name}");
        if matches!(name, "pole.sco" | "house.sco") {
            assert_eq!(ty.lower_lods.len(), 1, "{name}");
            assert_eq!(ty.lower_lods[0].1[0].0.indices.len(), 6, "{name}");
        } else {
            assert!(ty.lower_lods.is_empty(), "{name}");
        }
    }
}

/// A one-material strip whose texture decides the `[surface]` id the tyres read.
fn strip_with_surface(stations: &[(f32, f32)], texture: &str) -> String {
    let vertices: Vec<_> = stations
        .iter()
        .flat_map(|&(y, z)| [-3.0, 3.0].map(|x| format!("{x};{z};{y};")))
        .collect();
    let faces: Vec<_> = (0..stations.len() - 1)
        .flat_map(|i| {
            let a = 2 * i;
            [
                format!("3;{a},{},{a_plus};", a + 2, a_plus = a + 1),
                format!("3;{},{},{};", a + 1, a + 2, a + 3),
            ]
        })
        .collect();
    let indices = vec!["0"; faces.len()].join(",");
    format!(
        "xof 0303txt 0032\nMesh strip {{\n{};\n{};\n{};\n{};\nMeshMaterialList {{\n1;\n{};\n{};;\nMaterial {{\n1;1;1;1;; 1; 0;0;0;; 0;0;0;;\nTextureFilename {{ \"{texture}\"; }}\n}}\n}}\n}}\n",
        vertices.len(),
        vertices.join(",\n"),
        faces.len(),
        faces.join(",\n"),
        faces.len(),
        indices
    )
}

fn staged(path: PathBuf, ot: Arc<ObjectType>, pose: Pose) -> StagedTile {
    StagedTile {
        tx: 0,
        ty: 0,
        origin: DVec3::ZERO,
        path,
        base_terrain: Terrain::flat(),
        align: Vec::new(),
        hole_rims: Vec::new(),
        water: None,
        bakes_light_map: false,
        splines: Vec::new(),
        meshes: Mutex::new(Some(Vec::new())),
        drive: Vec::new(),
        lanes: Mutex::new(Vec::new()),
        street_points: Vec::new(),
        sound_lines: Vec::new(),
        objects: vec![StagedObject {
            ot,
            id: 1,
            place: Placement::Pose(pose),
            rules: Vec::new(),
            extra: Vec::new(),
            lamp_parent: None,
            parked: false,
            map_object: true,
            detail: 0,
            instance: 0,
            key: 1,
        }],
        anchors: Vec::new(),
        counts: LoadStats::default(),
        resolved: std::sync::OnceLock::new(),
    }
}

fn ground_covers(p: &Prepared, x: f32, y: f32) -> bool {
    let mesh = p.terrain.as_ref().unwrap();
    let mut faces = omsi_geometry::DriveGrid::default();
    for t in mesh.indices.chunks_exact(3) {
        faces.push_ground([t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]));
    }
    faces.build(tile_size() as f32);
    faces.probe(x, y, f32::MAX).below.is_some()
}

#[test]
fn aligned_ditch_preparation_keeps_a_solid_floor_without_an_alpha_hole() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nAligned ditch\n[map]\n0\n0\ntile_0_0.map\n",
    );
    fixture.write("ditch.sli", "[heightprofile]\n2.92\n5.35\n0.10\n0.04\n[texture]\ngras1.bmp\n[profile]\n0\n[profilepnt]\n2.92\n0.10\n0.7\n0.167\n[profilepnt]\n4.23\n-0.47\n0.7\n0.167\n[profilepnt]\n5.35\n0.04\n0.2\n0.167\n");
    for flag in [
        "[spline_terrain_align]".to_string(),
        "[spline_terrain_align_2]\n4".to_string(),
    ] {
        fixture.write("tile_0_0.map", &format!("[version]\n14\n[spline]\n0\nditch.sli\n1\n0\n0\n40\n0\n40\n0\n20\n0\n0\n0\n0\n0\n0\n0\n0\n\n{flag}\n"));
        let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
        let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
        assert_eq!(prepared.len(), 1);
        let p = &prepared[0];
        assert!(
            !p.splines.is_empty(),
            "the fixture spline must actually be loaded"
        );
        assert!(
            p.cut.is_none(),
            "an aligned ditch must not punch a raster hole in its solid backing"
        );
        assert!(
            ground_covers(p, 44.0, 50.0),
            "the shoulders are ground geometry"
        );
        // Inject a fitting error at the production result handler. The original
        // outline must still cut the saved ground, including a neighboring tile.
        let cache = world.staged.lock();
        let q = cache.get(&(0, 0)).unwrap();
        assert!(!q.hole_rims.is_empty());
        for (key, origin) in [
            ((0, 0), DVec3::ZERO),
            ((0, 1), DVec3::new(0.0, tile_size(), 0.0)),
        ] {
            let mut ts = TileSurface::new(64);
            let mut rims = Vec::new();
            let fallback = crate::cut_terrain::finish_spline_fit(
                Err("injected triangulation error"),
                &q.base_terrain,
                &mut ts,
                &mut rims,
                &[q],
                key,
                origin,
            );
            assert_eq!(
                fallback.positions,
                build_terrain_mesh(&q.base_terrain).positions
            );
            assert_eq!(rims.len(), q.hole_rims.len());
            assert_eq!(rims[0][0], q.hole_rims[0].0[0] - origin);
            if key == (0, 0) {
                assert!(
                    ts.cut_at(44.23, 50.0, 0.0, 0.03),
                    "failure must retain the original ditch hole"
                );
            }
        }
        drop(cache);
        let terrain = p.terrain.as_ref().unwrap();
        assert!(field_height(terrain, 44.23, 50.0).unwrap() < -0.47);
        for y in [39.5, 39.75, 40.0, 50.0, 60.0, 60.25, 60.5] {
            assert!(
                field_height(terrain, 44.23, y).is_some(),
                "the extended end cannot expose the sky"
            );
        }
    }
}

#[test]
fn aligned_ditch_shoulder_does_not_cover_the_adjacent_road() {
    check_adjacent_asphalt(true);
}

#[test]
fn aligned_ditch_shoulder_respects_asphalt_without_vehicle_paths() {
    check_adjacent_asphalt(false);
}

fn check_adjacent_asphalt(has_vehicle_paths: bool) {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nDitch next to road\n[map]\n0\n0\ntile_0_0.map\n",
    );
    fixture.write("ditch.sli", "[heightprofile]\n2.92\n5.35\n0.10\n0.04\n[texture]\ngras1.bmp\n[profile]\n0\n[profilepnt]\n2.92\n0.10\n0.7\n0.167\n[profilepnt]\n4.23\n-0.47\n0.7\n0.167\n[profilepnt]\n5.35\n0.04\n0.2\n0.167\n");
    let mut asphalt = "[heightprofile]\n-3\n2.92\n0\n0\n[texture]\nasphalt.bmp\n[profile]\n0\n[profilepnt]\n-3\n0\n0\n1\n[profilepnt]\n2.92\n0\n1\n1\n".to_string();
    if has_vehicle_paths {
        asphalt.push_str("[path]\n0\n0\n0\n3\n0\n");
    }
    fixture.write("road.sli", &asphalt);
    let mut tile = "[version]\n14\n".to_string();
    for (id, file, z, flag) in [
        (1, "ditch.sli", 0.18, "[spline_terrain_align_2]\n4\n"),
        (2, "road.sli", 0.03, ""),
    ] {
        tile.push_str(&format!("[spline]\n0\n{file}\n{id}\n0\n0\n40\n{z}\n40\n0\n20\n0\n0\n0\n0\n0\n0\n0\n0\n\n{flag}\n"));
    }
    fixture.write("tile_0_0.map", &tile);
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    assert_eq!(prepared.len(), 1);
    let p = &prepared[0];
    assert!(
        p.cut.is_none(),
        "road protection must not create an alpha hole"
    );
    let terrain = p.terrain.as_ref().unwrap();
    for y in [40.1, 45.0, 50.0, 55.0, 59.9] {
        for x in [41.0, 42.0, 42.8, 42.91] {
            assert!(
                field_height(terrain, x, y).unwrap() <= 0.028,
                "the real road surface at 3 cm must remain visible at {x}, {y}"
            );
        }
    }
    assert!(
        field_height(terrain, 44.23, 50.0).unwrap() < -0.29,
        "the ditch floor must remain underneath its graphical profile"
    );
}

#[test]
fn streaming_overlapping_ditches_at_negative_tiles_keeps_the_entire_batch() {
    let fixture = Fixture::new();
    let keys = [(-28, 6), (-29, 6), (-28, 7)];
    let mut global = "[name]\nStreaming ditch regression\n".to_string();
    let mut tiles = Vec::new();
    for (tx, ty) in keys {
        let name = format!("tile_{tx}_{ty}.map");
        global.push_str(&format!("[map]\n{tx}\n{ty}\n{name}\n"));
        let mut tile = "[version]\n14\n".to_string();
        for (i, heading, dx, dy) in [
            (1, 7.123, 0.0, 0.0),
            (2, 7.123, 0.00000317, -0.00000197),
            (3, 24.25, 0.0, 0.0),
        ] {
            tile.push_str(&format!("[spline]\n0\nditch.sli\n{i}\n0\n0\n{}\n0\n{}\n{heading}\n20\n31.319\n0\n0\n0\n0\n0\n0\n0\nmirror\n\n[spline_terrain_align]\n", 39.731 + dx, 40.127 + dy));
        }
        fixture.write(&name, &tile);
        assert_eq!(
            omsi_map::Tile::load(&fixture.0.join(&name))
                .unwrap()
                .splines
                .len(),
            3
        );
        tiles.push((tx, ty, fixture.0.join(name)));
    }
    fixture.write("global.cfg", &global);
    fixture.write("ditch.sli", "[heightprofile]\n2.92\n5.35\n0.10\n0.04\n[texture]\ngras1.bmp\n[profile]\n0\n[profilepnt]\n2.92\n0.10\n0.7\n0.167\n[profilepnt]\n4.23\n-0.47\n0.7\n0.167\n[profilepnt]\n5.35\n0.04\n0.2\n0.167\n");
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&tiles);
    assert_eq!(
        prepared.len(),
        tiles.len(),
        "no tile in the streaming batch may be discarded"
    );
    for p in prepared {
        assert!(
            !p.splines.is_empty(),
            "the three source splines may be merged into a render batch"
        );
        assert!(!p.terrain.as_ref().unwrap().indices.is_empty());
        assert!(p.cut.is_none());
    }
}

#[test]
fn uncovered_crossing_entrance_preserves_render_and_wheel_heights() {
    for field_sign in [-1.0, 1.0] {
        // Also retain an intentional 20 cm step; deformation must not stitch it away.
        for authored_step in [0.0, 0.2] {
            let fixture = Fixture::new();
            fixture.write("global.cfg", "[name]\nArtificial junction\n");
            fixture.write("junction.sco", "[surface]\n[absheight]\n[mesh]\njunction.x\n[crossing_heightdeformation]\nfield.x\n");
            fixture.write(
                "junction.x",
                &strip(&[0.0, 2.0, 4.0, 6.0, 8.0].map(|y| (y, 0.1 + authored_step))),
            );
            fixture.write(
                "field.x",
                &strip(&[(4.0, field_sign * 0.4), (8.0, field_sign * 0.8)]),
            );
            let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
            let ot = world
                .object_type("junction.sco")
                .expect("artificial junction loads");
            let field = ot.deform.as_ref().unwrap();
            assert_eq!(field_height(field, 0.0, 0.0), None);

            for elevation in [0.0, 20.0] {
                for heading in [0.0, 37.0] {
                    fixture.write("tile_0_0.map", &format!(
                        "[version]\n14\n[object]\n0\njunction.sco\n1\n100\n100\n{elevation}\n{heading}\n0\n0\n0\n\n"));
                    let tile = omsi_map::Tile::load(&fixture.0.join("tile_0_0.map")).unwrap();
                    let object = &tile.objects[0];
                    let pose = Pose {
                        pos: DVec3::from(object.pos),
                        rot: object_rotation(omsi_geometry::map_rotation(object.rot)),
                    };
                    let src: HashMap<_, _> = [(
                        (0, 0),
                        Arc::new(staged(fixture.0.join("tile_0_0.map"), ot.clone(), pose)),
                    )]
                    .into_iter()
                    .collect();
                    let warped = world.warp_crossings(&src[&(0, 0)], &src);
                    let mesh = &warped.get(&0).expect("covered stations are deformed")[0];
                    for (before, after) in ot.meshes[0].0.positions.iter().zip(&mesh.positions) {
                        assert_eq!(after.truncate(), before.truncate());
                        let expected = if before.y < 4.0 {
                            before.z
                        } else {
                            before.z + field_sign * before.y * 0.1
                        };
                        assert!(
                            (after.z - expected).abs() < 1e-6,
                            "vertex {before:?}: {after:?}, expected {expected}"
                        );
                        if before.y < 4.0 {
                            assert_eq!(
                                after.z.to_bits(),
                                before.z.to_bits(),
                                "uncovered vertices remain exact"
                            );
                        }
                    }
                    assert!(
                        mesh.normals
                            .iter()
                            .all(|n| n.is_finite() && (n.length() - 1.0).abs() < 1e-5)
                    );

                    let road = omsi_geometry::mesh_from_o3d(
                        &omsi_o3d::xfile::parse_x(strip(&[(-5.0, 0.1), (0.0, 0.1)]).as_bytes())
                            .unwrap(),
                    );
                    let mut surface = TileSurface::new(128);
                    surface.add_drive_mesh(&road, &pose.rot, pose.pos, 0, 0);
                    surface.add_drive_mesh(mesh, &pose.rot, pose.pos, 0, 0);
                    surface.finish();
                    // The production wheel query, across the seam at both tyre tracks.
                    for lateral in [-1.5, 1.5] {
                        let sample = |y| {
                            let p = pose.pos
                                + pose
                                    .rot
                                    .transform_point3(glam::Vec3::new(lateral, y, 0.0))
                                    .as_dvec3();
                            probe_tile(Some(&surface), None, (0, 0), p.x, p.y, elevation + 2.0)
                                .below
                                .unwrap()
                        };
                        let approach = sample(-0.05);
                        let entrance = sample(0.05);
                        assert!((approach - (elevation + 0.1)).abs() < 1e-5);
                        assert!(
                            (entrance - approach - authored_step as f64).abs() < 1e-5,
                            "wheel step {approach} -> {entrance}, authored {authored_step}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_crossing_entirely_outside_its_field_keeps_its_original_mesh() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nArtificial uncovered junction\n");
    fixture.write(
        "junction.sco",
        "[surface]\n[mesh]\njunction.x\n[crossing_heightdeformation]\nfield.x\n",
    );
    fixture.write("junction.x", &strip(&[(0.0, 0.1), (2.0, 0.1)]));
    fixture.write("field.x", &strip(&[(4.0, 0.4), (8.0, 0.8)]));
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let ot = world.object_type("junction.sco").unwrap();
    let src: HashMap<_, _> = [(
        (0, 0),
        Arc::new(staged(
            fixture.0.join("tile_0_0.map"),
            ot.clone(),
            Pose {
                pos: DVec3::new(100.0, 100.0, 20.0),
                rot: Mat4::IDENTITY,
            },
        )),
    )]
    .into_iter()
    .collect();
    assert!(world.warp_crossings(&src[&(0, 0)], &src).is_empty());
    assert!(ot.meshes[0].0.positions.iter().all(|p| p.z == 0.1));
}

#[test]
fn ai_lane_heights_are_independent_of_visual_vertex_coverage() {
    for covered_vertices in [false, true] {
        for field_sign in [-1.0, 0.0, 1.0] {
            let fixture = Fixture::new();
            fixture.write(
                "global.cfg",
                "[name]\nArtificial AI junction\n[map]\n0\n0\ntile_0_0.map\n",
            );
            fixture.write(
                "tile_0_0.map",
                "[version]\n14\n[object]\n0\njunction.sco\n1\n100\n100\n20\n37\n0\n0\n0\n\n",
            );
            fixture.write("junction.sco", "[surface]\n[absheight]\n[mesh]\njunction.x\n[crossing_heightdeformation]\nfield.x\n[path]\n0\n0\n0.1\n0\n0\n10\n0\n0\n0\n3\n0\n0\n");
            // The coarse variant spans the field with triangles but has no vertex
            // inside it. AI path samples at y=4 and y=6 are covered in both variants.
            let stations = if covered_vertices {
                vec![(0.0, 0.1), (4.0, 0.1), (6.0, 0.1), (10.0, 0.1)]
            } else {
                vec![(0.0, 0.1), (10.0, 0.1)]
            };
            fixture.write("junction.x", &strip(&stations));
            fixture.write(
                "field.x",
                &strip(&[(4.0, field_sign * 0.4), (6.0, field_sign * 0.6)]),
            );
            let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
            let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
            assert_eq!(prepared.len(), 1);
            assert_eq!(prepared[0].objects.len(), 1);
            assert_eq!(
                prepared[0].objects[0].warped.is_some(),
                covered_vertices && field_sign != 0.0
            );

            let lanes = world
                .traffic_inbox
                .peek(omsi_sim::world_data::TrafficArrivals::lanes_of);
            assert_eq!(lanes.len(), 1, "the map's artificial [path] is placed");
            let lane = &lanes[0];
            assert_eq!(lane.points.len(), 6);
            let rotation = object_rotation([37.0, 0.0, 0.0]);
            for (i, point) in lane.points.iter().enumerate() {
                let y = i as f32 * 2.0;
                let expected_xy = DVec3::new(100.0, 100.0, 20.0)
                    + rotation
                        .transform_point3(glam::Vec3::new(0.0, y, 0.1))
                        .as_dvec3();
                assert!((point.truncate() - expected_xy.truncate()).length() < 1e-5);
                let offset = if (4.0..=6.0).contains(&y) {
                    field_sign * y * 0.1
                } else {
                    0.0
                };
                assert!(
                    (point.z - (20.1 + offset as f64)).abs() < 1e-5,
                    "covered_vertices={covered_vertices}, field_sign={field_sign}, y={y}: lane height {}",
                    point.z
                );
            }
        }
    }
}

// A scenery backdrop can cover several distant areas in separate meshes. Splitting
// one object into parts must not change the source tiles from which it is visible.
#[test]
fn split_backdrop_keeps_whole_object_visibility_bounds() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nArtificial background\n");
    fixture.write(
        "split.sco",
        "[rendertype]\nsurface\n[absheight]\n[mesh]\nsouth.x\n[mesh]\nnorth.x\n",
    );
    fixture.write(
        "single.sco",
        "[rendertype]\nsurface\n[absheight]\n[mesh]\nwhole.x\n",
    );
    fixture.write("south.x", &strip(&[(-1400.0, 0.0), (-1000.0, 0.0)]));
    fixture.write("north.x", &strip(&[(300.0, 0.2), (1100.0, 0.2)]));
    fixture.write(
        "whole.x",
        &strip(&[(-1400.0, 0.0), (-1000.0, 0.0), (300.0, 0.2), (1100.0, 0.2)]),
    );
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let split = world.object_type("split.sco").unwrap();
    let single = world.object_type("single.sco").unwrap();
    assert_eq!(split.meshes.len(), 2);
    let tile = (-3, 4);
    let ts = tile_size();
    let expected = Some([-4.0 * ts, 3.0 * ts, -1.0 * ts, 6.0 * ts]);
    for heading in [0.0, 37.0, 90.0] {
        let xf = object_rotation([heading, 0.0, 0.0]);
        let pos = DVec3::new(-770.0, 1450.0, 20.0);
        assert_eq!(stand_in_area(&single, &xf, pos, tile), expected);
        assert_eq!(
            stand_in_area(&split, &xf, pos, tile),
            expected,
            "splitting a large backdrop into meshes must preserve its visibility at heading {heading}"
        );
        // Placement scale still controls the footprint, just as for a single mesh.
        let small = xf * Mat4::from_scale(glam::Vec3::splat(0.5));
        assert_eq!(stand_in_area(&split, &small, pos, tile), None);
    }
}

#[test]
fn ordinary_split_object_keeps_full_view_distance() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nArtificial road structure\n");
    fixture.write(
        "road.sco",
        "[surface]\n[absheight]\n[mesh]\nwest.x\n[mesh]\neast.x\n",
    );
    // Even a sizeable road structure remains below the existing whole-object cutoff.
    fixture.write("west.x", &strip(&[(-750.0, 0.1), (0.0, 0.1)]));
    fixture.write("east.x", &strip(&[(0.0, 0.1), (750.0, 0.1)]));
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let road = world.object_type("road.sco").unwrap();
    for heading in [0.0, 37.0, 90.0] {
        assert_eq!(
            stand_in_area(
                &road,
                &object_rotation([heading, 0.0, 0.0]),
                DVec3::ZERO,
                (0, 0)
            ),
            None
        );
    }
}

// A backdrop card can start at its placement and run far out from there (HafenCity's
// `3_BG_niederbaum`, 1.6 km of the far bank of the Elbe). Its materials, drawn without
// the depth test or depth writes, tell it from an ordinary long model of the same size.
#[test]
fn backdrop_card_from_its_origin_is_a_stand_in() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]
Artificial harbour
",
    );
    fixture.write(
        "card.x",
        &strip(&[(0.0, 0.0), (800.0, 30.0), (1600.0, 0.0)]),
    );
    fixture.write(
        "backdrop.sco",
        "[mesh]
card.x
[matl]
harbour.dds
0
[matl_alpha]
2
[matl_noZcheck]
",
    );
    fixture.write(
        "pier.sco",
        "[mesh]
card.x
[matl]
harbour.dds
0
",
    );
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261008).unwrap();
    let backdrop = world.object_type("backdrop.sco").unwrap();
    let pier = world.object_type("pier.sco").unwrap();
    let tile = (-6, -4);
    let ts = tile_size();
    let expected = Some([-7.0 * ts, -5.0 * ts, -4.0 * ts, -2.0 * ts]);
    for heading in [0.0, 37.0, 90.0] {
        let xf = object_rotation([heading, 0.0, 0.0]);
        let pos = DVec3::new(-1515.0, -914.0, 0.0);
        assert_eq!(
            stand_in_area(&backdrop, &xf, pos, tile),
            expected,
            "a backdrop card at heading {heading} keeps to the tiles around its own"
        );
        assert_eq!(
            stand_in_area(&pier, &xf, pos, tile),
            None,
            "an ordinary model of the same size keeps the far view at heading {heading}"
        );
    }
}

#[test]
fn aligned_overhead_only_spline_keeps_saved_ground() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nOverhead regression\n[map]\n0\n0\ntile_0_0.map\n",
    );
    fixture.write("wire.sli", "[texture]\nwire.bmp\n[profile]\n0\n[profilepnt]\n-0.1\n5.5\n0\n1\n[profilepnt]\n0.1\n5.5\n1\n1\n");
    fixture.write("tile_0_0.map", "[version]\n14\n[spline]\n0\nwire.sli\n1\n0\n0\n40\n0\n40\n0\n20\n0\n0\n0\n0\n0\n0\n0\n0\n\n[spline_terrain_align]\n");
    let mut saved = Terrain::flat();
    for y in 0..saved.samples() {
        for x in 0..saved.samples() {
            let i = y * saved.samples() + x;
            saved.heights[i] = x as f32 * 0.013 + y as f32 * 0.021 + (x * y) as f32 * 0.0001;
        }
    }
    std::fs::write(fixture.0.join("tile_0_0.map.terrain"), saved.to_bytes()).unwrap();
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    assert_eq!(prepared.len(), 1);
    let cache = world.staged.lock();
    let staged = cache.get(&(0, 0)).unwrap();
    assert_eq!(staged.splines.len(), 1, "fixture must load a real spline");
    assert!(!staged.align.is_empty(), "fixture must be aligned");
    assert!(!staged.splines[0].cuts_terrain);
    assert!(staged.splines[0].terrain_profile.is_none());
    assert_eq!(
        staged.base_terrain, saved,
        "use the authored, non-flat terrain"
    );
    let expected = build_terrain_mesh(&saved);
    let actual = prepared[0].terrain.as_ref().unwrap();
    assert_eq!(actual.positions, expected.positions);
    assert_eq!(actual.indices, expected.indices);
    assert_eq!(actual.normals, expected.normals);
    assert!(prepared[0].cut.is_none());
}

#[test]
fn aligned_spline_with_its_own_terrain_hole_profile_keeps_the_hole() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nAligned ramp\n[map]\n0\n0\ntile_0_0.map\n",
    );
    fixture.write("ramp.sli", "[texture]\ngras1.bmp\n[profile]\n0\n[profilepnt]\n2.92\n0.10\n0.7\n0.167\n[profilepnt]\n4.23\n-0.47\n0.7\n0.167\n[profilepnt]\n5.35\n0.04\n0.2\n0.167\n[terrainholeprofile]\n[terrainholeprofilepnt]\n-5\n0\n0\n[terrainholeprofilepnt]\n5\n0\n0\n");
    fixture.write("tile_0_0.map", "[version]\n14\n[spline]\n0\nramp.sli\n1\n0\n0\n40\n0\n40\n0\n20\n0\n0\n0\n0\n0\n0\n0\n0\n\n[spline_terrain_align]\n");
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    let p = &prepared[0];
    assert!(!p.splines.is_empty());
    assert!(
        !ground_covers(p, 40.0, 50.0) && ground_covers(p, 48.0, 50.0),
        "a [terrainholeprofile] cuts the ground away, as in Omsi.exe"
    );
}

#[test]
fn aligned_spline_drawn_with_alpha_textures_keeps_its_hole() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nAligned box cut\n[map]\n0\n0\ntile_0_0.map\n",
    );
    fixture.write("boxcut.sli", "[texture]\nwall.bmp\n[matl]\nwall.bmp\n0\n[matl_alpha]\n2\n[profile]\n0\n[profilepnt]\n-4.5\n0.5\n0\n0\n[profilepnt]\n-4.5\n-7\n1\n0\n[profile]\n0\n[profilepnt]\n4.5\n-7\n0\n0\n[profilepnt]\n4.5\n0.5\n1\n0\n[terrainholeprofile]\n[terrainholeprofilepnt]\n-5\n0\n0\n[terrainholeprofilepnt]\n5\n0\n0\n");
    fixture.write("tile_0_0.map", "[version]\n14\n[spline]\n0\nboxcut.sli\n1\n0\n0\n40\n0\n40\n0\n20\n0\n0\n0\n0\n0\n0\n0\n0\n\n[spline_terrain_align]\n");
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    let p = &prepared[0];
    assert!(!p.splines.is_empty());
    assert!(
        !ground_covers(p, 40.0, 50.0) && ground_covers(p, 48.0, 50.0),
        "an aligned box cut drawn with alpha textures still cuts the ground"
    );
}

#[test]
fn a_failed_fit_cuts_holes_only_where_the_ground_covers_the_spline() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nAligned\n[map]\n0\n0\ntile_0_0.map\n");
    fixture.write(
        "ditch.sli",
        "[heightprofile]\n2.92\n5.35\n0.10\n0.04\n[texture]\ngras1.bmp\n[profile]\n0\n\
         [profilepnt]\n2.92\n0.10\n0.7\n0.167\n[profilepnt]\n4.23\n-0.47\n0.7\n0.167\n\
         [profilepnt]\n5.35\n0.04\n0.2\n0.167\n",
    );
    for (height, cut) in [(0.0, true), (1.0, false)] {
        fixture.write(
            "tile_0_0.map",
            &format!(
                "[version]\n14\n[spline]\n0\nditch.sli\n1\n0\n0\n40\n{height}\n40\n0\n20\n\
                 0\n0\n0\n0\n0\n0\n0\n0\n\n[spline_terrain_align_2]\n4\n"
            ),
        );
        let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
        let _ = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
        let cache = world.staged.lock();
        let q = cache.get(&(0, 0)).unwrap();
        assert!(!q.hole_rims.is_empty() && !q.splines.is_empty());
        let mut ts = TileSurface::new(512);
        for sp in &q.splines {
            ts.rasterize(&sp.shape, &glam::Mat4::IDENTITY, q.origin, 0, 0);
        }
        let mut rims = Vec::new();
        let _ = crate::cut_terrain::finish_spline_fit(
            Err("injected"),
            &q.base_terrain,
            &mut ts,
            &mut rims,
            &[q],
            (0, 0),
            DVec3::ZERO,
        );
        assert_eq!(!rims.is_empty(), cut, "spline {height} m over the ground");
    }
}

/// X10 Berlin's `StrSchaden3.sco` has no render mesh: OMSI hides it with `[onlyeditor]` but
/// still drives over its `[collision_mesh]` because it is a `[surface]`. Its cobblestone
/// texture must reach the wheels even though nothing of the object is drawn.
#[test]
fn invisible_surface_object_drives_on_its_collision_mesh() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nInvisible road damage\n[map]\n0\n0\ntile_0_0.map\n",
    );
    fixture.write(
        "damage.sco",
        "[onlyeditor]\n[surface]\n[collision_mesh]\ndamage.x\n",
    );
    fixture.write(
        "damage.x",
        &strip_with_surface(&[(0.0, 0.1), (2.0, 0.1)], "kopfstein.bmp"),
    );
    std::fs::create_dir_all(fixture.0.join("texture")).unwrap();
    let cobblestone = solid_bmp(255);
    std::fs::write(fixture.0.join("texture/kopfstein.bmp"), &cobblestone).unwrap();
    std::fs::write(fixture.0.join("texture/kopfstein.bmp.surf"), &cobblestone).unwrap();
    fixture.write(
        "tile_0_0.map",
        "[version]\n14\n[object]\n0\ndamage.sco\n1\n100\n100\n0\n0\n0\n0\n0\n\n",
    );
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    assert_eq!(prepared.len(), 1);
    assert_eq!(
        world.surface_under(DVec3::new(100.0, 101.0, 0.1)),
        Some(surface_by_name("kopfstein.bmp")),
        "the meshless surface object's cobblestone id reaches the tyre"
    );
    assert!(
        (world.ground_height(100.0, 101.0).unwrap() - 0.1).abs() < 1e-5,
        "the collision mesh becomes the ground the wheels stand on"
    );
}

#[test]
fn editor_only_surface_with_a_render_mesh_stays_hidden() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nEditor-only road damage\n[map]\n0\n0\ntile_0_0.map\n",
    );
    // This one has a render mesh as well as a collision mesh, so it is not a drive-only
    // plate: `[onlyeditor]` must keep it out of the game even though it is a `[surface]`.
    fixture.write(
        "damage.sco",
        "[onlyeditor]\n[surface]\n[mesh]\ndamage.x\n[collision_mesh]\ndamage.x\n",
    );
    fixture.write(
        "damage.x",
        &strip_with_surface(&[(0.0, 0.1), (2.0, 0.1)], "kopfstein.bmp"),
    );
    std::fs::create_dir_all(fixture.0.join("texture")).unwrap();
    let cobblestone = solid_bmp(255);
    std::fs::write(fixture.0.join("texture/kopfstein.bmp"), &cobblestone).unwrap();
    std::fs::write(fixture.0.join("texture/kopfstein.bmp.surf"), &cobblestone).unwrap();
    fixture.write(
        "tile_0_0.map",
        "[version]\n14\n[object]\n0\ndamage.sco\n1\n100\n100\n0\n0\n0\n0\n0\n\n",
    );
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    assert_eq!(prepared.len(), 1);
    assert!(
        prepared[0].objects.is_empty(),
        "an editor-only surface with a render mesh must not be placed"
    );
}

#[test]
fn an_editor_only_object_still_sends_its_particles_off() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nEditor-only emitter\n[map]\n0\n0\ntile_0_0.map\n",
    );
    fixture.write(
        "rockets.sco",
        "[onlyeditor]\n[mesh]\nrockets.x\n[particle_emitter]\n0\n0\n0\n0\n0\n1\n--PS_freq--\n1\n0\n",
    );
    fixture.write(
        "rockets.x",
        &strip_with_surface(&[(0.0, 0.1), (2.0, 0.1)], "kopfstein.bmp"),
    );
    fixture.write(
        "tile_0_0.map",
        "[version]\n14\n[object]\n0\nrockets.sco\n1\n100\n100\n0\n0\n0\n0\n0\n\n",
    );
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    assert!(prepared[0].objects.is_empty(), "its mesh stays hidden");
    let particles = world.particle_sleepers.lock();
    assert_eq!(particles.len(), 1);
    assert_eq!(particles[0].0, (0, 0));
}

#[test]
fn a_sleeping_particle_object_catches_a_short_pulse() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nPulsed emitters\n[map]\n0\n0\ntile_0_0.map\n",
    );
    fixture.write(
        "puff.sco",
        "[mesh]\npuff.x\n[particle_emitter]\n0\n0\n0\n0\n0\n1\n--PS_freq--\npulse\n0\n--PS_livetime--\n5\n0\n",
    );
    fixture.write(
        "puff.x",
        &strip_with_surface(&[(0.0, 0.1), (2.0, 0.1)], "kopfstein.bmp"),
    );
    let mut tile = String::from("[version]\n14\n");
    for id in 1..=200 {
        tile += &format!("[object]\n0\npuff.sco\n{id}\n100\n100\n0\n0\n0\n0\n0\n\n");
    }
    fixture.write("tile_0_0.map", &tile);
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    let (id, pos) = {
        let asleep = world.particle_sleepers.lock();
        assert_eq!(asleep.len(), 200);
        (asleep[150].1.map_id, asleep[150].1.pos)
    };
    let program = Arc::new(omsi_script::compile(&omsi_script::CompileInput {
        builtin_vars: vec!["pulse".into()],
        ..Default::default()
    }));
    let k = program.var("pulse").unwrap() as usize;
    let mut out = omsi_sim::scenery::SceneryOutputs::default();
    out.watched.push((id, program, (0, k as u32 + 1)));
    out.watched_vars = vec![0.0; k + 1];
    let flying = || -> usize {
        let awake = world.particle_objects.lock();
        let sets = awake.values().flatten().filter(|po| po.map_id == id);
        sets.map(|po| po.set.particles().count()).sum()
    };
    world.update_particles(0.02, pos, &out);
    assert_eq!(flying(), 0);
    out.watched_vars[k] = 200.0;
    out.woken.push(id);
    world.update_particles(0.02, pos + DVec3::new(2000.0, 0.0, 0.0), &out);
    let asleep = world.particle_sleepers.lock().len();
    assert_eq!(asleep, 200, "too far away to be woken");
    world.update_particles(0.02, pos, &out);
    out.woken.clear();
    world.update_particles(0.02, pos, &out);
    world.update_particles(0.02, pos, &out);
    out.watched_vars[k] = 0.0;
    out.woken.push(id);
    world.update_particles(0.02, pos, &out);
    assert!(flying() > 0, "three frames at 200 a second");
}

#[test]
fn fireworks_switched_off_stay_asleep_and_other_particles_go_on() {
    let fixture = Fixture::new();
    fixture.write(
        "global.cfg",
        "[name]\nRockets and a chimney\n[map]\n0\n0\ntile_0_0.map\n",
    );
    let emitter = "[particle_emitter]\n0\n0\n0\n0\n0\n1\n--PS_livetime--\n5\n0\n";
    fixture.write(
        "rockets.sco",
        &format!(
            "[mesh]\nbox.x\n{emitter}--PS_freq--\n50\n0\n{emitter}--PS_emissive--\n--PS_instExplosion_partcount--\n5\n0\n[PS_attachTo]\n0\n1\n0\n"
        ),
    );
    fixture.write(
        "chimney.sco",
        &format!("[mesh]\nbox.x\n{emitter}--PS_freq--\n50\n0\n"),
    );
    fixture.write(
        "box.x",
        &strip_with_surface(&[(0.0, 0.1), (2.0, 0.1)], "kopfstein.bmp"),
    );
    fixture.write(
        "tile_0_0.map",
        "[version]\n14\n[object]\n0\nrockets.sco\n1\n100\n100\n0\n0\n0\n0\n0\n\n[object]\n0\nchimney.sco\n2\n100\n100\n0\n0\n0\n0\n0\n\n",
    );
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    let pos = {
        let asleep = world.particle_sleepers.lock();
        let kinds: Vec<(i64, bool)> = asleep
            .iter()
            .map(|(_, o)| (o.map_id, o.fireworks))
            .collect();
        assert_eq!(kinds, vec![(1, true), (2, false)]);
        asleep[0].1.pos
    };
    let out = omsi_sim::scenery::SceneryOutputs::default();
    let frames = |mode: Fireworks| -> Vec<i64> {
        world.set_fireworks(mode);
        for _ in 0..4 {
            world.update_particles(0.02, pos, &out);
        }
        let awake = world.particle_objects.lock();
        let mut ids: Vec<i64> = awake.values().flatten().map(|o| o.map_id).collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(frames(Fireworks::Off), vec![2]);
    assert_eq!(frames(Fireworks::All), vec![1, 2]);
    let live = || {
        world
            .fireworks_live
            .load(std::sync::atomic::Ordering::Relaxed)
    };
    assert!(live() > 0);
    world.update_particles(0.02, pos + DVec3::new(2000.0, 0.0, 0.0), &out);
    assert_eq!(live(), 0, "the sparks left behind are gone");
    assert_eq!(frames(Fireworks::All), vec![1, 2]);
    assert_eq!(frames(Fireworks::Off), vec![2]);
    let asleep = world.particle_sleepers.lock();
    assert_eq!(asleep.len(), 1);
    assert_eq!(asleep[0].1.set.live(), 0);
}

/// A bridge deck high over the ground under it (London Bridge over the Thames) is
/// draped by its `[crossing_heightdeformation]` as one lying on the ground is: Omsi.exe
/// does it in the object's own frame, wherever the map puts the object (#961).
#[test]
fn a_crossing_far_over_the_ground_is_draped_by_its_height_field() {
    let dir = std::env::temp_dir().join(format!("openomsi-deck-warp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("global.cfg"), "[name]\nDeck\n").unwrap();
    std::fs::write(
        dir.join("deck.sco"),
        "[surface]\n[mesh]\ndeck.x\n[crossing_heightdeformation]\ndeck_def.x\n",
    )
    .unwrap();
    // a 10 m square deck at 0, and its field 1 m higher at the far end (y up in a .x)
    let quad = |name: &str, far: f32| {
        format!(
            "xof 0303txt 0032\nMesh {name} {{\n 4;\n 0;0;0;,\n 10;0;0;,\n 10;{far};10;,\n 0;{far};10;;\n 2;\n 3;0,2,1;,\n 3;0,3,2;;\n}}\n"
        )
    };
    std::fs::write(dir.join("deck.x"), quad("deck", 0.0)).unwrap();
    std::fs::write(dir.join("deck_def.x"), quad("field", 1.0)).unwrap();
    let world = World::open(&dir, &dir.join("global.cfg"), 20261001).unwrap();
    let ot = world.object_type("deck.sco").expect("the deck loads");
    assert!(ot.deform.is_some());
    let staged = |z: f64| StagedTile {
        tx: 0,
        ty: 0,
        origin: DVec3::ZERO,
        path: dir.join("tile_0_0.map"),
        base_terrain: Terrain::flat(),
        align: Vec::new(),
        hole_rims: Vec::new(),
        water: None,
        bakes_light_map: false,
        splines: Vec::new(),
        meshes: Mutex::new(Some(Vec::new())),
        drive: Vec::new(),
        lanes: Mutex::new(Vec::new()),
        street_points: Vec::new(),
        sound_lines: Vec::new(),
        objects: vec![StagedObject {
            ot: ot.clone(),
            id: 1,
            place: Placement::Ground {
                x: 100.0,
                y: 100.0,
                z,
                rot: [0.0; 3],
            },
            rules: Vec::new(),
            extra: Vec::new(),
            lamp_parent: None,
            parked: false,
            map_object: true,
            detail: 0,
            instance: 0,
            key: 1,
        }],
        anchors: Vec::new(),
        counts: LoadStats::default(),
        resolved: std::sync::OnceLock::new(),
    };
    // On the ground and 20 m over it, alike. A tile loaded again shares the same model
    // deformation rather than cloning and warping every vertex for every placement.
    let shared = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| ot.deformed_meshes().unwrap()))
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(shared.iter().all(|mesh| Arc::ptr_eq(mesh, &shared[0])));
    // Deforming a shared copy must leave the original type's mesh unchanged.
    assert!(ot.meshes[0].0.positions.iter().all(|p| p.z.abs() < 1e-6));
    for z in [0.0, 20.0] {
        let src: HashMap<(i32, i32), Arc<StagedTile>> =
            [((0, 0), Arc::new(staged(z)))].into_iter().collect();
        let warped = world.warp_crossings(&src[&(0, 0)], &src);
        let deck = warped
            .get(&0)
            .unwrap_or_else(|| panic!("the deck {z} m over the ground is draped"));
        assert!(Arc::ptr_eq(&shared[0], deck));
        let top = deck[0]
            .positions
            .iter()
            .map(|p| p.z)
            .fold(f32::MIN, f32::max);
        assert!(
            (top - 1.0).abs() < 1e-3,
            "its far end is raised by the field: {top}"
        );
    }
    // A flat field does not retain a second copy of an unchanged model.
    std::fs::write(dir.join("flat_def.x"), quad("flat", 0.0)).unwrap();
    std::fs::write(
        dir.join("flat.sco"),
        "[surface]\n[mesh]\ndeck.x\n[crossing_heightdeformation]\nflat_def.x\n",
    )
    .unwrap();
    let flat = world.object_type("flat.sco").unwrap();
    assert!(flat.deformed_meshes().is_none());
    assert!(matches!(flat.crossing_meshes.get(), Some(None)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ground_stops_the_outside_camera_without_object_collisions() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nFlat\n[map]\n0\n0\ntile_0_0.map\n");
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    world.data.update(|d| {
        std::sync::Arc::make_mut(&mut d.ground)
            .terrains
            .insert((0, 0), std::sync::Arc::new(omsi_map::Terrain::flat()))
    });
    let pivot = glam::DVec3::new(100.0, 100.0, 1.5);
    let back = glam::DVec3::new(0.0, -1.0, -0.3).normalize();
    let right = glam::DVec3::X;
    let skim = crate::camera_arm::over_ground(&world, pivot, back, 18.0, true);
    let level = glam::DVec3::new(0.0, -1.0, 0.3).normalize();
    assert_eq!(
        crate::camera_arm::over_ground(&world, pivot, level, 18.0, true),
        level
    );
    for (back, objects) in [(back, false), (back, true), (skim, false), (skim, true)] {
        let free = crate::camera_arm::free_length(
            &world,
            pivot,
            back,
            right,
            back.cross(right),
            18.0,
            objects,
        );
        let eye = pivot + back * free;
        assert!(eye.z > 0.5, "objects {objects}: {eye}");
        assert_eq!(free > 17.99, back == skim, "objects {objects}: {free}");
    }
}

#[test]
fn the_outside_camera_follows_a_slope() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nSlope\n[map]\n0\n0\ntile_0_0.map\n");
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    // 15 % down towards the north
    let mut slope = Terrain::flat();
    let side = slope.cells + 1;
    let step = 300.0 / slope.cells as f32;
    for (i, h) in slope.heights.iter_mut().enumerate() {
        *h = 45.0 - 0.15 * step * (i / side) as f32;
    }
    world.data.update(|d| {
        Arc::make_mut(&mut d.ground)
            .terrains
            .insert((0, 0), Arc::new(slope))
    });
    let ground = |p: DVec3| world.ground_height(p.x, p.y).unwrap();
    let pivot = DVec3::new(100.0, 100.0, 0.0);
    let pivot = pivot.with_z(ground(pivot) + 1.5);
    for (north, drop) in [(-1.0, 0.0), (-1.0, -0.3), (1.0, -0.3)] {
        let back = DVec3::new(0.0, north, drop).normalize();
        let raised = crate::camera_arm::over_ground(&world, pivot, back, 18.0, true);
        let up = raised.cross(DVec3::X).normalize();
        for objects in [false, true] {
            let free =
                crate::camera_arm::free_length(&world, pivot, raised, DVec3::X, up, 18.0, objects);
            let eye = pivot + raised * free;
            let over = eye.z - ground(eye);
            assert!(free > 17.99, "north {north}, drop {drop}: {free}");
            assert!(
                (0.6..1.2).contains(&over),
                "north {north}, drop {drop}: {over}"
            );
        }
    }
    let downhill = DVec3::new(0.0, 1.0, 0.0);
    assert_eq!(
        crate::camera_arm::over_ground(&world, pivot, downhill, 18.0, true),
        downhill
    );
}

#[test]
fn the_outside_camera_keeps_to_its_own_side_of_a_bridge() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nBridge\n[map]\n0\n0\ntile_0_0.map\n");
    fixture.write(
        "deck.sco",
        "[onlyeditor]\n[surface]\n[collision_mesh]\ndeck.x\n",
    );
    fixture.write("deck.x", &strip(&[(0.0, 6.0), (40.0, 6.0)]));
    fixture.write(
        "tile_0_0.map",
        "[version]\n14\n[object]\n0\ndeck.sco\n1\n100\n100\n0\n0\n0\n0\n0\n\n",
    );
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    assert_eq!(prepared.len(), 1);
    let back = DVec3::new(0.0, -1.0, -0.3).normalize();
    // under the deck, coming out from under it, going in under it, and on it
    for (y, floor) in [(130.0, 0.0), (110.0, 0.0), (150.0, 0.0), (130.0, 6.0)] {
        let pivot = DVec3::new(100.0, y, floor + 1.5);
        let raised = crate::camera_arm::over_ground(&world, pivot, back, 18.0, true);
        let eye = pivot + raised * 18.0;
        assert!(
            (0.6..1.2).contains(&(eye.z - floor)),
            "from y {y} over {floor}: {eye}"
        );
    }
}

/// A hedge laid as a spline is an object: with the camera collisions off it neither lifts the
/// outside camera nor stops it (#5452).
#[test]
fn a_hedge_is_no_ground_without_object_collisions() {
    let fixture = Fixture::new();
    fixture.write("global.cfg", "[name]\nHedge\n[map]\n0\n0\ntile_0_0.map\n");
    fixture.write(
        "hedge.sli",
        "[texture]\nhedge.bmp\n[profile]\n0\n[profilepnt]\n-1.0\n0.58\n0\n1\n[profilepnt]\n1.0\n0.58\n1\n1\n",
    );
    fixture.write("tile_0_0.map", "[version]\n14\n[spline]\n0\nhedge.sli\n1\n0\n0\n40\n0\n40\n0\n20\n0\n0\n0\n0\n0\n0\n0\n0\n\n");
    let world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    let (prepared, _) = world.prepare_tiles(&[(0, 0, fixture.0.join("tile_0_0.map"))]);
    assert_eq!(prepared.len(), 1);
    // from beside the hedge, across it, just over the ground
    let pivot = DVec3::new(35.0, 50.0, 1.5);
    let back = DVec3::new(1.0, 0.0, -0.06).normalize();
    let up = back.cross(-DVec3::Y).normalize();
    let arm = |objects| {
        let raised = crate::camera_arm::over_ground(&world, pivot, back, 10.0, objects);
        let free =
            crate::camera_arm::free_length(&world, pivot, back, -DVec3::Y, up, 10.0, objects);
        (raised == back, free > 9.99)
    };
    assert_eq!(arm(true), (false, false), "the hedge is in the way");
    assert_eq!(arm(false), (true, true));
}

/// The cap of the options leaves other spaces empty when a tile comes in again: the traffic
/// is told which cars stand there now, or it stops for one that is gone.
#[test]
fn the_traffic_hears_of_the_parked_cars_of_a_tile_that_comes_in_again() {
    use omsi_sim::world_data::TrafficArrivals;
    let fixture = Fixture::new();
    let tile = fixture.0.join("tile_0_0.map");
    fixture.write(
        "global.cfg",
        "[name]\nArtificial car park\n[map]\n0\n0\ntile_0_0.map\n",
    );
    let spaces: String = (1..=40)
        .map(|i| {
            format!(
                "[object]\n0\nspace.sco\n{i}\n{}\n100\n0\n0\n0\n0\n0\n\n",
                i * 5
            )
        })
        .collect();
    fixture.write("tile_0_0.map", &format!("[version]\n14\n{spaces}"));
    fixture.write("parklist_p.txt", "car.sco\n");
    fixture.write("space.sco", "[carpark_p]\n[mesh]\ncar.x\n");
    fixture.write("car.sco", "[mesh]\ncar.x\n");
    fixture.write("car.x", &strip(&[(0.0, 0.1), (4.0, 0.1)]));
    let mut world = World::open(&fixture.0, &fixture.0.join("global.cfg"), 20261001).unwrap();
    world.parked_max = 1000;
    world.prepare_tiles(&[(0, 0, tile.clone())]);
    let first = TrafficArrivals::gather(world.traffic_inbox.take()).parked;
    assert!(first.len() > 20, "{} parked cars", first.len());

    world.parked_max = first.len() as i64 + 5;
    world.prepare_tiles(&[(0, 0, tile)]);
    let again = TrafficArrivals::gather(world.traffic_inbox.take());
    assert_eq!(again.parked_anew, [(0, 0)]);
    assert_eq!(again.parked.len(), 5);
}
