//! The mods in the content folder, one by one: what each install put there (its own folders,
//! or the archive it is read from), switched off and on, and removed.
//!
//! Every install the launcher makes is noted in `Mods/.mods.json` with the folders it made
//! (a bus's own folder, a map's) or the archive used in place. What lies in the content folder
//! without such a note - put there by hand, or installed before the notes - is listed as well,
//! one entry per bus, map, other folder and archive, so that anything can be switched off or
//! removed by itself. Switched off, a mod's folders move to `Mods/disabled/<id>` (the game
//! and the lists no longer see them) and back again when it is switched on; removed, they are
//! deleted. The original OMSI 2 folder is never touched: only the content folder holds mods.

use crate::i18n::{tr, trf};
use crate::install::{self, ARCHIVES};
use crate::map_uses::{self, Plan};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub mod map_owner;
pub(crate) mod old_copy;
pub mod replaced;

/// The notes of the installs, in `<content>/Mods`.
pub const REGISTRY: &str = ".mods.json";
/// Where a switched-off mod's folders wait, in `<content>/Mods`.
pub const DISABLED: &str = "disabled";

/// What a mod is, by what it holds first.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bus,
    Map,
    Archive,
    #[default]
    Other,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Mod {
    /// Its name in `Mods/disabled` and in the notes (a file name).
    pub id: String,
    /// What it is called: the folder or archive it was installed from.
    pub name: String,
    /// What it owns, content-relative with '/': `Vehicles/MAN_SD202`, `Archives/x.zip`.
    pub paths: Vec<String>,
    pub enabled: bool,
    /// When it was installed (seconds since 1970; 0: not known).
    #[serde(default)]
    pub installed: u64,
    /// Bytes on the disk (worked out when listed).
    #[serde(skip_deserializing, default)]
    pub bytes: u64,
    #[serde(skip_deserializing, default)]
    pub kind: Kind,
    /// Noted by an install (else found in the content folder without a note).
    #[serde(skip_deserializing, default)]
    pub noted: bool,
    /// Files of other mods its install replaced, content-relative: their originals wait in
    /// `Mods/replaced/<id>` while it is on (`replaced`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaced: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct Registry {
    mods: Vec<Mod>,
    /// By file (lower case), the ids of the mods that replaced it, the lowest first
    /// (`replaced`); switched-off ones stay in it and do not count.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    layers: BTreeMap<String, Vec<String>>,
    /// The file is there but could not be read: nothing is changed or written over it.
    #[serde(skip)]
    unread: bool,
}

fn registry_file(content: &Path) -> PathBuf {
    content.join("Mods").join(REGISTRY)
}

/// Held from reading the list of mods to writing it: a change made meanwhile would be lost.
fn changing() -> MutexGuard<'static, ()> {
    static LIST: Mutex<()> = Mutex::new(());
    LIST.lock().unwrap_or_else(PoisonError::into_inner)
}

fn load(content: &Path) -> Registry {
    crate::read_json(&registry_file(content)).unwrap_or_else(|e| {
        crate::log_to_file(&format!("mods: {e:#}"));
        Registry {
            unread: true,
            ..Default::default()
        }
    })
}

fn check_read(r: &Registry) -> anyhow::Result<()> {
    if r.unread {
        anyhow::bail!("the list of mods cannot be read just now: nothing was changed");
    }
    Ok(())
}

fn save(content: &Path, r: &Registry) -> anyhow::Result<()> {
    check_read(r)?;
    let f = registry_file(content);
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    omsi_cfg::write_whole(&f, &serde_json::to_vec_pretty(r)?)?;
    Ok(())
}

/// A file name of `name`, not yet taken by another mod.
fn new_id(r: &Registry, name: &str) -> String {
    let base: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .to_string();
    let base = if base.is_empty() {
        "mod".to_string()
    } else {
        base
    };
    let mut id = base.clone();
    let mut k = 2;
    while r.mods.iter().any(|m| m.id.eq_ignore_ascii_case(&id)) {
        id = format!("{base} ({k})");
        k += 1;
    }
    id
}

fn kind_of(paths: &[String]) -> Kind {
    let top = |p: &String| p.split('/').next().unwrap_or("").to_ascii_lowercase();
    if paths
        .iter()
        .any(|p| top(p) == ARCHIVES.to_ascii_lowercase())
    {
        Kind::Archive
    } else if paths.iter().any(|p| top(p) == "maps") {
        Kind::Map
    } else if paths.iter().any(|p| top(p) == "vehicles") {
        Kind::Bus
    } else {
        Kind::Other
    }
}

/// The note of the install `name`, switched on and dated now; a new one when there is none.
fn note_of(r: &mut Registry, name: &str) -> usize {
    let k = match r
        .mods
        .iter()
        .position(|m| m.name.eq_ignore_ascii_case(name))
    {
        Some(k) => {
            // (switched off, it gave back the files it had replaced: only those the new
            // install replaces count from now on. Kept in the note, a file the new version
            // does not have was taken for its own - another mod's original, deleted with it)
            if !r.mods[k].enabled {
                r.mods[k].replaced.clear();
            }
            k
        }
        None => {
            let id = new_id(r, name);
            r.mods.push(Mod {
                id,
                name: name.to_string(),
                paths: Vec::new(),
                enabled: true,
                installed: 0,
                bytes: 0,
                kind: Kind::Other,
                noted: true,
                replaced: Vec::new(),
            });
            r.mods.len() - 1
        }
    };
    r.mods[k].enabled = true;
    r.mods[k].installed = install::now_secs();
    k
}

/// Note an install: `name` put `paths` (the folders it made, or its archive) into the content
/// folder. An earlier note of the same name gains them (installed again).
pub fn record(content: &Path, name: &str, paths: &[String]) -> Option<String> {
    record_over(content, name, paths, &[])
}

/// `record` for an install that also replaced the files `over` (their originals are put
/// aside, see `replaced::keep`).
///
/// Returns a warning for the install when the mod is on again only in part: some of its old
/// copy could not be moved (a file in use) and stands in the way of switching it off.
pub(crate) fn record_over(
    content: &Path,
    name: &str,
    paths: &[String],
    over: &[String],
) -> Option<String> {
    if paths.is_empty() && over.is_empty() {
        return None;
    }
    let _changing = changing();
    let mut r = load(content);
    // (what it had put in the place of other mods' files: `note_of` forgets it)
    let versions = r
        .mods
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(name) && !m.enabled)
        .map(|m| m.replaced.clone());
    let k = note_of(&mut r, name);
    let m = &mut r.mods[k];
    for p in paths {
        if !m.paths.iter().any(|x| x.eq_ignore_ascii_case(p)) {
            m.paths.push(p.clone());
        }
    }
    let warning = versions.and_then(|v| old_copy::take_back(content, &mut r, k, &v, paths, over));
    if let Err(e) = save(content, &r) {
        crate::log_to_file(&format!("mods: the note of {name} was not written: {e:#}"));
    }
    warning
}

pub fn attach(content: &Path, owner: &str, paths: &[String]) {
    let top = owner.split('/').next().unwrap_or("");
    if paths.is_empty() || !(top.eq_ignore_ascii_case("maps") || top.eq_ignore_ascii_case(ARCHIVES))
    {
        return;
    }
    let _changing = changing();
    let mut r = load(content);
    import_records(content, &mut r);
    let owned = |p: &String| {
        owner.eq_ignore_ascii_case(p)
            || owner
                .to_ascii_lowercase()
                .starts_with(&format!("{}/", p.to_ascii_lowercase()))
    };
    let k = match r
        .mods
        .iter()
        .position(|m| m.enabled && m.paths.iter().any(owned))
        .or_else(|| r.mods.iter().position(|m| m.paths.iter().any(owned)))
    {
        Some(k) => k,
        None => {
            let name = owner.rsplit('/').next().unwrap_or(owner).to_string();
            let id = new_id(&r, &name);
            r.mods.push(Mod {
                id,
                name,
                paths: vec![owner.to_string()],
                enabled: true,
                installed: 0,
                bytes: 0,
                kind: Kind::Other,
                noted: true,
                replaced: Vec::new(),
            });
            r.mods.len() - 1
        }
    };
    for p in paths {
        if !r.mods[k].paths.iter().any(|x| x.eq_ignore_ascii_case(p)) {
            r.mods[k].paths.push(p.clone());
        }
    }
    if let Err(e) = save(content, &r) {
        crate::log_to_file(&format!("mods: the note of {owner} was not written: {e:#}"));
    }
}

fn size_of(p: &Path) -> u64 {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p)
            .map(|rd| rd.flatten().map(|e| size_of(&e.path())).sum())
            .unwrap_or(0),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

pub(crate) fn disabled_dir(content: &Path, id: &str) -> PathBuf {
    content.join("Mods").join(DISABLED).join(id)
}

/// Every mod of the content folder: the noted ones (switched on or off), then what lies there
/// without a note, one entry per bus, map, other folder and archive.
pub fn list(content: &Path) -> Vec<Mod> {
    let changing = changing();
    let mut r = load(content);
    import_records(content, &mut r);
    // (a note whose folders are gone everywhere - deleted by hand - goes too)
    let before = r.mods.len();
    // (a mod that only replaced files of others has no folder: its versions of them count)
    r.mods.retain(|m| {
        m.paths
            .iter()
            .chain(&m.replaced)
            .any(|p| content.join(p).exists() || disabled_dir(content, &m.id).join(p).exists())
            || replaced::half_deleted(content, &m.id)
    });
    if r.mods.len() != before {
        let _ = save(content, &r);
    }
    drop(changing);
    let mut out = Vec::new();
    for m in &r.mods {
        let mut m = m.clone();
        let at = |p: &String| {
            if m.enabled {
                content.join(p)
            } else {
                disabled_dir(content, &m.id).join(p)
            }
        };
        m.bytes = m.paths.iter().map(|p| size_of(&at(p))).sum();
        m.kind = kind_of(&m.paths);
        m.noted = true;
        if let Some(folder) = m.name.strip_suffix(" (loose files)") {
            m.name = trf("{folder} (loose files)", &[("folder", &folder)]);
        }
        out.push(m);
    }
    let claimed: Vec<String> = r
        .mods
        .iter()
        .flat_map(|m| m.paths.iter().map(|p| p.to_ascii_lowercase()))
        .collect();
    let is_claimed = |rel: &str| {
        let rel = rel.to_ascii_lowercase();
        claimed.iter().any(|c| {
            *c == rel || rel.starts_with(&format!("{c}/")) || c.starts_with(&format!("{rel}/"))
        })
    };
    let mut found = Vec::new();
    for folder in omsi_cfg::CONTENT_FOLDERS {
        let Ok(rd) = std::fs::read_dir(content.join(folder)) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || !e.path().is_dir() {
                continue;
            }
            let rel = format!("{folder}/{name}");
            if is_claimed(&rel) {
                continue;
            }
            found.push((name, rel));
        }
    }
    // (files lying loose in a folder all mods share - fonts, textures - one entry per folder:
    // listed by folders alone they were not in the list at all)
    for folder in omsi_cfg::CONTENT_FOLDERS {
        let files = loose_files(content, folder, &is_claimed);
        if !files.is_empty() {
            let paths: Vec<String> = files.iter().map(|f| format!("{folder}/{f}")).collect();
            let bytes = paths.iter().map(|p| size_of(&content.join(p))).sum();
            out.push(Mod {
                id: format!("{LOOSE}{folder}"),
                name: trf("{folder} (loose files)", &[("folder", &folder)]),
                kind: kind_of(&paths),
                paths,
                bytes,
                enabled: true,
                installed: 0,
                noted: false,
                replaced: Vec::new(),
            });
        }
    }
    if let Ok(rd) = std::fs::read_dir(content.join(ARCHIVES)) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let rel = format!("{ARCHIVES}/{name}");
            if !name.starts_with('.') && e.path().is_file() && !is_claimed(&rel) {
                found.push((name, rel));
            }
        }
    }
    for (name, rel) in found {
        let paths = vec![rel.clone()];
        out.push(Mod {
            id: format!("found:{rel}"),
            name,
            bytes: size_of(&content.join(&rel)),
            kind: kind_of(&paths),
            paths,
            enabled: true,
            installed: 0,
            noted: false,
            replaced: Vec::new(),
        });
    }
    out
}

/// The id of the entry that stands for a folder's loose files (`list`).
const LOOSE: &str = "found-loose:";

/// The files of `folder` (not its subfolders) no note claims.
fn loose_files(content: &Path, folder: &str, is_claimed: &dyn Fn(&str) -> bool) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(content.join(folder)) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.') && !is_claimed(&format!("{folder}/{n}")))
        .collect();
    out.sort_by_key(|n| n.to_ascii_lowercase());
    out
}

/// The name an install notes a file of the inbox under: an archive's goes without its extension.
fn noted_name(file: &str) -> &str {
    match file.rsplit_once('.') {
        Some((stem, x))
            if ["zip", "7z", "rar"]
                .iter()
                .any(|a| x.eq_ignore_ascii_case(a)) =>
        {
            stem
        }
        _ => file,
    }
}

/// Whether an enabled mod owns the path `p`.
fn owned(r: &Registry, p: &str) -> bool {
    r.mods
        .iter()
        .any(|m| m.enabled && m.paths.iter().any(|x| x.eq_ignore_ascii_case(p)))
}

/// Up to 0.3.65 an archive of the inbox was noted twice, the second time from its record: one
/// note is left, on or off as its files are.
fn join_noted_twice(content: &Path, r: &mut Registry) -> bool {
    let mut changed = false;
    let mut k = 0;
    while k < r.mods.len() {
        let m = &r.mods[k];
        let from_record =
            m.installed == 0 && m.replaced.is_empty() && noted_name(&m.name) != m.name;
        let first = r.mods.iter().position(|x| {
            from_record
                && x.id != m.id
                && (x.enabled || x.replaced.is_empty())
                && m.paths
                    .iter()
                    .all(|p| x.paths.iter().any(|q| q.eq_ignore_ascii_case(p)))
        });
        let Some(first) = first else {
            k += 1;
            continue;
        };
        let in_game = m.paths.iter().all(|p| content.join(p).exists());
        let (aside, first_aside) = (
            disabled_dir(content, &m.id),
            disabled_dir(content, &r.mods[first].id),
        );
        let joined = match (in_game, aside.exists(), first_aside.exists()) {
            (true, false, false) | (false, false, true) => true,
            (false, true, false) => std::fs::rename(&aside, &first_aside).is_ok(),
            _ => false,
        };
        if !joined {
            k += 1;
            continue;
        }
        r.mods[first].enabled = in_game;
        r.mods.remove(k);
        changed = true;
    }
    changed
}

/// The notes of the inbox installs made before `Mods/.mods.json` (`Mods/.installed-records`)
/// taken over.
fn import_records(content: &Path, r: &mut Registry) {
    let dir = content.join("Mods").join(install::RECORDS);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut changed = join_noted_twice(content, r);
    for e in rd.flatten() {
        let Some(name) = e
            .file_name()
            .to_string_lossy()
            .strip_suffix(".txt")
            .map(str::to_string)
        else {
            continue;
        };
        if r.mods.iter().any(|m| m.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let paths: Vec<String> = std::fs::read_to_string(e.path())
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && content.join(l).exists() && !owned(r, l))
            .collect();
        if paths.is_empty() {
            continue;
        }
        let id = new_id(r, &name);
        r.mods.push(Mod {
            id,
            name,
            paths,
            enabled: true,
            installed: 0,
            bytes: 0,
            kind: Kind::Other,
            noted: true,
            replaced: Vec::new(),
        });
        changed = true;
    }
    if changed {
        let _ = save(content, r);
    }
}

/// The note of `id` (a mod found without one gets one now).
fn take(content: &Path, r: &mut Registry, id: &str) -> anyhow::Result<usize> {
    check_read(r)?;
    if let Some(k) = r.mods.iter().position(|m| m.id == id) {
        return Ok(k);
    }
    if let Some(folder) = id.strip_prefix(LOOSE) {
        // (a folder's loose files: noted together, as the list shows them)
        let claimed: Vec<String> = r
            .mods
            .iter()
            .flat_map(|m| m.paths.iter().map(|p| p.to_ascii_lowercase()))
            .collect();
        let is_claimed = |rel: &str| claimed.iter().any(|c| c.eq_ignore_ascii_case(rel));
        let paths: Vec<String> = loose_files(content, folder, &is_claimed)
            .into_iter()
            .map(|f| format!("{folder}/{f}"))
            .collect();
        if paths.is_empty()
            || !omsi_cfg::CONTENT_FOLDERS
                .iter()
                .any(|f| f.eq_ignore_ascii_case(folder))
        {
            anyhow::bail!(trf("no loose files in {folder}", &[("folder", &folder)]));
        }
        let new = new_id(r, &format!("{folder} (loose files)"));
        r.mods.push(Mod {
            id: new,
            name: format!("{folder} (loose files)"),
            paths,
            enabled: true,
            installed: 0,
            bytes: 0,
            kind: Kind::Other,
            noted: true,
            replaced: Vec::new(),
        });
        return Ok(r.mods.len() - 1);
    }
    let rel = id
        .strip_prefix("found:")
        .ok_or_else(|| anyhow::anyhow!("no mod {id}"))?;
    if install::check_installed_rel(rel).is_err() || !content.join(rel).exists() {
        anyhow::bail!(trf("{rel} is not in the content folder", &[("rel", &rel)]));
    }
    let name = rel.rsplit('/').next().unwrap_or(rel).to_string();
    let new = new_id(r, &name);
    r.mods.push(Mod {
        id: new,
        name,
        paths: vec![rel.to_string()],
        enabled: true,
        installed: 0,
        bytes: 0,
        kind: Kind::Other,
        noted: true,
        replaced: Vec::new(),
    });
    Ok(r.mods.len() - 1)
}

/// Whether an install runs (it may be moving folders this would move too). (The tests of the
/// installer run their installs beside these, in other folders.)
fn installing() -> bool {
    !cfg!(test) && install::jobs().iter().any(|j| j.finished.is_none())
}

fn move_path(from: &Path, to: &Path) -> anyhow::Result<()> {
    if !from.exists() {
        return Ok(());
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    if to.exists() {
        anyhow::bail!(trf("{path} is in the way", &[("path", &to.display())]));
    }
    std::fs::rename(from, to)
        .map_err(|e| anyhow::anyhow!("moving {} to {}: {e}", from.display(), to.display()))
}

/// The archives among `paths` no longer read by the lists (switched off or removed). Returns
/// the ones that were mounted.
fn unmount(content: &Path, paths: &[String]) -> Vec<PathBuf> {
    let mut was = Vec::new();
    for p in paths.iter().filter(|p| {
        p.to_ascii_lowercase()
            .starts_with(&format!("{}/", ARCHIVES.to_ascii_lowercase()))
    }) {
        let zip = content.join(p);
        let roots: Vec<PathBuf> = omsi_cfg::content_roots()
            .into_iter()
            .filter(|r| r.starts_with(&zip))
            .collect();
        for root in &roots {
            omsi_cfg::remove_content_root(root);
        }
        if !roots.is_empty() {
            was.push(zip);
        }
    }
    was
}

/// Switch the mod `id` off (its folders into `Mods/disabled/<id>`) or on (back again).
pub fn set_enabled(content: &Path, id: &str, on: bool) -> anyhow::Result<String> {
    set_enabled_in(content, id, on, &omsi_cfg::content_roots())
}

fn set_enabled_in(content: &Path, id: &str, on: bool, roots: &[PathBuf]) -> anyhow::Result<String> {
    let _changing = changing();
    if installing() {
        anyhow::bail!(tr("an install is under way: wait for it to end"));
    }
    let mut r = load(content);
    let k = take(content, &mut r, id)?;
    let m = r.mods[k].clone();
    if m.enabled == on {
        return Ok(m.name);
    }
    let kept = if on {
        Vec::new()
    } else {
        plan_in(content, &r, k, roots, false).kept
    };
    let off = disabled_dir(content, &m.id);
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    if !on {
        let _ = unmount(content, &m.paths);
    }
    let moving: Vec<String> = m
        .paths
        .iter()
        .filter(|p| !kept.contains(p))
        .cloned()
        .collect();
    // (the files of its paths another mod replaced: kept apart from the move, #2247)
    let held = replaced::before(content, &r, k, &moving, on)?;
    let mut shared_elsewhere = Vec::new();
    for p in &moving {
        let (from, to) = if on {
            (off.join(p), content.join(p))
        } else {
            (content.join(p), off.join(p))
        };
        if on && p.to_ascii_lowercase().starts_with("hofs/") && to.exists() {
            shared_elsewhere.push(p.clone());
            continue;
        }
        if let Err(e) = move_path(&from, &to) {
            // (what was moved goes back: a mod is either on or off, never half)
            for (a, b) in moved.into_iter().rev() {
                let _ = std::fs::rename(&b, &a);
            }
            replaced::undo(held);
            return Err(e);
        }
        moved.push((from, to));
    }
    // (the replaced files follow; if one cannot, all of it goes back as it was)
    let mut j = replaced::Journal::default();
    if let Err(e) =
        replaced::after(&held, &mut j).and_then(|()| replaced::switch(content, &r, k, on, &mut j))
    {
        j.undo();
        for (a, b) in moved.into_iter().rev() {
            let _ = std::fs::rename(&b, &a);
        }
        replaced::undo(held);
        return Err(e);
    }
    if on {
        for p in m.paths.iter().filter(|p| {
            p.to_ascii_lowercase()
                .starts_with(&format!("{}/", ARCHIVES.to_ascii_lowercase()))
        }) {
            crate::mount_archive(&content.join(p));
        }
        let _ = std::fs::remove_dir_all(&off);
    }
    if on {
        replaced::raise_all(&mut r, k);
    }
    r.mods[k].enabled = on;
    r.mods[k].paths.retain(|p| !shared_elsewhere.contains(p));
    save(content, &r)?;
    omsi_cfg::content_changed();
    Ok(m.name)
}

/// Delete the mod `id`: its folders (wherever they are, on or off), its note, and what its
/// inbox install left in `Mods/installed`.
pub fn remove(content: &Path, id: &str) -> anyhow::Result<String> {
    remove_in(content, id, &omsi_cfg::content_roots())
}

pub fn remove_preview(content: &Path, id: &str) -> anyhow::Result<Plan> {
    let mut r = load(content);
    let k = take(content, &mut r, id)?;
    Ok(plan_in(content, &r, k, &omsi_cfg::content_roots(), true))
}

/// Whether what is at the path `p` of the mod `k` in the content folder is not its own: its
/// copy is the one under `Mods/disabled`. So it is for a switched-off mod, whose place
/// another may have taken, and for one switched on whose old copy could not be moved
/// (`old_copy`) while another mod has the place.
fn place_taken(content: &Path, r: &Registry, k: usize, p: &str) -> bool {
    let m = &r.mods[k];
    let aside = disabled_dir(content, &m.id).join(p);
    aside.symlink_metadata().is_ok()
        && (!m.enabled
            || replaced::original_place(content, r, p).is_some()
            || r.mods
                .iter()
                .enumerate()
                .any(|(i, x)| i != k && x.enabled && x.paths.iter().any(|q| replaced::under(p, q))))
}

fn plan_in(content: &Path, r: &Registry, k: usize, roots: &[PathBuf], full: bool) -> Plan {
    let m = &r.mods[k];
    let off = disabled_dir(content, &m.id);
    // (a switched-off map is the copy under Mods/disabled: a map of the same name in the content
    // folder then is another one, installed while it was off, and counts among the others)
    let at = |p: &String| {
        if place_taken(content, r, k, p) {
            vec![off.join(p)]
        } else {
            vec![content.join(p), off.join(p)]
        }
    };
    let mut lost = false;
    let mut mine: Vec<PathBuf> = Vec::new();
    for p in &m.paths {
        let lower = p.to_ascii_lowercase();
        if lower.starts_with("maps/") {
            mine.extend(at(p).into_iter().filter(|d| d.is_dir()));
        } else if lower.starts_with(&format!("{}/", ARCHIVES.to_ascii_lowercase())) {
            let zip = content.join(p);
            for root in roots.iter().filter(|x| x.starts_with(&zip)) {
                mine.extend(
                    map_uses::child(root, "maps", &mut false)
                        .map(|d| map_uses::subdirs(&d, &mut false))
                        .unwrap_or_default(),
                );
            }
        }
    }
    let mut parents: Vec<PathBuf> = roots
        .iter()
        .chain([&content.to_path_buf()])
        .filter_map(|x| map_uses::child(x, "maps", &mut lost))
        .collect();
    for d in map_uses::subdirs(&content.join("Mods").join(DISABLED), &mut lost) {
        parents.extend(map_uses::child(&d, "maps", &mut lost));
    }
    let mut others: Vec<PathBuf> = Vec::new();
    for d in parents
        .iter()
        .flat_map(|p| map_uses::subdirs(p, &mut lost))
        .collect::<Vec<_>>()
    {
        if !mine.iter().chain(&others).any(|x| map_uses::same(x, &d)) {
            others.push(d);
        }
    }
    let foreign: Vec<String> = r
        .mods
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != k)
        .flat_map(|(_, x)| x.paths.clone())
        .collect();
    let archive = |p: &String| {
        p.to_ascii_lowercase()
            .starts_with(&format!("{}/", ARCHIVES.to_ascii_lowercase()))
    };
    let unread = std::fs::read_dir(content.join(ARCHIVES))
        .map(|rd| {
            rd.flatten().any(|e| {
                e.path().is_file()
                    && e.path()
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("zip"))
                    && !roots.iter().any(|x| x.starts_with(e.path()))
            })
        })
        .unwrap_or_else(|_| content.join(ARCHIVES).symlink_metadata().is_ok());
    let blind = lost
        || unread
        || r.mods
            .iter()
            .enumerate()
            .any(|(i, x)| i != k && !x.enabled && x.paths.iter().any(archive));
    let maps = !mine.is_empty() || matches!(kind_of(&m.paths), Kind::Map | Kind::Archive);
    let scope = map_uses::Scope {
        mine,
        others,
        owned: &m.paths,
        foreign,
        blind,
        maps,
    };
    let mut plan = map_uses::plan(content, roots, &scope, full);
    plan.bytes = plan.freed.iter().map(|p| size_of(&content.join(p))).sum();
    plan
}

fn remove_in(content: &Path, id: &str, roots: &[PathBuf]) -> anyhow::Result<String> {
    let _changing = changing();
    if installing() {
        anyhow::bail!(tr("an install is under way: wait for it to end"));
    }
    let mut r = load(content);
    let k = take(content, &mut r, id)?;
    map_uses::forget();
    let plan = plan_in(content, &r, k, roots, true);
    let m = r.mods[k].clone();
    let going: Vec<String> = m
        .paths
        .iter()
        .filter(|p| !plan.kept.contains(p))
        .cloned()
        .collect();
    for p in &going {
        install::check_installed_rel(p)?;
    }
    let off = disabled_dir(content, &m.id);
    fn here(p: &Path) -> bool {
        p.symlink_metadata().is_ok()
    }
    // (the kept folders of a switched-off map go back before anything is deleted; one whose
    // place in the content folder is taken - another mod's folder of the same name, installed
    // while the map was off - stops the delete before anything moves, so neither copy is lost)
    let back: Vec<(PathBuf, PathBuf)> = plan
        .kept
        .iter()
        .map(|p| (off.join(p), content.join(p)))
        .filter(|(from, _)| here(from))
        .collect();
    if let Some((_, to)) = back.iter().find(|(_, to)| here(to)) {
        anyhow::bail!(trf("{path} is in the way", &[("path", &to.display())]));
    }
    // (what is in the place of these is another mod's, and stays)
    let (taken, leaving): (Vec<String>, Vec<String>) = going
        .iter()
        .cloned()
        .partition(|p| place_taken(content, &r, k, p));
    let held = if m.enabled {
        Some(replaced::before(content, &r, k, &leaving, false)?)
    } else {
        None
    };
    let unmounted = unmount(content, &m.paths);
    // (its paths go aside first, and are deleted once nothing else can fail: a file of
    // another mod that cannot move back, a locked one, puts everything back as it was
    // rather than leaving that mod's files half moved with this one's gone, #2247 review)
    let trash = replaced::trash_dir(content, &m.id);
    let mut j = replaced::Journal::default();
    let gone = (|| -> anyhow::Result<()> {
        for (from, to) in &back {
            j.shift(from, to)?;
        }
        for p in &going {
            if !taken.contains(p) {
                j.shift(&content.join(p), &trash.join("on").join(p))?;
            }
            j.shift(&off.join(p), &trash.join("off").join(p))?;
        }
        if let Some(held) = &held {
            replaced::after(held, &mut j)?;
        }
        replaced::forget(content, &r, k, &trash, &mut j)
    })();
    if let Err(e) = gone {
        let whole = j.undo();
        if let Some(held) = held {
            replaced::undo(held);
        }
        // (the mod stays, so do its archives)
        for zip in unmounted.iter().filter(|z| z.is_file()) {
            crate::mount_archive(zip);
        }
        let mut e = format!("{e:#}");
        if whole {
            let _ = std::fs::remove_dir_all(&trash);
        } else {
            // (what could not go back is only there: deleting it would lose it)
            let at = format!("what could not be put back is in {}", trash.display());
            crate::log_to_file(&format!("mods: deleting {}: {at}", m.name));
            e = format!("{e}; {at}");
        }
        return Err(anyhow::anyhow!(trf(
            "deleting {path}: {e}",
            &[("path", &m.name), ("e", &e)]
        )));
    }
    replaced::throw_away(content, &m.id);
    let _ = std::fs::remove_dir_all(&off);
    r.mods.remove(k);
    replaced::forgotten(content, &mut r, &m);
    // (an inbox install's leftovers: gone with it, so it is not taken for a new install)
    for dir in ["installed", install::RECORDS] {
        for e in std::fs::read_dir(content.join("Mods").join(dir))
            .into_iter()
            .flatten()
            .flatten()
        {
            let file = e.file_name().to_string_lossy().to_string();
            let file = if dir == install::RECORDS {
                file.strip_suffix(".txt").unwrap_or(&file)
            } else {
                &file
            };
            if file == m.name || noted_name(file) == m.name {
                let _ = std::fs::remove_dir_all(e.path());
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    save(content, &r)?;
    for p in plan
        .freed
        .iter()
        .filter(|p| install::check_installed_rel(p).is_ok())
    {
        if let Err(e) = std::fs::remove_dir_all(content.join(p)) {
            crate::log_to_file(&format!(
                "mods: {p}, used by {} alone, was not deleted: {e}",
                m.name
            ));
        }
    }
    omsi_cfg::content_changed();
    Ok(m.name)
}

#[cfg(test)]
mod unread_tests;

#[cfg(test)]
mod tests;
