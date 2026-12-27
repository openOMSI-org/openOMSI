//! The folders' listings kept in memory, and the misses they tell without the disk.

use super::*;

/// The entries of one directory by [`name_key`]. A key holds more than one name only on a
/// case-sensitive file system that has two spellings of it side by side (`maps` and `Maps`,
/// after an add-on was unpacked next to the original folders) - a name means any of them.
type Listing = std::sync::Arc<std::collections::HashMap<String, Vec<std::ffi::OsString>>>;
// (read far more often than added to, by the loaders side by side: a lock for readers)
// (each with the folder's modification time when it was read, if a miss may trust it: see
// `ListingsSeen`)
#[allow(clippy::type_complexity)]
static LISTINGS: std::sync::OnceLock<
    std::sync::RwLock<std::collections::HashMap<PathBuf, (Listing, Option<std::time::SystemTime>)>>,
> = std::sync::OnceLock::new();
/// Bumped whenever content may have come or gone (a root added or taken away, a mod
/// installed while the game runs): the caches of what is where start afresh.
static CONTENT_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Bumped before listings are dropped: one read before that and kept after it would hide new files.
static DROPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The content changed: directory listings are read again, and lookups that missed before
/// (see `content_generation`) are tried again.
pub fn content_changed() {
    CONTENT_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    DROPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(l) = LISTINGS.get() {
        l.write().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// Content came at `at` alone (a sealed mount of one bus, see `vfs::mount_sealed`): only the
/// listings of `at`, of what is inside it and of the folders above it are read again. Unlike
/// `content_changed`, the caches of lookups elsewhere (textures, depot files) are kept and
/// the generation stays: every bus fetched from another player emptied them all.
pub fn content_added_at(at: &Path) {
    DROPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(l) = LISTINGS.get() {
        l.write()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|dir, _| !(at.starts_with(dir) || dir.starts_with(at)));
    }
}

/// How often the content changed so far (a cache of lookups keeps its misses only as
/// long as this stays the same).
pub fn content_generation() -> u64 {
    CONTENT_GENERATION.load(std::sync::atomic::Ordering::SeqCst)
}

/// The entries of a directory by [`name_key`], listed once.
pub(super) fn dir_listing(dir: &Path) -> Listing {
    let cache = LISTINGS.get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()));
    if let Some((l, _)) = cache.read().unwrap().get(dir) {
        return l.clone();
    }
    let drops = DROPS.load(std::sync::atomic::Ordering::SeqCst);
    // (read before the listing: an entry made while it is read changes it, and the listing
    // is not trusted; one read within the file system's time resolution of a change never is)
    let read_at = std::time::SystemTime::now();
    let stamp = std::fs::metadata(dir)
        .and_then(|m| m.modified())
        .ok()
        .filter(|t| {
            read_at
                .duration_since(*t)
                .is_ok_and(|d| d > std::time::Duration::from_secs(2))
        });
    let mut map: std::collections::HashMap<String, Vec<std::ffi::OsString>> =
        std::collections::HashMap::new();
    let entries = vfs::list_dir(dir).unwrap_or_default();
    for (name, _) in &entries {
        // every spelling, not the last one read: one that held the rest of a path used to be
        // dropped for another differing only in case, and its content went missing
        let names = map.entry(name_key(&name.to_string_lossy())).or_default();
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    // the file system's own order is no order of ours: sorted, the spelling a lookup
    // settles on is the same from one run to the next
    for names in map.values_mut() {
        if names.len() > 1 {
            names.sort();
        }
    }
    // the other spellings of names beyond ASCII (see `codepage::name_variants`), behind
    // every real name
    for (name, _) in &entries {
        for v in codepage::name_variants(&name.to_string_lossy()) {
            map.entry(name_key(&v))
                .or_insert_with(|| vec![name.clone()]);
        }
    }
    let l = std::sync::Arc::new(map);
    let mut kept = cache.write().unwrap();
    if DROPS.load(std::sync::atomic::Ordering::SeqCst) == drops {
        kept.insert(dir.to_path_buf(), (l.clone(), stamp));
    }
    l
}

/// The folders one lookup saw unchanged since they were listed, each looked at once: a
/// listing tells that a name is missing only while its folder's modification time is still
/// the one it had when it was read.
#[derive(Default)]
pub struct ListingsSeen(std::collections::HashMap<PathBuf, bool>);

impl ListingsSeen {
    fn unchanged(&mut self, dir: &Path) -> bool {
        *self.0.entry(dir.to_path_buf()).or_insert_with(|| {
            // (no folder on the disk to ask: a pack's files are what its manifest says)
            if vfs::in_publisher_pack(dir) {
                return true;
            }
            let stamp = LISTINGS
                .get()
                .and_then(|c| c.read().unwrap().get(dir).and_then(|(_, t)| *t));
            stamp.is_some_and(|t| {
                std::fs::metadata(dir)
                    .and_then(|m| m.modified())
                    .is_ok_and(|now| now == t)
            })
        })
    }
}

/// Whether `rel` from `base` is in none of the places [`resolve_path`] looks, by the kept
/// listings alone. A miss of a texture lookup probed each candidate on the disk two or three
/// times: a winter map, with its season folders, spent 39 ms per name. False whenever the
/// listings may not tell: `base` under no content root (spelt otherwise, a short 8.3 name or
/// a junction), files in memory or a sealed store, a name meaning two entries, or a folder
/// changed since it was listed or listed too soon after a change.
pub fn surely_missing(base: &Path, rel: &str, seen: &mut ListingsSeen) -> bool {
    let roots = content_roots();
    vfs::listings_cover_all(&roots) && missing_from_listings(base, rel, &roots, seen)
}

pub(super) fn missing_from_listings(
    base: &Path,
    rel: &str,
    roots: &[PathBuf],
    seen: &mut ListingsSeen,
) -> bool {
    let rel = windows_components(rel);
    let Some(owner) = owner_root(base, roots) else {
        return false;
    };
    let Some(suffix) = base.strip_prefix(owner).ok().and_then(|s| {
        s.components()
            .map(|c| c.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()
    }) else {
        return false;
    };
    if rel.contains(&"..") || suffix.contains(&"..") {
        return false;
    }
    let path: Vec<&str> = suffix.into_iter().chain(rel).collect();
    // every root, walked from its top: a mod's copy of the folder need not exist
    roots
        .iter()
        .all(|r| lacking_dir(r, &path).is_some_and(|d| seen.unchanged(&d)))
}

/// The folder whose listing lacks the next name of `rel` from `base`; None when the listings
/// hold all of it, or when a name means two entries (which one is meant is not told here).
fn lacking_dir(base: &Path, rel: &[&str]) -> Option<PathBuf> {
    let mut cur = base.to_path_buf();
    for comp in rel {
        if comp.is_empty() || *comp == "." {
            continue;
        }
        let mut names = candidates_in_dir(&cur, comp);
        match names.len() {
            0 => return Some(cur),
            1 => cur.push(names.remove(0)),
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_new_file_is_found_while_another_thread_lists_its_folder() {
        let dir = std::env::temp_dir().join(format!("omsi-cfg-listing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let done = AtomicBool::new(false);
        let missed = std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    while !done.load(Ordering::Relaxed) {
                        dir_listing(&dir);
                    }
                });
            }
            let missed = (0..1500)
                .filter(|i| {
                    let name = format!("new{i}.owt");
                    std::fs::write(dir.join(&name), "").unwrap();
                    content_changed();
                    std::thread::yield_now();
                    let found = dir_listing(&dir).contains_key(&name_key(&name));
                    std::fs::remove_file(dir.join(&name)).unwrap();
                    !found
                })
                .count();
            done.store(true, Ordering::Relaxed);
            missed
        });
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(missed, 0);
    }
}
