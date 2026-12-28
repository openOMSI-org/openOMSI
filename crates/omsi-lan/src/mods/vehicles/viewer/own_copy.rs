//! Is a player's bus here already, in this machine's own copy?
//!
//! Two computers seldom hold a bus file for file: one has a repaint more in its texture folder,
//! another version of a font all buses share, a list of numbers the player wrote. Compared by
//! all its files it was another bus then, and came over the line again (or, from a server that
//! takes no buses, never). So what makes it that bus is compared (`bus_files::Listed::own`):
//! its description, scripts, meshes and sounds, and the pictures it names in that paint.

use super::*;

/// This machine's copy of a bus in one paint.
#[derive(Clone, Debug)]
pub(in crate::mods::vehicles) struct OwnCopy {
    pub path: PathBuf,
    /// The fingerprint of all its files, and of what makes it that bus.
    pub fp: String,
    pub core: String,
    /// What makes it that bus: SHA-256 by key.
    own: HashMap<String, String>,
    /// The files it names that are not here (`bus_files::Listed::lacks`).
    lacks: std::collections::BTreeSet<String>,
    /// A font of its displays is not here.
    pub no_font: bool,
    /// Why nobody is ever sent it (`guard`).
    kept: Option<String>,
}

/// The copies looked at so far, by bus and paint, each as long as the content stays as it was:
/// a bus that was not to be had was read and hashed here again for every try.
pub(super) type Copies = HashMap<(String, String), (u64, Arc<Vec<OwnCopy>>)>;

impl OwnCopy {
    /// Does the host's list `m` say the same bus as this copy: each of our own files in it as
    /// it is here, and none that this copy names and has not?
    pub(super) fn is_in(&self, m: &VehicleManifest) -> bool {
        let theirs: HashMap<String, &str> = m
            .entries
            .iter()
            .filter_map(|e| Some((identity::key(&e.path)?, e.sha256.as_str())))
            .collect();
        self.own
            .iter()
            .all(|(k, sha)| theirs.get(k).is_some_and(|t| t.eq_ignore_ascii_case(sha)))
            && !theirs.keys().any(|k| {
                !self.own.contains_key(k)
                    && crate::mods::bus_files::stem(k).is_some_and(|s| self.lacks.contains(&s))
            })
    }
}

/// The copy that is the bus `fp` file for file.
pub(super) fn exact(copies: &[OwnCopy], fp: &str) -> Option<PathBuf> {
    let c = copies.iter().find(|c| c.fp == fp)?;
    log::info!("vehicles: {} is the same here ({fp})", c.path.display());
    Some(c.path.clone())
}

/// A copy that is kept back (`guard`) will do in another version too: its driver's game sends
/// that bus to nobody, and no host can say so (it answers "no such bus" once it has waited for
/// it). Its variables follow theirs only as far as the two variable tables agree
/// (`game::sync_vars`).
pub(super) fn kept_back(copies: &[OwnCopy]) -> Option<PathBuf> {
    let (c, why) = copies.iter().find_map(|c| Some((c, c.kept.as_ref()?)))?;
    log::info!(
        "vehicles: {} is another version here, never sent ({why})",
        c.path.display()
    );
    Some(c.path.clone())
}

/// This machine's copy of `bus` in `paint`, if it is the bus `fp` or kept back.
#[cfg(test)]
pub(in crate::mods::vehicles) fn local_copy(
    root: &Path,
    fp: &str,
    bus: &str,
    paint: &str,
) -> Result<PathBuf, String> {
    let copies = look(root, bus, paint)?;
    exact(&copies, fp)
        .or_else(|| kept_back(&copies))
        .ok_or_else(|| "the copy here is another version".to_string())
}

impl Viewer {
    /// This machine's copies of `bus` in `paint` (none: why not).
    pub(super) fn copies_of(
        &self,
        root: &Path,
        bus: &str,
        paint: &str,
    ) -> Result<Arc<Vec<OwnCopy>>, String> {
        let generation = omsi_cfg::content_generation();
        let key = (bus.to_string(), paint.to_string());
        let copies = || self.copies.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((g, c)) = copies().get(&key) {
            if *g == generation {
                return Ok(c.clone());
            }
        }
        let found = Arc::new(look(root, bus, paint)?);
        let mut all = copies();
        // (a player who announces one bus after the other: the older ones go)
        all.retain(|_, (g, _)| *g == generation);
        if all.len() >= 256 {
            all.clear();
        }
        all.insert(key, (generation, found.clone()));
        Ok(found)
    }
}

fn look(root: &Path, bus: &str, paint: &str) -> Result<Vec<OwnCopy>, String> {
    let rel = omsi_net::vehicle_path(bus).ok_or("no vehicle path")?;
    let path = omsi_cfg::find_in_roots(&rel)
        .map(|(_, p)| p)
        .ok_or("not installed here")?;
    let ty = omsi_sim::VehicleType::load(root, &path).map_err(|e| e.to_string())?;
    // (the paint by its name; a player who picked none may be in the type's own look)
    let named = ty
        .paint_schemes
        .iter()
        .position(|s| s.name.eq_ignore_ascii_case(paint));
    let mut tries = vec![named];
    if named.is_some() {
        tries.push(None);
    }
    let mut copies = Vec::new();
    for scheme in tries {
        let listed = crate::mods::bus_files::of_parts(root, &ty, &[], scheme);
        let files = crate::mods::upload::listed(root, listed.files);
        let m = VehicleManifest {
            bus: rel.clone(),
            entries: crate::mods::upload::hashed(&files),
        };
        let kept = crate::mods::guard::bus_kept(&files, &m.entries).map(|k| k.to_string());
        let Ok(m) = m.validated() else {
            continue;
        };
        let core = crate::mods::upload::core_of(root, &m, listed.own);
        copies.push(OwnCopy {
            path: path.clone(),
            fp: m.fingerprint(),
            core: core.fingerprint(),
            own: core
                .entries
                .into_iter()
                .filter_map(|e| Some((identity::key(&e.path)?, e.sha256)))
                .collect(),
            lacks: listed.lacks,
            no_font: listed.no_font,
            kept,
        });
    }
    if copies.is_empty() {
        return Err("the copy here makes no valid list".into());
    }
    Ok(copies)
}
