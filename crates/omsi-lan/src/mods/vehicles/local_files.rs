//! Files of a bus this machine has itself, in the same version: taken from here, not sent.

use super::*;

pub(in crate::mods) fn adopt_local(m: &VehicleManifest) -> usize {
    buses().adopt_local(m)
}

/// Hashes of this machine's own files, by path: (size, modification time, SHA-256).
pub(super) type LocalShas = HashMap<PathBuf, (u64, u64, String)>;

impl Buses {
    /// The files of `m` not kept yet that this machine has itself in the same version (in its
    /// own content or the installation, at the same path) are kept from there: nothing to
    /// send. How many.
    ///
    /// A list comes from any player, and names what it likes: one offer at a time compares (a
    /// list of thousands of the server's own paths, sent over a hundred connections at once,
    /// had the server read and hash its whole installation over and over), each file by its
    /// size first and by its hash remembered (`local_sha`) - only a file that is the same is
    /// read.
    pub(super) fn adopt_local(&self, m: &VehicleManifest) -> usize {
        let _one = self.adopting.lock().unwrap_or_else(|e| e.into_inner());
        let mut n = 0;
        for k in self.missing(m) {
            let e = &m.entries[k];
            if let Some(d) = self.own_copy(e) {
                if self.put_sent(e, &d).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    /// This machine's own file at `e`'s path (in its content or the installation, never a
    /// session's), if it is that file: read only once its size and hash say so.
    pub(super) fn own_copy(&self, e: &Entry) -> Option<Vec<u8>> {
        let (_, p) = omsi_cfg::find_in_roots(&e.path).filter(|(r, _)| !omsi_cfg::is_sandbox(r))?;
        if !self
            .local_sha(&p, e.size)
            .is_some_and(|h| h.eq_ignore_ascii_case(&e.sha256))
        {
            return None;
        }
        omsi_cfg::vfs::read(&p).ok().filter(|d| {
            d.len() as u64 == e.size && crate::mods::sha256_of(d).eq_ignore_ascii_case(&e.sha256)
        })
    }

    /// The SHA-256 of the local file `p` if it has `size` bytes: nothing is read for another
    /// size, and a plain file's hash is remembered by its size and time.
    pub(super) fn local_sha(&self, p: &Path, size: u64) -> Option<String> {
        let Ok(md) = std::fs::metadata(p) else {
            // (a file in a mounted archive: its size, then its bytes)
            if omsi_cfg::vfs::file_size(p) != Some(size) {
                return None;
            }
            return omsi_cfg::vfs::read(p)
                .ok()
                .filter(|d| d.len() as u64 == size)
                .map(|d| crate::mods::sha256_of(&d));
        };
        if !md.is_file() || md.len() != size {
            return None;
        }
        let mtime = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let shas = || self.local_shas.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, h)) = shas().get(p).filter(|(s, t, _)| *s == size && *t == mtime) {
            return Some(h.clone());
        }
        // (or hashed by a game before this one)
        let h = match crate::mods::hash_remembered(&p.to_string_lossy()) {
            Some((s, t, h)) if s == size && t == mtime => h,
            _ => crate::mods::sha256_of(&std::fs::read(p).ok()?),
        };
        shas().insert(p.to_path_buf(), (size, mtime, h.clone()));
        Some(h)
    }

    /// The local hashes worked out since are remembered for the next games too.
    fn remember_local_shas(&self) {
        let new: HashMap<String, (u64, u64, String)> = self
            .local_shas
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(p, v)| (p.to_string_lossy().into_owned(), v.clone()))
            .filter(|(k, v)| crate::mods::hash_remembered(k).as_ref() != Some(v))
            .collect();
        if !new.is_empty() {
            crate::mods::save_hash_cache(&new);
        }
    }

    /// The files of `m` still to be fetched, one of each content, once all this machine has
    /// itself are kept from there: at the same path, in another of its bus folders (the same
    /// bus installed under another name or in another version, whose textures and sounds are
    /// the same files), and among the host's mods fetched at a join. Taken by their size and
    /// SHA-256 alone.
    pub(super) fn take_own(&self, m: &VehicleManifest) -> Result<Vec<usize>, String> {
        let keep = |e: &Entry, d: &[u8]| -> Result<bool, String> {
            if crate::mods::quarantine::screen(&e.path, d).is_err() {
                return Ok(false);
            }
            self.put(e, d).map(|_| true)
        };
        let mut left = Vec::new();
        let mut taken = 0u64;
        for k in self.missing(m) {
            let e = &m.entries[k];
            match self.own_copy(e) {
                Some(d) if keep(e, &d)? => taken += e.size,
                _ => left.push(k),
            }
        }
        let joined = crate::mods::store_dir()
            .filter(|d| d.is_dir() && !left.is_empty())
            .and_then(|d| Store::open(&d).ok());
        let elsewhere = elsewhere(m, &left);
        let mut todo = Vec::new();
        for k in left {
            let e = &m.entries[k];
            let same = |d: &Vec<u8>| {
                d.len() as u64 == e.size
                    && crate::mods::sha256_of(d).eq_ignore_ascii_case(&e.sha256)
            };
            let from_join = || joined.as_ref()?.read(e).ok().filter(same);
            let from_folder = || {
                elsewhere.get(&k)?.iter().find_map(|p| {
                    self.local_sha(p, e.size)
                        .filter(|h| h.eq_ignore_ascii_case(&e.sha256))
                        .and_then(|_| std::fs::read(p).ok())
                        .filter(same)
                })
            };
            match from_join().or_else(from_folder) {
                Some(d) if keep(e, &d)? => taken += e.size,
                _ => todo.push(k),
            }
        }
        self.remember_local_shas();
        if taken > 0 {
            log::info!(
                "vehicles: {} of {} taken from this machine's own files, nothing to fetch for them",
                crate::mods::upload::mb(taken),
                m.bus
            );
        }
        // (kept by their content: one of two equal files brings the other)
        let mut seen = HashSet::new();
        todo.retain(|k| seen.insert(m.entries[*k].sha256.to_ascii_lowercase()));
        Ok(todo)
    }
}

/// Less than this to fetch is fetched rather than looked for in every bus folder.
const LOOK_ELSEWHERE_FROM: u64 = 1 << 20;

/// This machine's own bus files of the same name and size as the files `left` of `m`,
/// wherever they lie under `Vehicles`: one walk through the folders.
fn elsewhere(m: &VehicleManifest, left: &[usize]) -> HashMap<usize, Vec<PathBuf>> {
    let mut out: HashMap<usize, Vec<PathBuf>> = HashMap::new();
    if left.iter().map(|k| m.entries[*k].size).sum::<u64>() < LOOK_ELSEWHERE_FROM {
        return out;
    }
    let mut wanted: HashMap<String, Vec<usize>> = HashMap::new();
    for k in left {
        let path = &m.entries[*k].path;
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        wanted.entry(name.to_lowercase()).or_default().push(*k);
    }
    let mut dirs: Vec<(PathBuf, u32)> = omsi_cfg::content_roots()
        .into_iter()
        .filter(|r| !omsi_cfg::is_sandbox(r))
        .map(|r| (omsi_cfg::resolve_path(&r, "Vehicles"), 0))
        .collect();
    while let Some((dir, depth)) = dirs.pop() {
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        for f in files.flatten() {
            let Ok(kind) = f.file_type() else { continue };
            if kind.is_dir() {
                if depth < 8 {
                    dirs.push((f.path(), depth + 1));
                }
                continue;
            }
            let name = f.file_name().to_string_lossy().to_lowercase();
            let Some(like) = wanted.get(&name) else {
                continue;
            };
            let Ok(md) = f.metadata() else { continue };
            for k in like {
                let found = out.entry(*k).or_default();
                let p = f.path();
                if md.is_file() && md.len() == m.entries[*k].size && !found.contains(&p) {
                    found.push(p);
                }
            }
        }
    }
    out
}
