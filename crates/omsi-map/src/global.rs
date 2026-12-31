//! `global.cfg` (unit `mc_mapclass`, `TMap.loadGlobalFile`).

use omsi_cfg::CfgFile;
use std::path::{Path, PathBuf};

/// One `[groundtex]` of `global.cfg`: a ground texture the map can be painted with.
///
/// The three numbers are the editor's settings for the layer: the size of the painting mask
/// as a power of two (`8` = 256×256 alpha texels over the tile - the stock masks in
/// `texture/map/tile_x_y.map.<layer>.dds` are exactly that size), how often the texture
/// repeats across the tile, and how often the detail texture does. The first entry is the
/// ground everything starts as and has no mask of its own.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GroundTex {
    pub texture: String,
    pub detail_texture: String,
    pub params: [f32; 3],
}

impl GroundTex {
    /// Edge length of this layer's painting mask in texels (`2^params[0]`).
    pub fn mask_size(&self) -> u32 {
        let p = self.params[0].round() as i32;
        if (1..=13).contains(&p) { 1 << p } else { 256 }
    }

    /// How often the texture repeats across one tile.
    pub fn repeats(&self) -> f32 {
        if self.params[1] > 0.0 {
            self.params[1]
        } else {
            1.0
        }
    }

    /// How often the detail texture repeats across one tile.
    pub fn detail_repeats(&self) -> f32 {
        if self.params[2] > 0.0 {
            self.params[2]
        } else {
            self.repeats()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapTileRef {
    pub x: i32,
    pub y: i32,
    pub file: String,
    /// Its place in global.cfg's `[map]` list (0-based, every entry counted): the number
    /// entry points, repeaters and timetable tracks name a tile by.
    pub index: usize,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Season {
    pub kind: i32,
    pub start_day: i32,
    pub end_day: i32,
}

impl Season {
    /// Texture subfolder of a season kind: 1 spring, 2 autumn, 3 and 4 winter, 5 dry summer
    /// (`SummerDry`, the editor's "Summer (dry)": Omsi.exe 0x7f93a6). Kind 4, "winter with
    /// snow", takes the `Winter` pictures as 3 does: Omsi.exe gives a texture its
    /// `WinterSnowMap` only while the weather has snow (0x7f910c: seasons 3 and 4 alike take
    /// `WinterMap`, else `FallMap`) - a map whose winter is kind 4 showed snowy roads under a
    /// clear sky (#2131).
    pub fn folder(kind: i32) -> Option<&'static str> {
        match kind {
            1 => Some("spring"),
            2 => Some("fall"),
            3 | 4 => Some("Winter"),
            5 => Some("SummerDry"),
            _ => None,
        }
    }
}

/// Value of an hourly curve `[(hour, value)]` at `hour` (linear between points, first/last
/// value outside).
pub fn curve_at(curve: &[(f32, f32)], hour: f32) -> f32 {
    if curve.is_empty() {
        return 1.0;
    }
    let mut pts: Vec<(f32, f32)> = curve.to_vec();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    if hour <= pts[0].0 {
        return pts[0].1;
    }
    for w in pts.windows(2) {
        if hour >= w[0].0 && hour <= w[1].0 {
            let t = if w[1].0 > w[0].0 {
                (hour - w[0].0) / (w[1].0 - w[0].0)
            } else {
                0.0
            };
            return w[0].1 + (w[1].1 - w[0].1) * t;
        }
    }
    pts[pts.len() - 1].1
}

/// `[entrypoints]` record: the entry point is a scenery object (`[entrypoint]`) placed on the
/// map; the position is stored in the object's own frame order (x, height, y) and the
/// orientation as a quaternion.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EntryPoint {
    pub index: i32,
    pub object_id: i64,
    pub unknown: i32,
    pub pos: [f64; 3],
    pub quat: [f64; 4],
    pub group: i32,
    pub name: String,
}

/// A place of `[openomsi_bays]` for one of the player's depot buses.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bay {
    /// World metres; the height is the paving's.
    pub pos: [f64; 3],
    pub heading: f64,
    /// The longest vehicle it holds (m).
    pub length: f64,
    /// Before the workshop: for the buses with something broken.
    pub workshop: bool,
}

/// The furthest `[openomsi_flat]` lays its tiles (121 x 121 of them).
const MAX_FLAT_REACH: i32 = 60;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GlobalCfg {
    pub path: PathBuf,
    pub name: String,
    pub friendly_name: String,
    pub description: String,
    pub version: i32,
    pub next_id_code: i64,
    pub world_coordinates: bool,
    pub dyn_helper_active: bool,
    pub real_rail: bool,
    pub left_hand_traffic: bool,
    /// Use the depot's service destination while an AI bus waits between trips.
    pub layover_service_trip: bool,
    /// The modes the map is built for, from `[bus_transport]`, `[tram_transport]`,
    /// `[railway_transport]`, `[metro_transport]` and `[trolleybus_transport]` (openOMSI
    /// keywords). Empty: the map names none and takes every vehicle.
    pub transport: omsi_cfg::transport::ModeSet,
    pub background_image: Vec<String>,
    pub map_cam: Vec<f64>,
    pub money_system: String,
    pub ticket_pack: String,
    pub repair_time_min: f32,
    /// A map's override of the minutes a bus may be late before its boarders complain. None
    /// when the map does not set it, so the player's `pax_late_tolerance_min` applies.
    pub pax_late_tolerance_min: Option<f32>,
    /// The country whose traffic laws the AI keeps on this map, from openOMSI's
    /// `[openomsi_traffic]` (a code such as `br`, `us`, `de`, `gb`), lowercase. None: OMSI's own
    /// behaviour.
    pub traffic_rules: Option<String>,
    pub years: (i32, i32),
    pub real_year_offset: i32,
    pub standard_depot: String,
    pub ground_textures: Vec<GroundTex>,
    pub seasons: Vec<Season>,
    pub traffic_density_road: Vec<(f32, f32)>,
    pub traffic_density_passenger: Vec<(f32, f32)>,
    pub entry_points: Vec<EntryPoint>,
    /// Where the buses of the player's depot stand (openOMSI's `[openomsi_bays]`).
    pub bays: Vec<Bay>,
    /// The way out of the depot: x, y and how near counts (openOMSI's `[openomsi_exit]`).
    pub exit: Option<[f64; 3]>,
    pub spline_obj_types: Vec<String>,
    pub scen_obj_list: Vec<String>,
    pub tiles: Vec<MapTileRef>,
    /// Every `[map]` entry's tile in file order, an entry listed twice too: a tile index of
    /// the map's files counts those (Westcountry 3 lists 33 tiles twice, and every index
    /// after the first of them named the wrong tile).
    pub raw_tiles: Vec<(i32, i32)>,
    pub unknown_keywords: Vec<(String, usize)>,
}

impl GlobalCfg {
    /// Season kind for a day of the year (0 = summer / none).
    pub fn season_kind(&self, day_of_year: i32) -> i32 {
        self.seasons
            .iter()
            .find(|s| day_of_year >= s.start_day && day_of_year < s.end_day)
            .map(|s| s.kind)
            .unwrap_or(0)
    }

    /// Road traffic density factor at an hour of the day (1 without a curve).
    pub fn road_density(&self, hour: f32) -> f32 {
        curve_at(&self.traffic_density_road, hour)
    }

    /// Passenger density factor at an hour of the day.
    pub fn passenger_density(&self, hour: f32) -> f32 {
        curve_at(&self.traffic_density_passenger, hour)
    }

    /// Minutes late tolerated on this map, or the player's setting when the map leaves it out.
    pub fn late_tolerance_min(&self, fallback: f32) -> f32 {
        self.pax_late_tolerance_min.unwrap_or(fallback)
    }

    pub fn load(path: &Path) -> Result<GlobalCfg, omsi_cfg::CfgError> {
        let f = CfgFile::read(path)?;
        Ok(Self::parse(&f))
    }

    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new(""))
    }

    pub fn parse(file: &CfgFile) -> GlobalCfg {
        let mut g = GlobalCfg {
            path: file.path.clone(),
            repair_time_min: 10.0,
            pax_late_tolerance_min: None,
            ..Default::default()
        };
        let mut r = file.reader();
        while let Some(k) = r.next_keyword() {
            match k.as_str() {
                "name" => g.name = r.str().to_string(),
                "friendlyname" => g.friendly_name = r.str().to_string(),
                "description" => g.description = r.until("[end]").join("\n"),
                "version" => g.version = r.i32(),
                "nextidcode" => g.next_id_code = r.i64(),
                "worldcoordinates" => g.world_coordinates = true,
                "dynhelperactive" => g.dyn_helper_active = true,
                "realrail" => g.real_rail = true,
                "lht" => g.left_hand_traffic = true,
                "layover_service_trip" => g.layover_service_trip = true,
                k2 if omsi_cfg::transport::TransportMode::from_keyword(k2).is_some() => {
                    g.transport.declare_keyword(k2);
                }
                "backgroundimage" => {
                    g.background_image = (0..5).map(|_| r.str().to_string()).collect()
                }
                "mapcam" => g.map_cam = (0..8).map(|_| r.f64()).collect(),
                "moneysystem" => g.money_system = r.str().to_string(),
                "ticketpack" => g.ticket_pack = r.str().to_string(),
                "repair_time_min" => g.repair_time_min = r.f32(),
                "pax_late_tolerance_min" => {
                    let minutes = r.f32();
                    g.pax_late_tolerance_min =
                        minutes.is_finite().then(|| minutes.clamp(0.0, 120.0));
                }
                "openomsi_traffic" => {
                    let code = r.str().trim().to_ascii_lowercase();
                    g.traffic_rules = (!code.is_empty()).then_some(code);
                }
                "years" => {
                    let a = r.i32();
                    let b = r.i32();
                    g.years = (a, b);
                }
                "realyearoffset" => g.real_year_offset = r.i32(),
                "standarddepot" => g.standard_depot = r.str().to_string(),
                "groundtex" => {
                    let texture = r.str().to_string();
                    let detail_texture = r.str().to_string();
                    let params = r.f32s::<3>();
                    g.ground_textures.push(GroundTex {
                        texture,
                        detail_texture,
                        params,
                    });
                }
                "addseason" => {
                    let kind = r.i32();
                    let start_day = r.i32();
                    let end_day = r.i32();
                    g.seasons.push(Season {
                        kind,
                        start_day,
                        end_day,
                    });
                }
                "trafficdensity_road" => {
                    let t = r.f32();
                    let d = r.f32();
                    g.traffic_density_road.push((t, d));
                }
                "trafficdensity_passenger" => {
                    let t = r.f32();
                    let d = r.f32();
                    g.traffic_density_passenger.push((t, d));
                }
                "entrypoints" => {
                    let n = r.count();
                    for _ in 0..n {
                        if r.pos() >= r.lines().len() {
                            break;
                        }
                        let index = r.i32();
                        let object_id = r.i64();
                        let unknown = r.i32();
                        let x = r.f64();
                        let z = r.f64();
                        let y = r.f64();
                        let quat = r.f64s::<4>();
                        let group = r.i32();
                        let name = r.str().to_string();
                        g.entry_points.push(EntryPoint {
                            index,
                            object_id,
                            unknown,
                            pos: [x, y, z],
                            quat,
                            group,
                            name,
                        });
                    }
                }
                "splineobjtypes" => {
                    g.spline_obj_types = r
                        .rest_of_block()
                        .into_iter()
                        .map(|s| s.to_string())
                        .collect()
                }
                "scenobjlist" => {
                    g.scen_obj_list = r
                        .rest_of_block()
                        .into_iter()
                        .map(|s| s.to_string())
                        .collect()
                }
                "map" => {
                    let x = r.i32();
                    let y = r.i32();
                    let file = r.str().to_string();
                    // (a map listing a tile twice drew every object of it twice in one
                    // place: fences, houses, all of it flickering; the first entry counts)
                    let index = g.raw_tiles.len();
                    g.raw_tiles.push((x, y));
                    if !g
                        .tiles
                        .iter()
                        .any(|t| (t.x == x && t.y == y) || t.file.eq_ignore_ascii_case(&file))
                    {
                        g.tiles.push(MapTileRef { x, y, file, index });
                    }
                }
                "openomsi_bays" => {
                    for _ in 0..r.i32().clamp(0, 500) {
                        let [x, y, z, heading, length, kind] = r.f64s();
                        g.bays.push(Bay {
                            pos: [x, y, z],
                            heading,
                            length,
                            workshop: kind == 1.0,
                        });
                    }
                }
                "openomsi_exit" => g.exit = Some(r.f64s()),
                "openomsi_flat" => {
                    let reach = r.i32().clamp(0, MAX_FLAT_REACH);
                    let file = r.str().to_string();
                    g.add_flat_tiles(reach, &file);
                }
                _ => g.unknown_keywords.push((k, r.block_line())),
            }
        }
        g
    }

    /// `[openomsi_flat]`: the square of tiles up to `reach` from tile (0, 0) in every
    /// direction, all of them from the one tile file `file`. The tile (0, 0) comes first, then
    /// row by row; a tile `[map]` has listed already keeps its own file.
    fn add_flat_tiles(&mut self, reach: i32, file: &str) {
        let listed: std::collections::HashSet<(i32, i32)> =
            self.tiles.iter().map(|t| (t.x, t.y)).collect();
        let rows = (-reach..=reach).flat_map(|y| (-reach..=reach).map(move |x| (x, y)));
        let all = std::iter::once((0, 0)).chain(rows.filter(|t| *t != (0, 0)));
        for (x, y) in all.filter(|t| !listed.contains(t)) {
            let index = self.raw_tiles.len();
            self.raw_tiles.push((x, y));
            self.tiles.push(MapTileRef {
                x,
                y,
                file: file.to_string(),
                index,
            });
        }
    }

    /// The entry points the tiles hold that `[entrypoints]` does not list, added after the
    /// listed ones; how many. The callers ask for them only when global.cfg lists none: on
    /// a map that lists its own, reading every tile and object again before the load cost a
    /// second or more and found nothing on any map tried. Omsi.exe loads every tile when
    /// it opens a map and then goes through their objects (RefreshSpecialObjects, 0x77efec): an object whose type is an
    /// `[entrypoint]` updates the entry of its tile and IDCode, and one not listed is
    /// appended, tile by tile in `[map]` order and object by object in the tile's - its
    /// place, its heading and its first label as the name. A map from OMSI 1 (Great
    /// Grundorf 2: 49 entry objects, no `[entrypoints]` at all) has its entry points only
    /// this way.
    pub fn add_object_entry_points(&mut self) -> usize {
        let dir = self.dir().to_path_buf();
        // which object files are entry points (false: not one, or not found)
        let mut kinds: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
        let mut is_entry = |file: &str| -> bool {
            *kinds.entry(file.to_ascii_lowercase()).or_insert_with(|| {
                omsi_cfg::find_in_roots(file)
                    .and_then(|(_, p)| CfgFile::read(&p).ok())
                    .is_some_and(|f| {
                        f.lines
                            .iter()
                            .any(|l| l.trim().eq_ignore_ascii_case("[entrypoint]"))
                    })
            })
        };
        let mut next = self
            .entry_points
            .iter()
            .map(|e| e.index)
            .max()
            .map_or(0, |i| i + 1);
        let mut added = 0;
        let grid = crate::grid_of(self);
        for t in self.tiles.clone() {
            let Ok(file) = CfgFile::read(omsi_cfg::resolve_path(&dir, &t.file)) else {
                continue;
            };
            // (the whole tile is parsed only when it has an object of an entry point's type)
            let mut lines = file.lines.iter();
            let mut any = false;
            while let Some(l) = lines.next() {
                if l.trim().eq_ignore_ascii_case("[object]") {
                    // the path is the first or (from tile version 9 on) the second line
                    let mut next_two = lines.clone().take(2).map(|s| s.trim());
                    if next_two.any(|p| p.to_ascii_lowercase().ends_with(".sco") && is_entry(p)) {
                        any = true;
                        break;
                    }
                }
            }
            if !any {
                continue;
            }
            let mut tile = crate::Tile::parse(&file);
            // (on a `[worldcoordinates]` map onto the grid, as `read_tile` does; this map's
            // own, which need not be the one in force)
            if let Some((_, ty)) = crate::tile_index_of(&t.file) {
                let (kx, ky) = crate::scale_on(grid, ty);
                tile.scale_onto_grid(kx, ky);
            }
            for o in &tile.objects {
                if !is_entry(&o.file) {
                    continue;
                }
                if self
                    .entry_points
                    .iter()
                    .any(|e| e.group == t.index as i32 && e.object_id == o.id)
                {
                    continue;
                }
                let half = o.rot[0].to_radians() * 0.5;
                self.entry_points.push(EntryPoint {
                    index: next,
                    object_id: o.id,
                    unknown: 0,
                    // (an object's height is over the terrain there, the list's its own:
                    // none - the object's place is taken, as for a record without one)
                    pos: [o.pos[0], o.pos[1], f64::NAN],
                    quat: [0.0, half.sin(), 0.0, half.cos()],
                    group: t.index as i32,
                    name: o.extra.first().cloned().unwrap_or_default(),
                });
                next += 1;
                added += 1;
            }
        }
        added
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_can_opt_in_to_service_signs_on_layovers() {
        for (tag, enabled) in [("", false), ("[layover_service_trip]\n", true)] {
            let cfg =
                omsi_cfg::CfgFile::from_str("global.cfg", &format!("[name]\nT\n{tag}[LHT]\n"));
            let map = GlobalCfg::parse(&cfg);
            assert_eq!(map.layover_service_trip, enabled);
            assert!(map.left_hand_traffic && map.unknown_keywords.is_empty());
        }
    }

    /// Both winter kinds take the winter pictures; the snowy ones come with the weather (#2131).
    #[test]
    fn a_map_names_its_transport_modes() {
        let f = omsi_cfg::CfgFile::from_str(
            "global.cfg",
            "[name]\nT\n[tram_transport]\n[Metro_Transport]\n[LHT]\n",
        );
        let g = GlobalCfg::parse(&f);
        assert_eq!(g.transport.describe(), "tram, metro");
        assert!(g.left_hand_traffic, "{:?}", g.unknown_keywords);
        assert!(g.unknown_keywords.is_empty(), "{:?}", g.unknown_keywords);
        assert!(
            GlobalCfg::parse(&omsi_cfg::CfgFile::from_str("global.cfg", "[name]\nT\n"))
                .transport
                .is_empty()
        );
    }

    #[test]
    fn winter_kinds_take_the_winter_folder() {
        assert_eq!(Season::folder(3), Some("Winter"));
        assert_eq!(Season::folder(4), Some("Winter"));
        assert_eq!(Season::folder(5), Some("SummerDry"));
        assert_eq!(Season::folder(0), None);
    }

    /// A map can be more forgiving than the player's setting; without the keyword the setting
    /// still decides (#2718).
    #[test]
    fn a_map_can_set_the_passenger_delay_tolerance() {
        let with = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str(
            "global.cfg",
            "[name]\nT\n[pax_late_tolerance_min]\n10\n",
        ));
        assert_eq!(with.pax_late_tolerance_min, Some(10.0));
        assert_eq!(with.late_tolerance_min(5.0), 10.0);
        assert!(
            with.unknown_keywords.is_empty(),
            "{:?}",
            with.unknown_keywords
        );

        let without = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str("global.cfg", "[name]\nT\n"));
        assert_eq!(without.late_tolerance_min(5.0), 5.0);

        let clamped = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str(
            "global.cfg",
            "[pax_late_tolerance_min]\n200\n",
        ));
        assert_eq!(clamped.late_tolerance_min(5.0), 120.0);
    }

    /// A map names the country whose traffic laws its AI keeps; without the keyword it keeps
    /// OMSI's own behaviour.
    #[test]
    fn a_map_can_name_its_traffic_laws() {
        let with = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str(
            "global.cfg",
            "[name]\nT\n[openomsi_traffic]\n DE \n",
        ));
        assert_eq!(with.traffic_rules.as_deref(), Some("de"));
        assert!(
            with.unknown_keywords.is_empty(),
            "{:?}",
            with.unknown_keywords
        );
        let without = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str("global.cfg", "[name]\nT\n"));
        assert_eq!(without.traffic_rules, None);
    }

    /// A tile listed twice counts in the numbering the map's files use (an entry point on
    /// the tile after the repeat names index 2, which is tile (5, 5)).
    #[test]
    fn a_repeated_tile_keeps_the_numbering() {
        let text =
            "[map]\n0\n0\ntile_0_0.map\n\n[map]\n0\n0\ntile_0_0.map\n\n[map]\n5\n5\ntile_5_5.map\n";
        let g = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str("global.cfg", text));
        assert_eq!(g.tiles.len(), 2);
        assert_eq!(g.raw_tiles, vec![(0, 0), (0, 0), (5, 5)]);
        assert_eq!(g.tiles[1].index, 2);
        assert_eq!(g.raw_tiles.get(2), Some(&(5, 5)));
    }

    /// openOMSI's empty map: one tile file for the whole square, the middle first, and a tile
    /// listed by hand keeps its own.
    #[test]
    fn a_flat_map_is_a_square_of_one_tile_file() {
        let g = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str(
            "global.cfg",
            "[openomsi_flat]\n2\nflat.map\n",
        ));
        assert!(g.unknown_keywords.is_empty(), "{:?}", g.unknown_keywords);
        assert_eq!(g.tiles.len(), 25);
        assert_eq!((g.tiles[0].x, g.tiles[0].y), (0, 0));
        assert!(g.tiles.iter().all(|t| t.file == "flat.map"));
        let places: std::collections::HashSet<_> = g.raw_tiles.iter().collect();
        assert_eq!(places.len(), 25, "every tile once");
        let g = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str(
            "global.cfg",
            "[map]\n1\n0\ntile_1_0.map\n[openomsi_flat]\n1\nflat.map\n",
        ));
        assert_eq!(g.tiles.len(), 9);
        assert_eq!(g.tiles[0].file, "tile_1_0.map");
    }

    /// The map openOMSI brings itself can be read: ground, tiles and a place to start.
    #[test]
    fn the_built_in_map_is_complete() {
        let text = include_str!("../../omsi-cfg/src/builtin/maps/openOMSI Test Area/global.cfg");
        let g = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str("global.cfg", text));
        assert!(g.unknown_keywords.is_empty(), "{:?}", g.unknown_keywords);
        assert_eq!(g.tiles.len(), 61 * 61);
        assert_eq!(g.ground_textures.len(), 1);
        assert_eq!(g.entry_points.len(), 1);
        assert_eq!(g.entry_points[0].pos, [150.0, 150.0, 0.0]);
        assert_eq!(g.entry_points[0].name, "Middle");
    }

    #[test]
    fn the_built_in_depot_has_bays_and_a_way_out() {
        let text = include_str!("../../omsi-cfg/src/builtin/maps/openOMSI Depot/global.cfg");
        let g = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str("global.cfg", text));
        assert!(g.unknown_keywords.is_empty(), "{:?}", g.unknown_keywords);
        let [x, y, near] = g.exit.unwrap();
        assert!(!g.bays.is_empty() && near > 0.0);
        let clear = |b: &Bay| (b.pos[0] - x).hypot(b.pos[1] - y) > near + b.length;
        assert!(g.bays.iter().all(clear), "a parked bus stands at the gate");
    }

    /// The test track: every tile it lists is there, and so is every file of openOMSI's own
    /// that a tile names.
    #[test]
    fn the_built_in_test_track_is_complete() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../omsi-cfg/src/builtin");
        let map = root.join("maps/openOMSI Test Track");
        let g = GlobalCfg::load(&map.join("global.cfg")).unwrap();
        assert!(g.unknown_keywords.is_empty(), "{:?}", g.unknown_keywords);
        assert_eq!(g.tiles.len(), 11 * 11);
        assert_eq!(g.entry_points.len(), 14);
        for t in &g.tiles {
            let text = std::fs::read_to_string(map.join(&t.file)).unwrap();
            for line in text.lines().filter(|l| {
                l.contains("\\openOMSI Test Track\\") || l.contains("\\openOMSI_parked_")
            }) {
                assert!(root.join(line.replace('\\', "/")).is_file(), "{line}");
            }
        }
    }

    #[test]
    fn an_entry_point_count_larger_than_the_file_reads_what_is_there() {
        let text = "[entrypoints]\n1000000000000\n0\n7\n0\n1\n2\n3\n0\n0\n0\n1\n0\nDepot\n";
        let g = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str("global.cfg", text));
        assert_eq!(g.entry_points.len(), 1);
        assert_eq!(g.entry_points[0].name, "Depot");
        let g = GlobalCfg::parse(&omsi_cfg::CfgFile::from_str(
            "global.cfg",
            "[entrypoints]\n1000000000000\n",
        ));
        assert!(g.entry_points.is_empty());
    }

    /// A map from OMSI 1 (Great Grundorf 2) has no `[entrypoints]`: its entry points are the
    /// `[entrypoint]` objects of its tiles, in `[map]` order, each named by its first label.
    /// One the list has already (same tile, same IDCode) is not added twice.
    #[test]
    fn entry_points_come_from_the_tiles_entry_objects() {
        let root = std::env::temp_dir().join(format!("omsi-entry-objects-{}", std::process::id()));
        let map = root.join("maps").join("Old");
        std::fs::create_dir_all(&map).unwrap();
        std::fs::create_dir_all(root.join("Sceneryobjects").join("Generic")).unwrap();
        std::fs::write(
            root.join("Sceneryobjects/Generic/entrypoint_bus.sco"),
            "[entrypoint]\n[onlyeditor]\n",
        )
        .unwrap();
        std::fs::write(
            root.join("Sceneryobjects/Generic/tree.sco"),
            "[mesh]\ntree.o3d\n",
        )
        .unwrap();
        std::fs::write(map.join("tile_0_0.map"), "[version]\n10\n\n\
[object]\n0\nSceneryobjects\\Generic\\tree.sco\n5\n1\n2\n0\n0\n0\n\n\
[object]\n0\nSceneryobjects\\Generic\\entrypoint_bus.sco\n7\n6.5\n225.5\n0.2\n90\n1\nAirport Maintenance Area\n").unwrap();
        std::fs::write(
            map.join("tile_1_0.map"),
            "[version]\n10\n\n\
[object]\n0\nSceneryobjects\\Generic\\entrypoint_bus.sco\n9\n10\n20\n0\n0\n1\nBauernhof\n",
        )
        .unwrap();
        std::fs::write(
            map.join("global.cfg"),
            "[map]\n0\n0\ntile_0_0.map\n\n[map]\n1\n0\ntile_1_0.map\n",
        )
        .unwrap();
        omsi_cfg::add_content_root(root.clone());
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                omsi_cfg::remove_content_root(&self.0);
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let mut g = GlobalCfg::load(&map.join("global.cfg")).unwrap();
        assert_eq!(g.add_object_entry_points(), 2);
        let names: Vec<_> = g
            .entry_points
            .iter()
            .map(|e| (e.name.as_str(), e.group, e.object_id))
            .collect();
        assert_eq!(
            names,
            vec![("Airport Maintenance Area", 0, 7), ("Bauernhof", 1, 9)]
        );
        let e = &g.entry_points[0];
        // (the object's height is over the terrain: none for the list)
        assert_eq!((e.pos[0], e.pos[1]), (6.5, 225.5));
        assert!(e.pos[2].is_nan());
        // (the quaternion of a 90 degree heading, as `[entrypoints]` writes it)
        let heading = (2.0 * e.quat[1].atan2(e.quat[3])).to_degrees();
        assert!((heading - 90.0).abs() < 1e-9);
        assert_eq!(g.add_object_entry_points(), 0, "listed already");
    }
}
