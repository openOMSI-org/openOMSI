//! What may leave a machine for other players: only what its author lets be passed on. Freeware
//! is no exception: free to download is not free to redistribute.
//!
//! A vehicle, map, object pack or spline pack (its whole folder, `group_of`) may go when its
//! author says so in its folder (`omsi_cfg::share_permission`), or all its files are in a
//! publisher pack that may be passed on. It is kept back all the same when:
//! - one of its meshes is a protected OMSI 2 mesh (`omsi_o3d::is_protected`: version 7 with
//!   the protection flags, the form payware ships in) - one such file marks the whole folder;
//! - it holds a file of a paid add-on from Steam (`omsi_cfg::steam_dlc`), by its path or as a
//!   copied model, whatever the author's file says;
//! - it is a vehicle, map, object or spline pack of OMSI 2 itself: no author's file speaks for it;
//! - its author put a marker file in its folder (`NOSHARE`);
//! - one of its files belongs to a publisher pack (`omsi_cfg::publisher`) that is protected
//!   (has a content key) or says it may not be passed on.
//!
//! Where it applies: a player's bus on its way to the server (`upload`), what a server keeps
//! (`vehicles::commit`, and the buses it kept before, purged at its start), the host's map and
//! what that uses (`collect`) and a server's own buses (`server_fleet`). A server judges a
//! bus by the packs installed on it: a pack only the player has is checked by the player's game.
//!
//! What it does not do: the author's file is a statement, not a proof. Someone who writes one
//! into a folder that is not theirs is not found out here.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use omsi_cfg::share_permission::{self, Statement};

/// The files an author puts in a vehicle's or map's folder (any one, any case) to keep it out
/// of multiplayer sharing.
pub(crate) const NOSHARE: &[&str] = &["openomsi-noshare.txt", "noshare", "noshare.txt"];

/// Why a folder is kept back (in English, for the log and the player's card).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kept {
    /// A protected mesh (this file).
    Protected(String),
    /// A file of a paid add-on from Steam.
    Paid(String),
    /// A file of OMSI 2 itself.
    Base(String),
    /// Its author's marker in this folder.
    NoShare(String),
    /// A file of a protected or not-to-be-passed-on publisher pack.
    Pack(String),
    /// Nobody said that this file may be passed on.
    NotAllowed(String),
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Kept::Protected(p) => write!(f, "{p} is a protected (payware) model"),
            Kept::Paid(p) => write!(f, "{p} belongs to a paid add-on from Steam"),
            Kept::Base(p) => write!(f, "{p} came with OMSI 2 itself"),
            Kept::NoShare(d) => write!(f, "its author marked {d} as not to be shared"),
            Kept::Pack(p) => write!(
                f,
                "{p} is in a pack its publisher does not let be passed on"
            ),
            Kept::NotAllowed(p) => write!(f, "its author has not allowed {p} to be passed on"),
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
pub(crate) fn folder_on_disk(rel: &str, source: &Path) -> Option<PathBuf> {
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
    /// The paid add-ons from Steam this machine knows of.
    pub(crate) dlc: std::sync::Arc<omsi_cfg::steam_dlc::Paid>,
    /// A test of how files travel, not of who allowed it.
    #[cfg(test)]
    pub(crate) no_word_needed: bool,
}

impl Packs {
    /// From every content root that trusts a publisher (`Publishers.json`).
    pub(crate) fn installed() -> Packs {
        let mut p = Packs {
            dlc: omsi_cfg::steam_dlc::Paid::installed(),
            ..Default::default()
        };
        #[cfg(test)]
        {
            p.no_word_needed = !NEEDS_WORD.load(std::sync::atomic::Ordering::SeqCst);
        }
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

    /// Is it a file of a pack that may be passed on?
    fn allows(&self, sha: &str) -> bool {
        self.restricted.get(&sha.to_ascii_lowercase()) == Some(&false)
    }

    fn needs_word(&self) -> bool {
        #[cfg(test)]
        if self.no_word_needed {
            return false;
        }
        true
    }
}

/// `Packs::installed` asks for the authors' word, as in the game (`needs_word_for_test`).
#[cfg(test)]
static NEEDS_WORD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Until it is dropped; taken after `vehicles::TEST_LOCK`, so no other test sees it.
#[cfg(test)]
pub(crate) struct NeedsWord;

#[cfg(test)]
pub(crate) fn needs_word_for_test() -> NeedsWord {
    NEEDS_WORD.store(true, std::sync::atomic::Ordering::SeqCst);
    NeedsWord
}

#[cfg(test)]
impl Drop for NeedsWord {
    fn drop(&mut self) {
        NEEDS_WORD.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The files (path, SHA-256) nobody allowed to be passed on, by their folder: neither its
/// author (`words`, by folder), nor the author of another mod of this list whose file it is,
/// nor a pack's publisher.
fn without_word<'a>(
    files: impl IntoIterator<Item = (&'a str, &'a str)>,
    words: &HashMap<String, Statement>,
    packs: &Packs,
) -> HashMap<String, Kept> {
    let mut out = HashMap::new();
    if !packs.needs_word() {
        return out;
    }
    for (rel, sha) in files {
        let g = group_of(rel);
        let base = packs.dlc.is_base(rel);
        let said = (!base && words.get(&g).is_some_and(|w| w.share))
            || packs.allows(sha)
            || words.values().any(|w| w.share && w.also_covers(rel));
        if !said {
            let why = if base { Kept::Base } else { Kept::NotAllowed };
            out.entry(g).or_insert_with(|| why(rel.to_string()));
        }
    }
    out
}

/// The authors' files of the folders `files` (relative path, where it is read from) are in, to
/// go with them: who gets the mod sees the same word, and a server checks it.
pub(crate) fn statements_of(files: &[(String, PathBuf)]) -> Vec<(String, PathBuf)> {
    let mut seen = std::collections::HashSet::new();
    files
        .iter()
        .filter_map(|(rel, source)| {
            let group = group_of(rel);
            if !seen.insert(group.clone()) {
                return None;
            }
            let at = share_permission::file_in(&folder_on_disk(rel, source)?)?;
            // (the folder as this list spells it)
            let folder: Vec<&str> = rel
                .split(['/', '\\'])
                .filter(|p| !p.is_empty())
                .take(group.split('/').count())
                .collect();
            Some((
                format!("{}/{}", folder.join("/"), share_permission::FILE),
                at,
            ))
        })
        .collect()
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
    let mut words: HashMap<String, Statement> = HashMap::new();
    let mut asked: std::collections::HashSet<String> = Default::default();
    let files: Vec<File> = files.into_iter().collect();
    for f in &files {
        let g = group_of(f.rel);
        if asked.insert(g.clone()) {
            let folder = folder_on_disk(f.rel, f.source);
            if let Some(w) = folder.and_then(|d| share_permission::in_folder(&d)) {
                words.insert(g.clone(), w);
            }
        }
        if out.contains_key(&g) {
            continue;
        }
        // (by where it is read from too: the catalog of installed packs has a size budget)
        if packs.restricts(f.sha256) || omsi_cfg::vfs::in_encrypted_pack(f.source) {
            out.insert(g, Kept::Pack(f.rel.to_string()));
            continue;
        }
        if packs.dlc.has(f.rel, f.source) {
            out.insert(g, Kept::Paid(f.rel.to_string()));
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
    // (what is kept back for another reason speaks for nothing else either)
    words.retain(|g, _| !out.contains_key(g));
    for (g, why) in without_word(files.iter().map(|f| (f.rel, f.sha256)), &words, packs) {
        out.entry(g).or_insert(why);
    }
    out
}

/// Why a player's own bus (all of `files`) may not go, if it may not: any one file of it that
/// is kept back keeps the whole bus.
pub(crate) fn bus_kept(
    files: &[(String, PathBuf)],
    m: &crate::mods::identity::VehicleManifest,
) -> Option<Kept> {
    let sha: HashMap<String, &str> = m
        .entries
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
    std::iter::once(group_of(&m.bus))
        .chain(files.iter().map(|(rel, _)| group_of(rel)))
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
    if let Some(e) = m.entries.iter().find(|e| packs.dlc.names(&e.path)) {
        return Some(Kept::Paid(e.path.clone()));
    }
    for e in m.entries.iter().filter(|e| is_mesh(&e.path)) {
        let Some(d) = read(e) else { continue };
        if omsi_o3d::is_protected(&d) {
            return Some(Kept::Protected(e.path.clone()));
        }
        if packs.dlc.is(&d) {
            return Some(Kept::Paid(e.path.clone()));
        }
    }
    let words: HashMap<String, Statement> = m
        .entries
        .iter()
        .filter(|e| is_statement(&e.path))
        .filter_map(|e| Some((group_of(&e.path), Statement::parse(&read(e)?))))
        .collect();
    let mut kept = without_word(
        m.entries
            .iter()
            .map(|e| (e.path.as_str(), e.sha256.as_str())),
        &words,
        packs,
    );
    let first = m
        .entries
        .iter()
        .map(|e| group_of(&e.path))
        .find(|g| kept.contains_key(g))?;
    kept.remove(&group_of(&m.bus))
        .or_else(|| kept.remove(&first))
}

/// Is `rel` the author's file of the folder it belongs to (not one deeper in it)?
fn is_statement(rel: &str) -> bool {
    let rel = rel.replace('\\', "/").to_lowercase();
    rel.strip_suffix(share_permission::FILE)
        .and_then(|d| d.strip_suffix('/'))
        .is_some_and(|d| d == group_of(&rel))
}

#[cfg(test)]
#[path = "guard_tests.rs"]
pub(crate) mod tests;
