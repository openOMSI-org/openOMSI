//! Optional publisher packs, trusted provenance and map dependency references.
use omsi_pack::{Dependency, Manifest, TrustedPublishers, VerifiedPack};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use unicode_normalization::UnicodeNormalization;

mod vehicles;
pub use vehicles::{mount_vehicle_packs, mount_vehicle_packs_with};

static NEXT_DEPENDENCY_MOUNT: AtomicU64 = AtomicU64::new(1);
static MAP_ALIASES: std::sync::RwLock<Vec<MapAliasScope>> = std::sync::RwLock::new(Vec::new());
struct MapAliasScope {
    id: u64,
    map: PathBuf,
    declarations: BTreeMap<String, String>,
    pack_revisions: Vec<(PathBuf, String)>,
    aliases: BTreeMap<String, PathBuf>,
    mounts: Vec<PathBuf>,
    leases: usize,
}

const MAX_ALIAS_SCOPES: usize = 64;
/// Signed manifests `PackIndex` reads per catalog: room for four of the largest packs.
const INDEX_BYTES: usize = 4 * omsi_pack::MANIFEST_LIMIT;

fn invalid(message: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

pub fn digest(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn map_scope_path(path: &Path) -> io::Result<PathBuf> {
    if let Ok(path) = std::fs::canonicalize(path) {
        return Ok(path);
    }
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                clean.push(component.as_os_str())
            }
            std::path::Component::Normal(name) => clean.push(name),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !clean.pop() {
                    return Err(invalid("map path escapes its root"));
                }
            }
        }
    }
    Ok(clean)
}

pub fn bounded_read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    if std::fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Err(invalid("publisher metadata must not be a symbolic link"));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("publisher input exceeds its size limit"));
    }
    Ok(bytes)
}

/// One trusted source/output identity. Exact hashes do not recognize arbitrary modifications.
#[derive(Clone, Debug)]
pub struct Provenance {
    pub dependency: Dependency,
    pub asset_id: String,
    pub path: String,
    pub source_sha256: String,
    pub output_sha256: String,
    pub redistribution: bool,
    pub license: String,
    pub author: String,
    pub protected: bool,
}

#[derive(Default)]
pub struct Catalog {
    pub entries: Vec<Provenance>,
}

fn trust(content: &Path) -> io::Result<TrustedPublishers> {
    let path = content.join("Publishers.json");
    if !path.exists() {
        return Ok(TrustedPublishers::default());
    }
    TrustedPublishers::load_json(&bounded_read(&path, 1024 * 1024)?).map_err(invalid)
}

fn folders(root: &Path) -> io::Result<Vec<PathBuf>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    if std::fs::symlink_metadata(root)?.file_type().is_symlink() {
        return Err(invalid("publisher folder must not be a symbolic link"));
    }
    let mut result = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() {
            return Err(invalid("symbolic link in publisher folder"));
        }
        if entry.file_type()?.is_dir() {
            result.push(entry.path());
            if result.len() > 128 {
                return Err(invalid("too many publisher packs"));
            }
        }
    }
    result.sort();
    Ok(result)
}

fn dependency(m: &Manifest) -> Dependency {
    Dependency {
        publisher_id: m.publisher_id.clone(),
        pack_id: m.pack_id.clone(),
        version: m.version.clone(),
    }
}

/// Keep a snapshot of an installed manifest in `PackIndex`; returns its snapshot name.
fn cache_manifest(content: &Path, pack: &Path) -> io::Result<String> {
    let bytes = bounded_read(
        &pack.join("manifest.json"),
        omsi_pack::MANIFEST_LIMIT as u64,
    )?;
    let sig = bounded_read(&pack.join("manifest.sig"), 1024)?;
    let root = content.join("PackIndex");
    if root.exists() && std::fs::symlink_metadata(&root)?.file_type().is_symlink() {
        return Err(invalid("publisher index must not be a symbolic link"));
    }
    std::fs::create_dir_all(&root)?;
    let name = digest(&bytes);
    let target = root.join(&name);
    if target.exists() {
        return Ok(name);
    }
    let temp = root.join(format!(".new-{}", digest(&crate::vfs::random_key()?)));
    std::fs::create_dir(&temp)?;
    let result = (|| {
        std::fs::write(temp.join("manifest.json"), bytes)?;
        std::fs::write(temp.join("manifest.sig"), sig)?;
        std::fs::rename(&temp, &target)
    })();
    if temp.exists() {
        let _ = std::fs::remove_dir_all(temp);
    }
    if result.is_err() && target.is_dir() {
        return Ok(name);
    }
    result.map(|()| name)
}

/// The snapshot folders of `PackIndex`, installed revisions first so that retained history
/// never crowds them out. Only digest names count: an interrupted write leaves a `.new-*` folder.
fn snapshots(root: &Path, installed: &BTreeSet<String>) -> io::Result<Vec<(bool, PathBuf)>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    if std::fs::symlink_metadata(root)?.file_type().is_symlink() {
        return Err(invalid("publisher index must not be a symbolic link"));
    }
    let mut result = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir()
            && name.len() == 64
            && name.bytes().all(|b| b.is_ascii_hexdigit())
        {
            result.push((installed.contains(&name), entry.path()));
        }
    }
    result.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    Ok(result)
}

/// Past the index budget, retained history is skipped; an installed revision still fails closed.
fn over_index_budget(installed: bool, limit: &'static str) -> io::Result<()> {
    if installed {
        return Err(invalid(limit));
    }
    log::warn!("publisher index budget reached; older retained snapshots were not consulted");
    Ok(())
}

fn catalog_manifest(path: &Path, trusted: &TrustedPublishers) -> io::Result<Option<Manifest>> {
    match omsi_pack::load_manifest(path, trusted) {
        Ok(manifest) => Ok(Some(manifest)),
        Err(omsi_pack::PackError::Io(error)) if error.kind() != io::ErrorKind::NotFound => {
            Err(error)
        }
        Err(
            error @ (omsi_pack::PackError::UntrustedPublisher
            | omsi_pack::PackError::InvalidSignature
            | omsi_pack::PackError::Invalid(_)
            | omsi_pack::PackError::Json(_)
            | omsi_pack::PackError::Io(_)),
        ) => {
            log::warn!("publisher catalog skipped {}: {error}", path.display());
            Ok(None)
        }
        Err(error) => Err(invalid(error)),
    }
}

impl Catalog {
    pub fn load(content: &Path) -> io::Result<Self> {
        let trust = trust(content)?;
        let mut installed = BTreeSet::new();
        for path in folders(&content.join("Packs"))? {
            if path.join("manifest.json").exists() && catalog_manifest(&path, &trust)?.is_some() {
                installed.insert(cache_manifest(content, &path)?);
            }
        }
        let mut catalog = Self::default();
        let (mut total, mut read) = (0, 0);
        for (current, path) in snapshots(&content.join("PackIndex"), &installed)? {
            let bytes = match bounded_read(
                &path.join("manifest.json"),
                omsi_pack::MANIFEST_LIMIT as u64,
            ) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                bytes => bytes?,
            };
            total += bytes.len();
            read += 1;
            if total > INDEX_BYTES || read > 1024 {
                over_index_budget(current, "publisher index exceeds its size limit")?;
                break;
            }
            let Some(manifest) = catalog_manifest(&path, &trust)? else {
                continue;
            };
            for asset in &manifest.assets {
                catalog.entries.push(Provenance {
                    dependency: dependency(&manifest),
                    asset_id: asset.id.clone(),
                    path: asset.path.clone(),
                    source_sha256: asset.source_sha256.clone(),
                    output_sha256: asset.output_sha256.clone(),
                    redistribution: manifest.redistribution,
                    license: manifest.license.clone(),
                    author: manifest.author.clone(),
                    protected: manifest.key_id.is_some(),
                });
            }
        }
        Ok(catalog)
    }

    pub fn recognize(&self, hash: &str) -> Option<&Provenance> {
        self.recognize_restrictive(hash)
    }

    pub fn matches(&self, hash: &str) -> Vec<&Provenance> {
        self.entries
            .iter()
            .filter(|a| a.source_sha256 == hash || a.output_sha256 == hash)
            .collect()
    }

    /// If publishers make conflicting claims for the same bytes, surface the most restrictive
    /// claim first so ordinary export warns until a rights-holder explicitly overrides it.
    pub fn recognize_restrictive(&self, hash: &str) -> Option<&Provenance> {
        self.matches(hash)
            .into_iter()
            .min_by_key(|a| (!a.protected, a.redistribution))
    }
}

/// Local output path -> stable signed asset identity, carried alongside a shared map.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetReference {
    pub path: String,
    pub dependency: Dependency,
    pub asset_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapReferences {
    pub format_version: u32,
    pub dependencies: Vec<Dependency>,
    pub assets: Vec<AssetReference>,
}

impl Default for MapReferences {
    fn default() -> Self {
        Self {
            format_version: 1,
            dependencies: Vec::new(),
            assets: Vec::new(),
        }
    }
}

fn same(a: &Dependency, b: &Dependency) -> bool {
    a.publisher_id == b.publisher_id && a.pack_id == b.pack_id && a.version == b.version
}

type PackKey = (String, String, String);

fn pack_key(d: &Dependency) -> PackKey {
    (d.publisher_id.clone(), d.pack_id.clone(), d.version.clone())
}

fn trusted_installed(
    content: &Path,
    trust: &TrustedPublishers,
) -> io::Result<Vec<(PathBuf, Manifest)>> {
    let mut result = Vec::new();
    for path in folders(&content.join("Packs"))? {
        // Untrusted or incomplete packages are never mounted. A map naming one fails below
        // as a missing dependency; unrelated legacy folders do not disable ordinary maps.
        let Ok(manifest) = omsi_pack::load_manifest(&path, trust) else {
            continue;
        };
        if result
            .iter()
            .any(|(_, m): &(PathBuf, Manifest)| dependency(m) == dependency(&manifest))
        {
            return Err(invalid("duplicate installed publisher pack identity"));
        }
        result.push((path, manifest));
    }
    Ok(result)
}

/// The map-scoped virtual roots installed during world open. Dropping the World removes
/// these aliases so another map cannot inherit them.
#[derive(Debug, Default)]
pub struct DependencyMounts {
    mounts: Vec<PathBuf>,
    alias_scope: Option<u64>,
}

impl DependencyMounts {
    /// Resolve a signed alias only within this lease's map scope.
    pub fn resolve_map_alias(&self, map_dir: &Path, rel: &str) -> Option<PathBuf> {
        let id = self.alias_scope?;
        let map = map_scope_path(map_dir).ok()?;
        let scopes = MAP_ALIASES.read().unwrap_or_else(|e| e.into_inner());
        let scope = scopes
            .iter()
            .find(|scope| scope.id == id && scope.map == map)?;
        resolve_alias_in_scope(scope, &map, rel)
    }

    /// The `Texture` folders mounted for this map's verified publisher dependencies.
    pub fn texture_dirs(&self) -> Vec<PathBuf> {
        let scopes = MAP_ALIASES.read().unwrap_or_else(|e| e.into_inner());
        let roots: Vec<&PathBuf> = if let Some(id) = self.alias_scope {
            scopes
                .iter()
                .find(|scope| scope.id == id)
                .map(|scope| scope.mounts.iter().collect())
                .unwrap_or_default()
        } else {
            self.mounts.iter().collect()
        };
        roots.into_iter().map(|root| root.join("Texture")).collect()
    }
}

impl Drop for DependencyMounts {
    fn drop(&mut self) {
        if let Some(id) = self.alias_scope.take() {
            let mut scopes = MAP_ALIASES.write().unwrap_or_else(|e| e.into_inner());
            if let Some(index) = scopes.iter().position(|s| s.id == id) {
                scopes[index].leases = scopes[index].leases.saturating_sub(1);
                if scopes[index].leases == 0 {
                    let scope = scopes.remove(index);
                    drop(scopes);
                    for root in scope.mounts.into_iter().rev() {
                        crate::vfs::unmount_sealed(&root);
                    }
                    crate::content_changed();
                }
            }
        } else {
            for root in self.mounts.drain(..).rev() {
                crate::vfs::unmount_sealed(&root);
            }
        }
    }
}

fn path_key(path: &str) -> String {
    path.nfkc().flat_map(char::to_lowercase).collect()
}

fn safe_game_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > 1024
        || path.contains(['\\', ':', '\0'])
        || path.starts_with('/')
    {
        return false;
    }
    path.split('/').all(|part| {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || part.chars().any(char::is_control)
        {
            return false;
        }
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        !matches!(
            stem.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
    })
}

/// Validate a map's data alias against the signed asset path without mounting it.
pub fn validate_asset_alias(alias: &str, canonical: &str) -> io::Result<()> {
    if !safe_game_path(alias) || !safe_game_path(canonical) {
        return Err(invalid("unsafe publisher asset path"));
    }
    let category = |p: &str| p.split('/').next().unwrap_or("").to_ascii_lowercase();
    let extension = |p: &str| {
        Path::new(p)
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let supported = [
        "maps",
        "sceneryobjects",
        "splines",
        "texture",
        "vehicles",
        "fonts",
    ];
    let formats = [
        "cfg", "map", "terrain", "sco", "sli", "o3d", "x", "gltf", "glb", "fbx", "obj", "dds",
        "bmp", "tga", "png", "jpg", "jpeg", "wav", "oft", "bin", "ttp", "ttl", "ttr",
    ];
    if category(alias) != category(canonical)
        || !supported.contains(&category(alias).as_str())
        || extension(alias) != extension(canonical)
        || !formats.contains(&extension(alias).as_str())
    {
        return Err(invalid(
            "publisher aliases must keep a data file's folder and format",
        ));
    }
    Ok(())
}

fn check_aliases(aliases: &[(String, String)]) -> io::Result<()> {
    let mut seen = BTreeSet::new();
    for (alias, canonical) in aliases {
        validate_asset_alias(alias, canonical)?;
        let key = path_key(alias);
        if !seen.insert(key.clone()) {
            return Err(invalid("duplicate publisher dependency alias"));
        }
        for slash in key.match_indices('/') {
            let prefix = &key[..slash.0];
            if seen.contains(prefix) {
                return Err(invalid("publisher aliases collide as a file and folder"));
            }
        }
        if seen
            .iter()
            .any(|prior: &String| prior.starts_with(&(key.clone() + "/")))
        {
            return Err(invalid("publisher aliases collide as a file and folder"));
        }
    }
    Ok(())
}

fn register_aliases(
    map_dir: &Path,
    declarations: BTreeMap<String, String>,
    pack_revisions: Vec<(PathBuf, String)>,
    aliases: BTreeMap<String, PathBuf>,
    mounts: &mut Vec<PathBuf>,
) -> io::Result<(u64, bool)> {
    if aliases.is_empty() {
        return Ok((0, false));
    }
    let map = map_scope_path(map_dir)?;
    let mut scopes = MAP_ALIASES.write().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = scopes.iter_mut().find(|s| {
        s.map == map && s.declarations == declarations && s.pack_revisions == pack_revisions
    }) {
        existing.leases = existing
            .leases
            .checked_add(1)
            .ok_or_else(|| invalid("publisher map scope limit reached"))?;
        let id = existing.id;
        drop(scopes);
        for root in mounts.drain(..).rev() {
            crate::vfs::unmount_sealed(&root);
        }
        return Ok((id, true));
    }
    if scopes.len() >= MAX_ALIAS_SCOPES {
        return Err(invalid("too many active publisher map aliases"));
    }
    let id = NEXT_DEPENDENCY_MOUNT.fetch_add(1, Ordering::Relaxed);
    scopes.push(MapAliasScope {
        id,
        map,
        declarations,
        pack_revisions,
        aliases,
        mounts: std::mem::take(mounts),
        leases: 1,
    });
    drop(scopes);
    crate::content_changed();
    Ok((id, false))
}

// A path alone cannot distinguish two active revisions of one map.
fn with_map_data<T>(dir: &Path, read: impl FnOnce(&MapAliasScope, &str) -> Option<T>) -> Option<T> {
    if !dir.parent()?.file_name()?.eq_ignore_ascii_case("maps") {
        return None;
    }
    let scopes = MAP_ALIASES.read().unwrap_or_else(|e| e.into_inner());
    if scopes.is_empty() {
        return None;
    }
    let map = map_scope_path(dir).ok()?;
    let mut matches = scopes.iter().filter(|s| s.map == map);
    let scope = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    read(
        scope,
        &path_key(&format!("maps/{}/", map.file_name()?.to_str()?)),
    )
}

pub(crate) fn map_data_path(dir: &Path, rel: &[&str]) -> Option<PathBuf> {
    if !dir.parent()?.file_name()?.eq_ignore_ascii_case("maps") {
        return None;
    }
    let leaf = rel.last()?.to_ascii_lowercase();
    let tile = leaf.ends_with(".map") || leaf.ends_with(".map.terrain");
    let texture = matches!(leaf.rsplit_once('.')?.1, "png" | "bmp" | "dds");
    if !(tile || texture) || rel.contains(&"..") {
        return None;
    }
    with_map_data(dir, |scope, prefix| {
        let key = alias_key(Path::new(""), &rel.join("/"))?;
        let local = key.strip_prefix(prefix).unwrap_or(&key);
        if local.starts_with("maps/") || (!tile && !local.starts_with("texture/")) {
            return None;
        }
        scope.aliases.get(&format!("{prefix}{local}")).cloned()
    })
}

/// List the map's own timetable files across its dependencies. A loose copy wins.
pub fn timetable_files(dir: &Path) -> Vec<PathBuf> {
    let mut paths = crate::vfs::read_dir_paths(dir);
    if !dir
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("TTData"))
    {
        return paths;
    }
    if let Some(map) = dir.parent() {
        with_map_data(map, |scope, prefix| {
            let prefix = format!("{prefix}ttdata/");
            let loose: BTreeSet<_> = paths
                .iter()
                .filter_map(|p| Some(path_key(p.file_name()?.to_str()?)))
                .collect();
            for (key, path) in scope.aliases.range(prefix.clone()..) {
                let Some(name) = key.strip_prefix(&prefix) else {
                    break;
                };
                if !name.contains('/')
                    && !loose.contains(name)
                    && (matches!(name, "busstops.cfg" | "stnlinks.cfg")
                        || matches!(
                            name.rsplit_once('.').map(|s| s.1),
                            Some("ttl" | "ttp" | "ttr")
                        ))
                {
                    paths.push(path.clone());
                }
            }
            Some(())
        });
    }
    paths
}

fn resolve_alias_in_scope(scope: &MapAliasScope, base: &Path, rel: &str) -> Option<PathBuf> {
    let suffix = base.strip_prefix(&scope.map).ok().or_else(|| {
        scope
            .mounts
            .iter()
            .find_map(|mount| base.strip_prefix(mount).ok())
    })?;
    scope.aliases.get(&alias_key(suffix, rel)?).cloned()
}

fn alias_key(suffix: &Path, rel: &str) -> Option<String> {
    let mut parts: Vec<String> = suffix
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(p) => Some(p.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    for part in rel.split(['\\', '/']) {
        match part {
            "" | "." => {}
            ".." if !parts.is_empty() => {
                parts.pop();
            }
            ".." => return None,
            p if p.starts_with('/') || p.contains(':') => return None,
            p => parts.push(p.to_string()),
        }
    }
    Some(path_key(&parts.join("/")))
}

fn dependency_closure(
    required: &Dependency,
    available: &BTreeMap<PackKey, (PathBuf, Manifest)>,
    visiting: &mut BTreeSet<PackKey>,
    selected: &mut BTreeSet<PackKey>,
    depth: usize,
) -> io::Result<()> {
    let key = pack_key(required);
    if selected.contains(&key) {
        return Ok(());
    }
    if depth > 128 || !visiting.insert(key.clone()) {
        return Err(invalid("publisher dependency cycle or depth limit"));
    }
    let (_, manifest) = available.get(&key).ok_or_else(|| {
        invalid(format!(
            "publisher dependency {}/{}/{} is missing, has another version, or its publisher is not trusted in Publishers.json",
            required.publisher_id, required.pack_id, required.version
        ))
    })?;
    for dependency in &manifest.dependencies {
        dependency_closure(dependency, available, visiting, selected, depth + 1)?;
    }
    visiting.remove(&key);
    selected.insert(key);
    Ok(())
}

/// Verify every asset before making a publisher pack visible to parsers and decoders.
pub fn mount_packs(content: &Path) -> io::Result<Vec<PathBuf>> {
    let trust = trust(content)?;
    let mut packs: Vec<(PathBuf, Manifest)> = Vec::new();
    for path in folders(&content.join("Packs"))? {
        let manifest = match omsi_pack::load_manifest(&path, &trust) {
            Ok(manifest) => manifest,
            Err(error) => {
                log::warn!("publisher pack {} is unavailable: {error}", path.display());
                continue;
            }
        };
        if packs
            .iter()
            .any(|(_, existing)| same(&dependency(existing), &dependency(&manifest)))
        {
            log::warn!(
                "publisher pack {} duplicates an installed identity and was skipped",
                path.display()
            );
            continue;
        }
        packs.push((path, manifest));
    }
    let mut opened = Vec::new();
    for (path, manifest) in packs {
        match VerifiedPack::open_unlocked(&path, &trust, &omsi_pack::SystemKeyStore) {
            Ok(pack) => opened.push((path, manifest, Arc::new(pack))),
            Err(error) => log::warn!(
                "publisher pack {} is unavailable until unlocked: {error}",
                path.display()
            ),
        }
    }
    loop {
        let before = opened.len();
        let available: BTreeSet<PackKey> = opened
            .iter()
            .map(|(_, manifest, _)| pack_key(&dependency(manifest)))
            .collect();
        opened.retain(|(path, manifest, _)| {
            let missing = manifest
                .dependencies
                .iter()
                .find(|required| !available.contains(&pack_key(required)));
            if let Some(required) = missing {
                log::warn!(
                    "publisher pack {} is unavailable because dependency {}/{}/{} is not mounted",
                    path.display(),
                    required.publisher_id,
                    required.pack_id,
                    required.version
                );
                false
            } else {
                true
            }
        });
        if opened.len() == before {
            break;
        }
    }
    let mut mounts = Vec::new();
    for (path, _, pack) in opened {
        let mount = path.join(".mount");
        match crate::vfs::mount_publisher(&mount, pack, BTreeMap::new()) {
            // (not a content root: an ordinary lookup never reaches a pack's files, only the
            // scope `validate_map` gives a map that declares the pack)
            Ok(_) => mounts.push(mount),
            Err(error) => log::warn!(
                "publisher pack {} could not be mounted: {error}",
                path.display()
            ),
        }
    }
    Ok(mounts)
}

/// Called at the common world-loader boundary; ordinary maps require no new metadata.
pub fn validate_map(map_dir: &Path) -> io::Result<DependencyMounts> {
    let file = map_dir.join("dependencies.json");
    if !crate::vfs::is_file(&file) {
        return Ok(DependencyMounts::default());
    }
    let bytes = crate::vfs::read_bounded(&file, 1024 * 1024)?;
    let refs: MapReferences = serde_json::from_slice(&bytes).map_err(invalid)?;
    if refs.format_version != 1 || refs.dependencies.len() > 128 || refs.assets.len() > 4096 {
        return Err(invalid("unsupported or oversized map dependency manifest"));
    }
    let mut roots = Vec::new();
    let mut available = BTreeMap::new();
    for root in crate::content_roots()
        .into_iter()
        .filter(|r| r.join("Publishers.json").is_file())
    {
        let trusted = trust(&root)?;
        for (path, manifest) in trusted_installed(&root, &trusted)? {
            let key = pack_key(&dependency(&manifest));
            if available.insert(key, (path, manifest)).is_some() {
                return Err(invalid(
                    "publisher dependency is duplicated across content roots",
                ));
            }
        }
        roots.push((root, trusted));
    }
    let mut selected = BTreeSet::new();
    for required in &refs.dependencies {
        dependency_closure(required, &available, &mut BTreeSet::new(), &mut selected, 0)?;
    }
    let mut packs = Vec::new();
    for key in &selected {
        let (path, _) = available
            .get(key)
            .ok_or_else(|| invalid("publisher dependency disappeared"))?;
        let trusted = roots
            .iter()
            .find(|(root, _)| path.starts_with(root))
            .map(|(_, trust)| trust)
            .ok_or_else(|| invalid("publisher trust root disappeared"))?;
        let pack = VerifiedPack::open_unlocked(path, trusted, &omsi_pack::SystemKeyStore)
            .map_err(invalid)?;
        packs.push((path.clone(), Arc::new(pack)));
    }
    // (each signed manifest is serialized and hashed once, for its aliases and its revision)
    let digests = packs
        .iter()
        .map(|(_, p)| Ok(digest(&serde_json::to_vec(p.manifest()).map_err(invalid)?)))
        .collect::<io::Result<Vec<_>>>()?;
    for required in &refs.dependencies {
        if !packs
            .iter()
            .any(|(_, p)| same(required, &dependency(p.manifest())))
        {
            return Err(invalid(format!(
                "publisher dependency {}/{}/{} is missing, has another version, or its publisher is not trusted in Publishers.json",
                required.publisher_id, required.pack_id, required.version
            )));
        }
    }
    let mut aliases = Vec::new();
    let mut declarations = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for reference in &refs.assets {
        if !seen.insert(path_key(&reference.path)) {
            return Err(invalid("duplicate dependency alias"));
        }
        if !refs
            .dependencies
            .iter()
            .any(|d| same(d, &reference.dependency))
        {
            return Err(invalid("asset names an undeclared dependency"));
        }
        let (index, pack) = packs
            .iter()
            .enumerate()
            .find(|(_, (_, p))| same(&reference.dependency, &dependency(p.manifest())))
            .map(|(i, (_, p))| (i, p))
            .ok_or_else(|| invalid("asset dependency is not in the verified closure"))?;
        let asset = pack
            .asset_by_id(&reference.asset_id)
            .ok_or_else(|| invalid("dependency asset identity was not found"))?;
        validate_asset_alias(&reference.path, &asset.path)?;
        aliases.push((reference.path.clone(), asset.path.clone()));
        let dep = pack_key(&reference.dependency);
        declarations.insert(
            reference.path.clone(),
            format!(
                "{}\0{}\0{}\0{}\0{}",
                dep.0, dep.1, dep.2, digests[index], asset.path
            ),
        );
    }
    check_aliases(&aliases)?;
    let pack_revisions = packs
        .iter()
        .zip(&digests)
        .map(|((path, _), digest)| Ok((std::fs::canonicalize(path)?, digest.clone())))
        .collect::<io::Result<Vec<_>>>()?;
    let mut roots_added = BTreeMap::new();
    let mut virtual_mounts: Vec<PathBuf> = Vec::new();
    for (index, (_, pack)) in packs.into_iter().enumerate() {
        // Canonical signed files include scripts; only untrusted renames use the data allowlist.
        let mut pack_aliases: BTreeMap<String, String> = pack
            .assets()
            .iter()
            .map(|asset| (asset.path.clone(), asset.path.clone()))
            .collect();
        for reference in refs
            .assets
            .iter()
            .filter(|r| same(&r.dependency, &dependency(pack.manifest())))
        {
            let canonical = pack.asset_by_id(&reference.asset_id).unwrap().path.clone();
            // An alias that only changes the case of the signed path names that path: the
            // mount ignores case, and a second entry would collide with it.
            if path_key(&reference.path) == path_key(&canonical) {
                continue;
            }
            pack_aliases.insert(reference.path.clone(), canonical);
        }
        if pack_aliases.is_empty() {
            continue;
        }
        let id = NEXT_DEPENDENCY_MOUNT.fetch_add(1, Ordering::Relaxed);
        let mount = map_dir.join(format!(
            ".publisher-world/{}/{id}-{index}",
            std::process::id()
        ));
        for alias in pack_aliases.keys() {
            let key = path_key(alias);
            let target = mount.join(alias);
            if roots_added
                .insert(key, target.clone())
                .is_some_and(|prior| prior != target)
            {
                for root in virtual_mounts.drain(..).rev() {
                    crate::vfs::unmount_sealed(&root);
                }
                return Err(invalid("publisher aliases collide across dependencies"));
            }
        }
        if let Err(error) = crate::vfs::mount_publisher(&mount, pack.clone(), pack_aliases) {
            for root in virtual_mounts.drain(..).rev() {
                crate::vfs::unmount_sealed(&root);
            }
            return Err(error);
        }
        virtual_mounts.push(mount);
    }
    let (alias_scope, shared_scope) = match register_aliases(
        map_dir,
        declarations,
        pack_revisions,
        roots_added,
        &mut virtual_mounts,
    ) {
        Ok(id) => id,
        Err(error) => {
            for root in virtual_mounts.drain(..).rev() {
                crate::vfs::unmount_sealed(&root);
            }
            return Err(error);
        }
    };
    if shared_scope {
        for root in virtual_mounts.drain(..).rev() {
            crate::vfs::unmount_sealed(&root);
        }
    }
    Ok(DependencyMounts {
        mounts: virtual_mounts,
        alias_scope: (alias_scope != 0).then_some(alias_scope),
    })
}
