//! What this computer's files hash to, remembered from one game to the next.

use super::*;

/// Local files' hashes by path: (size, modification time, SHA-256).
pub(crate) type HashCache = std::collections::HashMap<String, (u64, u64, String)>;

fn hash_cache_path() -> Option<std::path::PathBuf> {
    sandbox_base().map(|b| b.with_file_name("lan-hash-cache.json"))
}

/// The cache as this process knows it: read from disk once (a server's fleet check asked for
/// it once a bus and parsed the whole file each time), and the one every save merges into
/// (buses checked at once saved over each other's new hashes).
static HASH_CACHE: Mutex<Option<HashCache>> = Mutex::new(None);

#[cfg(test)]
pub(crate) fn hash_cache() -> HashCache {
    let mut c = HASH_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.get_or_insert_with(read_hash_cache).clone()
}

fn read_hash_cache() -> HashCache {
    hash_cache_path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// One file's remembered hash (`hash_cache`), without a copy of them all.
pub(crate) fn hash_remembered(key: &str) -> Option<(u64, u64, String)> {
    let mut c = HASH_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.get_or_insert_with(read_hash_cache).get(key).cloned()
}

/// `new` hashes are remembered besides those known.
pub(crate) fn save_hash_cache(new: &HashCache) {
    if new.is_empty() {
        return;
    }
    let mut all = HASH_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(read_hash_cache);
    all.extend(new.iter().map(|(k, v)| (k.clone(), v.clone())));
    if let Some(p) = hash_cache_path() {
        if let Err(e) = write_hash_cache(&p, all) {
            log::warn!("LAN mods: could not save hash cache: {e}");
        }
    }
}

pub(crate) fn write_hash_cache(path: &Path, cache: &HashCache) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let bytes = serde_json::to_vec(cache)?;
    let tmp = path.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        // Same-directory rename replaces the old snapshot without exposing partial JSON.
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}
