//! On-demand, server-owned vehicle packages for one selected model and repaint.
//! Separate from share_maps and from bus uploads offered by other players.
use super::*;
use crate::server_cfg::SERVER_VEHICLES;

type Package = Arc<(Manifest, Vec<PathBuf>)>;

/// A fleet bus's complete list (every paint) as the fleet check made it at the start, with
/// its paints' names and each source's size and time: a player asking for the bus
/// (`package`) gets it from here rather than have the bus loaded and every folder of it read
/// again - per paint asked for, and players asked for many at once.
struct Model {
    paints: Vec<String>,
    manifest: identity::VehicleManifest,
    sources: Vec<PathBuf>,
    stamps: Vec<Stamp>,
}

type Stamp = Option<(u64, std::time::SystemTime)>;

static MODELS: Mutex<Option<HashMap<String, Arc<Model>>>> = Mutex::new(None);

fn paints_of(ty: &omsi_sim::VehicleType) -> Vec<String> {
    ty.paint_schemes
        .iter()
        .take(128)
        .map(|p| p.name.clone())
        .collect()
}

fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

fn keep_model(
    bus: &str,
    paints: Vec<String>,
    manifest: &identity::VehicleManifest,
    sources: &[PathBuf],
) {
    let model = Model {
        paints,
        manifest: manifest.clone(),
        stamps: sources.iter().map(|p| stamp(p)).collect(),
        sources: sources.to_vec(),
    };
    MODELS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(omsi_cfg::name_key(bus), Arc::new(model));
}

/// The kept list of `bus`, while every one of its files has the size and time it had.
fn kept_model(bus: &str) -> Option<Arc<Model>> {
    let m = MODELS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(&omsi_cfg::name_key(bus))
        .cloned()?;
    m.sources
        .iter()
        .zip(&m.stamps)
        .all(|(p, s)| stamp(p) == *s)
        .then_some(m)
}

pub(super) fn model_size(bus: &str) -> Option<u64> {
    let models = MODELS.lock().unwrap_or_else(|e| e.into_inner());
    let m = models.as_ref()?.get(&omsi_cfg::name_key(bus))?;
    Some(m.manifest.size())
}

/// The files of a bus of the `vehicles` list, or of every bus right in a folder of it, read from
/// the disk where no player has asked for the bus yet.
pub(super) fn files_used(root: &Path, listed: &str) -> Vec<String> {
    let mut files = Vec::new();
    for bus in buses_of(listed) {
        if let Some(m) = kept_model(&bus) {
            files.extend(m.manifest.entries.iter().map(|e| e.path.clone()));
            continue;
        }
        let path = omsi_cfg::find_in_roots(&bus)
            .map(|(_, p)| p)
            .unwrap_or_else(|| root.join(&bus));
        if !trusted_source(root, &path) {
            continue;
        }
        let found = omsi_sim::VehicleType::load(root, &path)
            .map_err(|e| e.to_string())
            .and_then(|ty| gathered(root, &ty));
        match found {
            Ok(found) => files.extend(found.into_iter().map(|(rel, _)| rel)),
            Err(e) => log::warn!("server fleet: {bus}: what it uses is not known: {e}"),
        }
    }
    files
}

fn buses_of(listed: &str) -> Vec<String> {
    if omsi_net::vehicle_path(listed).is_some() {
        return vec![listed.to_string()];
    }
    let Some((_, dir)) = omsi_cfg::find_in_roots(listed) else {
        return Vec::new();
    };
    let mut buses: Vec<String> = omsi_cfg::mirrored_dirs(&dir)
        .iter()
        .flat_map(|d| omsi_cfg::vfs::list_dir(d).unwrap_or_default())
        .filter(|(_, is_dir)| !is_dir)
        .map(|(name, _)| format!("{listed}/{}", name.to_string_lossy()))
        .filter(|b| b.to_lowercase().ends_with(".bus"))
        .collect();
    buses.sort();
    buses.dedup();
    buses
}

type Cached = Arc<std::sync::OnceLock<Result<Package, String>>>;
pub(super) type Cache = Mutex<HashMap<String, (Instant, Cached)>>;

/// Bound memory while keeping every request cached, including negative answers.
/// One builder per key runs outside the map lock, so case variants and simultaneous
/// requests cannot repeatedly load and hash the same vehicle.
pub(super) fn cached(
    cache: &Cache,
    key: String,
    build: impl FnOnce() -> Result<(Manifest, Vec<PathBuf>), String>,
) -> Result<Package, String> {
    let entry = {
        let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (at, value)| {
            at.elapsed()
                < Duration::from_secs(if value.get().is_some_and(Result::is_err) {
                    30
                } else {
                    600
                })
        });
        if let Some((at, hit)) = map.get_mut(&key) {
            *at = Instant::now();
            hit.clone()
        } else {
            if map.len() >= 128 {
                if let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, (at, _))| *at)
                    .map(|(key, _)| key.clone())
                {
                    map.remove(&oldest);
                }
            }
            let entry = Arc::new(std::sync::OnceLock::new());
            map.insert(key, (Instant::now(), entry.clone()));
            entry
        }
    };
    entry.get_or_init(|| build().map(Arc::new)).clone()
}

pub(super) fn cache_key(exact: bool, bus: &str, paint: &str) -> String {
    format!(
        "{}:{}\u{1f}{}",
        exact,
        omsi_cfg::name_key(&bus.replace('\\', "/")),
        omsi_cfg::name_key(paint)
    )
}

// A name inside Vehicles/ or another content folder is not enough to make a
// disk file safe to serve: a mod can include a symlink into a private directory.
// Check the resolved file against the *declared* content root, not just its
// textual path. Virtual entries in sealed stores/archives do not have a normal
// on-disk path and remain subject to the manifest and quarantine checks.
pub(super) fn trusted_source(root: &Path, source: &Path) -> bool {
    let mut roots = omsi_cfg::content_roots();
    roots.push(root.to_path_buf());
    let Some(declared) = roots
        .iter()
        .filter(|r| source.starts_with(r))
        .max_by_key(|r| r.components().count())
    else {
        return false;
    };
    // Physical files, including symlinks, must resolve inside their declared
    // content root. Do not let an existing symlink use the virtual-file bypass.
    if std::fs::symlink_metadata(source).is_ok() {
        let (Ok(file), Ok(base)) = (source.canonicalize(), declared.canonicalize()) else {
            return false;
        };
        return file.is_file() && file.starts_with(base);
    }
    omsi_cfg::vfs::is_virtual(source)
}

/// The selected bus is offered only when its canonical path is explicitly configured.
pub(super) fn package(
    root: &Path,
    base: &(Manifest, Vec<PathBuf>),
    bus: &str,
    paint: &str,
) -> Result<(Manifest, Vec<PathBuf>), String> {
    let bus = omsi_net::vehicle_path(bus).ok_or("invalid bus path")?;
    let Some(allowed) = SERVER_VEHICLES.get().filter(|v| !v.is_empty()) else {
        return Err("fleet not configured".into());
    };
    if !allowed
        .iter()
        .any(|v| omsi_net::vehicle_path(v).is_some_and(|b| b.eq_ignore_ascii_case(&bus)))
    {
        return Err("that bus is not in the dedicated server's vehicles list".into());
    }
    if refuse_path(&bus).is_some() {
        return Err("refused vehicle path".into());
    }
    let path = omsi_cfg::find_in_roots(&bus)
        .map(|(_, p)| p)
        .unwrap_or_else(|| root.join(&bus));
    if !trusted_source(root, &path) {
        return Err("the selected bus resolves outside the trusted content roots".into());
    }
    // (a list not kept yet - asked for before the fleet check got to the bus, or its files
    // changed - is made by one request at a time: players asking together wait for it)
    static MAKING: Mutex<()> = Mutex::new(());
    let model = match kept_model(&bus) {
        Some(m) => m,
        None => {
            let _one = MAKING.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(m) = kept_model(&bus) {
                return finish_package(base, &bus, paint, m);
            }
            let ty = omsi_sim::VehicleType::load(root, &path).map_err(|e| format!("{bus}: {e}"))?;
            let (manifest, sources) = model_manifest(root, &bus, &ty)?;
            keep_model(&bus, paints_of(&ty), &manifest, &sources);
            kept_model(&bus).ok_or("the bus's files changed while they were listed")?
        }
    };
    finish_package(base, &bus, paint, model)
}

/// `package` with the bus's kept list: the paint asked for checked, the map's files beside.
fn finish_package(
    base: &(Manifest, Vec<PathBuf>),
    bus: &str,
    paint: &str,
    model: Arc<Model>,
) -> Result<(Manifest, Vec<PathBuf>), String> {
    let bus = bus.to_string();
    if !paint.is_empty() && !model.paints.iter().any(|p| p.eq_ignore_ascii_case(paint)) {
        return Err("the selected repaint is not offered by the server".into());
    }
    // (every source is checked again as it is sent: `trusted_source` before each GET)
    let (manifest, sources) = (model.manifest.clone(), model.sources.clone());
    let entries = manifest.entries.clone();
    // Add the selected version on top of the optional map manifest. Keep GET indexes
    // aligned with the source paths; prefer this exact vehicle over map dependencies.
    let mut combined: HashMap<String, (Entry, PathBuf)> = base
        .0
        .entries
        .iter()
        .cloned()
        .zip(base.1.iter().cloned())
        .map(|(e, p)| (omsi_cfg::name_key(&e.path), (e, p)))
        .collect();
    for (entry, source) in entries.into_iter().zip(sources) {
        combined.insert(omsi_cfg::name_key(&entry.path), (entry, source));
    }
    let mut combined: Vec<_> = combined.into_values().collect();
    combined.sort_by(|a, b| a.0.path.cmp(&b.0.path));
    let total: u64 = combined.iter().map(|(e, _)| e.size).sum();
    if combined.len() > MAX_FILES || total > MAX_TOTAL {
        return Err("the combined package exceeds session limits".into());
    }
    let (entries, sources) = combined.into_iter().unzip();
    log::info!(
        "LAN mods: server fleet offers {bus} ({paint}), {} files ({:.1} MB)",
        manifest.entries.len(),
        manifest.size() as f64 / 1e6
    );
    Ok((
        Manifest {
            map: base.0.map.clone(),
            bus,
            entries,
            allowed_only: true,
        },
        sources,
    ))
}

/// The installed complete model fingerprint, with no network downloads or mounts.
/// This permits a local-only join when the mod transport is unavailable.
pub fn fingerprint(root: &Path, bus: &str) -> Result<String, String> {
    let bus = omsi_net::vehicle_path(bus).ok_or("invalid bus path")?;
    let path = omsi_cfg::find_in_roots(&bus)
        .map(|(_, p)| p)
        .unwrap_or_else(|| root.join(&bus));
    if !trusted_source(root, &path) {
        return Err("untrusted bus path".into());
    }
    let ty = omsi_sim::VehicleType::load(root, &path).map_err(|e| e.to_string())?;
    model_manifest(root, &bus, &ty).map(|(m, _)| m.fingerprint())
}

/// `fingerprint` of a bus already loaded from `path` (the server's fleet check loads each
/// once, not twice).
pub fn fingerprint_loaded(
    root: &Path,
    bus: &str,
    path: &Path,
    ty: &omsi_sim::VehicleType,
) -> Result<String, String> {
    let bus = omsi_net::vehicle_path(bus).ok_or("invalid bus path")?;
    if !trusted_source(root, path) {
        return Err("untrusted bus path".into());
    }
    let t = std::time::Instant::now();
    let gathered = gathered(root, ty)?;
    let listed = t.elapsed().as_secs_f64();
    let (entries, cached, read) = upload::hashed_counted(&gathered);
    log::info!(
        "server fleet: {bus}: {} files listed in {listed:.1} s, hashed in {:.1} s ({cached} known from the hash cache, {:.1} MB read)",
        gathered.len(),
        t.elapsed().as_secs_f64() - listed,
        read as f64 / 1e6
    );
    let (m, sources) = manifest_of(&bus, gathered, entries)?;
    // (kept for the players who ask for the bus: `package`)
    keep_model(&bus, paints_of(ty), &m, &sources);
    Ok(m.fingerprint())
}

/// Every file of the bus in every paint it offers (the first 128), as `listed` names them.
fn gathered(root: &Path, ty: &omsi_sim::VehicleType) -> Result<Vec<(String, PathBuf)>, String> {
    let schemes: Vec<Option<usize>> = std::iter::once(None)
        .chain((0..ty.paint_schemes.len().min(128)).map(Some))
        .collect();
    let all = bus_files::of_type_paints(root, ty, &schemes);
    if all.iter().any(|path| !trusted_source(root, path)) {
        return Err(
            "selected vehicle dependencies resolve outside the trusted content roots".into(),
        );
    }
    Ok(upload::listed(root, all.into_iter().collect()))
}

fn model_manifest(
    root: &Path,
    bus: &str,
    ty: &omsi_sim::VehicleType,
) -> Result<(identity::VehicleManifest, Vec<PathBuf>), String> {
    // The server offers the *complete configured model*, including the default
    // and all advertised repaint dependencies. A player with the same bus but
    // without a server repaint must obtain that repaint without replacing OMSI 2.
    // BTreeSet deduplicates shared textures, models, scripts and sounds.
    let files = gathered(root, ty)?;
    let entries = upload::hashed(&files);
    manifest_of(bus, files, entries)
}

fn manifest_of(
    bus: &str,
    files: Vec<(String, PathBuf)>,
    entries: Vec<Entry>,
) -> Result<(identity::VehicleManifest, Vec<PathBuf>), String> {
    // Hashing skips files it cannot safely read. Never zip a shortened hash
    // list with the original paths: that could serve the wrong bytes for a hash.
    if entries.len() != files.len() {
        return Err(format!(
            "{} of {} selected vehicle files could not be verified",
            files.len() - entries.len(),
            files.len()
        ));
    }
    let manifest = identity::VehicleManifest {
        bus: bus.to_string(),
        entries,
    }
    .validated()?;
    if manifest.entries.len() > MAX_FILES || manifest.size() > MAX_TOTAL {
        return Err("server vehicle package exceeds the download limits".into());
    }
    if let Some(e) = manifest
        .entries
        .iter()
        .find(|e| refuse_path(&e.path).is_some() || e.size > MAX_FILE)
    {
        return Err(format!(
            "server vehicle contains a refused file: {}",
            e.path
        ));
    }
    let sources = sources_in_order(&manifest, files)?;
    Ok((manifest, sources))
}

// validated() sorts by normalized identity keys, whereas listed() sorts by the
// displayed path. Preserve GET indexes even with mixed-case or Unicode names.
fn sources_in_order(
    manifest: &identity::VehicleManifest,
    files: Vec<(String, PathBuf)>,
) -> Result<Vec<PathBuf>, String> {
    let mut sources: HashMap<_, _> = files
        .into_iter()
        .filter_map(|(name, path)| identity::key(&name).map(|key| (key, path)))
        .collect();
    manifest
        .entries
        .iter()
        .map(|entry| {
            identity::key(&entry.path)
                .and_then(|key| sources.remove(&key))
                .ok_or_else(|| format!("{}: no verified source", entry.path))
        })
        .collect()
}

/// The exact bus and selected paint used for remote-player fingerprint checks.
/// Unlike LISTBUS (which offers every advertised repaint for the local driver),
/// this must contain only the selected paint's dependencies. A different version
/// must never be passed off as another player's fingerprint.
pub(super) fn exact(
    root: &Path,
    bus: &str,
    paint: &str,
) -> Result<(Manifest, Vec<PathBuf>), String> {
    let bus = omsi_net::vehicle_path(bus).ok_or("invalid bus path")?;
    let Some(allowed) = SERVER_VEHICLES.get().filter(|v| !v.is_empty()) else {
        return Err("fleet not configured".into());
    };
    if !allowed
        .iter()
        .any(|v| omsi_net::vehicle_path(v).is_some_and(|b| b.eq_ignore_ascii_case(&bus)))
    {
        return Err("that bus is not in the dedicated server's vehicles list".into());
    }
    if refuse_path(&bus).is_some() {
        return Err("refused vehicle path".into());
    }
    let path = omsi_cfg::find_in_roots(&bus)
        .map(|(_, p)| p)
        .unwrap_or_else(|| root.join(&bus));
    if !trusted_source(root, &path) {
        return Err("the selected bus resolves outside the trusted content roots".into());
    }
    let ty = omsi_sim::VehicleType::load(root, &path).map_err(|e| format!("{bus}: {e}"))?;
    let scheme = if paint.is_empty() {
        None
    } else {
        Some(
            ty.paint_schemes
                .iter()
                .take(128)
                .position(|p| p.name.eq_ignore_ascii_case(paint))
                .ok_or("the selected repaint is not offered by the server")?,
        )
    };
    let dependencies = bus_files::of_type(root, &ty, scheme, None);
    if dependencies.iter().any(|path| !trusted_source(root, path)) {
        return Err(
            "selected vehicle dependencies resolve outside the trusted content roots".into(),
        );
    }
    let files = upload::listed(root, dependencies);
    let entries = upload::hashed(&files);
    if entries.len() != files.len() {
        return Err(format!(
            "{} of {} selected vehicle files could not be verified",
            files.len() - entries.len(),
            files.len()
        ));
    }
    let m = identity::VehicleManifest {
        bus: bus.clone(),
        entries,
    }
    .validated()?;
    if m.entries.len() > MAX_FILES || m.size() > MAX_TOTAL {
        return Err("server vehicle exceeds the transfer limits".into());
    }
    if let Some(e) = m
        .entries
        .iter()
        .find(|e| refuse_path(&e.path).is_some() || e.size > MAX_FILE)
    {
        return Err(format!(
            "server vehicle contains a refused file: {}",
            e.path
        ));
    }
    let sources = sources_in_order(&m, files)?;
    Ok((
        Manifest {
            map: String::new(),
            bus,
            entries: m.entries,
            allowed_only: true,
        },
        sources,
    ))
}

/// A bounded ASCII request: paths and paint names are hex-encoded UTF-8 to preserve spaces.
pub(super) fn hex_text(text: &str) -> String {
    if text.is_empty() {
        return "-".to_string();
    }
    text.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}
pub(super) fn unhex_text(text: &str) -> Option<String> {
    if text == "-" {
        return Some(String::new());
    }
    if text.len() > 1024 || text.len() % 2 != 0 || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let bytes: Option<Vec<u8>> = text
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized_manifest_order_keeps_get_sources_aligned() {
        let names = [
            "Vehicles/Test/main.bus",
            "Vehicles/Test/Z.dds",
            "Vehicles/Test/a.dds",
        ];
        let entries = names
            .iter()
            .map(|path| Entry {
                path: path.to_string(),
                size: 1,
                sha256: "ab".repeat(32),
            })
            .collect();
        let manifest = identity::VehicleManifest {
            bus: names[0].into(),
            entries,
        }
        .validated()
        .unwrap();
        let files = names
            .iter()
            .map(|name| (name.to_string(), PathBuf::from(name)))
            .collect();
        let sources = sources_in_order(&manifest, files).unwrap();
        for (entry, source) in manifest.entries.iter().zip(sources) {
            assert_eq!(Path::new(&entry.path), source);
        }
    }

    #[test]
    fn cache_deduplicates_case_variants_and_negative_results() {
        let cache = Cache::default();
        let first = cache_key(true, "Vehicles/Bus.bus", "Blue");
        let second = cache_key(true, "vehicles\\bus.BUS", "BLUE");
        assert_eq!(first, second);
        assert!(cached(&cache, first, || Err("not offered".into())).is_err());
        assert_eq!(
            cached(&cache, second, || panic!("a failed request must be cached")).unwrap_err(),
            "not offered"
        );
    }

    #[test]
    fn cache_keeps_new_entries_after_reaching_its_capacity() {
        let cache = Cache::default();
        for i in 0..140 {
            let _ = cached(&cache, i.to_string(), || Err("not offered".into()));
        }
        assert_eq!(cache.lock().unwrap().len(), 128);
        assert!(
            cached(&cache, "139".into(), || panic!(
                "new entries must still be cached"
            ))
            .is_err()
        );
    }

    #[test]
    fn refuses_untrusted_files_outside_content_roots() {
        let base =
            std::env::temp_dir().join(format!("openomsi-fleet-sources-{}", std::process::id()));
        let root = base.join("game");
        let inside = root.join("Vehicles").join("Bus");
        std::fs::create_dir_all(&inside).unwrap();
        let regular = inside.join("safe.dds");
        std::fs::write(&regular, b"safe texture").unwrap();
        let outside = base.join("private.dds");
        std::fs::write(&outside, b"private contents").unwrap();
        assert!(trusted_source(&root, &regular));
        assert!(!trusted_source(&root, &outside));
        #[cfg(unix)]
        {
            let link = inside.join("linked.dds");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(
                !trusted_source(&root, &link),
                "a mod symlink must not expose a private file"
            );
            std::fs::remove_file(link).unwrap();
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn selected_names_round_trip_and_reject_malformed_encoding() {
        for text in [
            "",
            "Vehicles/Marcopolo Torino 1999/torino.bus",
            "Bahia - São João",
        ] {
            assert_eq!(unhex_text(&hex_text(text)).as_deref(), Some(text));
        }
        assert_eq!(unhex_text("f"), None);
        assert_eq!(unhex_text("gg"), None);
        assert_eq!(unhex_text("ff"), None);
    }

    /// A bus's list kept from the fleet check is given while its files are as they were, and
    /// made again once one of them changed (a player never gets a list whose file differs).
    #[test]
    fn a_kept_list_holds_while_its_files_do() {
        let dir = std::env::temp_dir().join(format!("omsi-fleet-kept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("kept.bus");
        std::fs::write(&file, b"[name]\nkept\n").unwrap();
        let entry = Entry {
            path: "Vehicles/Kept/kept.bus".into(),
            size: 13,
            sha256: crate::mods::sha256_of(b"[name]\nkept\n"),
        };
        let m = identity::VehicleManifest {
            bus: "Vehicles/Kept/kept.bus".into(),
            entries: vec![entry],
        };
        keep_model(
            "Vehicles/Kept/kept.bus",
            vec!["Blue".into()],
            &m,
            std::slice::from_ref(&file),
        );
        let kept = kept_model("vehicles/kept/KEPT.bus").expect("kept, whatever the case");
        assert_eq!(
            (kept.paints.clone(), kept.sources.clone()),
            (vec!["Blue".to_string()], vec![file.clone()])
        );
        std::fs::write(&file, b"[name]\nother bytes\n").unwrap();
        assert!(
            kept_model("Vehicles/Kept/kept.bus").is_none(),
            "a file changed: listed again"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
