//! The launcher's data side: what the window asks for (maps, buses, lines, tours, the
//! roadbook, weather, profiles, settings) and how a duty is turned into a command line for
//! the game. Everything here is plain functions over the OMSI content crates; the window
//! (the game binary's `launcher` module, drawn with wgpu) calls them directly, and
//! `cli()` exposes the same functions to a terminal (`omsi-launcher --cli ...`).
//!
//! `install` runs mod installs as background jobs, `index` caches the content lists and
//! tells the page when they changed, `instances` keeps track of the games started.

#![recursion_limit = "256"]

pub mod achievements;
pub mod ai_list_profiles;
pub mod ai_lists;
pub mod campaign;
pub mod company;
pub mod crash;
pub mod depot;
mod file_dialog;
mod game_setting_options;
mod graphics_profile_transfer;
#[cfg(test)]
mod graphics_profile_transfer_tests;
pub use game_setting_options::game_setting_options;
pub mod auto_setup;
mod graphics_profiles;
mod hof_sync;
pub mod i18n;
pub mod index;
pub mod input_profiles;
pub mod install;
pub mod instances;
mod logbook;
pub mod map_uses;
pub mod min_fps;
pub mod mods;
pub mod optimise;
pub mod plugin_catalog;
pub mod plugin_settings;
pub mod plugins;
mod settings;
pub mod storage;
pub use graphics_profile_transfer::{export_graphics_profile, import_graphics_profile};
pub use graphics_profiles::*;
use logbook::xp_of;
pub use settings::*;
mod situations;
mod trip_paths;
pub use situations::{
    SavedSituation, delete_situation, last_situation, rename_situation, saved_situations,
};
pub use trip_paths::{network_routes, trip_path};

pub use file_dialog::{pick_file, pick_folder, pick_graphics_profile, pick_hofs, pick_mod};
pub use hof_sync::{MapHofOffer, add_shared_hofs, share_map_hofs};

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------------------
// configuration: where the game and the OMSI content are

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    /// The OMSI 2 folder (maps, Vehicles, ...).
    pub root: String,
    /// The `omsi` game binary.
    pub game: String,
    /// The current profile name.
    pub profile: String,
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub fn data_dir() -> PathBuf {
    // (made once: asked for dozens of times a second - the launcher's frames, its polls - and
    // made each time, two system calls for a folder that was there)
    static MADE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let d = omsi_cfg::folders::user_dir().unwrap_or_else(|| home().join(".openomsi"));
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if made.as_ref() != Some(&d) && std::fs::create_dir_all(&d).is_ok() {
        *made = Some(d.clone());
    }
    d
}

/// The cache folder (`cache` in the settings folder, or the one chosen for it, #2906).
pub fn cache_dir() -> PathBuf {
    omsi_cfg::folders::cache_of(&data_dir())
}

fn config_path() -> PathBuf {
    data_dir().join("launcher.json")
}

/// A complete installation of the original OMSI 2 (the same test the game makes: it refuses
/// to start on anything else).
fn is_omsi_root(p: &Path) -> bool {
    omsi_cfg::missing_original_essentials(p).is_empty()
}

/// Where the game binary is: the configured path, next to the launcher, or the
/// development build in the source tree.
fn find_game(configured: &str) -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    // the game that came with this launcher first: a path remembered from an older
    // installation (`target/release/omsi` of the days before the rename) kept starting an
    // old build after every update - the new pause menu "was not there" on macOS
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join(if cfg!(windows) {
                "openomsi.exe"
            } else {
                "openomsi"
            }));
        }
    }
    if !configured.trim().is_empty() {
        let c = PathBuf::from(configured.trim());
        // (only a game of today's name: the old `omsi` binary is not taken any more)
        let stem = c
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if stem == "openomsi" {
            cands.push(c);
        }
    }
    if let Some(p) = std::env::var_os("OPENOMSI_BIN") {
        cands.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        for a in exe.ancestors().skip(1).take(7) {
            cands.push(a.join("openomsi"));
            cands.push(a.join("openomsi.exe"));
            cands.push(a.join("target").join("release").join("openomsi"));
            cands.push(a.join("target").join("release").join("openomsi.exe"));
            cands.push(a.join("Resources").join("openomsi"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for a in cwd.ancestors().take(4) {
            cands.push(a.join("target").join("release").join("openomsi"));
        }
    }
    cands.push(data_dir().join("openomsi"));
    cands.into_iter().find(|p| p.is_file())
}

/// The last search for the OMSI folder: (the places given first, what was found).
static FOUND: std::sync::Mutex<Option<(Vec<PathBuf>, Option<PathBuf>)>> =
    std::sync::Mutex::new(None);

/// The OMSI folder: configured, remembered by the game, or found in any usual place
/// (beside the program, Steam libraries, Wine bottles, the user's folders).
fn find_root(configured: &str) -> Option<PathBuf> {
    let mut first: Vec<PathBuf> = Vec::new();
    if !configured.trim().is_empty() {
        first.push(PathBuf::from(configured.trim()));
    }
    if let Some(p) = omsi_cfg::flags::OMSI_ROOT.live_os() {
        first.push(PathBuf::from(p));
    }
    if let Ok(t) = omsi_cfg::vfs::read_text(&home().join(".openomsi-root")) {
        first.push(PathBuf::from(t.trim()));
    }
    // searching the disk costs a moment: once per process is enough (until the settings
    // are saved again, see `save_config`)
    let mut g = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, v)) = g.as_ref() {
        if *k == first && v.as_ref().map(|p| is_omsi_root(p)).unwrap_or(true) {
            return v.clone();
        }
    }
    let r = omsi_cfg::find_original_install(&first);
    if let Some(p) = &r {
        // the game finds it the same way next time
        let _ = std::fs::write(
            home().join(".openomsi-root"),
            p.to_string_lossy().as_bytes(),
        );
    }
    *g = Some((first, r.clone()));
    r
}

pub fn load_config() -> Config {
    let mut c: Config = std::fs::read_to_string(config_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if let Some(r) = find_root(&c.root) {
        c.root = r.to_string_lossy().to_string();
    }
    if let Some(g) = find_game(&c.game) {
        c.game = g.to_string_lossy().to_string();
    }
    if c.profile.trim().is_empty() {
        // a first start takes the driver OMSI 2 had last ([last_driver] of its options.cfg)
        c.profile = Path::new(&c.root)
            .is_dir()
            .then(|| omsi_options(Path::new(&c.root)))
            .flatten()
            .and_then(|o| o.last_driver)
            .unwrap_or_else(|| "Driver".into());
    }
    c
}

pub fn save_config(c: &Config) -> Result<()> {
    omsi_cfg::write_whole(&config_path(), &serde_json::to_vec_pretty(c)?)?;
    // the folder is looked for again: a folder that was not a complete OMSI 2 when it was
    // first chosen (still being copied, a part missing) and is now stayed "not found" until
    // the launcher was restarted, however often it was chosen and saved again
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}

/// The OMSI 2 folder the launcher works with (configured or found).
pub fn root_dir() -> Result<PathBuf> {
    root()
}

/// The game program a duty is started with (see `find_game`).
pub fn game_binary() -> Option<PathBuf> {
    find_game(&load_config().game)
}

/// Where a content path (`maps/Grundorf/picture.jpg`) is: the content folder and the
/// archives first, then the OMSI 2 folder.
pub fn content_path(rel: &str) -> Result<PathBuf> {
    resolve_content(rel)
}

/// The buses the map's ailists.cfg gives a tour's AI group on `date` (#1886: to drive a
/// model the AI drives on it): of a depot group each vehicle type with a bus that runs
/// that day - the file, the first such bus's repaint and fleet number -, else the group's
/// vehicles, the most likely first. (file, paint, number)
pub fn tour_buses(map: &str, group: &str, date: &str) -> Vec<(String, String, String)> {
    let want = group.trim();
    let (Ok(dir), Some(day)) = (resolve_content(map), omsi_map::ailists::date_code(date)) else {
        return Vec::new();
    };
    let Some(dir) = dir.parent().filter(|_| !want.is_empty()) else {
        return Vec::new();
    };
    let lists = omsi_map::ailists::ailists_with_chrono(
        dir,
        &omsi_map::ailists::active_chrono_dirs(dir, day),
    );
    let Some(g) = lists
        .groups
        .iter()
        .find(|g| g.name.trim().eq_ignore_ascii_case(want))
    else {
        return Vec::new();
    };
    let file = |f: &str| f.trim().replace('\\', "/");
    let mut depot: Vec<(String, String, String)> = g
        .typgroups
        .iter()
        .filter_map(|t| {
            t.entries
                .iter()
                .find(|e| e.from.is_none_or(|f| f <= day) && e.to.is_none_or(|to| day <= to))
                .map(|e| {
                    (
                        file(&t.file),
                        e.paint.trim().to_string(),
                        e.number.trim().to_string(),
                    )
                })
        })
        .collect();
    // (a type listed in several groups of the depot: once)
    let mut seen = std::collections::HashSet::new();
    depot.retain(|(f, _, _)| seen.insert(f.to_ascii_lowercase()));
    if !depot.is_empty() {
        return depot;
    }
    let mut v: Vec<_> = g.vehicles.iter().collect();
    v.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    v.into_iter()
        .map(|v| {
            (
                file(&v.file),
                String::new(),
                v.number.clone().unwrap_or_default().trim().to_string(),
            )
        })
        .collect()
}

/// The depot file a bus uses on `map` on `date`: the map's own buses' of that day (chrono
/// scenarios move it - Berlin's 1994 depot has 137, 1986's 92), one of the bus's carrying
/// the line driven, its own of that name or named like the map, else the first (#896).
pub fn default_hof(
    map: Option<&MapInfo>,
    bus: Option<&VehicleInfo>,
    date: &str,
    line: Option<&str>,
) -> String {
    let on_date = map.and_then(|m| {
        let dir = resolve_content(&m.file).ok()?;
        omsi_map::ailists::depot_hof_on(dir.parent()?, omsi_map::ailists::date_code(date)?)
    });
    let want = on_date
        .or_else(|| map.map(|m| m.hof.clone()))
        .unwrap_or_default();
    let Some(v) = bus else { return want };
    let names: Vec<&str> = v.hofs.iter().map(|h| h.as_str()).collect();
    let like =
        |hints: &[&str]| omsi_vehicle::hof::closest_name(&names, hints).map(|i| v.hofs[i].clone());
    let map_hints: Vec<String> = map
        .map(|m| {
            vec![
                m.name.clone(),
                m.friendly.clone(),
                m.file
                    .trim_end_matches("/global.cfg")
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string(),
            ]
        })
        .unwrap_or_default();
    let map_hints: Vec<&str> = map_hints.iter().map(|h| h.as_str()).collect();
    let with_line = match (line, root()) {
        (Some(line), Ok(r)) => depot_names_with_line(&r, &v.file, line),
        _ => Vec::new(),
    };
    // (not over the map's own depot borrowed from elsewhere when it carries the line: a bus
    // without it took a depot of its folder that had a line of the same number - the map's was
    // no longer given to a bus that lacks it, #1837)
    let map_depot_has_line = match (line, want.is_empty()) {
        (Some(line), false) => depot_has_line(&want, line) == Some(true),
        _ => false,
    };
    let with_line = match (line, map, root()) {
        (Some(line), Some(m), Ok(r)) if with_line.is_empty() && !map_depot_has_line => {
            depot_names_with_line(&r, &m.file, line)
        }
        _ => with_line,
    };
    if !with_line.is_empty()
        && !map_depot_has_line
        && !with_line.iter().any(|h| h.eq_ignore_ascii_case(&want))
    {
        let names: Vec<&str> = with_line.iter().map(|h| h.as_str()).collect();
        let hints: Vec<&str> = std::iter::once(want.as_str())
            .chain(map_hints.iter().copied())
            .collect();
        let pick = omsi_vehicle::hof::closest_name(&names, &hints).unwrap_or(0);
        return with_line[pick].clone();
    }
    v.hofs
        .iter()
        .find(|h| h.eq_ignore_ascii_case(&want))
        .cloned()
        .or_else(|| like(&[want.as_str()]))
        .or(Some(want.clone()).filter(|w| !w.is_empty()))
        .or_else(|| like(&map_hints))
        .or_else(|| v.hofs.iter().find(|h| !is_own_depot(h)).cloned())
        .unwrap_or_default()
}

pub(crate) fn root() -> Result<PathBuf> {
    let c = load_config();
    let r = PathBuf::from(&c.root);
    if c.root.trim().is_empty() {
        return Err(anyhow!(i18n::tr(
            "no OMSI 2 folder configured (set it under Setup)"
        )));
    }
    let missing = omsi_cfg::missing_original_essentials(&r);
    if !missing.is_empty() {
        return Err(anyhow!(i18n::trf(
            "{folder} is not a complete OMSI 2 installation (missing: {missing}); choose the original game's folder under Setup",
            &[("folder", &r.display()), ("missing", &missing.join(", "))]
        )));
    }
    Ok(r)
}

/// The game's own content folder: the folder of the game binary, laid out like OMSI 2
/// (Vehicles, maps, Sceneryobjects ...). Installed mods live here; the game searches it
/// before the original installation.
pub fn content_dir() -> Option<PathBuf> {
    // the same rules as the game: $OMSI_CONTENT or the folder openomsi-folders.cfg names,
    // else the folder of the game binary (beside the bundle when the binary sits inside a
    // macOS .app)
    let dir = match omsi_cfg::folders::content_override() {
        Some(d) => d,
        None => {
            let c = load_config_raw();
            let game = find_game(&c.game)?;
            let dir = game.parent()?.to_path_buf();
            let beside = if dir.ends_with("Contents/MacOS") {
                dir.parent()?.parent()?.parent()?.to_path_buf()
            } else {
                dir
            };
            let cand = omsi_cfg::content_folder_of(&beside);
            if !omsi_cfg::is_programs_folder(&cand)
                && (cand.exists() || std::fs::create_dir_all(&cand).is_ok())
                && omsi_cfg::is_writable(&cand)
            {
                cand
            } else {
                data_dir().join("content")
            }
        }
    };
    let _ = omsi_cfg::ensure_content_layout(&dir);
    register_roots(&dir);
    Some(dir)
}

/// Tell the OMSI readers about the content folder, the archives used in place in its
/// `Archives` folder and the OMSI folder (in that order, as the game has them), so a path
/// inside one is also looked for in the others (a repaint's `.cti`, a map in an archive).
fn register_roots(content: &Path) {
    static DONE: std::sync::Once = std::sync::Once::new();
    let content = content.to_path_buf();
    DONE.call_once(|| {
        omsi_cfg::add_content_root(content.clone());
        mount_archives(&content);
    });
    // the OMSI folder - also one chosen under Setup while the launcher runs (it was only
    // looked for once, at the start, and a folder set later was never a root)
    if let Some(r) = find_root(&load_config_raw().root) {
        omsi_cfg::add_content_root(r);
        // openOMSI's own content after it, as the game has it (#712)
        if let Some(own) = omsi_cfg::builtin::content_root() {
            omsi_cfg::add_content_root(own);
        }
    }
}

/// Mount the archives in `<content>/Archives` that are not mounted yet (an install may
/// have put one there, or the user did), each as a content root in front of the OMSI
/// folder. Archives that went away stay mounted until the launcher restarts.
fn mount_archives(content: &Path) {
    let dir = content.join(install::ARCHIVES);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut zips: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|e| e.eq_ignore_ascii_case("zip"))
                    .unwrap_or(false)
        })
        .collect();
    zips.sort();
    let mounted: Vec<PathBuf> = omsi_cfg::vfs::mounts()
        .iter()
        .map(|m| m.path().to_path_buf())
        .collect();
    for z in zips.into_iter().filter(|z| !mounted.contains(z)) {
        mount_archive(&z);
    }
}

/// Mount one archive of the content folder for the lists.
pub(crate) fn mount_archive(zip: &Path) {
    match omsi_cfg::vfs::mount_zip(zip) {
        Ok(m) => match find_root(&load_config_raw().root) {
            Some(r) => omsi_cfg::add_content_root_before(m, &r),
            None => omsi_cfg::add_content_root(m),
        },
        Err(e) => {
            log_to_file(&format!("archive {}: {e}", zip.display()));
        }
    }
}

/// The archives of the content folder that are mounted, in name order.
fn archive_roots(content: &Path) -> Vec<PathBuf> {
    let dir = content.join(install::ARCHIVES);
    let mut v: Vec<PathBuf> = omsi_cfg::vfs::mounts()
        .iter()
        .map(|m| m.path().to_path_buf())
        .filter(|p| p.starts_with(&dir) && p.exists())
        .collect();
    v.sort();
    v
}

/// A JSON file of the player's, its default when there is none. A damaged one is copied to
/// `<name>.damaged` before it counts as none: the next save writes over it.
pub fn read_json<T: Default + serde::de::DeserializeOwned>(p: &Path) -> Result<T> {
    let bytes = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", p.display())),
    };
    serde_json::from_slice(&bytes).or_else(|e| {
        let mut name = p.file_name().unwrap_or_default().to_os_string();
        name.push(".damaged");
        let copy = p.with_file_name(name);
        std::fs::write(&copy, &bytes).with_context(|| format!("writing {}", copy.display()))?;
        log_to_file(&format!(
            "{} is damaged ({e}), kept as {}",
            p.display(),
            copy.display()
        ));
        Ok(T::default())
    })
}

fn load_config_raw() -> Config {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// `rel` (a path as the game takes it, `Vehicles/Foo/foo.bus`) in the content folder if it
/// is there, else in the OMSI folder.
fn resolve_content(rel: &str) -> Result<PathBuf> {
    let root = root()?;
    for b in bases() {
        if b == root {
            continue;
        }
        let p = omsi_cfg::resolve_path(&b, rel);
        if omsi_cfg::vfs::exists(&p) {
            return Ok(p);
        }
    }
    Ok(omsi_cfg::resolve_path(&root, rel))
}

/// The folders the lists are made of: the content folder first, then the archives used in
/// place (mounted as folders), then the OMSI folder.
fn bases() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(c) = content_dir() {
        mount_archives(&c);
        v.push(c.clone());
        v.extend(archive_roots(&c));
    }
    if let Ok(r) = root() {
        v.push(r);
        v.extend(omsi_cfg::builtin::content_root());
    }
    // buses in publisher packs, after every plain folder, as the game mounts them
    if let Some(c) = content_dir() {
        v.extend(omsi_cfg::publisher::mount_vehicle_packs(&c, &v));
    }
    v
}

/// Entries of `rel` (e.g. "Vehicles") across the content folder and the OMSI 2 folder;
/// a name in the content folder hides the same name in the installation.
fn merged_entries(rel: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let dirs: Vec<PathBuf> = bases().iter().map(|b| b.join(rel)).collect();
    for d in dirs {
        for (name, _) in omsi_cfg::vfs::list_dir(&d).unwrap_or_default() {
            if seen.insert(name.to_string_lossy().to_ascii_lowercase()) {
                out.push(d.join(name));
            }
        }
    }
    out.sort();
    out
}

/// Folders of `rel` by name across the content folder and the OMSI folder: each name with
/// all its copies, the content folder's first (a mod may add files to a stock folder).
fn merged_folders(rel: &str) -> Vec<(String, Vec<PathBuf>)> {
    let mut out: Vec<(String, Vec<PathBuf>)> = Vec::new();
    let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for base in bases() {
        let dir = base.join(rel);
        let Some(list) = omsi_cfg::vfs::list_dir(&dir) else {
            continue;
        };
        let mut names: Vec<PathBuf> = list
            .into_iter()
            .filter(|(_, is_dir)| *is_dir)
            .map(|(n, _)| dir.join(n))
            .collect();
        names.sort();
        for p in names {
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            if name.starts_with('.') {
                continue;
            }
            // (by an index: thousands of folders compared each with all before took long)
            match at.get(&name.to_ascii_lowercase()) {
                Some(&i) => out[i].1.push(p),
                None => {
                    at.insert(name.to_ascii_lowercase(), out.len());
                    out.push((name, vec![p]));
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
    out
}

/// Is `p` in the content folder (a mod) rather than the OMSI folder?
/// (An archive used in place lies in the content folder's `Archives` too.)
fn in_content(p: &Path) -> bool {
    content_dir().map(|c| p.starts_with(c)).unwrap_or(false)
}

// ---------------------------------------------------------------------------------------
// mods: sorting a mod's folders into the content folder, the way it would be copied into
// an OMSI 2 installation by hand

#[derive(Serialize, Clone, Debug)]
pub struct ModsStatus {
    pub content_dir: String,
    /// (folder, number of entries)
    pub folders: Vec<(String, usize)>,
    pub inbox: String,
    /// What lies in the inbox now.
    pub inbox_items: Vec<String>,
    /// Packs waiting in Mods/waiting for the bus they belong to.
    pub waiting: Vec<String>,
    /// Archives used in place (in `<content>/Archives`): (name, size in bytes).
    pub archives: Vec<(String, u64)>,
    /// Free space on the content folder's disk (bytes).
    pub free_bytes: u64,
    /// What an earlier, interrupted install left and was removed now.
    pub cleaned: Vec<String>,
    pub jobs: Vec<install::Progress>,
    pub hof_warnings: Vec<String>,
    pub hof_offers: Vec<MapHofOffer>,
    /// Every mod, one by one (see `mods`).
    pub installed: Vec<mods::Mod>,
}

/// Start installing the mod at `src` (a folder, .zip, .7z or .rar) into the content folder in the
/// background; `mode` is "auto" (unpack, or use a .zip in place when it does not fit; .7z
/// and .rar are always unpacked),
/// "extract" or "inplace".
pub fn start_install(src: &Path, mode: &str) -> Result<install::Progress> {
    let content = content_dir()
        .ok_or_else(|| anyhow!(i18n::tr("no game binary configured, so no content folder")))?;
    if !src.exists() {
        return Err(anyhow!("{} does not exist", src.display()));
    }
    let from_inbox = install::is_inbox(&content, src);
    let job = install::start(
        content,
        root().ok(),
        src.to_path_buf(),
        install::InstallMode::parse(mode),
        from_inbox,
    );
    Ok(job.snapshot())
}

/// How big the mod at `src` is unpacked, what is free, and whether it can be used in place.
pub fn inspect_mod(src: &Path) -> Result<install::SourceInfo> {
    let content = content_dir()
        .ok_or_else(|| anyhow!(i18n::tr("no game binary configured, so no content folder")))?;
    install::inspect(&content, root().ok().as_deref(), src)
}

/// Install the mod at `src` and wait for it (the terminal), printing the progress.
pub fn install_mod_blocking(
    src: &Path,
    mode: &str,
    cancel_after_ms: Option<u64>,
) -> Result<install::Progress> {
    let content = content_dir()
        .ok_or_else(|| anyhow!(i18n::tr("no game binary configured, so no content folder")))?;
    Ok(install::run_blocking(
        content,
        root().ok(),
        src.to_path_buf(),
        install::InstallMode::parse(mode),
        cancel_after_ms.map(std::time::Duration::from_millis),
        true,
    ))
}

fn inbox_entries(content: &Path) -> Vec<PathBuf> {
    let inbox = content.join("Mods");
    let Ok(rd) = std::fs::read_dir(&inbox) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            !(name.starts_with('.')
                || name.eq_ignore_ascii_case("installed")
                || name.eq_ignore_ascii_case(install::WAITING)
                || name.eq_ignore_ascii_case(install::PLUGINS_HELD)
                || name.eq_ignore_ascii_case(install::UNINSTALLED)
                || name.eq_ignore_ascii_case(mods::DISABLED)
                || name.eq_ignore_ascii_case(mods::replaced::REPLACED)
                || name.eq_ignore_ascii_case("README.txt"))
                && (p.is_dir()
                    || p.extension()
                        .map(|x| {
                            ["zip", "7z", "rar"]
                                .iter()
                                .any(|ext| x.eq_ignore_ascii_case(ext))
                        })
                        .unwrap_or(false))
        })
        .collect();
    v.sort();
    v
}

/// (size, newest time, files) of a file or a folder tree.
fn tree_signature(p: &Path) -> (u64, u64, u64) {
    let Ok(md) = std::fs::symlink_metadata(p) else {
        return (0, 0, 0);
    };
    let t = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    if !md.is_dir() {
        return (md.len(), t, 1);
    }
    let mut acc = (0, t, 0);
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let (s, m, n) = tree_signature(&e.path());
            acc = (acc.0 + s, acc.1.max(m), acc.2 + n);
        }
    }
    acc
}

/// The inbox watcher: something dropped into Mods/ is installed once it has stopped
/// growing (the same size and time on two looks at least two seconds apart); packs in
/// Mods/waiting are installed once their bus is. Returns the sources of the jobs started.
fn watch_inbox(content: &Path) -> Vec<String> {
    struct Seen {
        sig: (u64, u64, u64),
        at: std::time::Instant,
        started: bool,
        /// When the signature was last read (a big folder whose install failed is looked
        /// at again only now and then).
        checked: std::time::Instant,
    }
    static SEEN: std::sync::Mutex<Option<std::collections::HashMap<PathBuf, Seen>>> =
        std::sync::Mutex::new(None);
    // a mod deleted from Mods/installed is taken out of the lists (#819)
    let gone = install::uninstall_removed(content);
    for g in &gone {
        log_line(&format!(
            "mods: {g} was deleted from Mods/installed - uninstalled, its folders are in Mods/{}/{g}",
            install::UNINSTALLED
        ));
    }
    if !gone.is_empty() {
        omsi_cfg::content_changed();
    }
    let mut started = Vec::new();
    let mut guard = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = guard.get_or_insert_with(Default::default);
    let waiting_dir = content.join("Mods").join(install::WAITING);
    let items = inbox_entries(content);
    // On installs with many packages, linear contains() made this a quadratic
    // scan on every launcher poll. Keep the membership test O(1).
    let present: std::collections::HashSet<&PathBuf> = items.iter().collect();
    seen.retain(|p, _| present.contains(p) || (p.starts_with(&waiting_dir) && p.exists()));
    for p in items {
        if install::is_busy(&p) {
            continue;
        }
        let now = std::time::Instant::now();
        // Reading every file in a large mod tree for *every* UI poll consumed CPU
        // and storage bandwidth while the package was still being copied. Check a
        // growing package at most once per second; completed installs retain their
        // existing 30-second recheck. The two-second stable-size requirement stays.
        if seen.get(&p).is_some_and(|s| {
            now.duration_since(s.checked)
                < if s.started {
                    std::time::Duration::from_secs(30)
                } else {
                    std::time::Duration::from_secs(1)
                }
        }) {
            continue;
        }
        let sig = tree_signature(&p);
        if let Some(s) = seen.get_mut(&p) {
            s.checked = now;
        }
        match seen.get_mut(&p) {
            Some(s) if s.sig == sig => {
                if !s.started && now.duration_since(s.at) >= std::time::Duration::from_secs(2) {
                    s.started = true;
                    install::start(
                        content.to_path_buf(),
                        root().ok(),
                        p.clone(),
                        install::InstallMode::Auto,
                        true,
                    );
                    started.push(p.to_string_lossy().to_string());
                }
            }
            // new, still growing (a copy in progress), or changed after a failed try
            _ => {
                seen.insert(
                    p.clone(),
                    Seen {
                        sig,
                        at: now,
                        started: false,
                        checked: now,
                    },
                );
            }
        }
    }
    let busy = install::jobs().iter().any(|j| j.finished.is_none());
    if !busy {
        for p in install::waiting_ready(content, root().ok().as_deref()) {
            let sig = tree_signature(&p);
            if seen
                .get(&p)
                .map(|s| s.started && s.sig == sig)
                .unwrap_or(false)
            {
                continue;
            }
            seen.insert(
                p.clone(),
                Seen {
                    sig,
                    at: std::time::Instant::now(),
                    started: true,
                    checked: std::time::Instant::now(),
                },
            );
            install::start(
                content.to_path_buf(),
                root().ok(),
                p.clone(),
                install::InstallMode::Extract,
                true,
            );
            started.push(p.to_string_lossy().to_string());
        }
    }
    started
}

/// Install everything in the inbox (and the waiting packs whose bus is there) now, and
/// wait (the terminal's `mods`).
pub fn install_inbox_blocking() -> Vec<install::Progress> {
    let Some(content) = content_dir() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in inbox_entries(&content)
        .into_iter()
        .chain(install::waiting_ready(&content, root().ok().as_deref()))
    {
        let job = install::start(
            content.clone(),
            root().ok(),
            p,
            install::InstallMode::Auto,
            true,
        );
        while job.snapshot().finished.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        out.push(job.snapshot());
    }
    out
}

pub fn mods_status() -> Result<ModsStatus> {
    let content = content_dir()
        .ok_or_else(|| anyhow!(i18n::tr("no game binary configured, so no content folder")))?;
    let cleaned = install::cleanup_stale(&data_dir(), Some(&content));
    let (hof_offers, hof_warnings) = hof_sync::offers();
    let folders = omsi_cfg::CONTENT_FOLDERS
        .iter()
        .map(|f| {
            let n = std::fs::read_dir(content.join(f))
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                        .count()
                })
                .unwrap_or(0);
            (f.to_string(), n)
        })
        .collect();
    let names = |v: Vec<PathBuf>| {
        v.iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .collect::<Vec<_>>()
    };
    let waiting: Vec<PathBuf> = std::fs::read_dir(content.join("Mods").join(install::WAITING))
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    let mut archives: Vec<(String, u64)> = std::fs::read_dir(content.join(install::ARCHIVES))
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .map(|x| x.eq_ignore_ascii_case("zip"))
                        .unwrap_or(false)
                })
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().to_string(),
                        e.metadata().map(|m| m.len()).unwrap_or(0),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    archives.sort();
    Ok(ModsStatus {
        content_dir: content.to_string_lossy().to_string(),
        folders,
        inbox: content.join("Mods").to_string_lossy().to_string(),
        inbox_items: names(inbox_entries(&content)),
        waiting: names(waiting),
        archives,
        free_bytes: install::free_space(&content).unwrap_or(0),
        cleaned,
        jobs: install::jobs(),
        hof_warnings,
        hof_offers,
        installed: mods::list(&content),
    })
}

/// Switch the mod `id` of the content folder off or on (see `mods::set_enabled`); its name.
pub fn mod_set_enabled(id: &str, on: bool) -> Result<String> {
    let content = content_dir()
        .ok_or_else(|| anyhow!(i18n::tr("no game binary configured, so no content folder")))?;
    mods::set_enabled(&content, id, on)
}

/// Delete the mod `id` of the content folder (see `mods::remove`); its name.
pub fn mod_remove(id: &str) -> Result<String> {
    let content = content_dir()
        .ok_or_else(|| anyhow!(i18n::tr("no game binary configured, so no content folder")))?;
    mods::remove(&content, id)
}

pub fn mod_remove_preview(id: &str) -> Result<map_uses::Plan> {
    let content = content_dir()
        .ok_or_else(|| anyhow!(i18n::tr("no game binary configured, so no content folder")))?;
    mods::remove_preview(&content, id)
}

/// What the page asks every few seconds: whether the content changed (then it asks for the
/// lists again), the install jobs and the running games. It also starts the inbox installs.
#[derive(Serialize, Clone, Debug)]
pub struct Poll {
    pub stamp: String,
    pub jobs: Vec<install::Progress>,
    pub instances: Vec<instances::Instance>,
    /// The games that ended within the last half hour (as long as the registry keeps them):
    /// how each ended (its exit code, or killed by Stop) and its log, apart from the running ones.
    pub ended: Vec<instances::Instance>,
    /// Inbox items whose install started with this poll.
    pub started: Vec<String>,
}

pub fn poll() -> Result<Poll> {
    let content = content_dir();
    let started = content.as_deref().map(watch_inbox).unwrap_or_default();
    let stamp = index::content_stamp(
        &bases(),
        content.as_ref().map(|c| c.join("Mods")).as_deref(),
    );
    // (only the games still running in `instances`: an ended one stays listed a while for its
    // log, in `ended`, not as running)
    let (running, ended) = instances::list().into_iter().partition(|i| i.running);
    Ok(Poll {
        stamp,
        jobs: install::jobs(),
        instances: running,
        ended,
        started,
    })
}

// ---------------------------------------------------------------------------------------
// content lists

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MapInfo {
    pub name: String,
    pub friendly: String,
    pub file: String,
    pub description: String,
    pub entry_points: Vec<EntryInfo>,
    /// The depot file (`.hof` name) the map's own buses use, from ailists.cfg.
    pub hof: String,
    /// Installed as a mod (in the content folder).
    #[serde(default)]
    pub installed: bool,
    /// The years the map's `[years]` (global.cfg) allows, first and last, when it sets any;
    /// a date outside them is moved in ([`fit_date_to_years`]).
    #[serde(default)]
    pub year_span: Option<(i32, i32)>,
    /// The transport modes the map is built for (`[bus_transport]` ... in global.cfg); empty:
    /// every vehicle may run on it.
    #[serde(default)]
    pub transport: Vec<String>,
}

/// The span of years a map's `[years]` allows: none for `0 0`; no first year when the first
/// is 0, no last when the last is 0 or before the first.
fn year_span_of(g: &omsi_map::GlobalCfg) -> Option<(i32, i32)> {
    match g.years {
        (first, last) if first <= 0 && last <= 0 => None,
        (first, last) => {
            let from = if first > 0 { first } else { i32::MIN };
            let to = if last > 0 && last >= from {
                last
            } else {
                i32::MAX
            };
            Some((from, to))
        }
    }
}

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// `date` (YYYY-MM-DD) fitted to a map's year span, as OMSI 2 starts a map on a day it
/// allows so that its AI lists, chrono and timetables fit: the same day in the nearest
/// allowed year (29 February becomes the 28th where that year has none). A date inside the
/// span, or one that is no date, is kept.
pub fn fit_date_to_years(date: &str, span: Option<(i32, i32)>) -> String {
    let mut fields = date.trim().splitn(3, '-').map(|f| f.trim().parse::<i32>());
    let (Some((from, to)), Some(Ok(year)), Some(Ok(month)), Some(Ok(day))) =
        (span, fields.next(), fields.next(), fields.next())
    else {
        return date.to_string();
    };
    if (from..=to).contains(&year) {
        return date.to_string();
    }
    let year = year.clamp(from, to);
    let day = if (month, day) == (2, 29) && !is_leap_year(year) {
        28
    } else {
        day
    };
    format!("{year:04}-{month:02}-{day:02}")
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct EntryInfo {
    pub index: i32,
    pub name: String,
}

pub fn list_maps() -> Result<Vec<MapInfo>> {
    root()?;
    let lang = content_language();
    let mut out = Vec::new();
    let mut keys = Vec::new();
    for (folder, dirs) in merged_folders("maps") {
        // a map is one folder: the first copy that has a global.cfg
        let Some(d) = dirs
            .into_iter()
            .find(|d| omsi_cfg::vfs::is_file(&d.join("global.cfg")))
        else {
            continue;
        };
        let key = format!("map|{lang}|{}", d.display());
        let mut stamped = vec![d.clone(), d.join("global.cfg"), d.join("ailists.cfg")];
        stamped.extend(dsc_candidates(&d.join("global.cfg"), lang));
        let stamp = index::files_stamp(&stamped);
        keys.push(key.clone());
        let info: Option<MapInfo> = index::cached(&key, stamp, || read_map(&d, &folder, lang));
        out.extend(info);
    }
    index::save("map|", Some(&keys));
    if out.is_empty() {
        log_empty("maps", "global.cfg");
    }
    Ok(out)
}

/// Say in launcher.log where a list that came out empty was looked for: each folder of
/// `rel` and how many entries it has (a player whose lists stay empty sends the log).
fn log_empty(rel: &str, what: &str) {
    let places: Vec<String> = bases()
        .iter()
        .map(|b| {
            let d = b.join(rel);
            match omsi_cfg::vfs::list_dir(&d) {
                Some(l) => format!("{} ({} entries)", d.display(), l.len()),
                None => format!(
                    "{} (cannot be read: {})",
                    d.display(),
                    std::fs::read_dir(&d)
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "not a folder".into())
                ),
            }
        })
        .collect();
    log_line(&format!(
        "{rel}: nothing with a {what} found in {}",
        if places.is_empty() {
            "no folder (no OMSI 2 folder and no content folder)".to_string()
        } else {
            places.join(", ")
        }
    ));
}

/// The map in `d` and the files its entry is read from beyond the stamped ones (the tiles,
/// when their entry objects are its entry points).
fn read_map(d: &Path, folder: &str, lang: &str) -> (Option<MapInfo>, Vec<PathBuf>) {
    let mut g = match omsi_map::GlobalCfg::load(&d.join("global.cfg")) {
        Ok(g) => g,
        Err(e) => {
            log_line(&format!(
                "maps: {} cannot be read ({e:#}) - not listed",
                d.join("global.cfg").display()
            ));
            return (None, Vec::new());
        }
    };
    // A map from OMSI 1 lists no entry points in global.cfg: the game takes them from the
    // entry objects of its tiles (`GlobalCfg::add_object_entry_points`). Only then are the
    // tiles read here - the list of maps stays quick.
    let mut deps = Vec::new();
    if g.entry_points.is_empty() {
        g.add_object_entry_points();
        deps = g
            .tiles
            .iter()
            .map(|t| omsi_cfg::resolve_path(g.dir(), &t.file))
            .collect();
    }
    // `global_ENG.dsc` (the language of the settings) names and describes the map
    let dsc = find_dsc(&d.join("global.cfg"), lang);
    let friendly = dsc
        .as_ref()
        .and_then(|x| x.name.first().cloned())
        .unwrap_or_else(|| g.friendly_name.trim().to_string());
    let description = dsc
        .map(|x| x.description)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| g.description.trim().to_string());
    let mut entries: Vec<EntryInfo> = g
        .entry_points
        .iter()
        .map(|e| EntryInfo {
            index: e.index,
            name: e.name.trim().to_string(),
        })
        .collect();
    // the game's --entry is the position in the list, not the index field; several
    // entries often share a name (one per stop position), so number them
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let total: std::collections::HashMap<String, usize> =
        entries
            .iter()
            .fold(std::collections::HashMap::new(), |mut m, e| {
                *m.entry(e.name.clone()).or_default() += 1;
                m
            });
    for (i, e) in entries.iter_mut().enumerate() {
        e.index = i as i32;
        let n = seen.entry(e.name.clone()).or_default();
        *n += 1;
        if total.get(&e.name).copied().unwrap_or(0) > 1 {
            e.name = format!("{} ({})", e.name, n);
        }
    }
    // (the depot groups' first: a plain car group's name line is no depot)
    let hof = omsi_map::ailists::AiLists::load(&d.join("ailists.cfg"))
        .ok()
        .and_then(|l| {
            l.groups
                .iter()
                .filter(|g| g.is_depot)
                .chain(l.groups.iter())
                .find_map(|g| g.hof.clone())
        })
        .unwrap_or_default();
    (
        Some(MapInfo {
            name: if g.name.trim().is_empty() {
                folder.to_string()
            } else {
                g.name.trim().to_string()
            },
            friendly,
            file: format!("maps/{folder}/global.cfg"),
            description,
            entry_points: entries,
            hof,
            installed: in_content(d),
            year_span: year_span_of(&g),
            transport: g.transport.iter().map(|m| m.name().to_string()).collect(),
        }),
        deps,
    )
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VehicleInfo {
    pub name: String,
    pub manufacturer: String,
    pub type_name: String,
    pub file: String,
    pub folder: String,
    pub description: String,
    /// The original third [friendlyname] line, shown for the bus's standard paint.
    #[serde(default)]
    pub default_paint: String,
    pub paints: Vec<String>,
    pub hofs: Vec<String>,
    /// Installed as a mod (the bus file is in the content folder).
    #[serde(default)]
    pub installed: bool,
    /// Vehicle packs this bus borrows parts from that are not installed (the Ahlheim
    /// Citaro's dashboard, steering wheel and ticket machine come from `Urbino_II`): it
    /// drives, but with holes in the cockpit, as it would in OMSI.
    #[serde(default)]
    pub missing_packs: Vec<String>,
    /// The fleet numbers of the bus's `[number]` list with the plate each comes with
    /// (Omsi.exe's number combo in the vehicle dialog; empty: the bus has no list).
    #[serde(default)]
    pub numbers: Vec<(String, String)>,
    /// The transport modes of the vehicle: what its file declares, else what its shape says.
    #[serde(default)]
    pub transport: Vec<String>,
    /// The variables the bus's paint files set (`[setvar] name value` in a `.cti`), with the
    /// values each is given and the paints that give them. The launcher offers the ones that
    /// choose the onboard computer (an IBIS unit, a ticket printer) in the vehicle's options:
    /// picking one is the same as picking the repaint that names it (#4077).
    #[serde(default)]
    pub variables: Vec<VehicleVariable>,
    /// One of the bus's scripts has the IBIS forward key (`{trigger:IBIS_vor}`) the game's
    /// arrival announcements press; without it they say nothing on this bus (#3281).
    #[serde(default = "yes")]
    pub auto_announce: bool,
}

fn yes() -> bool {
    true
}

/// One variable of a bus's paint files, as the launcher offers it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct VehicleVariable {
    /// The name as the files write it.
    pub name: String,
    /// The launcher shows it as the vehicle's onboard computer (its IBIS, its ticket printer):
    /// its name is one the modding community gives such a unit (`is_onboard_computer`).
    pub onboard_computer: bool,
    /// The values the paints give it, ascending; the paints that give them beside each.
    pub values: Vec<VehicleVariableValue>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct VehicleVariableValue {
    /// The value as the files write it (`1`, `0.5`): what the game's `setvar` takes.
    pub value: String,
    /// The paints (the `[item]`s of the `.cti` files) that set the variable to it.
    pub paints: Vec<String>,
}

/// Whether the modding community names the onboard computer of a bus with this variable: the
/// IBIS and its successors (Atron's AFR4, Almex, Krauth, the IVU box), the ticket printers
/// (Kasse, Drucker) and the cockpit computers of the add-on packs. OMSI has no standard for it
/// - each pack picks a name - so the launcher looks for the words the packs use and offers such
/// a variable as the vehicle's "Onboard computer". A pack that names it differently shows no
/// selector; the word it uses is a line in this list.
pub fn is_onboard_computer(name: &str) -> bool {
    const WORDS: [&str; 17] = [
        "ibis",
        "kasse",
        "kassa",
        "ticket",
        "fahrschein",
        "fahrkarte",
        "entwerter",
        "drucker",
        "printer",
        "bordcomputer",
        "boardcomputer",
        "board_comp",
        "atron",
        "afr4",
        "almex",
        "krauth",
        "ticketbox",
    ];
    let lower = name.to_ascii_lowercase();
    WORDS.iter().any(|w| lower.contains(w))
}

/// The variables of a bus's paints (paint name -> its `[setvar]` lines) as the launcher offers
/// them: one entry per variable, its values ascending, the onboard computers first.
fn vehicle_variables(paints: &[(String, Vec<(String, f32)>)]) -> Vec<VehicleVariable> {
    // (lower-case name, the name as written, its values with the paints that give them)
    let mut by: Vec<(String, String, Vec<(f32, Vec<String>)>)> = Vec::new();
    for (paint, vars) in paints {
        for (name, value) in vars {
            let at = match by
                .iter()
                .position(|(key, _, _)| key.eq_ignore_ascii_case(name))
            {
                Some(at) => at,
                None => {
                    by.push((
                        name.to_ascii_lowercase(),
                        name.trim().to_string(),
                        Vec::new(),
                    ));
                    by.len() - 1
                }
            };
            let values = &mut by[at].2;
            match values.iter_mut().find(|(v, _)| *v == *value) {
                Some((_, paints_here)) => {
                    if !paints_here.iter().any(|p| p.eq_ignore_ascii_case(paint)) {
                        paints_here.push(paint.clone());
                    }
                }
                None => values.push((*value, vec![paint.clone()])),
            }
        }
    }
    let mut out: Vec<VehicleVariable> = by
        .into_iter()
        .map(|(_, name, mut values)| {
            values.sort_by(|a, b| a.0.total_cmp(&b.0));
            VehicleVariable {
                onboard_computer: is_onboard_computer(&name),
                name,
                values: values
                    .into_iter()
                    .map(|(v, mut paints)| {
                        paints.sort();
                        VehicleVariableValue {
                            value: v.to_string(),
                            paints,
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    // the onboard computers first, then by name, so that the one the player wants is at hand
    out.sort_by(|a, b| {
        b.onboard_computer.cmp(&a.onboard_computer).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    out
}

/// Why `vehicle` may not run on `map`, or `None` when it may (a map that names no transport
/// mode takes every vehicle). The game checks the same rule when it starts.
pub fn transport_refusal(map: &MapInfo, vehicle: &VehicleInfo) -> Option<String> {
    let modes = |v: &[String]| -> omsi_cfg::transport::ModeSet {
        v.iter()
            .filter_map(|n| omsi_cfg::transport::TransportMode::from_name(n))
            .collect()
    };
    match omsi_cfg::transport::admit(modes(&map.transport), modes(&vehicle.transport), false) {
        omsi_cfg::transport::Admission::Allowed => None,
        omsi_cfg::transport::Admission::Refused(why) => Some(why),
    }
}

/// Names in older vehicle packs use underscores as spaces.
pub fn display_bus_name(name: &str) -> String {
    name.replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The displayed vehicle type, using its file name when [friendlyname] leaves it empty.
pub fn vehicle_type_label(type_name: &str, path: &Path) -> String {
    if type_name.trim().is_empty() {
        display_bus_name(&path.file_stem().unwrap_or_default().to_string_lossy())
    } else {
        display_bus_name(type_name)
    }
}

/// The vehicle packs whose parts a model file names and that are installed nowhere.
fn missing_packs_of(model: &Path) -> Vec<String> {
    let Ok(text) = omsi_cfg::vfs::read(model) else {
        return Vec::new();
    };
    let text = omsi_cfg::codepage::decode(&text);
    let dir = model.parent().unwrap_or(Path::new("."));
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if !l.starts_with("..") {
            continue;
        }
        let p = omsi_cfg::resolve_path(dir, l);
        // (the game also finds a part from the model's parent folders - `<vehicle>/model`
        // and the vehicle folder for a cfg in `model/Configuration Files`: mesh_path)
        let found = |d: &Path| omsi_cfg::vfs::is_file(&omsi_cfg::resolve_path(d, l));
        if omsi_cfg::vfs::is_file(&p) || dir.ancestors().skip(1).take(2).any(found) {
            continue;
        }
        if let Some(pack) = omsi_cfg::missing_vehicle_pack(&p) {
            if !out.contains(&pack) {
                out.push(pack);
            }
        }
    }
    out
}

/// `[item]` names of every `.cti` in the model's `[CTC]` folders (in every content root):
/// the paint schemes, the folders they were read from, and the `[setvar]`s each sets.
struct PaintScan {
    names: Vec<String>,
    dirs: Vec<PathBuf>,
    /// paint name -> its `[setvar]` lines, in the order the files write them.
    vars: Vec<(String, Vec<(String, f32)>)>,
}

fn paint_schemes(vehicle: &omsi_vehicle::Vehicle) -> PaintScan {
    let mut names: Vec<String> = Vec::new();
    let mut dirs_read: Vec<PathBuf> = Vec::new();
    let mut vars: Vec<(String, Vec<(String, f32)>)> = Vec::new();
    let Some(model_rel) = vehicle.model.as_ref() else {
        return PaintScan {
            names,
            dirs: dirs_read,
            vars,
        };
    };
    let model_path = omsi_cfg::resolve_path(vehicle.dir(), model_rel);
    let Ok(model) = omsi_model::Model::load(&model_path) else {
        return PaintScan {
            names,
            dirs: dirs_read,
            vars,
        };
    };
    for c in &model.ctc {
        let dir = omsi_cfg::resolve_path(vehicle.dir(), &c.path);
        let mut files: Vec<PathBuf> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut copies = omsi_cfg::mirrored_dirs(&dir);
        if !copies.contains(&dir) {
            copies.push(dir.clone());
        }
        for d in copies {
            dirs_read.push(d.clone());
            let Some(list) = omsi_cfg::vfs::list_dir(&d) else {
                continue;
            };
            let mut here: Vec<PathBuf> = list
                .into_iter()
                .map(|(n, _)| d.join(n))
                .filter(|p| {
                    p.extension()
                        .map(|e| e.eq_ignore_ascii_case("cti"))
                        .unwrap_or(false)
                })
                .collect();
            here.sort();
            for f in here {
                if seen.insert(
                    f.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_lowercase(),
                ) {
                    files.push(f);
                }
            }
        }
        for f in files {
            let Ok(cfg) = omsi_cfg::CfgFile::read(&f) else {
                continue;
            };
            let mut r = cfg.reader();
            // (a `[setvar]` belongs to the `[item]` before it, as Omsi.exe files it)
            let mut item: Option<String> = None;
            while let Some(k) = r.next_keyword() {
                match k.as_str() {
                    "item" => {
                        let name = r.str().trim().to_string();
                        item = Some(name.clone()).filter(|n| !n.is_empty());
                        if let Some(name) = &item {
                            if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                                names.push(name.clone());
                            }
                            if !vars.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
                                vars.push((name.clone(), Vec::new()));
                            }
                        }
                    }
                    "setvar" => {
                        let var = r.str().trim().to_string();
                        let value = r.f32();
                        if let Some(item) = &item {
                            if !var.is_empty() {
                                if let Some((_, list)) =
                                    vars.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(item))
                                {
                                    list.push((var, value));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    dirs_read.sort();
    dirs_read.dedup();
    PaintScan {
        names,
        dirs: dirs_read,
        vars,
    }
}

/// The `[name]`s of the depot files in the top-level `HOFs/` folder of every content root
/// (shared by all vehicles; a higher-priority root's file hides the same file name lower down).
fn shared_depot_names() -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut names = Vec::new();
    for base in bases() {
        let dir = base.join("HOFs");
        let mut list = omsi_cfg::vfs::list_dir(&dir).unwrap_or_default();
        list.sort();
        for (n, is_dir) in list {
            let file = n.to_string_lossy().to_ascii_lowercase();
            if is_dir || !file.ends_with(".hof") || !seen.insert(file) {
                continue;
            }
            if let Some(name) = omsi_vehicle::Hof::read_name(&dir.join(&n)) {
                names.push(name.trim().to_string());
            }
        }
    }
    names
}

/// One line into ~/.openomsi/launcher.log.
fn log_line(line: &str) {
    use std::io::Write;
    let p = data_dir().join("launcher.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&p)
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "{now} {line}");
    }
}

pub fn list_vehicles() -> Result<Vec<VehicleInfo>> {
    list_vehicles_progress(|_, _, _| {})
}

/// Is `name` a depot of openOMSI's own content (the test track's)? No bus takes it by itself on
/// a map that does not name it, as in the game (`omsi_vehicle::hof::first_depot`).
fn is_own_depot(name: &str) -> bool {
    omsi_cfg::builtin::content_root().is_some_and(|root| {
        omsi_cfg::vfs::read_dir_paths(&root.join("HOFs"))
            .iter()
            .filter_map(|p| omsi_vehicle::Hof::read_name(p))
            .any(|n| n.trim().eq_ignore_ascii_case(name.trim()))
    })
}

/// The depot files (by `[name]`) beside bus or map file `bus` (relative to `root`) whose IBIS
/// trips carry line `line`, the fullest first, read once per file and line.
pub fn depot_names_with_line(root: &Path, bus: &str, line: &str) -> Vec<String> {
    type Cache = std::collections::HashMap<(PathBuf, String, String), Vec<String>>;
    static CACHE: std::sync::LazyLock<std::sync::Mutex<Cache>> =
        std::sync::LazyLock::new(Default::default);
    let key = (root.to_path_buf(), bus.to_string(), line.to_string());
    if let Some(v) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return v.clone();
    }
    let file = omsi_cfg::resolve_path(root, bus);
    let found: Vec<String> = file
        .parent()
        .map(|dir| {
            let mut hofs: Vec<omsi_vehicle::Hof> = omsi_vehicle::hof::depot_files(dir)
                .into_iter()
                .filter(|p| !omsi_cfg::builtin::is_ours(p))
                .filter_map(|p| omsi_vehicle::Hof::load(&p).ok())
                .filter(|h| h.has_line(line))
                .collect();
            hofs.sort_by_key(|h| std::cmp::Reverse(h.info_trips.len()));
            hofs.into_iter()
                .map(|h| h.name.trim().to_string())
                .collect()
        })
        .unwrap_or_default();
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, found.clone());
    found
}

/// Whether the depot file called `name`, wherever it is installed (the bus's own folder,
/// another bus's, the shared `HOFs/`), carries line `line`; None when there is no such file.
/// Read once per name and line.
pub fn depot_has_line(name: &str, line: &str) -> Option<bool> {
    type Cache = std::collections::HashMap<(String, String), Option<bool>>;
    static CACHE: std::sync::LazyLock<std::sync::Mutex<Cache>> =
        std::sync::LazyLock::new(Default::default);
    let key = (name.trim().to_ascii_lowercase(), line.to_string());
    if let Some(v) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return *v;
    }
    let found = omsi_vehicle::hof::depot_anywhere(name).map(|h| h.has_line(line));
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, found);
    found
}

/// The buses, as `list_vehicles`, with `progress` told after every few folders what they
/// held, how many folders are done and how many there are: a big installation's first
/// reading (thousands of vehicle folders, nothing in the cache yet) takes minutes, and the
/// page showed nothing at all until the last folder was read.
pub fn list_vehicles_progress(
    progress: impl Fn(&[VehicleInfo], usize, usize),
) -> Result<Vec<VehicleInfo>> {
    use rayon::prelude::*;
    root()?;
    let lang = content_language();
    let folders = merged_folders("Vehicles");
    let shared_hofs = shared_depot_names();
    let keys: Vec<String> = folders
        .iter()
        .map(|(_, dirs)| {
            format!(
                "bus5|{lang}|{}",
                dirs.iter()
                    .map(|d| d.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("|")
            )
        })
        .collect();
    let read = |(folder, dirs): &(String, Vec<PathBuf>), key: &String| -> Vec<VehicleInfo> {
        // the stamp covers every copy of the folder and their direct entries (Model/,
        // Script/ ...); the paint folders the entry read are its dependencies
        let mut stamped: Vec<PathBuf> = dirs.clone();
        for d in dirs {
            if let Some(list) = omsi_cfg::vfs::list_dir(d) {
                let mut subs: Vec<PathBuf> = list
                    .into_iter()
                    .filter(|(n, is_dir)| *is_dir && !index::only_media(n))
                    .map(|(n, _)| d.join(n))
                    .collect();
                subs.sort();
                stamped.extend(subs);
            }
        }
        // (what a bus of an encrypted pack says is not written into the index)
        if dirs.iter().any(|d| omsi_cfg::vfs::in_encrypted_pack(d)) {
            return read_vehicle_folder(folder, dirs, lang).0;
        }
        index::cached(key, index::folder_stamp(&stamped), || {
            read_vehicle_folder(folder, dirs, lang)
        })
    };
    // folders side by side (the files of one wait for the disk while another's are parsed),
    // a handful of threads so that a hard disk is not sent seeking all over
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(2, 8),
        )
        .build()
        .ok();
    let mut out = Vec::new();
    let total = folders.len();
    let mut done = 0;
    let mut saved = std::time::Instant::now();
    for (chunk, chunk_keys) in folders.chunks(32).zip(keys.chunks(32)) {
        let lists: Vec<Vec<VehicleInfo>> = match &pool {
            Some(pool) => pool.install(|| {
                chunk
                    .par_iter()
                    .zip(chunk_keys.par_iter())
                    .map(|(f, k)| read(f, k))
                    .collect()
            }),
            None => chunk
                .iter()
                .zip(chunk_keys.iter())
                .map(|(f, k)| read(f, k))
                .collect(),
        };
        let mut batch: Vec<VehicleInfo> = lists.into_iter().flatten().collect();
        // the shared depot files after each bus's own (as the game offers them,
        // `omsi_vehicle::hof::depot_files`; a bus's own of the same name wins) - after the
        // cache, whose stamps cover only the vehicle folders
        for v in batch.iter_mut() {
            for name in &shared_hofs {
                if !v.hofs.iter().any(|h| h.eq_ignore_ascii_case(name)) {
                    v.hofs.push(name.clone());
                }
            }
        }
        done += chunk.len();
        // what was read is kept every few seconds: a first reading left half-way (the
        // launcher closed) starts from there the next time
        if saved.elapsed().as_secs() >= 10 {
            index::save("bus5|", None);
            saved = std::time::Instant::now();
        }
        progress(&batch, done, total);
        out.extend(batch);
    }
    index::save("bus5|", Some(&keys));
    if out.is_empty() {
        log_empty("Vehicles", ".bus file");
    }
    Ok(out)
}

/// The buses of one vehicle folder (all its copies; a bus file in the content folder hides
/// the one of the same name in the OMSI folder), and the folders read besides its own.
fn read_vehicle_folder(
    folder: &str,
    dirs: &[PathBuf],
    lang: &str,
) -> (Vec<VehicleInfo>, Vec<PathBuf>) {
    // Every file of the folder and of the folders in it, however deep: OMSI's bus list looks
    // for `*.bus` and `*.ovh` under Vehicles to any depth (Omsi.exe 0x67bdf9, the search
    // with depth 255) - `Vehicles\Pack\Variant\x.bus` was not listed here (#137). A file of
    // the content folder hides the one at the same place in the installation.
    fn walk(d: &Path, rel: &str, depth: u32, out: &mut Vec<(String, PathBuf)>) {
        let mut list = omsi_cfg::vfs::list_dir(d).unwrap_or_default();
        list.sort();
        for (n, is_dir) in list {
            let name = n.to_string_lossy().to_string();
            let r = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if is_dir {
                if depth > 0 && !name.starts_with('.') && !index::only_media(&n) {
                    walk(&d.join(&n), &r, depth - 1, out);
                }
            } else {
                out.push((r, d.join(&n)));
            }
        }
    }
    let mut files: Vec<PathBuf> = Vec::new();
    let mut rel_of: std::collections::HashMap<PathBuf, String> = std::collections::HashMap::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for d in dirs {
        let mut here = Vec::new();
        walk(d, "", 8, &mut here);
        for (r, f) in here {
            if seen.insert(r.to_ascii_lowercase()) {
                rel_of.insert(f.clone(), r);
                files.push(f);
            }
        }
    }
    let mut out = Vec::new();
    let mut deps = Vec::new();
    if !files.iter().any(|f| {
        f.extension()
            .map(|e| e.eq_ignore_ascii_case("bus") || e.eq_ignore_ascii_case("ovh"))
            .unwrap_or(false)
    }) {
        // textures, or a repaint for a bus that is not installed: nothing to drive
        log_line(&format!(
            "vehicles: Vehicles/{folder} has no .bus file (a repaint or textures for a bus that is not installed?) - not listed"
        ));
        return (out, deps);
    }
    // the depot files beside each bus (a bus in a folder of the pack: those of its folder,
    // else those of the pack's own)
    let hof_dir = |f: &PathBuf| {
        rel_of
            .get(f)
            .map(|r| {
                r.rsplit_once('/')
                    .map(|(d, _)| d.to_ascii_lowercase())
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    };
    let mut hofs_in: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for f in files.iter().filter(|f| {
        f.extension()
            .map(|e| e.eq_ignore_ascii_case("hof"))
            .unwrap_or(false)
    }) {
        // (the name alone: UK depot files carry megabytes of trips)
        if let Some(name) = omsi_vehicle::Hof::read_name(f) {
            hofs_in
                .entry(hof_dir(f))
                .or_default()
                .push(name.trim().to_string());
        }
    }
    // (the scripts a folder's buses share, read once)
    let mut ibis_vor: std::collections::HashMap<PathBuf, bool> = Default::default();
    // OMSI offers what has a [friendlyname]: never the rear section of an articulated bus
    // (its front brings it along), an AI-only variant or a car
    for (f, v) in omsi_vehicle::vehicle::offered_vehicles(&files) {
        let f = &f;
        let stem = f
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_ascii_lowercase();
        // a vehicle file whose model is not there would load as nothing
        let model = v.model.as_ref().map(|m| omsi_cfg::resolve_path(v.dir(), m));
        if !model
            .as_ref()
            .map(|m| omsi_cfg::vfs::is_file(m))
            .unwrap_or(false)
        {
            log_line(&format!(
                "vehicles: {} - its model {} is missing, not listed",
                f.display(),
                model
                    .map(|m| m.display().to_string())
                    .unwrap_or_else(|| "(none)".into())
            ));
            continue;
        }
        let rel = format!(
            "Vehicles/{}/{}",
            folder,
            rel_of.get(f).cloned().unwrap_or_else(|| f
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string())
        );
        let hofs = hofs_in
            .get(&hof_dir(f))
            .or_else(|| hofs_in.get(""))
            .cloned()
            .unwrap_or_default();
        let name = format!("{} {}", v.manufacturer.trim(), v.type_name.trim())
            .trim()
            .to_string();
        let scan = paint_schemes(&v);
        let (paints, paint_dirs) = (scan.names, scan.dirs);
        let variables = vehicle_variables(&scan.vars);
        deps.extend(paint_dirs);
        // `<bus>_ENG.dsc` beside the bus file (the language of the settings) describes it
        let description = find_dsc(f, lang)
            .map(|x| x.description)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| v.description.trim().to_string());
        let missing_packs = model.as_deref().map(missing_packs_of).unwrap_or_default();
        if !missing_packs.is_empty() {
            log_line(&format!(
                "vehicles: {} borrows parts from packs that are not installed: {}",
                f.display(),
                missing_packs.join(", ")
            ));
        }
        out.push(VehicleInfo {
            name: if name.is_empty() { stem.clone() } else { name },
            manufacturer: v.manufacturer.trim().to_string(),
            type_name: v.type_name.trim().to_string(),
            file: rel,
            folder: folder.to_string(),
            description,
            default_paint: v.default_paint.trim().to_string(),
            paints,
            hofs,
            installed: in_content(f),
            missing_packs,
            numbers: v.numbers_with_plates().to_vec(),
            transport: v
                .transport_modes()
                .0
                .iter()
                .map(|m| m.name().to_string())
                .collect(),
            variables,
            auto_announce: v.scripts.scripts.iter().any(|s| {
                *ibis_vor
                    .entry(s.clone())
                    .or_insert_with(|| announce_keys::has_ibis_vor(s))
            }),
        });
    }
    deps.sort();
    deps.dedup();
    // the folders themselves are stamped by the caller
    deps.retain(|d| !dirs.contains(d));
    (out, deps)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WeatherInfo {
    pub name: String,
    pub file: String,
    pub description: String,
    pub fog_m: f32,
    pub temp: f32,
    pub clouds: String,
    pub precip: String,
    pub snow: bool,
    #[serde(default)]
    pub installed: bool,
    /// Saved by the player: it can be replaced and deleted.
    #[serde(default)]
    pub own: bool,
}

pub use omsi_content::weather_choice::metar_airports;
mod announce_keys;
pub use omsi_map::airports::nearest_airport;
mod custom_weather;
pub use custom_weather::{CustomWeather, custom_weather, delete_weather, save_weather};

pub fn list_weather() -> Result<Vec<WeatherInfo>> {
    root()?;
    let mut out = Vec::new();
    let mut keys = Vec::new();
    let lang = content_language();
    let mut files: Vec<PathBuf> = merged_entries("Weather")
        .into_iter()
        .filter(|p| {
            p.extension()
                .map(|e| e.eq_ignore_ascii_case("owt"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    for f in files {
        // the description in the settings' language lives in `<name>_ENG.dsc`
        let mut stamped = vec![f.clone()];
        stamped.extend(dsc_candidates(&f, lang));
        let key = format!("wx2|{lang}|{}", f.display());
        keys.push(key.clone());
        let info: Option<WeatherInfo> = index::cached(&key, index::files_stamp(&stamped), || {
            (read_weather(&f, lang), Vec::new())
        });
        out.extend(info);
    }
    index::save("wx2|", Some(&keys));
    Ok(out)
}

/// A weather's name as the player reads it: the `[name]` of its description in the
/// interface's language - the English one where OMSI has none in that language (the
/// interface's tables translate it further) - else its file's name. OMSI's own angle brackets
/// ("<Best Weather>", which sort it first in its list) are left out.
pub fn weather_name(f: &Path) -> String {
    weather_name_in(f, content_language())
}

/// OMSI 2's own weathers by their English names (its `_ENG.dsc`), which the interface's
/// tables translate for the languages OMSI has no descriptions in; listed here so the
/// translation check knows them as texts the program shows.
pub const STOCK_WEATHER_NAMES: [&str; 9] = [
    "Best Weather",
    "Ground Fog",
    "Twilight Fog",
    "Iciness",
    "Rainy",
    "Summerlike",
    "Heavy Snowfall",
    "Storm",
    "Freezing Wetness",
];

fn weather_name_in(f: &Path, lang: &str) -> String {
    let stem = f
        .file_stem()
        .map(|s| s.to_string_lossy().trim_start_matches('#').to_string())
        .unwrap_or_default();
    find_dsc(f, lang)
        .and_then(|d| {
            d.name.first().map(|n| {
                n.trim()
                    .trim_start_matches('<')
                    .trim_end_matches('>')
                    .trim()
                    .to_string()
            })
        })
        .filter(|n| !n.is_empty())
        .unwrap_or(stem)
}

fn read_weather(f: &Path, lang: &str) -> Option<WeatherInfo> {
    let w = omsi_content::weather::Weather::load(f).ok()?;
    // (the `[name]` of the file is not part of the description: "Ground Fog Heavy ground fog ...")
    let description = find_dsc(f, lang)
        .map(|x| x.description.replace('\n', " "))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| w.description.replace('\n', " "));
    let precip = match w.precip.first().copied().unwrap_or(0.0) as i32 {
        1 => format!(
            "rain {:.0}%",
            w.precip.get(1).copied().unwrap_or(0.0) / 255.0 * 100.0
        ),
        2 => format!(
            "snow {:.0}%",
            w.precip.get(1).copied().unwrap_or(0.0) / 255.0 * 100.0
        ),
        _ => "dry".into(),
    };
    Some(WeatherInfo {
        name: weather_name_in(f, lang),
        file: format!("Weather/{}", f.file_name().unwrap().to_string_lossy()),
        description,
        fog_m: w.fog.0,
        temp: w.temp.0,
        clouds: if w.clouds.0.trim().starts_with("-1") {
            "clear".into()
        } else {
            w.clouds.0.trim().to_string()
        },
        precip,
        snow: w.snow,
        installed: in_content(f),
        own: w.own && in_content(f),
    })
}

/// The content language of the settings (`language=`, English by default): which
/// `<file>_<LANG>.dsc` names and describes maps, buses and weathers.
fn content_language() -> &'static str {
    let text = std::fs::read_to_string(data_dir().join("settings.cfg")).ok();
    language_code(
        settings_from_text(text.as_deref())["language"]
            .as_str()
            .unwrap_or("ENG"),
    )
}

/// The description files OMSI reads for `file` (`global.cfg` -> `global_ENG.dsc`), in the
/// order they are tried: the language itself, then English for a language that has none
/// (German is the files' own language, so German falls back to the file itself).
fn dsc_candidates(file: &Path, lang: &str) -> Vec<PathBuf> {
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut langs = vec![lang];
    if lang != "DEU" && lang != "ENG" {
        langs.push("ENG");
    }
    langs
        .into_iter()
        .map(|l| file.with_file_name(format!("{stem}_{l}.dsc")))
        .collect()
}

/// A `.dsc` file: the `[name]` / `[friendlyname]` lines and the `[description]` text.
struct Dsc {
    name: Vec<String>,
    description: String,
}

fn parse_dsc(text: &str) -> Dsc {
    let mut name = Vec::new();
    let mut desc: Vec<&str> = Vec::new();
    let mut section = "";
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            section =
                if t.eq_ignore_ascii_case("[name]") || t.eq_ignore_ascii_case("[friendlyname]") {
                    "name"
                } else if t.eq_ignore_ascii_case("[description]") {
                    "description"
                } else {
                    ""
                };
            continue;
        }
        match section {
            "name" if !t.is_empty() => name.push(t.to_string()),
            "name" => section = "",
            "description" => desc.push(line.trim_end()),
            _ => {}
        }
    }
    Dsc {
        name,
        description: desc.join("\n").trim().to_string(),
    }
}

fn find_dsc(file: &Path, lang: &str) -> Option<Dsc> {
    dsc_candidates(file, lang)
        .iter()
        .find_map(|p| omsi_cfg::vfs::read(p).ok())
        .map(|b| parse_dsc(&encoding_latin1(&b)))
}

/// OMSI's text files are Latin-1, except that some description files were saved as
/// UTF-16 with a byte-order mark.
fn encoding_latin1(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xFF && b[1] == 0xFE {
        let u: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u);
    }
    if b.len() >= 2 && b[0] == 0xFE && b[1] == 0xFF {
        let u: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u);
    }
    b.iter().map(|&c| c as char).collect()
}

// ---------------------------------------------------------------------------------------
// timetable: lines, tours, trips and the roadbook

#[derive(Serialize, Clone, Debug)]
pub struct StopInfo {
    pub name: String,
    pub arr: f64,
    pub dep: f64,
    /// Seconds after the trip's departure (`arr` is their sum).
    #[serde(skip)]
    pub after: f64,
    /// The bus drives by without calling (`[profile_otherstopping]` 2): lists leave it out.
    pub passed: bool,
}

/// One trip of a tour, as OMSI's timetable dialog lists it: when it leaves, from where to
/// where, on which line, and the trip's (route's) own name.
#[derive(Serialize, Clone, Debug)]
pub struct TripInfo {
    /// The trip file's name ("4 Liman-ZS"): the name the map gives the route.
    pub name: String,
    /// Its place in the tour, 1 = the first (what `--trip` takes, as does its departure).
    pub index: usize,
    /// The line its displays show (a depot run has none).
    pub line: String,
    /// First and last stop.
    pub from: String,
    pub terminus: String,
    pub departure: f64,
    pub arrival: f64,
    pub stops: Vec<StopInfo>,
    pub km: f64,
}

#[derive(Serialize, Clone, Debug)]
pub struct TourInfo {
    /// Whether this same service can be loaded on the previous calendar date.
    pub prep_previous: bool,
    /// Trips beyond 24:00 normally belong to yesterday's tour.
    pub from_yesterday: bool,
    /// Selection identity within a line; the displayed number may repeat on other days.
    pub id: String,
    pub number: String,
    pub ai_group: String,
    pub first: f64,
    pub last: f64,
    /// The days it runs, in words ("Mon-Fri", "Sat", "daily", ...), from its validity mask.
    pub days: String,
    /// It runs on the date asked for (the game's timetable has only these tours that day).
    pub runs: bool,
    /// The first date from the one asked for on which it runs (`YYYY-MM-DD`): the game's
    /// timetable dialog lists only the tours of the chosen day, so a
    /// tour of another day is picked by moving the date to it.
    pub next_run: Option<String>,
    pub trips: Vec<TripInfo>,
}

#[derive(Serialize, Clone, Debug)]
pub struct LineInfo {
    pub name: String,
    pub user_allowed: bool,
    /// The line's ends: the first and the last stop of its longest trip (the trips' own
    /// termini where no trip has two stops).
    pub termini: Vec<String>,
    pub tours: Vec<TourInfo>,
}

impl LineInfo {
    /// Older saved choices contain just the tour number. Prefer today's variant when
    /// upgrading those choices, while exact IDs keep an explicit other-day selection.
    pub fn tour(&self, selection: &str) -> Option<&TourInfo> {
        self.tours
            .iter()
            .find(|t| t.id == selection)
            .or_else(|| self.tours.iter().find(|t| t.number == selection && t.runs))
            .or_else(|| self.tours.iter().find(|t| t.number == selection))
    }
}

/// Which of a trip's `n` stations its profile has the bus pass without calling. None on a trip
/// that calls at fewer than two (a depot run passes them all): its stations are all it has.
fn passed_stations(profile: Option<&omsi_timetable::TripProfile>, n: usize) -> Vec<bool> {
    let mut passed = vec![false; n];
    for &(i, kind) in profile.iter().flat_map(|p| &p.other_stopping) {
        if let Some(p) = usize::try_from(i).ok().and_then(|i| passed.get_mut(i)) {
            *p = kind == 2;
        }
    }
    if passed.iter().filter(|p| !**p).count() < 2 {
        passed.fill(false);
    }
    passed
}

/// The date the game starts on without `--date` (its clock's default, day 150 of 1989), and
/// the launcher's own default date.
pub const DEFAULT_DATE: &str = "1989-05-30";

/// A trip as a map picture needs it: the map's own road pieces the trip drives, in order,
/// and its stops.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TripPath {
    /// The road pieces it drives, in order (the shared piece of two links appears once).
    pub route: Vec<RoadPiece>,
    /// The stop objects the trip calls at, in order.
    pub stops: Vec<i64>,
}

/// One spline of the map a trip drives over: its id in its tile, which `[path]` of it the
/// trip uses, and the tile's place in `global.cfg`'s `[map]` list. It is the game's own
/// `LaneKey` (`schedule::steps_of` builds the same three fields), so the launcher's map
/// picture can find the very lane the game would drive the trip on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadPiece {
    pub tile_x: i32,
    pub tile_y: i32,
    pub spline: i64,
    /// The `[path]` of that spline's `.sli` the trip drives (the game's own lane).
    pub path: u16,
}

/// The road pieces a run of stops drives by the map's station links (consecutive links
/// repeat the piece they share).
fn link_route(
    data: &omsi_timetable::TimetableData,
    stops: &[i64],
    at: &dyn Fn(f64) -> Option<(i32, i32)>,
) -> Vec<RoadPiece> {
    let mut route: Vec<RoadPiece> = Vec::new();
    for w in stops.windows(2) {
        let Some(link) = data
            .stn_links
            .iter()
            .find(|l| l.from_id == w[0] && l.to_id == w[1])
        else {
            continue;
        };
        for e in &link.entries {
            if e.values.len() < 4 {
                continue;
            }
            let Some(tile) = at(e.values[2]) else {
                continue;
            };
            let p = RoadPiece {
                tile_x: tile.0,
                tile_y: tile.1,
                spline: e.values[0] as i64,
                path: e.values[1] as u16,
            };
            if route.last() != Some(&p) {
                route.push(p);
            }
        }
    }
    route
}

/// Active Chrono directories for `map_dir` when `date` parses.
pub fn chrono_dirs_for_date(map_dir: &Path, date: &str) -> Vec<PathBuf> {
    omsi_map::date_code(date.trim())
        .map(|c| omsi_map::active_chrono_dirs(map_dir, c))
        .unwrap_or_default()
}

/// Timetable data for `map_dir`, layering active Chrono events when `date` parses.
pub fn timetable_for_date(map_dir: &Path, date: &str) -> omsi_timetable::TimetableData {
    let chrono = chrono_dirs_for_date(map_dir, date);
    let off = omsi_map::chrono_deactivated_lines(&chrono);
    omsi_timetable::TimetableData::load_with_chrono(map_dir, &chrono, &off)
}

/// A run of stops - a trip being made in the timetable editor - as a map picture needs it:
/// the road pieces the map's station links drive between them.
pub fn chain_path(map: &str, date: &str, stops: &[i64]) -> Result<TripPath> {
    let map_dir = resolve_content(map)?
        .parent()
        .map(|p| p.to_path_buf())
        .context("map folder")?;
    trip_paths::chain(&map_dir, date, stops)
}

/// The lines of a map's timetable on `date` (`YYYY-MM-DD`, the game's default when empty):
/// the chrono folders active that day add their lines and take theirs off, as the game does
/// - Spandau's 1991 timetable change replaces line "5 & 5N" and sixteen others.
pub fn list_lines(map: &str, date: &str) -> Result<Vec<LineInfo>> {
    let map_dir = resolve_content(map)?
        .parent()
        .map(|p| p.to_path_buf())
        .context("map folder")?;
    lines_on(&map_dir, date)
}

fn lines_on(map_dir: &Path, date: &str) -> Result<Vec<LineInfo>> {
    let date = if date.trim().is_empty() {
        DEFAULT_DATE
    } else {
        date.trim()
    };
    let code = omsi_map::date_code(date)
        .with_context(|| i18n::trf("'{date}' is not a date (YYYY-MM-DD)", &[("date", &date)]))?;
    let chrono = omsi_map::active_chrono_dirs(map_dir, code);
    let off = omsi_map::chrono_deactivated_lines(&chrono);
    let data = omsi_timetable::TimetableData::load_with_chrono(map_dir, &chrono, &off);
    // Only a Chrono boundary warrants reading a second timetable. Do this once per
    // list, never on a frame or for each click. Keep the world's date independent.
    let previous = omsi_map::active_chrono_dirs(map_dir, day_before(code));
    let before = (previous != chrono).then(|| {
        let off = omsi_map::chrono_deactivated_lines(&previous);
        omsi_timetable::TimetableData::load_with_chrono(map_dir, &previous, &off)
    });
    // which tours run that day: the tour's mask as the game reads it (bits 0-6 Monday to
    // Sunday, 7 a public holiday, 8 school days, 9 school holidays: the original, #1883)
    let calendar = omsi_map::Calendar::load(&map_dir.join("Holidays.txt")).unwrap_or_default();
    let day_bit = if calendar.is_holiday(code) {
        1 << 7
    } else {
        1 << weekday(code)
    };
    let school_bit = if calendar.in_holiday_range(code) {
        1 << 9
    } else {
        1 << 8
    };
    // (of several of one name or number the first counts)
    let key = |name: &str| name.trim().to_ascii_lowercase();
    let mut trip_named = HashMap::new();
    for t in &data.trips {
        trip_named.entry(key(&t.name)).or_insert(t);
    }
    let mut link_length = HashMap::new();
    for k in &data.stn_links {
        link_length
            .entry((k.from_id, k.to_id))
            .or_insert(k.length.max(1.0));
    }
    let mut stop_name = HashMap::new();
    for b in &data.bus_stops {
        stop_name.entry(b.object_id).or_insert(b.name.trim());
    }
    let runs_on = |mask: i32, c: i32| {
        let day = if calendar.is_holiday(c) {
            1 << 7
        } else {
            1 << weekday(c)
        };
        let school = if calendar.in_holiday_range(c) {
            1 << 9
        } else {
            1 << 8
        };
        mask & day != 0 && mask & school != 0
    };
    let mut next_runs: HashMap<i32, Option<String>> = HashMap::new();
    let mut out = Vec::new();
    for l in &data.lines {
        let mut termini: Vec<String> = Vec::new();
        // the line's two ends: the first and last stop of its longest trip (the termini of
        // every short working and depot run, listed one after another, read as all its stops)
        let mut ends: Option<(usize, String, String)> = None;
        let mut tours = Vec::new();
        for (index, t) in l.tours.iter().enumerate() {
            let mask = t.extra.trim().parse::<i32>().unwrap_or(1023);
            // (and yesterday's night tour: its trips past 24:00 run today, #1576)
            let night = t.trips.iter().any(|tt| tt.departure >= 24.0 * 60.0);
            let runs = (mask & day_bit != 0 && mask & school_bit != 0)
                || (night && runs_on(mask, day_before(code)));
            let next_run = next_runs
                .entry(mask)
                .or_insert_with(|| {
                    (0..400)
                        .map(|k| add_days(code, k))
                        .find(|c| runs_on(mask, *c))
                        .map(|c| format!("{:04}-{:02}-{:02}", c / 10000, c / 100 % 100, c % 100))
                })
                .clone();
            let mut trips = Vec::new();
            for tt in &t.trips {
                let Some(&trip) = trip_named.get(&key(&tt.trip)) else {
                    continue;
                };
                let departure = tt.departure as f64 * 60.0;
                let profile = trip
                    .profiles
                    .get(tt.profile.max(0) as usize)
                    .or(trip.profiles.first());
                let duration = profile
                    .map(|p| p.factor as f64 * 60.0)
                    .filter(|d| *d > 0.0)
                    .unwrap_or(600.0);
                // its stations: [station_typ2] objects, or the [station] records of a type-1
                // trip (all of Novi Sad), which carry their stop's name themselves
                let legacy: Vec<(i64, String)> = trip
                    .stations_legacy
                    .iter()
                    .filter_map(|r| {
                        Some((
                            r.first()?.trim().parse::<i64>().ok()?,
                            r.get(2).map(|n| n.trim().to_string()).unwrap_or_default(),
                        ))
                    })
                    .collect();
                let stations: Vec<i64> = if trip.stations.is_empty() {
                    legacy.iter().map(|x| x.0).collect()
                } else {
                    trip.stations.clone()
                };
                let passed = passed_stations(profile, stations.len());
                let mut lens = Vec::new();
                for w in stations.windows(2) {
                    lens.push(link_length.get(&(w[0], w[1])).copied().unwrap_or(500.0));
                }
                let total: f64 = lens.iter().sum::<f64>().max(1.0);
                let mut acc = 0.0;
                let mut stops = Vec::new();
                for (i, id) in stations.iter().enumerate() {
                    let after = duration * acc / total;
                    let t_at = departure + after;
                    let name = stop_name
                        .get(id)
                        .map(|n| n.to_string())
                        .or_else(|| {
                            legacy
                                .iter()
                                .find(|x| x.0 == *id)
                                .map(|x| x.1.clone())
                                .filter(|n| !n.is_empty())
                        })
                        .unwrap_or_else(|| i18n::trf("stop {id}", &[("id", &id)]));
                    stops.push(StopInfo {
                        name,
                        arr: t_at,
                        dep: t_at,
                        after,
                        passed: passed[i],
                    });
                    if i < lens.len() {
                        acc += lens[i];
                    }
                }
                if !trip.terminus.trim().is_empty()
                    && !termini.iter().any(|x| x == trip.terminus.trim())
                {
                    termini.push(trip.terminus.trim().to_string());
                }
                let served: Vec<&StopInfo> = stops.iter().filter(|s| !s.passed).collect();
                // (where the bus stands at `departure`, also when it takes nobody on there)
                let from = stops.first().map(|s| s.name.clone()).unwrap_or_default();
                if served.len() >= 2 && ends.as_ref().is_none_or(|e| served.len() > e.0) {
                    ends = Some((
                        served.len(),
                        served.first().map(|s| s.name.clone()).unwrap_or_default(),
                        served.last().map(|s| s.name.clone()).unwrap_or_default(),
                    ));
                }
                let index = trips.len() + 1;
                trips.push(TripInfo {
                    name: trip.name.clone(),
                    index,
                    line: trip.line.trim().to_string(),
                    from,
                    terminus: trip.terminus.trim().to_string(),
                    departure,
                    arrival: departure + duration,
                    stops,
                    km: total / 1000.0,
                });
            }
            // (a tour with no trip the timetable knows cannot be driven: not offered)
            if trips.is_empty() {
                continue;
            }
            let first = trips.first().map(|t| t.departure).unwrap_or(0.0);
            let last = trips.last().map(|t| t.arrival).unwrap_or(0.0);
            let id = serde_json::to_string(&(index, &t.number, &t.ai_group, &t.extra))?;
            // The game resolves a displayed number to the first available tour,
            // falling back to the first of that number. A weekend variant with
            // the same number must never take the place of the selected duty.
            let prep_previous = if trips.iter().any(|x| x.departure.rem_euclid(86400.) < 1800.) {
                let old = before
                    .as_ref()
                    .and_then(|d| d.lines.iter().find(|line| line.name == l.name));
                let candidates = old
                    .unwrap_or(l)
                    .tours
                    .iter()
                    .filter(|x| x.number.eq_ignore_ascii_case(&t.number));
                let yesterday = day_before(code);
                let selected = candidates
                    .clone()
                    .find(|x| {
                        let mask = x.extra.trim().parse::<i32>().unwrap_or(1023);
                        runs_on(mask, yesterday)
                            || (x.trips.iter().any(|tt| tt.departure >= 1440.)
                                && runs_on(mask, day_before(yesterday)))
                    })
                    .or_else(|| candidates.into_iter().next());
                selected == Some(t)
                    && before.as_ref().is_none_or(|data| {
                        old.is_some()
                            && t.trips.iter().all(|tt| {
                                data.trips.iter().find(|x| x.is_named(&tt.trip))
                                    == trip_named.get(&key(&tt.trip)).copied()
                            })
                    })
            } else {
                true
            };
            tours.push(TourInfo {
                prep_previous,
                from_yesterday: night && runs_on(mask, day_before(code)),
                id,
                number: t.number.clone(),
                ai_group: t.ai_group.clone(),
                first,
                last,
                days: days_of(mask),
                runs,
                next_run,
                trips,
            });
        }
        tours.sort_by(|a, b| a.first.total_cmp(&b.first));
        if let Some((_, first, last)) = ends {
            termini = if first == last {
                vec![first]
            } else {
                vec![first, last]
            };
        }
        out.push(LineInfo {
            name: l.name.clone(),
            user_allowed: l.user_allowed,
            termini,
            tours,
        });
    }
    out.sort_by(|a, b| natural_key(&a.name).cmp(&natural_key(&b.name)));
    Ok(out)
}

/// Suggest a calendar start for the native launcher without shifting the trip itself.
pub fn trip_start(
    day: &str,
    departure: f64,
    prep: i32,
    real_date: bool,
    tour: Option<&TourInfo>,
) -> (i32, String, bool) {
    let departure = (departure / 60.0).floor() as i32;
    let minute = departure.rem_euclid(1440);
    let next =
        prep > 0 && departure >= 1440 && tour.is_some_and(|t| !t.from_yesterday) && !real_date;
    let Some(code) = omsi_map::date_code(day) else {
        return (minute, day.to_string(), false);
    };
    let early = minute < prep;
    if early && (real_date || (!next && tour.is_some_and(|t| !t.prep_previous))) {
        return (0, day.to_string(), true);
    }
    let date = match (next, early) {
        (true, false) => add_days(code, 1),
        (false, true) => day_before(code),
        _ => code,
    };
    (
        (minute - prep).rem_euclid(1440),
        format!(
            "{:04}-{:02}-{:02}",
            date / 10000,
            date / 100 % 100,
            date % 100
        ),
        false,
    )
}

mod date_codes;
use date_codes::{add_days, day_before, days_of, weekday};

fn natural_key(s: &str) -> (u64, String) {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    (digits.parse().unwrap_or(u64::MAX), s.to_ascii_lowercase())
}

/// What the driver types into the IBIS for a line, from the bus's depot file: the line
/// code, and for each destination the route code and the terminus code.
#[derive(Serialize, Clone, Debug)]
pub struct IbisInfo {
    pub hof: String,
    pub line_code: String,
    pub routes: Vec<IbisRoute>,
    pub trip_route: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct IbisRoute {
    pub code: String,
    pub route: String,
    pub name: String,
    pub terminus_code: i32,
    pub terminus: String,
}

pub fn ibis_info(
    bus: &str,
    hof_name: &str,
    line: &str,
    terminus: &str,
    stops: &[String],
) -> Result<IbisInfo> {
    let bus_path = resolve_content(bus)?;
    let dir = bus_path.parent().context("bus folder")?;
    // the bus's own depot file of that name (every content root's copy of its folder), else
    // the one another bus brings (the game borrows it the same way), else the bus's first
    let hof = omsi_vehicle::hof::depot_in(dir, hof_name)
        .or_else(|| omsi_vehicle::hof::depot_anywhere(hof_name))
        .or_else(|| {
            omsi_vehicle::hof::depot_files(dir)
                .iter()
                .find_map(|f| omsi_vehicle::Hof::load(f).ok())
        })
        .with_context(|| i18n::tr("no depot file next to the bus"))?;
    let hof = &hof;
    let mut line_digits: String = line.chars().take_while(|c| c.is_ascii_digit()).collect();
    // (a line group's name, "OVR 739": the routes of line 739, as the game types them, #3372)
    if line_digits.is_empty() {
        line_digits = omsi_vehicle::hof::line_number_word(line)
            .unwrap_or_default()
            .to_string();
    }
    let mut routes = Vec::new();
    for t in &hof.info_trips {
        let matches = t.line.trim().eq_ignore_ascii_case(line.trim())
            || (!line_digits.is_empty()
                && t.code
                    .trim_start_matches('0')
                    .starts_with(line_digits.trim_start_matches('0'))
                && t.code.len() >= line_digits.len());
        if !matches {
            continue;
        }
        let code = omsi_cfg::parse_i32(&t.route);
        let terminus = hof
            .termini
            .iter()
            .find(|x| x.code == code)
            .and_then(|x| x.strings.first().cloned())
            .unwrap_or_default();
        routes.push(IbisRoute {
            code: t.code.clone(),
            route: t.route.clone(),
            name: t.name.clone(),
            terminus_code: code,
            terminus,
        });
    }
    let stops: Vec<&str> = stops.iter().map(String::as_str).collect();
    let trip_route = (!terminus.trim().is_empty())
        .then(|| omsi_vehicle::hof::trip_terminus(hof, line, terminus, &stops))
        .flatten()
        .and_then(|(_, r)| r)
        .map(|r| hof.info_trips[r].code.clone());
    Ok(IbisInfo {
        hof: hof.name.clone(),
        line_code: line_digits,
        routes,
        trip_route,
    })
}

// ---------------------------------------------------------------------------------------
// profiles: the driver's personnel file plus the sessions the game writes

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Session {
    pub time: u64,
    pub driver: String,
    pub map: String,
    pub bus: String,
    pub line: Option<String>,
    pub tour: Option<String>,
    pub seconds: f64,
    pub metres: f64,
    pub stops: i32,
    pub early: i32,
    pub late: i32,
    pub tickets: i32,
    pub cash: f64,
    pub crashes: i32,
    pub hurt: i32,
    #[serde(default)]
    pub speed_cameras: i32,
    pub jolts: i32,
    pub driving: f64,
    pub comfort: f64,
    pub ticketing: f64,
    /// The trips finished; none in a file written before they were kept.
    pub trips: Option<Vec<logbook::Trip>>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub file: String,
    pub hours: f64,
    pub km: f64,
    pub xp: i64,
    pub level: i64,
    pub next_level_xp: i64,
    pub stops: i32,
    pub early: i32,
    pub late: i32,
    pub tickets: f64,
    pub cash: f64,
    pub crashes: i32,
    pub hurt: i32,
    #[serde(default)]
    pub speed_cameras: i32,
    pub rating_driving: f64,
    pub rating_comfort: f64,
    pub rating_tickets: f64,
    pub sessions: Vec<Session>,
    /// The best marked trip of each line and tour, and the last trips.
    pub records: Vec<logbook::Trip>,
    pub trips: Vec<logbook::Trip>,
    pub exists: bool,
}

fn sessions() -> Vec<Session> {
    let dir = data_dir().join("sessions");
    let mut out: Vec<Session> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                // (not a copy left beside its file by a game that was killed while writing)
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .filter_map(|p| std::fs::read_to_string(p).ok())
                .filter_map(|t| serde_json::from_str::<Session>(&t).ok())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.time.cmp(&a.time));
    out
}

fn level_of(xp: i64) -> (i64, i64) {
    let level = ((xp as f64 / 250.0).sqrt().floor() as i64) + 1;
    let next = (level * level) as i64 * 250;
    (level, next)
}

/// Where a driver's personnel file is written: the content folder's `Drivers` (the
/// original installation is only ever read).
fn driver_write_path(name: &str) -> PathBuf {
    own_drivers_dir().join(format!("{name}.odr"))
}

fn own_drivers_dir() -> PathBuf {
    content_dir()
        .unwrap_or_else(|| data_dir().join("content"))
        .join("Drivers")
}

/// Where a driver's personnel file is read: the content folder's copy once the game has
/// written one, else the original installation's (the stock `OMSI-Fan.odr`).
fn driver_read_path(root: &Path, name: &str) -> PathBuf {
    let own = driver_write_path(name);
    if own.exists() {
        own
    } else {
        root.join("Drivers").join(format!("{name}.odr"))
    }
}

pub fn list_profiles() -> Result<Vec<String>> {
    let root = root()?;
    let odr_names = |dir: PathBuf| -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension()
                            .map(|e| e.eq_ignore_ascii_case("odr"))
                            .unwrap_or(false)
                    })
                    .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut names = odr_names(root.join("Drivers"));
    names.extend(odr_names(own_drivers_dir()));
    for s in sessions() {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&s.driver)) {
            names.push(s.driver.clone());
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

pub fn get_profile(name: &str) -> Result<Profile> {
    let root = root()?;
    let name = name.trim();
    if name.is_empty() {
        return Err(anyhow!(i18n::tr("a profile needs a name")));
    }
    let file = driver_read_path(&root, name);
    let driver = omsi_content::driver::Driver::load(&file).ok();
    let mine: Vec<Session> = sessions()
        .into_iter()
        .filter(|s| s.driver.eq_ignore_ascii_case(name))
        .collect();
    let xp: i64 = mine.iter().map(xp_of).sum();
    let mut trips = logbook::trips_of(&mine);
    let records = logbook::records(&trips);
    trips.truncate(20);
    let (level, next) = level_of(xp);
    let hours = mine.iter().map(|s| s.seconds).sum::<f64>() / 3600.0;
    let (km, stops, early, late, tickets, cash, crashes, hurt, speed_cameras, rating) =
        match &driver {
            Some(d) => (
                d.hektom / 10.0,
                d.bus_stops[0],
                d.bus_stops[1],
                d.bus_stops[2],
                d.tickets[0],
                d.tickets[1],
                d.crashes[0],
                d.crashes[1],
                d.speed_camera_fines,
                [
                    d.driving_percent(),
                    d.comfort_percent().unwrap_or(100.0),
                    d.ticket_percent().unwrap_or(100.0),
                ],
            ),
            None => {
                let km = mine.iter().map(|s| s.metres).sum::<f64>() / 1000.0;
                let n = mine.len().max(1) as f64;
                (
                    km,
                    mine.iter().map(|s| s.stops).sum(),
                    mine.iter().map(|s| s.early).sum(),
                    mine.iter().map(|s| s.late).sum(),
                    mine.iter().map(|s| s.tickets as f64).sum(),
                    mine.iter().map(|s| s.cash).sum(),
                    mine.iter().map(|s| s.crashes).sum(),
                    mine.iter().map(|s| s.hurt).sum(),
                    mine.iter().map(|s| s.speed_cameras).sum(),
                    [
                        mine.iter().map(|s| s.driving).sum::<f64>() / n,
                        mine.iter().map(|s| s.comfort).sum::<f64>() / n,
                        mine.iter().map(|s| s.ticketing).sum::<f64>() / n,
                    ],
                )
            }
        };
    Ok(Profile {
        name: name.to_string(),
        file: format!("Drivers/{name}.odr"),
        hours,
        km,
        xp,
        level,
        next_level_xp: next,
        stops,
        early,
        late,
        tickets,
        cash,
        crashes,
        hurt,
        speed_cameras,
        rating_driving: rating[0],
        rating_comfort: rating[1],
        rating_tickets: rating[2],
        sessions: mine.into_iter().take(40).collect(),
        records,
        trips,
        exists: driver.is_some(),
    })
}

/// Create the personnel file for a new driver (OMSI's own `.odr` format), so that the game
/// can add every run to it.
pub fn create_profile(name: &str, sex: &str) -> Result<Profile> {
    let root = root()?;
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':']) {
        return Err(anyhow!(i18n::tr("the name must be a plain file name")));
    }
    let file = driver_write_path(name);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if !file.exists() && !driver_read_path(&root, name).exists() {
        let d = omsi_content::driver::Driver {
            path: file.clone(),
            name: name.to_string(),
            sex: if sex.trim().is_empty() {
                "M".into()
            } else {
                sex.trim().to_string()
            },
            employ_date: personnel::today(),
            ..Default::default()
        };
        d.save(&file)?;
    }
    let mut c = load_config();
    c.profile = name.to_string();
    save_config(&c)?;
    get_profile(name)
}

/// Remove only the history belonging to this driver. Unreadable or malformed records
/// have no trustworthy owner and are kept, as are records belonging to other drivers.
fn delete_profile_sessions(dir: &Path, name: &str) -> Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let Some(session) = std::fs::read_to_string(entry.path())
            .ok()
            .and_then(|text| serde_json::from_str::<Session>(&text).ok())
        else {
            continue;
        };
        if session.driver.eq_ignore_ascii_case(name) {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Delete the personnel file and its run history. A driver who exists only in the
/// original installation is left there: the original is never written.
pub fn delete_profile(name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':']) {
        return Err(anyhow!(i18n::tr("the name must be a plain file name")));
    }
    let root = root()?;
    let file = driver_write_path(name);
    if file.exists() {
        std::fs::remove_file(&file)?;
    } else if root
        .join("Drivers")
        .join(format!("{}.odr", name.trim()))
        .exists()
    {
        return Err(anyhow!(i18n::trf(
            "'{name}' belongs to the original OMSI 2 installation, which is not changed",
            &[("name", &name.trim())]
        )));
    }
    delete_profile_sessions(&data_dir().join("sessions"), name)
}

mod personnel;
#[cfg(test)]
mod profile_cleanup_tests;
pub use personnel::{DriverDetails, driver_details, save_driver_details};

// ---------------------------------------------------------------------------------------
// key bindings: the newer of ~/.openomsi/Inputs/keyboard.cfg and the content folder's once
// the page has saved one (the game reads that first), else the original installation's,
// which is never written

pub fn adopt_own_inputs() {
    let game = load_config_raw().game;
    omsi_cfg::adopt_own_inputs(Some(Path::new(game.trim())).filter(|p| !p.as_os_str().is_empty()));
}

fn keyboard_cfg_write_path() -> Result<PathBuf> {
    omsi_cfg::own_input("keyboard.cfg")
        .ok_or_else(|| anyhow!("no home folder to keep the key bindings in"))
}

fn keyboard_cfg_read_path() -> Result<PathBuf> {
    match omsi_cfg::input_in_use("keyboard.cfg") {
        Some(p) => Ok(p),
        None => Ok(omsi_cfg::original_keyboard_cfg(&root()?)),
    }
}

fn binding_to_json(b: &omsi_content::input::KeyBinding) -> Value {
    json!({ "action": b.action, "scan_code": b.scan_code, "modifier": b.modifier })
}

fn binding_from_json(v: &Value) -> Option<omsi_content::input::KeyBinding> {
    Some(omsi_content::input::KeyBinding {
        action: v.get("action")?.as_str()?.to_string(),
        scan_code: v.get("scan_code")?.as_i64()? as i32,
        modifier: v.get("modifier").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
    })
}

pub fn get_keybindings() -> Result<Value> {
    let path = keyboard_cfg_read_path()?;
    let k = omsi_content::input::KeyboardCfg::load(&path)?
        .with_game_defaults()
        .with_vr_defaults();
    Ok(
        json!({ "game": k.game.iter().map(binding_to_json).collect::<Vec<_>>(), "vehicles": k.vehicles.iter().map(binding_to_json).collect::<Vec<_>>() }),
    )
}

/// Replace the bindings with the page's list. Written to a temp file and read back through
/// the same loader the game uses before it replaces the real file, so a page bug never
/// leaves the player with a `keyboard.cfg` the game itself cannot parse.
pub fn save_keybindings(v: &Value) -> Result<()> {
    let list = |k: &str| -> Vec<omsi_content::input::KeyBinding> {
        v.get(k)
            .and_then(|x| x.as_array())
            .map(|a| a.iter().filter_map(binding_from_json).collect())
            .unwrap_or_default()
    };
    let k = omsi_content::input::KeyboardCfg {
        game: list("game"),
        vehicles: list("vehicles"),
    };
    let path = keyboard_cfg_write_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("cfg.tmp");
    k.save(&tmp)?;
    omsi_content::input::KeyboardCfg::load(&tmp)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

// (the language table lives in omsi-cfg, below the input crate that needs it too)
pub use omsi_cfg::lang::{LANGUAGES, language_code, language_iso};

/// OMSI's tutorials (`Tutorials/menu_<n>_<LANG>.html`): per lesson its title and what
/// it teaches, in the settings' language.
pub fn tutorials() -> Vec<(usize, String, String)> {
    let Ok(r) = root() else { return Vec::new() };
    let lang = content_language();
    let mut out = Vec::new();
    for n in 1..=4usize {
        let p = [lang, "ENG", "DEU"]
            .iter()
            .map(|l| r.join("Tutorials").join(format!("menu_{n}_{l}.html")))
            .find(|p| p.is_file());
        let Some(p) = p else { continue };
        let Ok(bytes) = std::fs::read(&p) else {
            continue;
        };
        let html = omsi_cfg::codepage::decode(&bytes);
        let body = html.split_once("</style>").map(|x| x.1).unwrap_or(&html);
        let mut text = String::new();
        let mut tag = false;
        for c in body
            .replace("</p>", "\n")
            .replace("<br>", "\n")
            .replace("</h2>", "\n")
            .replace("<li>", "\n• ")
            .chars()
        {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                _ if !tag => text.push(c),
                _ => {}
            }
        }
        let text = decode_html_entities(&text);
        let mut lines = text
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|l| !l.is_empty());
        let title = lines.next().unwrap_or_default();
        let rest: Vec<String> = lines.collect();
        out.push((n, title, rest.join("\n")));
    }
    out
}

pub use omsi_content::tutorial::decode_html_entities;

// ---------------------------------------------------------------------------------------
// the 3D preview and launching the game

/// Ask the game to write the bus as glTF (cached by bus and paint) and return the path.
pub fn bus_preview(bus: &str, paint: &str) -> Result<String> {
    let c = load_config();
    let game = find_game(&c.game).context("the game binary was not found (set it under Setup)")?;
    let root = root()?;
    let key: String = format!("{bus}|{paint}")
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    let out = cache_dir().join(format!("{key}.glb"));
    let bus_path = resolve_content(bus)?;
    // a bus inside an archive used in place changes with the archive
    let bus_path = omsi_cfg::vfs::archive_of(&bus_path).unwrap_or(bus_path);
    let newest_input = [&bus_path, &game]
        .iter()
        .filter_map(|p| p.metadata().and_then(|m| m.modified()).ok())
        .max();
    let fresh = out
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .zip(newest_input)
        .map(|(o, b)| o >= b)
        .unwrap_or(false);
    if !fresh {
        let mut cmd = std::process::Command::new(&game);
        cmd.arg("--root")
            .arg(&root)
            .arg("--bus")
            .arg(bus)
            .arg("--export-glb")
            .arg(&out);
        if !paint.trim().is_empty() {
            cmd.arg("--paint").arg(paint.trim());
        }
        let status = cmd
            .env("RUST_LOG", "warn")
            .status()
            .context("running the game for the preview")?;
        if !status.success() || !out.exists() {
            return Err(anyhow!("the game could not export {bus}"));
        }
    }
    Ok(out.to_string_lossy().to_string())
}

mod autostart;
pub mod duty;
pub use duty::*;

#[derive(Serialize, Clone, Debug)]
pub struct Launched {
    pub pid: u32,
    pub log: String,
    pub command: String,
    /// Games that were running already (and keep running).
    pub others: usize,
}

/// Start a game for the duty. Any number may run at once; each writes its own log.
pub fn launch(d: &Duty) -> Result<Launched> {
    if d.visit_depot {
        return launch(&d.visit());
    }
    if IN_PROCESS_GAMES {
        let args = duty_args(d)?;
        let command = args.join(" ");
        log_to_file(&format!("game in this process: {command}"));
        *IN_PROCESS.lock().unwrap_or_else(|e| e.into_inner()) = Some(args);
        return Ok(Launched {
            pid: std::process::id(),
            log: data_dir().join("game.log").to_string_lossy().to_string(),
            command,
            others: 0,
        });
    }
    let c = load_config();
    let game = find_game(&c.game).context("the game binary was not found (set it under Setup)")?;
    let args = duty_args(d)?;
    let profile = d
        .profile
        .clone()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(c.profile);
    if let Some(p) =
        input_profiles::for_bus(&d.bus).context("the controls profile could not be switched")?
    {
        log_to_file(&format!("controls profile {p} for {}", d.bus));
    }
    let s = instances::start(&game, &args, d, &profile)?;
    Ok(Launched {
        pid: s.pid,
        log: s.log.to_string_lossy().to_string(),
        command: s.command,
        others: s.others,
    })
}

/// What a LAN join field means (or what is wrong with it), and the sessions hosted here.
pub fn check_join(text: &str) -> Value {
    match omsi_net::describe_join(text) {
        Ok(d) => json!({ "ok": true, "text": i18n::tr(&d), "local": instances::local_hosts() }),
        Err(e) => json!({ "ok": false, "text": i18n::tr(&e), "local": instances::local_hosts() }),
    }
}

// ---------------------------------------------------------------------------------------
// small services for the window

/// How the desktop launcher (`openomsi-launcher-app`) ends when it cannot show its window,
/// read by the game's start guard (omsi-guard's `launcher_link`), which then tells the player
/// what to do and offers the game's own menu instead. A panic still ends it with Rust's 101.
pub mod launcher_exit {
    /// The web view did not start (WebView2 or WebKitGTK refused the window).
    pub const WEBVIEW_FAILED: i32 = 3;
    /// Windows has no usable WebView2 runtime (none registered, or its files are gone).
    pub const WEBVIEW_MISSING: i32 = 4;
    /// Set by a launcher started on its own when it hands the failure to the game program:
    /// what went wrong, in English, for the guard's message.
    pub const FAILED_ENV: &str = "OPENOMSI_LAUNCHER_FAILED";
}

/// The launcher's log: ~/.openomsi/launcher.log (on Windows in the openOMSI data folder).
pub fn launcher_log_path() -> std::path::PathBuf {
    data_dir().join("launcher.log")
}

/// A line into ~/.openomsi/launcher.log. The log is kept below 1 MB: past that the old part
/// becomes launcher.log.old, so the lines of the last starts are always there to attach.
pub fn log_to_file(line: &str) {
    use std::io::Write;
    let p = launcher_log_path();
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::rename(&p, p.with_extension("log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&p)
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "{now} {line}");
    }
}

/// What interrupted installs left behind (and the old unzip folder): cleaned up once when
/// the launcher opens.
pub fn cleanup() {
    for line in install::cleanup_stale(&data_dir(), content_dir().as_deref()) {
        log_to_file(&format!("cleanup: {line}"));
    }
}

/// A phone runs one program: the launcher hands the game's command line over here and the
/// same process plays it in the same window (see the app's `android.rs`) instead of starting
/// another process.
static IN_PROCESS: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);

/// The command line of a game the launcher asked for (taken once).
pub fn take_in_process_launch() -> Option<Vec<String>> {
    let asked = IN_PROCESS.lock().unwrap_or_else(|e| e.into_inner()).take();
    let line = asked.or_else(autostart::take)?;
    instances::begins_here(&line);
    Some(line)
}

/// Whether games run inside the launcher's own process (a phone, an iPhone, an iPad: an app
/// there may not start programs).
pub const IN_PROCESS_GAMES: bool = cfg!(any(target_os = "android", target_os = "ios"));

pub use instances::{Instance, list as list_instances, log_tail, stop as stop_instance};

/// Terminal access to the same functions: `--cli lines '{"map":"maps/Grundorf/global.cfg"}'`.
pub fn cli(cmd: &str, arg: &str) -> Result<Value> {
    let a: Value = serde_json::from_str(arg).unwrap_or(json!({}));
    let s = |k: &str| a.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    Ok(match cmd {
        "config" => serde_json::to_value(load_config())?,
        "maps" => serde_json::to_value(list_maps()?)?,
        "vehicles" => serde_json::to_value(list_vehicles()?)?,
        "weather" => serde_json::to_value(list_weather()?)?,
        "lines" => serde_json::to_value(list_lines(&s("map"), &s("date"))?)?,
        "ai_vehicles" => serde_json::to_value(ai_lists::vehicles(false)?)?,
        "ai_lists" => ai_lists::view(&s("map"), &s("date"), &s("layer"))?,
        "ai_lists_save" => ai_lists::save(
            &s("map"),
            &s("date"),
            &s("layer"),
            &serde_json::from_value::<Vec<ai_lists::GroupJson>>(
                a.get("groups").cloned().unwrap_or_default(),
            )?,
            &serde_json::from_value::<Vec<ai_lists::RuleJson>>(
                a.get("rules").cloned().unwrap_or_default(),
            )?,
        )?,
        "ai_lists_reset" => {
            ai_lists::reset(&s("map"), &s("layer"))?;
            json!({})
        }
        "ibis" => serde_json::to_value(ibis_info(
            &s("bus"),
            &s("hof"),
            &s("line"),
            &s("terminus"),
            &serde_json::from_value::<Vec<String>>(a.get("stops").cloned().unwrap_or_default())
                .unwrap_or_default(),
        )?)?,
        "profiles" => serde_json::to_value(list_profiles()?)?,
        "profile" => serde_json::to_value(get_profile(&s("name"))?)?,
        "mods" => {
            // the inbox is installed right away here (there is no page to follow it)
            let done = install_inbox_blocking();
            let mut v = serde_json::to_value(mods_status()?)?;
            v["installed_now"] = serde_json::to_value(done)?;
            v
        }
        "install" => {
            let cancel = a.get("cancel_after_ms").and_then(|v| v.as_u64());
            let mode = s("mode");
            let p = install_mod_blocking(
                Path::new(&s("path")),
                if mode.is_empty() {
                    "auto"
                } else {
                    mode.as_str()
                },
                cancel,
            )?;
            if p.state == "failed" {
                return Err(anyhow!("{}", p.message));
            }
            serde_json::to_value(p)?
        }
        "modinfo" => serde_json::to_value(inspect_mod(Path::new(&s("path")))?)?,
        "stamp" => json!(poll()?.stamp),
        "poll" => {
            // {"watch": seconds}: keep polling like the page does (the inbox watcher needs
            // two looks), then wait for the installs it started
            let watch = a.get("watch").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let t0 = std::time::Instant::now();
            let mut stamps = vec![poll()?.stamp];
            let mut started = Vec::new();
            while t0.elapsed().as_secs_f64() < watch
                || install::jobs().iter().any(|j| j.finished.is_none())
            {
                std::thread::sleep(std::time::Duration::from_millis(1000));
                let p = poll()?;
                started.extend(p.started);
                if stamps.last() != Some(&p.stamp) {
                    stamps.push(p.stamp);
                }
            }
            let mut v = serde_json::to_value(poll()?)?;
            v["started"] = json!(started);
            v["stamps"] = json!(stamps);
            v
        }
        "instances" => serde_json::to_value(instances::list())?,
        "stop" => {
            let by_itself =
                instances::stop(a.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32)?;
            json!({ "stopped": true, "ended_by_itself": by_itself })
        }
        "log" => json!(instances::log_tail(
            a.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
            a.get("lines").and_then(|v| v.as_u64()).unwrap_or(40) as usize
        )?),
        "join" => check_join(&s("text")),
        "settings" => get_settings()?,
        // what the page's Save does: `--cli save_settings '{"view_distance":"1500"}'` (the
        // other values from the file as it is)
        "save_settings" => {
            let mut v = get_settings()?;
            if let (Some(v), Some(changes)) = (v.as_object_mut(), a.as_object()) {
                v.extend(changes.clone());
            }
            save_settings(&v)?;
            get_settings()?
        }
        "keybindings" => get_keybindings()?,
        // `--cli save_keybindings '{"game":[...],"vehicles":[...]}'`: the whole list, as
        // `keybindings` returns it - a partial update reads the current file first
        "save_keybindings" => {
            save_keybindings(&a)?;
            get_keybindings()?
        }
        "preview" => json!(bus_preview(&s("bus"), &s("paint"))?),
        "args" => json!(duty_args(&serde_json::from_value(a.clone())?)?),
        "launch" => serde_json::to_value(launch(&serde_json::from_value(a.clone())?)?)?,
        _ => return Err(anyhow!("unknown command {cmd}")),
    })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod trip_preparation_tests;

/// The machine's local date and time: (year, month, day, hour, minute).
#[cfg(unix)]
pub fn local_now() -> Option<(i32, i32, i32, i32, i32)> {
    // SAFETY: time and localtime_r only write the struct handed to them
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return None;
        }
        Some((
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
        ))
    }
}

#[cfg(windows)]
pub fn local_now() -> Option<(i32, i32, i32, i32, i32)> {
    // SAFETY: GetLocalTime only fills the struct handed to it
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    Some((
        t.wYear as i32,
        t.wMonth as i32,
        t.wDay as i32,
        t.wHour as i32,
        t.wMinute as i32,
    ))
}

#[cfg(not(any(unix, windows)))]
pub fn local_now() -> Option<(i32, i32, i32, i32, i32)> {
    None
}

#[cfg(test)]
mod omsi_options_tests;

#[cfg(test)]
mod head_tracking_tests;
#[cfg(test)]
mod right_stick_look_tests;

#[cfg(test)]
#[path = "passenger_connections_tests.rs"]
mod passenger_connections_tests;

#[cfg(test)]
#[path = "passenger_settings_tests.rs"]
mod passenger_settings_tests;

#[cfg(test)]
mod renderer_migration_tests;

#[cfg(test)]
mod milezero_settings_tests;
