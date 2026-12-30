//! Where a session starts from: the clock, the depot (`.hof`), a saved situation and writing one.

use super::*;

/// The folder beside a situation file that keeps its bus's script textures (the
/// destination displays, the IBIS, the ticket printer as they were drawn), as OMSI keeps
/// them with a situation (#1559).
pub(crate) fn script_texture_dir(osn: &Path) -> PathBuf {
    let mut name = osn
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".scripttex");
    osn.with_file_name(name)
}

/// Write the player's bus's script textures beside the situation `osn` was saved to.
pub(crate) fn save_script_textures(osn: &Path, vehicle: &omsi_sim::VehicleInstance) {
    let all: Vec<(&[u8], u32, u32)> = saved_script_textures(vehicle)
        .iter()
        .map(|st| (&st.rgba[..], st.width, st.height))
        .collect();
    write_script_textures(osn, &all);
}

/// The script textures that may be written to disk: none of a bus of an encrypted pack,
/// whose displays show the pack's pictures.
pub(crate) fn saved_script_textures(
    vehicle: &omsi_sim::VehicleInstance,
) -> &[omsi_sim::scripttex::ScriptTexture] {
    if omsi_cfg::vfs::is_sealed(&vehicle.ty.def.path) {
        return &[];
    }
    &vehicle.host.script_textures
}

/// [`save_script_textures`] from the textures' pixels (rgba, width, height), in their order.
pub(crate) fn write_script_textures<P: AsRef<[u8]>>(osn: &Path, textures: &[(P, u32, u32)]) {
    let dir = script_texture_dir(osn);
    let _ = std::fs::remove_dir_all(&dir);
    if textures.is_empty() || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for (i, (rgba, width, height)) in textures.iter().enumerate() {
        if let Err(e) = image::save_buffer(
            dir.join(format!("{i}.png")),
            rgba.as_ref(),
            *width,
            *height,
            image::ColorType::Rgba8,
        ) {
            log::warn!("saving script texture {i} beside {}: {e}", osn.display());
        }
    }
}

/// Put the script textures saved beside the situation `osn` back on the bus. How many.
pub(crate) fn restore_script_textures(
    osn: &Path,
    vehicle: &mut omsi_sim::VehicleInstance,
) -> usize {
    let dir = script_texture_dir(osn);
    let mut n = 0;
    for (i, st) in vehicle.host.script_textures.iter_mut().enumerate() {
        let Ok(img) = image::open(dir.join(format!("{i}.png"))) else {
            continue;
        };
        let img = img.to_rgba8();
        n += usize::from(st.restore(img.width(), img.height(), img.into_raw()));
    }
    n
}

/// The situation file a session was started from (as `apply_situation` finds it).
pub(crate) fn situation_file(args: &Args) -> Option<PathBuf> {
    let rel = args.situation.as_ref()?;
    Some(if Path::new(rel).is_absolute() {
        PathBuf::from(rel)
    } else {
        omsi_cfg::resolve_path(&args.root, rel)
    })
}

/// The depot file of a vehicle for this map: `--hof`, else the hof named by the map's
/// `[aigroup_depot]`, else the first .hof next to the .bus file.
pub(crate) fn find_hof(
    args: &Args,
    world: &World,
    vt: &omsi_sim::VehicleType,
) -> Option<std::sync::Arc<omsi_vehicle::Hof>> {
    find_hof_named(args.hof.as_deref(), world, vt)
}

/// [`find_hof`] with the depot asked for (`--hof`) given alone.
pub(crate) fn find_hof_named(
    hof: Option<&str>,
    world: &World,
    vt: &omsi_sim::VehicleType,
) -> Option<std::sync::Arc<omsi_vehicle::Hof>> {
    let dir = vt.def.dir();
    let mut names: Vec<String> = Vec::new();
    if let Some(h) = hof {
        names.push(h.to_string());
    }
    names.extend(
        world
            .map()
            .ailists
            .groups
            .iter()
            .filter_map(|g| g.hof.clone()),
    );
    // every wanted name in order: the bus's own depot files first (by file name, then by
    // the [name] inside), then the map's depot as another vehicle folder has it (a mod bus
    // brings only the depot of its own map: see `omsi_vehicle::hof::depot_anywhere`)
    for n in &names {
        if let Some(h) = omsi_vehicle::hof::depot_in(dir, n) {
            log::info!("using depot file {} (name {n})", h.path.display());
            return Some(std::sync::Arc::new(h));
        }
    }
    // the bus's own depot of the same place under another name (its Spandau 2019 where the
    // map's buses use Spandau 1986: its displays know its own codes and pictures, #896)
    let wanted: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
    if let Some(h) = omsi_vehicle::hof::depot_like(dir, &wanted) {
        log::info!(
            "using depot file {} (the bus's own of {wanted:?})",
            h.path.display()
        );
        return Some(std::sync::Arc::new(h));
    }
    for n in &names {
        if let Some(h) = omsi_vehicle::hof::depot_anywhere(n) {
            log::info!(
                "{} has no depot file '{n}'; using {}",
                dir.display(),
                h.path.display()
            );
            return Some(std::sync::Arc::new(h));
        }
    }
    // a map without a depot of its own: the bus's depot named like the map (#896)
    let folder = world
        .map_dir
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let hints = [
        world.global.name.as_str(),
        world.global.friendly_name.as_str(),
        folder.as_str(),
    ];
    if let Some(h) = omsi_vehicle::hof::depot_like(dir, &hints) {
        log::info!("using depot file {} (named like the map)", h.path.display());
        return Some(std::sync::Arc::new(h));
    }
    let h = omsi_vehicle::hof::first_depot(dir)?;
    log::info!("using depot file {}", h.path.display());
    Some(std::sync::Arc::new(h))
}

pub(crate) fn start_clock(args: &Args) -> omsi_sim::SimClock {
    omsi_sim::SimClock::starting(args.date.as_deref(), args.day_of_year, &args.time)
}

/// Fill the arguments from a situation file (`.osn`): the original's saved game state.
pub(crate) fn apply_situation(args: &mut Args) -> Result<()> {
    let Some(rel) = args.situation.clone() else {
        return Ok(());
    };
    // (an absolute path is the file itself: a situation saved elsewhere, a test's)
    let path = if Path::new(&rel).is_absolute() {
        PathBuf::from(&rel)
    } else {
        omsi_cfg::resolve_path(&args.root, &rel)
    };
    let sit = omsi_content::Situation::load(&path)
        .map_err(|e| anyhow!("loading {}: {e}", path.display()))?;
    log::info!(
        "situation \"{}\": map {} time {:?} vehicles {}",
        sit.name,
        sit.map,
        sit.time,
        sit.vehicles.len()
    );
    apply_situation_parsed(&sit, args);
    Ok(())
}

pub(crate) fn apply_situation_parsed(sit: &omsi_content::situation::Situation, args: &mut Args) {
    args.situation_odometer_km = None;
    args.map = sit.map.replace('\\', "/");
    // A map from an archive was saved as its whole path (`\Users\…\Archives\x.zip\Maps\
    // Novi Sad\global.cfg`), which then went after the root and the game closed at once:
    // from its `maps/` folder on, as every map is named.
    args.map = content_relative(&args.map, "maps");
    args.date = Some(format!("{}-01-01", sit.time.0));
    args.day_of_year = Some(sit.time.1);
    args.time = format!("{:02}:{:02}:{}", sit.time.2, sit.time.3, sit.time.4 as i32);
    if let Some(w) = &sit.weather {
        args.weather = Some(w.clone());
    }
    args.schedule = true;
    args.no_menu = true;
    // the player's vehicle: [ismyVehicle] or [myvehicle] index
    let mine = sit
        .vehicles
        .iter()
        .position(|v| v.is_my_vehicle)
        .or_else(|| {
            usize::try_from(sit.my_vehicle)
                .ok()
                .filter(|&i| i < sit.vehicles.len())
        });
    // Older openOMSI wrote ordinal ids here, not mileage: 1 for the player, then 2+k
    // for placed buses (or 2+k alone without a player). Recognize the complete old
    // writer's pattern, including its description, so genuine OMSI starts at 8..10 km
    // survive and even the tenth legacy bus does not acquire a 10 km reading.
    let legacy_odometer_ids = sit.description.starts_with("Saved by the openOMSI at ")
        && sit
            .vehicles
            .iter()
            .enumerate()
            .all(|(i, v)| v.odometer_km == (i + if mine == Some(0) { 1 } else { 2 }) as f64);
    // the map's tile grid first: a position is a tile and a place in it, and a
    // `[worldcoordinates]` map's tiles are ~372 m and scaled onto the grid
    let global_path = omsi_cfg::resolve_path(&args.root, &args.map);
    let in_the_depot = match omsi_map::GlobalCfg::load(&global_path) {
        Ok(g) => {
            omsi_map::configure_grid(&g);
            !g.bays.is_empty()
        }
        Err(e) => {
            log::warn!("situation: map {}: {e}", global_path.display());
            false
        }
    };
    if let Some(i) = mine {
        let v = &sit.vehicles[i];
        args.bus = Some(content_relative(&v.file.replace('\\', "/"), "vehicles"));
        // tile-local x, height, y, then the body's rotation as a Direct3D quaternion
        // (x, y, z, w; y is up): a bus standing level has (0, sin a/2, 0, cos a/2) with a
        // its heading. "Linie 5" (0, 0.976, 0, -0.219) is 205.3 degrees, along the road
        // there; reading the pair as sin/cos of the heading itself turned it by half.
        let (x, y) = omsi_map::tile_local_to_world(v.tile.0, v.tile.1, v.pos[0], v.pos[2]);
        let heading = situation_heading(&v.orientation);
        // (with its height: a bus saved on a bridge stays on it)
        args.spawn = Some(format!("{x},{y},{heading},{}", v.pos[1]));
        if !v.paint.trim().is_empty() {
            args.hof = Some(v.paint.clone());
        }
        if args.riders == 0 {
            args.riders = v.riders;
        }
        if in_the_depot {
            args.depot = v.depot.clone();
        }
        args.situation_next_stop = None;
        if v.timetable.len() >= 2 {
            args.line = Some(v.timetable[0].clone());
            args.tour = Some(v.timetable[1].clone());
            args.situation_next_stop = v.timetable.get(3).and_then(|s| s.trim().parse().ok());
            // the third value is the trip of the tour under way (0 = the first); the duty
            // goes on from there with the rest of the tour, as it was driven (taken as a
            // picked trip, it was the whole duty, and the next save wrote it as trip 0 of
            // a one-trip duty: the game after that started at the tour's first trip, #653)
            if let Some(t) = v
                .timetable
                .get(2)
                .and_then(|t| t.trim().parse::<usize>().ok())
            {
                args.trip = Some((t + 1).to_string());
                args.whole_tour = true;
            }
        }
        args.situation_vars = v.vars.iter().map(|(n, x)| (n.clone(), *x as f32)).collect();
        args.situation_odometer_km = saved_odometer_km(v, legacy_odometer_ids);
        // the livery it was driven in: the scheme's index is the `Colorscheme` variable (the
        // bus came back in its default paint - the variable alone repaints nothing). -1 is
        // the default paint, which is what loads unless the starter named one itself with
        // `--paint`: Bus Company Simulator starts its buses as `--situation laststn.osn
        // --paint N` over a situation whose vehicle says -1, and clearing the paint named
        // there put every one of them in plain white (#3748).
        if let Some((_, c)) = v
            .vars
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("Colorscheme"))
            .filter(|(_, c)| *c >= 0.0)
        {
            args.paint = Some(format!("{}", *c as i64));
        }
        args.situation_strvars = v.string_vars.clone();
        args.situation_cars = v.cars.clone();
        log::info!(
            "situation: player {} at {:?} line {:?} tour {:?} hof {:?}, {} vars",
            v.file,
            args.spawn,
            args.line,
            args.tour,
            args.hof,
            v.vars.len()
        );
    } else {
        log::warn!("situation: no player vehicle found");
    }
    // the vehicles placed besides the one driven: they stand where they were saved, in the
    // state their variables say (lights, doors, the engine), as OMSI loads them
    args.situation_others = sit
        .vehicles
        .iter()
        .enumerate()
        .filter(|(i, v)| Some(*i) != mine && v.coupled_with.is_none())
        .map(|(_, v)| {
            let (x, y) = omsi_map::tile_local_to_world(v.tile.0, v.tile.1, v.pos[0], v.pos[2]);
            let paint = v
                .vars
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("Colorscheme"))
                .filter(|(_, c)| *c >= 0.0)
                .map(|(_, c)| format!("{}", *c as i64));
            crate::cli::SituationOther {
                bus: content_relative(&v.file.replace('\\', "/"), "vehicles"),
                spawn: format!("{x},{y},{},{}", situation_heading(&v.orientation), v.pos[1]),
                hof: Some(v.paint.clone()).filter(|p| !p.trim().is_empty()),
                paint,
                vars: v.vars.iter().map(|(n, x)| (n.clone(), *x as f32)).collect(),
                strvars: v.string_vars.clone(),
                cars: v.cars.clone(),
                odometer_km: saved_odometer_km(v, legacy_odometer_ids),
            }
        })
        .collect();
    if !args.situation_others.is_empty() {
        log::info!(
            "situation: {} more vehicle(s) placed",
            args.situation_others.len()
        );
    }
}

/// Prefer OMSI's saved total; old openOMSI only kept it in the script variables.
/// A new bus starts at least at 8 km (Omsi.exe 0x7D1E42), so smaller header values
/// are placeholders. The old writer's ordinal pattern also excludes its 8, 9, 10...
/// ids; rejecting every reading below 10 would discard legitimate OMSI situations.
fn saved_odometer_km(
    v: &omsi_content::situation::SituationVehicle,
    legacy_ids: bool,
) -> Option<f64> {
    if !legacy_ids && v.odometer_km.is_finite() && v.odometer_km >= 8.0 {
        return Some(v.odometer_km);
    }
    let var = |name: &str| {
        v.vars
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, x)| *x)
    };
    let km = var("kmcounter_km")?;
    let metres = var("kmcounter_m").unwrap_or(0.0);
    let total = km + metres / 1000.0;
    (km.is_finite()
        && metres.is_finite()
        && km >= 0.0
        && (0.0..1000.0).contains(&metres)
        && total.is_finite()
        && total >= 8.0)
        .then_some(total)
}

/// Build a `.osn` situation from the running world: map, clock, weather and every vehicle
/// with its script variables (the player's marked as `[ismyVehicle]`). Like OMSI, only
/// the vehicles the player placed are written - never the AI traffic, which a loaded
/// situation brings back by itself (every stock situation holds exactly one vehicle; the
/// AI cars within 900 m written before came back in OMSI as placed, standing vehicles).
pub(crate) fn build_situation(
    args: &Args,
    world: &scene::World,
    clock: &omsi_sim::SimClock,
    weather: Option<&str>,
    player: Option<&Player>,
    placed: &[&Player],
    camera: &Camera,
    duty: Option<&crate::schedule::PlayerDuty>,
    name: &str,
) -> omsi_content::situation::Situation {
    use omsi_content::situation::{Situation, SituationVehicle};
    let rel = |p: &std::path::Path| -> String {
        p.strip_prefix(&args.root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('/', "\\")
    };
    let vehicle_record = |v: &omsi_sim::VehicleInstance, mine: bool| -> SituationVehicle {
        let (tile, (lx, ly)) = omsi_map::world_to_tile_local(v.position.x, v.position.y);
        // the body's rotation as OMSI writes it: a quaternion (x, y, z, w) about the up axis,
        // then three more numbers (zero for a standing vehicle)
        let h = v.heading.to_radians() / 2.0;
        let orientation = [0.0, h.sin(), 0.0, h.cos(), 0.0, 0.0, 0.0, 0.0, 0.0];
        let vars: Vec<(String, f64)> =
            v.ty.program
                .var_names
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    (
                        n.clone(),
                        v.state.vars.get(i).copied().unwrap_or(0.0) as f64,
                    )
                })
                .collect();
        let string_vars: Vec<(String, String)> =
            v.ty.program
                .str_var_names
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    (
                        n.clone(),
                        v.state.str_vars.get(i).cloned().unwrap_or_default(),
                    )
                })
                .collect();
        SituationVehicle {
            file: rel(&v.ty.def.path),
            pos: [lx, v.position.z, ly],
            orientation,
            tile,
            odometer_km: v.odometer_km(),
            paint: saved_hof_name(v),
            coupled_with: None,
            is_my_vehicle: mine,
            vars,
            string_vars,
            timetable: Vec::new(),
            riders: if mine {
                v.host.humans_count.max(0.0) as usize
            } else {
                0
            },
            depot: args.depot.clone().filter(|_| mine),
            cars: v.car_states(),
        }
    };
    let mut vehicles = Vec::new();
    let mut my = -1;
    if let Some(p) = player {
        my = 0;
        let mut rec = vehicle_record(&p.vehicle, true);
        // the duty: line, tour, the trip under way and its next stop (OMSI writes two more
        // numbers whose meaning is not settled; they are left at 0 and not read back)
        if let Some(d) = duty {
            rec.timetable = vec![
                d.line.clone(),
                d.tour.clone(),
                (d.first_trip + d.trip_index).to_string(),
                d.next_stop.to_string(),
                "0".into(),
                "0".into(),
            ];
        }
        vehicles.push(rec);
    }
    // and the vehicles placed besides it, standing where they are (only the driven one was
    // written: a session continued with the last one alone, #139)
    for q in placed {
        vehicles.push(vehicle_record(&q.vehicle, false));
    }
    let (cam_tile, cam_local) = omsi_map::world_to_tile_local(camera.position.x, camera.position.y);
    Situation {
        path: Default::default(),
        name: name.to_string(),
        name_chosen: false,
        description: format!(
            "Saved by the openOMSI at {:02}:{:02}",
            (clock.time / 3600.0) as i32,
            ((clock.time % 3600.0) / 60.0) as i32
        ),
        map: rel(&world.global.path),
        weather: weather.map(|w| w.to_string()),
        time: (
            clock.year,
            clock.day_of_year,
            (clock.time / 3600.0) as i32,
            ((clock.time % 3600.0) / 60.0) as i32,
            (clock.time % 60.0) as f64,
        ),
        // the map camera is written in the centre tile's frame
        center_tile: cam_tile,
        map_cam: vec![
            cam_local.0,
            camera.position.z,
            cam_local.1,
            camera.yaw as f64,
            camera.pitch as f64,
            25.0,
        ],
        ego_pos: vec![10.0, 0.0, 10.0, 0.0, 0.0],
        timetable_active: args.schedule,
        my_vehicle: my,
        view: 0,
        vehicles,
    }
}

/// The heading (degrees clockwise from north) of a situation vehicle's rotation quaternion
/// (x, y, z, w with y up, as OMSI writes it).
pub(crate) fn situation_heading(q: &[f64; 9]) -> f64 {
    (2.0 * q[1].atan2(q[3]).to_degrees()).rem_euclid(360.0)
}

/// The key `Inputs/keyboard.cfg` gives `ticket_give`, as the key names file spells it.
pub(crate) fn ticket_key_name(root: &Path, bindings: &[omsi_content::KeyBinding]) -> String {
    key_name(root, bindings, "ticket_give").unwrap_or_else(|| "T".into())
}

pub(crate) fn key_name(
    root: &Path,
    bindings: &[omsi_content::KeyBinding],
    action: &str,
) -> Option<String> {
    let b = bindings
        .iter()
        .find(|b| b.action.eq_ignore_ascii_case(action) && b.scan_code != 0)?;
    let names =
        omsi_content::input::load_key_names(&root.join("Inputs/ENG.kyb")).unwrap_or_default();
    let key = names
        .iter()
        .find(|(c, _)| *c == b.scan_code)
        .map(|(_, n)| n.clone())
        .unwrap_or_else(|| format!("key {}", b.scan_code));
    let mut out = String::new();
    for (bit, name) in [
        (omsi_content::input::KEY_CTRL, "Ctrl+"),
        (omsi_content::input::KEY_SHIFT, "Shift+"),
        (omsi_content::input::KEY_ALT, "Alt+"),
    ] {
        if b.modifier & bit != 0 {
            out.push_str(name);
        }
    }
    Some(out + &key)
}

/// A content path saved whole (a map or bus from an archive or the content folder:
/// `/Users/…/Archives/x.zip/Maps/Novi Sad/global.cfg`) from its `folder` (`maps`,
/// `vehicles`) on, as the game names content; went after the root, it closed the game.
fn content_relative(path: &str, folder: &str) -> String {
    let p = path.replace('\\', "/");
    if !(p.starts_with('/') || p.get(1..2) == Some(":")) {
        return p;
    }
    match p.to_ascii_lowercase().rfind(&format!("/{folder}/")) {
        Some(i) => p[i + 1..].to_string(),
        None => p,
    }
}

fn saved_hof_name(v: &omsi_sim::VehicleInstance) -> String {
    v.host
        .hof
        .as_deref()
        .map(omsi_vehicle::hof::Hof::depot_name)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn situation_preserves_selected_hof_file_stem_over_shared_name() {
        let mut v = crate::schedule::tests::script_test_vehicle("{frame}\n{end}\n", "", "");
        v.host.hof = Some(std::sync::Arc::new(omsi_vehicle::Hof {
            name: "Shared".into(),
            path: std::path::PathBuf::from("HOF2.hof"),
            ..Default::default()
        }));
        let mut args = Args::parse_from(["openomsi", "--hof", "HOF1"]);
        apply_situation_parsed(
            &omsi_content::Situation {
                vehicles: vec![omsi_content::situation::SituationVehicle {
                    is_my_vehicle: true,
                    paint: saved_hof_name(&v),
                    ..Default::default()
                }],
                ..Default::default()
            },
            &mut args,
        );
        assert_eq!(args.hof.as_deref(), Some("HOF2"));
    }

    #[test]
    fn a_save_knows_its_depot_bus_on_the_depots_map_only() {
        let root = std::env::temp_dir().join(format!("omsi_depot_save_{}", std::process::id()));
        for (map, bays) in [
            ("yard", "[openomsi_bays]\n1\n0\n0\n0\n0\n12\n0\n"),
            ("town", ""),
        ] {
            let dir = root.join("maps").join(map);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("global.cfg"), format!("[name]\n{map}\n\n{bays}")).unwrap();
        }
        let load = |map: &str, saved: Option<&str>| {
            let mut args = Args::parse_from(["openomsi", "--depot", "given"]);
            args.root = root.clone();
            apply_situation_parsed(
                &omsi_content::Situation {
                    map: format!("maps\\{map}\\global.cfg"),
                    vehicles: vec![omsi_content::situation::SituationVehicle {
                        is_my_vehicle: true,
                        depot: saved.map(Into::into),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                &mut args,
            );
            args.depot
        };
        assert_eq!(load("yard", Some("b7")).as_deref(), Some("b7"));
        assert_eq!(load("yard", None), None, "another bus");
        assert_eq!(load("town", Some("b7")).as_deref(), Some("given"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saved_odometer_prefers_the_header_and_recovers_legacy_variables() {
        use omsi_content::situation::SituationVehicle;
        let mut v = SituationVehicle {
            odometer_km: 75556.639,
            vars: vec![
                ("KMCOUNTER_KM".into(), 12345.0),
                ("kmcounter_m".into(), 678.0),
            ],
            ..Default::default()
        };
        assert_eq!(saved_odometer_km(&v, false), Some(75556.639));
        for placeholder in [1.0, 2.0, 8.0, 9.0, 10.0] {
            v.odometer_km = placeholder;
            assert_eq!(saved_odometer_km(&v, true), Some(12345.678));
        }
        v.odometer_km = 1.0;
        assert_eq!(saved_odometer_km(&v, false), Some(12345.678));
        v.vars.clear();
        assert_eq!(saved_odometer_km(&v, true), None);
        for actual in [8.0, 8.5, 9.9] {
            v.odometer_km = actual;
            assert_eq!(saved_odometer_km(&v, false), Some(actual));
        }
        v.odometer_km = f64::NAN;
        v.vars = vec![("kmcounter_km".into(), f64::INFINITY)];
        assert_eq!(saved_odometer_km(&v, false), None);
    }

    #[test]
    fn legacy_odometer_ids_fall_back_for_player_and_placed_buses() {
        use omsi_content::situation::{Situation, SituationVehicle};
        let mut sit = Situation {
            description: "Saved by the openOMSI at 08:45".into(),
            vehicles: (1..=10)
                .map(|id| SituationVehicle {
                    odometer_km: id as f64,
                    is_my_vehicle: id == 1,
                    vars: vec![
                        ("kmcounter_km".into(), 12000.0 + id as f64),
                        ("kmcounter_m".into(), 125.0),
                    ],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut args = Args::parse_from(["openomsi"]);
        apply_situation_parsed(&sit, &mut args);
        assert_eq!(args.situation_odometer_km, Some(12001.125));
        assert_eq!(args.situation_others[0].odometer_km, Some(12002.125));
        assert_eq!(args.situation_others[8].odometer_km, Some(12010.125));
        sit.vehicles[0].vars.clear();
        apply_situation_parsed(&sit, &mut args);
        assert_eq!(args.situation_odometer_km, None);
    }

    #[test]
    fn a_bus_saved_in_its_default_paint_comes_back_in_it() {
        let sit = omsi_content::situation::Situation {
            vehicles: vec![omsi_content::situation::SituationVehicle {
                file: "Vehicles/MAN_NL_NG/MAN_EN92.bus".into(),
                is_my_vehicle: true,
                vars: vec![("Colorscheme".into(), -1.0)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut args = crate::cli::Args::parse_from(["openomsi"]);
        apply_situation_parsed(&sit, &mut args);
        assert_eq!(args.paint, None);
    }

    /// #3748: Bus Company Simulator names the paint on the command line over a situation
    /// whose vehicle is in its default paint (-1); the paint named is the one it wears.
    #[test]
    fn a_paint_named_with_the_situation_wins_over_its_default_paint() {
        let sit = omsi_content::situation::Situation {
            vehicles: vec![omsi_content::situation::SituationVehicle {
                file: "Vehicles/MAN_NL_NG/MAN_EN92.bus".into(),
                is_my_vehicle: true,
                vars: vec![("Colorscheme".into(), -1.0)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut args = crate::cli::Args::parse_from(["openomsi", "--paint", "156"]);
        apply_situation_parsed(&sit, &mut args);
        assert_eq!(args.paint.as_deref(), Some("156"));
    }

    #[test]
    fn situation_others_preserve_their_colorscheme() {
        let sit = omsi_content::situation::Situation {
            map: "maps/Berlin/global.cfg".into(),
            vehicles: vec![
                omsi_content::situation::SituationVehicle {
                    file: "Vehicles/MAN_SD200/MAN_SD77.bus".into(),
                    is_my_vehicle: true,
                    odometer_km: 10001.125,
                    vars: vec![("Colorscheme".into(), 1.0)],
                    ..Default::default()
                },
                omsi_content::situation::SituationVehicle {
                    file: "Vehicles/MAN_NL_NG/MAN_EN92.bus".into(),
                    is_my_vehicle: false,
                    odometer_km: 20002.375,
                    vars: vec![("Colorscheme".into(), 4.0)],
                    string_vars: vec![("destination".into(), "  Manual destination  ".into())],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut args = crate::cli::Args::parse_from(["openomsi"]);
        apply_situation_parsed(&sit, &mut args);
        assert_eq!(args.paint.as_deref(), Some("1"));
        assert_eq!(args.situation_odometer_km, Some(10001.125));
        assert_eq!(args.situation_others.len(), 1);
        assert_eq!(args.situation_others[0].paint.as_deref(), Some("4"));
        assert_eq!(args.situation_others[0].odometer_km, Some(20002.375));
        assert_eq!(
            args.situation_others[0].strvars,
            vec![("destination".into(), "  Manual destination  ".into())]
        );
    }

    /// #653: a saved duty goes on at the trip of the tour it was saved on, with the rest of
    /// the tour after it.
    #[test]
    fn a_saved_duty_goes_on_at_its_trip() {
        let sit = omsi_content::situation::Situation {
            map: "maps/Berlin/global.cfg".into(),
            vehicles: vec![omsi_content::situation::SituationVehicle {
                file: "Vehicles/MAN_SD200/MAN_SD77.bus".into(),
                is_my_vehicle: true,
                timetable: ["137", "4", "3", "2", "0", "0"].map(String::from).to_vec(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut args = crate::cli::Args::parse_from(["openomsi"]);
        apply_situation_parsed(&sit, &mut args);
        assert_eq!(
            (
                args.line.as_deref(),
                args.tour.as_deref(),
                args.trip.as_deref()
            ),
            (Some("137"), Some("4"), Some("4"))
        );
        assert!(args.whole_tour);
        assert_eq!(args.situation_next_stop, Some(2));
    }

    #[test]
    fn legacy_and_invalid_saved_stop_fields_keep_legacy_selection() {
        let mut args = crate::cli::Args::parse_from(["openomsi"]);
        for fields in [
            vec!["109", "65104", "16"],
            vec!["109", "65104", "16", "-1"],
            vec!["109", "65104", "16", "invalid"],
            vec![],
        ] {
            args.situation_next_stop = Some(9);
            let sit = omsi_content::situation::Situation {
                vehicles: vec![omsi_content::situation::SituationVehicle {
                    is_my_vehicle: true,
                    timetable: fields.into_iter().map(String::from).collect(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            apply_situation_parsed(&sit, &mut args);
            assert_eq!(args.situation_next_stop, None);
        }
    }

    #[test]
    fn a_string_only_snapshot_is_a_resume() {
        let mut args = crate::cli::Args::parse_from(["openomsi"]);
        assert!(!args.is_resuming());
        args.situation_strvars
            .push(("destination".into(), "Manual".into()));
        assert!(args.is_resuming());
    }

    #[test]
    fn an_odometer_only_snapshot_is_a_resume() {
        let mut args = Args::parse_from(["openomsi"]);
        args.situation_odometer_km = Some(75556.639);
        assert!(args.is_resuming());
    }

    #[test]
    fn negative_or_oob_my_vehicle_without_flag_does_not_panic() {
        for my_vehicle in [-1, -42, 5] {
            let sit = omsi_content::situation::Situation {
                my_vehicle,
                vehicles: vec![omsi_content::situation::SituationVehicle {
                    file: "Trains/Tram.ovh".into(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut args = Args::parse_from(["openomsi"]);
            apply_situation_parsed(&sit, &mut args);
            assert_eq!(
                (args.situation_others.len(), args.spawn.as_deref()),
                (1, None)
            );
        }
    }
}
