use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const FOLDER_HASH_PREFIX: &str = "f1-";
const HEADER: &[u8] = b"omsi-folder-manifest/v1\0sha256\0";
const MAX_HASH_FILES: usize = 20_000;
const MAX_HASH_BYTES: u64 = 2 << 30;
const MAX_HASH_DEPTH: usize = 12;

pub fn is_folder_hash(s: &str) -> bool {
    s.strip_prefix(FOLDER_HASH_PREFIX)
        .is_some_and(is_sha256_hex)
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn mod_folder(path: &str) -> Option<String> {
    let norm = path.replace('\\', "/");
    if !super::plain_path(&norm) {
        return None;
    }
    let mut parts = norm.split('/');
    Some(format!("{}/{}", parts.next()?, parts.next()?))
}

fn ignored_meta_file(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".ds_store"
            | "thumbs.db"
            | "desktop.ini"
            | "openomsi-share.txt"
            | "openomsi-noshare.txt"
            | "noshare"
            | "noshare.txt"
    )
}

/// A game saved in the map's folder (`laststn.osn`, `Slot 1.osn`) and what lies beside it
/// (`laststn.osn.journey`, `laststn.osn.scripttex`).
fn saved_game(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".osn") || name.contains(".osn.")
}

fn modified_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode_hex32(s: &str) -> Option<[u8; 32]> {
    if !is_sha256_hex(s) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn digest_bytes(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let mut raw = [0u8; 32];
    raw.copy_from_slice(&digest);
    raw
}

fn sha256_file(path: &Path, expected_len: u64) -> Option<[u8; 32]> {
    let mut file = std::fs::File::open(path).ok()?;
    let before = file.metadata().ok()?;
    if !before.is_file() || before.len() != expected_len {
        return None;
    }
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut read_total = 0u64;
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        read_total = read_total.checked_add(n as u64)?;
        if read_total > expected_len {
            return None;
        }
        hasher.update(&buf[..n]);
    }
    if read_total != expected_len {
        return None;
    }
    let after = std::fs::metadata(path).ok()?;
    if after.len() != expected_len || after.modified().ok() != before.modified().ok() {
        return None;
    }
    let digest = hasher.finalize();
    let mut raw = [0u8; 32];
    raw.copy_from_slice(&digest);
    Some(raw)
}

fn owner_root(dir: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    roots
        .iter()
        .filter(|r| dir.starts_with(r))
        .max_by_key(|r| r.components().count())
        .cloned()
}

/// `false` when not all of the folder can be told: a part of it makes no hash.
fn walk_folder(
    dir: &Path,
    canon_root: Option<&Path>,
    rel_prefix: &str,
    depth: usize,
    files: &mut BTreeMap<String, PathBuf>,
) -> bool {
    if depth > MAX_HASH_DEPTH {
        return false;
    }
    let Some(entries) = omsi_cfg::vfs::list_dir(dir) else {
        return depth == 0;
    };
    for (name, is_dir) in entries {
        let name = name.to_string_lossy();
        if saved_game(&name) {
            continue;
        }
        let child = dir.join(name.as_ref());
        let is_virtual = omsi_cfg::vfs::is_virtual(&child);
        if !is_virtual {
            let Some(base) = canon_root else {
                continue;
            };
            let Ok(canon) = child.canonicalize() else {
                continue;
            };
            if !canon.starts_with(base) {
                continue;
            }
            if is_dir && !canon.is_dir() || !is_dir && !canon.is_file() {
                continue;
            }
        }
        let child_rel = if rel_prefix.is_empty() {
            name.into_owned()
        } else {
            format!("{rel_prefix}/{name}")
        };
        if is_dir {
            if !walk_folder(&child, canon_root, &child_rel, depth + 1, files) {
                return false;
            }
            continue;
        }
        if ignored_meta_file(child_rel.rsplit('/').next().unwrap_or(&child_rel)) {
            continue;
        }
        let key = omsi_cfg::name_key(&child_rel);
        if files.contains_key(&key) {
            continue;
        }
        if files.len() >= MAX_HASH_FILES {
            return false;
        }
        files.insert(key, child);
    }
    true
}

pub fn folder_hash(
    folder_rel: &str,
    cached: impl Fn(&Path, u64, u64) -> Option<String>,
    store: impl FnMut(&Path, u64, u64, &str),
) -> Option<String> {
    hash_without(folder_rel, omsi_cfg::builtin::is_ours, cached, store)
}

/// `own`: openOMSI's files beside a mod's, which a server need not have and a release changes.
fn hash_without(
    folder_rel: &str,
    own: impl Fn(&Path) -> bool,
    cached: impl Fn(&Path, u64, u64) -> Option<String>,
    mut store: impl FnMut(&Path, u64, u64, &str),
) -> Option<String> {
    let folder_rel = mod_folder(folder_rel)?;
    let (_, first_dir) = omsi_cfg::find_in_roots(&folder_rel)?;
    if !omsi_cfg::vfs::is_dir(&first_dir) {
        return None;
    }
    let roots = omsi_cfg::content_roots();
    let mut files = BTreeMap::new();
    for dir in omsi_cfg::mirrored_dirs(&first_dir) {
        if own(&dir) {
            continue;
        }
        let Some(root) = owner_root(&dir, &roots) else {
            continue;
        };
        let canon_root = (!omsi_cfg::vfs::is_virtual(&root))
            .then(|| root.canonicalize().ok())
            .flatten();
        if !walk_folder(&dir, canon_root.as_deref(), "", 0, &mut files) {
            return None;
        }
    }
    if files.is_empty() {
        return None;
    }
    let mut outer = Sha256::new();
    outer.update(HEADER);
    let mut total_bytes = 0u64;
    for (key, path) in files {
        let (size, raw) = if omsi_cfg::vfs::is_virtual(&path) {
            let data = omsi_cfg::vfs::read(&path).ok()?;
            let size = data.len() as u64;
            total_bytes = total_bytes.checked_add(size)?;
            if total_bytes > MAX_HASH_BYTES {
                return None;
            }
            (size, digest_bytes(&data))
        } else {
            let meta = std::fs::metadata(&path).ok()?;
            if !meta.is_file() {
                return None;
            }
            let size = meta.len();
            let mtime = modified_secs(&meta);
            total_bytes = total_bytes.checked_add(size)?;
            if total_bytes > MAX_HASH_BYTES {
                return None;
            }
            let raw = match cached(&path, size, mtime).and_then(|h| decode_hex32(&h)) {
                Some(raw) => raw,
                None => {
                    let raw = sha256_file(&path, size)?;
                    store(&path, size, mtime, &hex_lower(&raw));
                    raw
                }
            };
            (size, raw)
        };
        outer.update((key.len() as u32).to_le_bytes());
        outer.update(key.as_bytes());
        outer.update(size.to_le_bytes());
        outer.update(raw);
    }
    Some(format!(
        "{FOLDER_HASH_PREFIX}{}",
        hex_lower(&outer.finalize())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[test]
    fn mod_folder_and_hash_validation() {
        assert_eq!(
            mod_folder("maps/Grundorf/global.cfg").as_deref(),
            Some("maps/Grundorf")
        );
        assert_eq!(
            mod_folder(r"Vehicles\MAN_SD200\MAN_SD77.bus").as_deref(),
            Some("Vehicles/MAN_SD200")
        );
        assert_eq!(
            mod_folder("Sceneryobjects/Pack").as_deref(),
            Some("Sceneryobjects/Pack")
        );
        assert_eq!(mod_folder("Vehicles/../../etc/passwd"), None);
        assert_eq!(mod_folder("C:/Windows/System32"), None);
        assert_eq!(mod_folder("single"), None);
        assert!(is_folder_hash(&format!("f1-{}", "0a".repeat(32))));
        assert!(!is_folder_hash(&format!("f1-{}", "0A".repeat(32))));
        assert!(!is_folder_hash(&format!("v2-{}", "0a".repeat(32))));
        assert!(!is_folder_hash("f1-short"));
    }

    #[test]
    fn folder_hash_tracks_content_ignores_metadata_and_uses_cache() {
        let dir = std::env::temp_dir().join(format!("openomsi-modhash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pack = dir.join("Sceneryobjects/TestPack");
        std::fs::create_dir_all(pack.join("sub")).unwrap();
        std::fs::write(pack.join("a.sco"), b"alpha").unwrap();
        std::fs::write(pack.join("sub/b.dds"), b"beta").unwrap();
        omsi_cfg::add_content_root(dir.clone());

        let cache = RefCell::new(HashMap::<(PathBuf, u64, u64), String>::new());
        let first = folder_hash(
            "Sceneryobjects/TestPack",
            |p, l, m| cache.borrow().get(&(p.to_path_buf(), l, m)).cloned(),
            |p, l, m, h| {
                cache
                    .borrow_mut()
                    .insert((p.to_path_buf(), l, m), h.to_string());
            },
        )
        .unwrap();
        assert!(is_folder_hash(&first));
        assert_eq!(cache.borrow().len(), 2);

        std::fs::write(pack.join("openomsi-share.txt"), b"share = yes\n").unwrap();
        std::fs::write(pack.join(".DS_Store"), b"junk").unwrap();
        std::fs::write(pack.join("laststn.osn"), b"saved").unwrap();
        std::fs::write(pack.join("laststn.osn.journey"), b"log").unwrap();
        std::fs::create_dir_all(pack.join("laststn.osn.scripttex")).unwrap();
        std::fs::write(pack.join("laststn.osn.scripttex/0.png"), b"png").unwrap();
        let same = folder_hash(
            "sceneryobjects/testpack",
            |p, l, m| cache.borrow().get(&(p.to_path_buf(), l, m)).cloned(),
            |_, _, _, _| panic!("cache should answer unchanged files"),
        )
        .unwrap();
        assert_eq!(first, same);

        #[cfg(unix)]
        {
            let outside = dir.with_extension("outside");
            std::fs::write(&outside, b"secret").unwrap();
            let link = pack.join("escape.txt");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            let with_link = folder_hash(
                "Sceneryobjects/TestPack",
                |p, l, m| cache.borrow().get(&(p.to_path_buf(), l, m)).cloned(),
                |_, _, _, _| panic!("symlink outside root must be skipped"),
            )
            .unwrap();
            assert_eq!(first, with_link);
            let _ = std::fs::remove_file(link);
            let _ = std::fs::remove_file(outside);
        }

        std::fs::write(pack.join("a.sco"), b"ALPHA2").unwrap();
        let changed = folder_hash(
            "Sceneryobjects/TestPack",
            |p, l, m| cache.borrow().get(&(p.to_path_buf(), l, m)).cloned(),
            |_, _, _, _| {},
        )
        .unwrap();
        assert_ne!(first, changed);

        omsi_cfg::remove_content_root(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_deeper_than_the_limit_has_no_hash() {
        let dir = std::env::temp_dir().join(format!("openomsi-moddeep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pack = dir.join("Sceneryobjects/DeepPack");
        let nested = |levels: usize| (0..levels).fold(pack.clone(), |p, _| p.join("d"));
        std::fs::create_dir_all(nested(MAX_HASH_DEPTH)).unwrap();
        std::fs::write(pack.join("a.sco"), b"alpha").unwrap();
        omsi_cfg::add_content_root(dir.clone());
        let hash = || folder_hash("Sceneryobjects/DeepPack", |_, _, _| None, |_, _, _, _| {});

        let deepest = nested(MAX_HASH_DEPTH).join("b.dds");
        std::fs::write(&deepest, b"one").unwrap();
        let first = hash().unwrap();
        std::fs::write(&deepest, b"two").unwrap();
        assert_ne!(first, hash().unwrap());

        let below = nested(MAX_HASH_DEPTH + 1);
        std::fs::create_dir_all(&below).unwrap();
        for content in [b"one", b"two"] {
            std::fs::write(below.join("c.dds"), content).unwrap();
            assert_eq!(hash(), None);
        }

        omsi_cfg::remove_content_root(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_games_own_files_beside_a_mod_make_no_other_version() {
        let base = std::env::temp_dir().join(format!("openomsi-modown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (mods, ours) = (base.join("mods"), base.join("ours"));
        for (root, file) in [(&mods, "a.bus"), (&ours, "openOMSI_parked.sco")] {
            let dir = root.join("Vehicles/OwnFilesBus");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(file), b"x").unwrap();
        }
        let hash = || {
            let own = |p: &Path| p.starts_with(&ours);
            hash_without("Vehicles/OwnFilesBus", own, |_, _, _| None, |_, _, _, _| {})
        };
        omsi_cfg::add_content_root(mods.clone());
        let server = hash();
        omsi_cfg::add_content_root(ours.clone());
        assert!(server.is_some());
        assert_eq!(server, hash());
        omsi_cfg::remove_content_root(&ours);
        omsi_cfg::remove_content_root(&mods);
        let _ = std::fs::remove_dir_all(&base);
    }
}
