//! Vehicles from publisher packs. A map reaches a pack only by declaring it; a bus has no map
//! to declare it, so a pack holding one is a content root of its own, searched last and showing
//! nothing but the folders of its vehicles. An ordinary lookup can therefore reach a pack only
//! by naming one of those folders, and never one another content root has a vehicle in.

use super::{bounded_read, folders, trust};
use omsi_pack::{KeyStore, Manifest, PackError, TrustedPublishers, VerifiedPack};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The largest licence file read (the largest entitlement a key store takes).
const LICENCE_BYTES: u64 = 64 * 1024;

/// Mount the vehicles of the packs installed in `content`, once in a process, and register
/// them as content roots after every other. `others` are the roots there are already.
pub fn mount_vehicle_packs(content: &Path, others: &[PathBuf]) -> Vec<PathBuf> {
    static MOUNTED: Mutex<BTreeMap<PathBuf, Vec<PathBuf>>> = Mutex::new(BTreeMap::new());
    let mut mounted = MOUNTED.lock().unwrap_or_else(PoisonError::into_inner);
    mounted
        .entry(content.to_path_buf())
        .or_insert_with(|| mount_vehicle_packs_with(content, others, &omsi_pack::SystemKeyStore))
        .clone()
}

/// [`mount_vehicle_packs`] with the caller's key store, every time it is called.
pub fn mount_vehicle_packs_with(
    content: &Path,
    others: &[PathBuf],
    keys: &dyn KeyStore,
) -> Vec<PathBuf> {
    let installed = content.join("Packs");
    // (without packs, a look for the folder is all this costs a start)
    if !installed.is_dir() {
        return Vec::new();
    }
    let (packs, trusted) = match folders(&installed).and_then(|p| Ok((p, trust(content)?))) {
        Ok(found) => found,
        Err(error) => {
            log::warn!("publisher packs of {}: {error}", content.display());
            return Vec::new();
        }
    };
    let mut roots: Vec<PathBuf> = others.to_vec();
    let mut mounts = Vec::new();
    for path in packs {
        match mount_one(&path, &trusted, keys, &roots) {
            Ok(Some(mount)) => {
                crate::add_content_root(mount.clone());
                roots.push(mount.clone());
                mounts.push(mount);
            }
            Ok(None) => {}
            Err(error) => log::warn!("publisher pack {} is left out: {error}", path.display()),
        }
    }
    mounts
}

/// The vehicle folders (`Vehicles/<folder>`, lower case) `manifest` has a definition in.
fn vehicle_folders(manifest: &Manifest) -> BTreeSet<String> {
    manifest
        .assets
        .iter()
        .filter_map(|a| {
            let lower = a.path.to_lowercase();
            let mut parts = lower.split('/');
            match (parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some("vehicles"), Some(folder), Some(file), None)
                    if file.ends_with(".bus") || file.ends_with(".ovh") =>
                {
                    Some(folder.to_string())
                }
                _ => None,
            }
        })
        .collect()
}

/// The mount of the pack at `path`; `None` when it has no vehicle to add.
fn mount_one(
    path: &Path,
    trusted: &TrustedPublishers,
    keys: &dyn KeyStore,
    roots: &[PathBuf],
) -> Result<Option<PathBuf>, String> {
    let manifest = omsi_pack::load_manifest(path, trusted).map_err(|e| e.to_string())?;
    let mut wanted = vehicle_folders(&manifest);
    wanted.retain(|folder| {
        let package = format!("Vehicles/{folder}");
        let owner = roots
            .iter()
            .find(|root| !crate::package_definitions(root, &package).is_empty());
        if let Some(root) = owner {
            log::warn!(
                "publisher pack {}: {package} is left out, {} has a vehicle there already",
                path.display(),
                root.display()
            );
        }
        owner.is_none()
    });
    if wanted.is_empty() {
        return Ok(None);
    }
    let pack = open(path, trusted, keys).map_err(|e| e.to_string())?;
    let shown: BTreeMap<String, String> = pack
        .assets()
        .iter()
        .filter(|a| {
            let lower = a.path.to_lowercase();
            let mut parts = lower.split('/');
            parts.next() == Some("vehicles")
                && parts.next().is_some_and(|folder| wanted.contains(folder))
                && parts.next().is_some()
        })
        .map(|a| (a.path.clone(), a.path.clone()))
        .collect();
    crate::vfs::mount_publisher(&path.join(".vehicles"), Arc::new(pack), shown)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// Open the pack, first storing the licence file beside it (`<name>.licence.json` next to
/// `<name>.oopp`) when no licence that opens it is stored yet: a buyer has no `omsi-pack`.
/// This never adds a publisher to `Publishers.json`.
fn open(
    path: &Path,
    trusted: &TrustedPublishers,
    keys: &dyn KeyStore,
) -> Result<VerifiedPack, PackError> {
    let opened = VerifiedPack::open_on_read(path, trusted, keys);
    let licence = path.with_extension("licence.json");
    if !matches!(
        opened,
        Err(PackError::MissingKey | PackError::Expired | PackError::Revoked)
    ) || !licence.is_file()
    {
        return opened;
    }
    let stored = bounded_read(&licence, LICENCE_BYTES)
        .map_err(PackError::Io)
        .and_then(|bytes| omsi_pack::unlock(path, &bytes, trusted, keys));
    match stored {
        Ok(_) => VerifiedPack::open_on_read(path, trusted, keys),
        Err(error) => {
            log::warn!("licence {}: {error}", licence.display());
            opened
        }
    }
}
