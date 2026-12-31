//! Which files belong to paid add-ons from Steam (OMSI 2's DLC): they are never passed on to
//! other players, whatever a file in their folder says.
//!
//! Known from what lies on this machine, without a list of names to keep up to date:
//! - Steam's own notes: `appmanifest_252530.acf` names the installed depots that belong to a DLC,
//!   and `depotcache/<depot>_<manifest>.manifest` the files of each, with their SHA-1;
//! - `NOTE`, which openOMSI's own download from Steam writes into the OMSI 2 folder.
//!
//! A file is known by its path, and a model also by its content, so a renamed copy is found too.
//! Where a DLC is installed but its files are not known, all of that OMSI 2 folder counts as
//! paid. So does an OMSI 2 with no such notes at all (a copy, the box edition, a machine
//! without Steam): nothing tells its DLC from the rest. Mods in a folder of their own go.
//!
//! The vehicles, maps, objects and splines of OMSI 2 itself are known the same way, by their
//! folder (`is_base`): no author's file can speak for them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const APP: &str = "252530";
/// The files of the DLC that openOMSI's own download put into this OMSI 2 folder, a line each:
/// SHA-1, size and path. A line that starts with `BASE` names a folder of OMSI 2 itself.
pub const NOTE: &str = ".openomsi-dlc";
const BASE: &str = "base ";
/// What that download leaves in every folder it fills (`omsi_steam::download`).
const DOWNLOADED: &str = ".openomsi-download";

#[derive(Debug, Default)]
pub struct Paid {
    /// By path (lower case, `/`).
    paths: HashSet<String>,
    /// Models by content: SHA-1 by size.
    models: HashMap<u64, HashSet<String>>,
    /// OMSI 2 folders of which nobody can tell what is paid.
    unknown: Vec<PathBuf>,
    /// The folders of OMSI 2 itself (`base_folder`).
    base: HashSet<String>,
}

/// The folder of a vehicle, map, object or spline pack that the file or folder `rel` is in.
fn base_folder(rel: &str) -> Option<String> {
    let rel = key(rel);
    let mut parts = rel.split('/');
    let (top, name) = (parts.next()?, parts.next()?);
    matches!(
        top,
        "vehicles" | "trains" | "maps" | "sceneryobjects" | "splines"
    )
    .then(|| format!("{top}/{name}"))
}

fn key(rel: &str) -> String {
    rel.split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/")
        .to_lowercase()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha1(data: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, data).as_ref())
}

fn is_model(rel: &str) -> bool {
    rel.to_ascii_lowercase().ends_with(".o3d")
}

impl Paid {
    /// What this machine knows; read again when the content folders change.
    pub fn installed() -> Arc<Paid> {
        static KNOWN: Mutex<Option<(Vec<PathBuf>, Arc<Paid>)>> = Mutex::new(None);
        let roots = crate::content_roots();
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((of, paid)) = known.as_ref()
            && *of == roots
        {
            return paid.clone();
        }
        let paid = Arc::new(Self::look(&crate::install_search::steam_folders(), &roots));
        *known = Some((roots, paid.clone()));
        paid
    }

    /// From the Steam folders and libraries `steams`, and the content folders `roots`.
    fn look(steams: &[PathBuf], roots: &[PathBuf]) -> Paid {
        let mut paid = Paid::default();
        let mut libraries: Vec<PathBuf> = steams.to_vec();
        // (a content folder in a Steam library: `<library>/steamapps/common/OMSI 2`)
        libraries.extend(
            roots
                .iter()
                .filter_map(|r| Some(r.ancestors().nth(3)?.to_path_buf())),
        );
        let mut seen = HashSet::new();
        // (the OMSI 2 folders Steam's notes tell of)
        let mut told = HashSet::new();
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        for library in &libraries {
            let apps = library.join("steamapps");
            let acf = apps.join(format!("appmanifest_{APP}.acf"));
            if !seen.insert(acf.clone()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&acf) else {
                continue;
            };
            let (folder, depots) = depots(&text);
            told.insert(real(&apps.join("common").join(&folder)));
            for (depot, manifest, dlc) in depots {
                let name = format!("depotcache/{depot}_{manifest}.manifest");
                let files = libraries
                    .iter()
                    .filter_map(|l| std::fs::read(l.join(&name)).ok())
                    .find_map(|d| files_of(&d));
                match files {
                    Some(f) if !dlc => f.iter().for_each(|f| paid.add_base(&f.0)),
                    None if !dlc => log::info!("OMSI 2: the files of depot {depot} are not known"),
                    Some(f) => f.into_iter().for_each(|f| paid.add(f)),
                    None => {
                        log::info!("Steam DLC: the files of depot {depot} are not known");
                        paid.unknown.push(apps.join("common").join(&folder));
                    }
                }
            }
        }
        for root in roots {
            match std::fs::read_to_string(root.join(NOTE)) {
                Ok(text) => text.lines().for_each(|l| match l.strip_prefix(BASE) {
                    Some(folder) => paid.add_base(folder),
                    None => noted(l).into_iter().for_each(|f| paid.add(f)),
                }),
                // (downloaded before there was a note)
                Err(_) if root.join(DOWNLOADED).is_file() => paid.unknown.push(root.clone()),
                // (a copy: no note says what of it is a DLC)
                Err(_)
                    if !told.contains(&real(root)) && crate::install_search::is_install(root) =>
                {
                    log::info!(
                        "Steam DLC: {} came without Steam's notes: nothing in it is shared",
                        root.display()
                    );
                    paid.unknown.push(root.clone());
                }
                Err(_) => {}
            }
        }
        if !paid.paths.is_empty() {
            log::info!("Steam DLC: {} files are never shared", paid.paths.len());
        }
        paid
    }

    /// One more paid file (path, size, SHA-1).
    pub fn add(&mut self, (name, size, sha): (String, u64, String)) {
        if is_model(&name) && size > 0 {
            self.models.entry(size).or_default().insert(sha);
        }
        self.paths.insert(key(&name));
    }

    /// One more file (or folder) of OMSI 2 itself.
    fn add_base(&mut self, rel: &str) {
        self.base.extend(base_folder(rel));
    }

    /// Is `rel` in the folder of a vehicle, map, object or spline pack of OMSI 2 itself? The
    /// folders every OMSI 2 has are known without Steam's notes.
    pub fn is_base(&self, rel: &str) -> bool {
        base_folder(rel).is_some_and(|f| {
            self.base.contains(&f)
                || crate::ORIGINAL_ESSENTIALS
                    .iter()
                    .any(|e| base_folder(e).as_ref() == Some(&f))
        })
    }

    /// Does the file `rel`, read from `source`, belong to a paid add-on?
    pub fn has(&self, rel: &str, source: &Path) -> bool {
        self.names(rel)
            || self.unknown.iter().any(|d| source.starts_with(d))
            || (is_model(rel)
                && !self.models.is_empty()
                && self.may_be(source)
                && crate::vfs::read(source).is_ok_and(|d| self.is(&d)))
    }

    /// Has the file the size of a paid model (so most are never read)? One in an archive may.
    fn may_be(&self, source: &Path) -> bool {
        std::fs::metadata(source).map_or(true, |m| self.models.contains_key(&m.len()))
    }

    /// Is there a paid file of this path?
    pub fn names(&self, rel: &str) -> bool {
        !self.paths.is_empty() && self.paths.contains(&key(rel))
    }

    /// Is `data` a model of a paid add-on?
    pub fn is(&self, data: &[u8]) -> bool {
        self.models
            .get(&(data.len() as u64))
            .is_some_and(|shas| shas.contains(&sha1(data)))
    }

    /// Does the folder `rel` (`Vehicles/<name>`), found at `dir`, hold files of a paid add-on?
    pub fn in_folder(&self, rel: &str, dir: &Path) -> bool {
        let folder = key(rel) + "/";
        self.paths.iter().any(|p| p.starts_with(&folder))
            || self.unknown.iter().any(|d| dir.starts_with(d))
    }
}

/// A line of `NOTE`.
fn noted(line: &str) -> Option<(String, u64, String)> {
    let mut parts = line.splitn(3, ' ');
    let (sha, size, name) = (parts.next()?, parts.next()?, parts.next()?);
    Some((name.to_string(), size.parse().ok()?, sha.to_string()))
}

/// Adds the DLC files (path, size, SHA-1) of a download into `root`, and the folders of its
/// files of OMSI 2 itself (`base`), to its `NOTE`, which is there from then on, also where the
/// download had none.
pub fn note<'a>(
    root: &Path,
    files: impl IntoIterator<Item = (&'a str, u64, &'a [u8])>,
    base: impl IntoIterator<Item = &'a str>,
) -> std::io::Result<()> {
    let at = root.join(NOTE);
    let before = std::fs::read_to_string(&at).unwrap_or_default();
    let mut lines: std::collections::BTreeSet<String> = before.lines().map(Into::into).collect();
    lines.extend(
        files
            .into_iter()
            .map(|(name, size, sha)| format!("{} {size} {name}", hex(sha))),
    );
    let base = base.into_iter().filter_map(base_folder);
    lines.extend(base.map(|f| BASE.to_string() + &f));
    std::fs::write(at, lines.into_iter().map(|l| l + "\n").collect::<String>())
}

/// The installation's folder name and its depots, each with its manifest and whether it is a
/// DLC's, from Steam's `appmanifest` (`"InstalledDepots" { "<depot>" { "manifest" "…" "dlcappid" "…" } }`).
fn depots(acf: &str) -> (String, Vec<(String, String, bool)>) {
    let mut folder = "OMSI 2".to_string();
    let mut out = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let (mut manifest, mut dlc) = (String::new(), false);
    for line in acf.lines() {
        let words: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        match (line.trim(), words.as_slice()) {
            ("{", _) => {}
            ("}", _) => {
                let depot = path.pop().unwrap_or_default();
                if path.last().is_some_and(|p| p == "installeddepots") {
                    out.push((depot, std::mem::take(&mut manifest), dlc));
                }
                dlc = false;
            }
            (_, [name]) => path.push(name.to_lowercase()),
            (_, [name, value]) => match name.to_ascii_lowercase().as_str() {
                "installdir" => folder = value.to_string(),
                "manifest" => manifest = value.to_string(),
                "dlcappid" => dlc = true,
                _ => {}
            },
            _ => {}
        }
    }
    (folder, out)
}

/// A field of a protobuf message: its number, and its bytes or its number.
enum Field<'a> {
    Bytes(u64, &'a [u8]),
    Number(u64, u64),
}

fn varint(d: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let (b, rest) = d.split_first()?;
        *d = rest;
        v |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn field<'a>(d: &mut &'a [u8]) -> Option<Field<'a>> {
    let tag = varint(d)?;
    let n = match tag & 7 {
        0 => return Some(Field::Number(tag >> 3, varint(d)?)),
        1 => 8,
        2 => usize::try_from(varint(d)?).ok()?,
        5 => 4,
        _ => return None,
    };
    let (bytes, rest) = d.split_at_checked(n)?;
    *d = rest;
    Some(Field::Bytes(tag >> 3, bytes))
}

/// The files (path, size, SHA-1) of a depot manifest as Steam keeps it; None if it is not one,
/// or its names are encrypted.
fn files_of(mut d: &[u8]) -> Option<Vec<(String, u64, String)>> {
    const PAYLOAD: u32 = 0x71F6_17D0;
    const METADATA: u32 = 0x1F48_12BE;
    // (names count as encrypted until the file says otherwise)
    let (mut payload, mut encrypted) = (None, true);
    while let Some((head, rest)) = d.split_at_checked(8) {
        let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        let Some((mut body, rest)) = rest.split_at_checked(word(4) as usize) else {
            break;
        };
        d = rest;
        match word(0) {
            PAYLOAD => payload = Some(body),
            METADATA => {
                encrypted = false;
                while !body.is_empty() {
                    if let Field::Number(4, on) = field(&mut body)? {
                        encrypted = on != 0;
                    }
                }
            }
            _ => {}
        }
    }
    let mut payload = payload.filter(|_| !encrypted)?;
    let mut out = Vec::new();
    while !payload.is_empty() {
        let Field::Bytes(1, mut file) = field(&mut payload)? else {
            continue;
        };
        let (mut name, mut size, mut folder, mut sha) = (String::new(), 0, false, String::new());
        while !file.is_empty() {
            match field(&mut file)? {
                Field::Bytes(1, b) => {
                    name = String::from_utf8_lossy(b)
                        .trim_end_matches('\0')
                        .to_string()
                }
                Field::Number(2, n) => size = n,
                // (`EDepotFileFlag::Directory`)
                Field::Number(3, flags) => folder = flags & 64 != 0,
                Field::Bytes(5, b) => sha = hex(b),
                _ => {}
            }
        }
        if !folder && !name.is_empty() {
            out.push((name, size, sha));
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "steam_dlc_tests.rs"]
mod tests;
