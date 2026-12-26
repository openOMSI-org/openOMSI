//! What never leaves a machine for other players: a vehicle or map that is recognisably paid
//! for or that its author keeps to themselves. Everything else - freeware in plain folders,
//! as it always was - is shared with no list, no signing and no setup.
//!
//! A vehicle, map, object pack or spline pack (its whole folder, `group_of`) is kept back when:
//! - one of its meshes is a protected OMSI 2 mesh (`omsi_o3d::is_protected`: version 7 with
//!   the protection flags, the form payware ships in) - one such file marks the whole folder;
//! - its author put a marker file in its folder (`NOSHARE`);
//! - one of its files belongs to a publisher pack (`omsi_cfg::publisher`) that is protected
//!   (has a content key) or says it may not be passed on.
//!
//! Where it applies: a player's bus on its way to the server (`upload`), what a server keeps
//! (`vehicles::commit`, and the buses it kept before, purged at its start), the host's map and
//! what that uses (`collect`) and a server's own buses (`server_fleet`). A server judges a
//! bus by the packs installed on it: a pack only the player has is checked by the player's game.
//!
//! What it does not do: unprotected payware that is in no pack and has no marker looks like
//! freeware here and is shared. Its publisher can ship it protected, or ask its authors to add
//! the marker.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The files an author puts in a vehicle's or map's folder (any one, any case) to keep it out
/// of multiplayer sharing.
pub(crate) const NOSHARE: &[&str] = &["openomsi-noshare.txt", "noshare", "noshare.txt"];

/// Why a folder is kept back (in English, for the log and the player's card).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kept {
    /// A protected mesh (this file).
    Protected(String),
    /// Its author's marker in this folder.
    NoShare(String),
    /// A file of a protected or not-to-be-passed-on publisher pack.
    Pack(String),
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Kept::Protected(p) => write!(f, "{p} is a protected (payware) model"),
            Kept::NoShare(d) => write!(f, "its author marked {d} as not to be shared"),
            Kept::Pack(p) => write!(
                f,
                "{p} is in a pack its publisher does not let be passed on"
            ),
        }
    }
}

/// The folder a file belongs to as a whole (lower case, `/`): a map or vehicle is its folder
/// under `maps`, `vehicles` or `trains`, and an object or spline its pack's folder under
/// `sceneryobjects` or `splines` (its `.sco`/`.sli`, `model` and `texture` together: one
/// protected mesh in `model` keeps the textures back too); anything else (a person, a
/// font) the folder the file is in.
pub(crate) fn group_of(rel: &str) -> String {
    let parts: Vec<String> = rel
        .split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .map(|p| p.to_lowercase())
        .collect();
    let top = parts.first().map(String::as_str).unwrap_or("");
    let n = if matches!(
        top,
        "maps" | "vehicles" | "trains" | "sceneryobjects" | "splines"
    ) && parts.len() > 2
    {
        2
    } else {
        parts.len().saturating_sub(1).max(1)
    };
    parts[..n.min(parts.len())].join("/")
}

/// The first bytes of a file (a plain one read only that far; one in an archive or a sealed
/// mount read whole).
fn head_of(path: &Path) -> Option<Vec<u8>> {
    if omsi_cfg::vfs::archive_of(path).is_none() && !omsi_cfg::vfs::is_sealed(path) {
        let mut b = [0u8; 8];
        let n = std::fs::File::open(path).ok()?.read(&mut b).ok()?;
        return Some(b[..n].to_vec());
    }
    omsi_cfg::vfs::read(path)
        .ok()
        .map(|d| d[..d.len().min(8)].to_vec())
}

fn is_mesh(rel: &str) -> bool {
    rel.to_ascii_lowercase().ends_with(".o3d")
}

/// The folder on the disk that holds the group of `rel`, from where `rel` is read (`source`).
fn folder_on_disk(rel: &str, source: &Path) -> Option<PathBuf> {
    let depth = rel.split(['/', '\\']).filter(|p| !p.is_empty()).count();
    let group = group_of(rel).split('/').count();
    let mut dir = source.to_path_buf();
    for _ in 0..depth.saturating_sub(group) {
        dir = dir.parent()?.to_path_buf();
    }
    Some(dir)
}

fn has_marker(dir: &Path) -> bool {
    NOSHARE
        .iter()
        .any(|m| omsi_cfg::vfs::is_file(&dir.join(m)) || std::fs::metadata(dir.join(m)).is_ok())
        || std::fs::read_dir(dir).is_ok_and(|list| {
            list.flatten().any(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                NOSHARE.contains(&n.as_str())
            })
        })
}

/// What the publisher packs installed here say about files, by SHA-256: true where any pack
/// that names it is protected or does not let it be passed on.
#[derive(Default)]
pub(crate) struct Packs {
    restricted: HashMap<String, bool>,
}

impl Packs {
    /// From every content root that trusts a publisher (`Publishers.json`).
    pub(crate) fn installed() -> Packs {
        let mut p = Packs::default();
        #[cfg(test)]
        for sha in TEST_RESTRICTED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            p.restrict(sha);
        }
        for root in omsi_cfg::content_roots()
            .into_iter()
            .filter(|r| r.join("Publishers.json").is_file())
        {
            match omsi_cfg::publisher::Catalog::load(&root) {
                Ok(c) => {
                    for e in c.entries {
                        let restricted = e.protected || !e.redistribution;
                        for sha in [e.source_sha256, e.output_sha256] {
                            *p.restricted.entry(sha.to_ascii_lowercase()).or_default() |=
                                restricted;
                        }
                    }
                }
                Err(e) => log::warn!("guard: publisher packs of {}: {e}", root.display()),
            }
        }
        p
    }

    #[cfg(test)]
    pub(crate) fn restrict(&mut self, sha: &str) {
        self.restricted.insert(sha.to_ascii_lowercase(), true);
    }

    fn restricts(&self, sha: &str) -> bool {
        self.restricted
            .get(&sha.to_ascii_lowercase())
            .copied()
            .unwrap_or(false)
    }
}

/// Files the tests make restricted as if an installed pack said so (`restrict_for_test`).
#[cfg(test)]
static TEST_RESTRICTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// From now on, in this test process, `Packs::installed` restricts this file (by SHA-256).
#[cfg(test)]
pub(crate) fn restrict_for_test(sha: &str) {
    TEST_RESTRICTED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(sha.to_ascii_lowercase());
}

/// One file to judge: its path relative to a content root, where it is read from, its SHA-256.
pub(crate) struct File<'a> {
    pub rel: &'a str,
    pub source: &'a Path,
    pub sha256: &'a str,
}

/// The groups of these files that are kept back, each with why.
pub(crate) fn kept<'a>(
    files: impl IntoIterator<Item = File<'a>>,
    packs: &Packs,
) -> HashMap<String, Kept> {
    let mut out: HashMap<String, Kept> = HashMap::new();
    let mut looked: HashMap<String, bool> = HashMap::new();
    for f in files {
        let g = group_of(f.rel);
        if out.contains_key(&g) {
            continue;
        }
        // (by where it is read from too: the catalog of installed packs has a size budget)
        if packs.restricts(f.sha256) || omsi_cfg::vfs::in_encrypted_pack(f.source) {
            out.insert(g, Kept::Pack(f.rel.to_string()));
            continue;
        }
        if is_mesh(f.rel) && head_of(f.source).is_some_and(|h| omsi_o3d::is_protected(&h)) {
            out.insert(g, Kept::Protected(f.rel.to_string()));
            continue;
        }
        // (the marker counts in the group's folder and in the file's own: an author who
        // marked `model/` of an object pack keeps the whole pack back)
        let dirs = [
            folder_on_disk(f.rel, f.source),
            f.source.parent().map(Path::to_path_buf),
        ];
        let marked = dirs.into_iter().flatten().any(|d| {
            *looked
                .entry(d.to_string_lossy().into_owned())
                .or_insert_with(|| has_marker(&d))
        });
        if marked {
            out.insert(g.clone(), Kept::NoShare(g));
        }
    }
    out
}

/// Why a player's own bus (all of `files`) may not go, if it may not: any one file of it that
/// is kept back keeps the whole bus.
pub(crate) fn bus_kept(
    files: &[(String, PathBuf)],
    entries: &[crate::mods::Entry],
) -> Option<Kept> {
    let sha: HashMap<String, &str> = entries
        .iter()
        .map(|e| (e.path.to_lowercase(), e.sha256.as_str()))
        .collect();
    let packs = Packs::installed();
    let kept = kept(
        files.iter().map(|(rel, source)| File {
            rel,
            source,
            sha256: sha.get(&rel.to_lowercase()).copied().unwrap_or(""),
        }),
        &packs,
    );
    // (the bus's own folder first, as the reason the player is told)
    files
        .iter()
        .map(|(rel, _)| group_of(rel))
        .find_map(|g| kept.get(&g).cloned())
}

/// Is a bus that came in kept back: a file of a restricted publisher pack (by the SHA-256 its
/// list names, which every stored file was checked against), a marker among its paths, or a
/// protected mesh (its bytes, as `read` gives them by entry)? A server judges what it is sent
/// so, the same as a player's game judges its own bus.
pub(crate) fn came_kept(
    m: &crate::mods::identity::VehicleManifest,
    packs: &Packs,
    read: impl Fn(&crate::mods::Entry) -> Option<Vec<u8>>,
) -> Option<Kept> {
    if let Some(e) = m.entries.iter().find(|e| packs.restricts(&e.sha256)) {
        return Some(Kept::Pack(e.path.clone()));
    }
    for e in &m.entries {
        let name = e
            .path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .to_lowercase();
        if NOSHARE.contains(&name.as_str()) {
            return Some(Kept::NoShare(group_of(&e.path)));
        }
    }
    m.entries
        .iter()
        .filter(|e| is_mesh(&e.path))
        .find(|e| read(e).is_some_and(|d| omsi_o3d::is_protected(&d)))
        .map(|e| Kept::Protected(e.path.clone()))
}

#[cfg(test)]
#[path = "guard_tests.rs"]
pub(crate) mod tests;
