//! What players sent that no admin has approved, kept within bounds: the lists of the buses
//! that wait, and the files of buses that were never finished.

use super::*;
use std::time::{Duration, Instant};

/// Buses that wait for an admin's word, and the memory of their lists: far more than players
/// drive in the month a bus is kept.
const MOST_WAITING: usize = 2000;
const WAITING_MEMORY: u64 = 512 << 20;

/// A file of a bus never finished goes after this long without an upload that names it ...
pub(super) const LOOSE_KEEP: Duration = Duration::from_secs(6 * 3600);
/// ... and after this long when the disk is short of room.
pub(super) const LOOSE_GRACE: Duration = Duration::from_secs(3600);
const TIDY_EVERY: Duration = Duration::from_secs(600);

const FILE: &str = "unfinished.txt";

/// The files players sent since their buses were last found kept: SHA-256 and size, also on the
/// disk, a line each. (The store holds a player's own downloads too, which are none of them.)
pub(super) struct Loose {
    file: PathBuf,
    sizes: HashMap<String, u64>,
}

impl Loose {
    pub(super) fn read(dir: &Path) -> Loose {
        let file = dir.join(FILE);
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let sizes = text
            .lines()
            .filter_map(|l| l.split_once(' '))
            .filter(|(sha, _)| sha.len() == 64)
            .filter_map(|(sha, size)| Some((sha.to_string(), size.parse().ok()?)))
            .collect();
        Loose { file, sizes }
    }

    pub(super) fn add(&mut self, e: &Entry) {
        let sha = e.sha256.to_ascii_lowercase();
        let line = format!("{sha} {}\n", e.size);
        if self.sizes.insert(sha, e.size).is_some() {
            return;
        }
        let mut open = std::fs::OpenOptions::new();
        let written = open
            .create(true)
            .append(true)
            .open(&self.file)
            .and_then(|mut f| f.write_all(line.as_bytes()));
        if let Err(e) = written {
            log::warn!("vehicles: {}: {e}", self.file.display());
        }
    }

    fn write(&self) {
        let text: String = self
            .sizes
            .iter()
            .map(|(sha, size)| format!("{sha} {size}\n"))
            .collect();
        let tmp = self.file.with_extension("part");
        if let Err(e) = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &self.file)) {
            log::warn!("vehicles: {}: {e}", self.file.display());
        }
    }
}

/// Is there a place for the list of `m` (`Buses::place_for`)?
pub(in crate::mods) fn place_for(m: &VehicleManifest) -> Result<(), String> {
    buses().place_for(m, MOST_WAITING, WAITING_MEMORY)
}

/// The files of buses never finished go, looked through now and then.
pub(in crate::mods) fn tidy_unused() {
    buses().tidy_unused()
}

impl Buses {
    /// A place for the list of `m`, which a player sent: when too many buses wait for an
    /// admin's word, as many as it takes the place of go, the least lately used first. Never an
    /// approved one, one driven now or one being sent.
    pub(super) fn place_for(
        &self,
        m: &VehicleManifest,
        most: usize,
        most_memory: u64,
    ) -> Result<(), String> {
        let memory = m.memory();
        self.make_room(memory, SENT_MAKES_ROOM_OF)?;
        let fp = m.fingerprint();
        let mut go = Vec::new();
        if let Some(v) = self.lock().as_ref() {
            if v.approved(&fp) || v.manifests.iter().any(|(f, _)| *f == fp) {
                return Ok(());
            }
            let waiting: Vec<(&String, u64)> = v
                .manifests
                .iter()
                .filter(|(f, _)| !v.approved(f))
                .map(|(f, m)| (f, m.memory()))
                .collect();
            let held: u64 = waiting.iter().map(|w| w.1).sum();
            let mut lists = usize::from(waiting.len() >= most);
            let mut bytes = if held + memory > most_memory {
                memory
            } else {
                0
            };
            if lists == 0 && bytes == 0 {
                return Ok(());
            }
            let mut by_age: Vec<_> = waiting
                .into_iter()
                .map(|(f, size)| (last_used(v, f), f, size))
                .collect();
            by_age.sort();
            for (at, f, size) in by_age {
                if lists == 0 && bytes == 0 {
                    break;
                }
                if at.elapsed().unwrap_or_default() > IN_USE && !self.leased(f) {
                    go.push(f.clone());
                    lists = 0;
                    bytes = bytes.saturating_sub(size);
                }
            }
            if lists > 0 || bytes > 0 {
                log::warn!(
                    "vehicles: too many buses wait for an admin: {} is not taken",
                    m.bus
                );
                return Err(crate::mods::failure::says::BUSY.into());
            }
        }
        for old in go {
            self.forget_bus(&old);
        }
        Ok(())
    }

    pub(super) fn tidy_unused(&self) {
        {
            let mut last = self.tidied.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|t| t.elapsed() < TIDY_EVERY) {
                return;
            }
            *last = Some(Instant::now());
        }
        self.drop_loose(u64::MAX, LOOSE_KEEP);
    }

    /// Files players sent that no kept bus has and no upload names go, the oldest first, until
    /// `need` bytes are freed: those unused for `age` at least. The bytes freed.
    pub(super) fn drop_loose(&self, need: u64, age: Duration) -> u64 {
        let mut g = self.lock();
        let Some(v) = g.as_mut().filter(|v| !v.loose.sizes.is_empty()) else {
            return 0;
        };
        let kept: HashSet<String> = v
            .manifests
            .iter()
            .flat_map(|(_, m)| m.entries.iter().map(|e| e.sha256.to_ascii_lowercase()))
            .collect();
        let before = v.loose.sizes.len();
        let mut old = Vec::new();
        for (sha256, size) in std::mem::take(&mut v.loose.sizes) {
            let e = Entry {
                path: String::new(),
                size,
                sha256,
            };
            if kept.contains(&e.sha256) {
                continue;
            }
            let Some((blob, unused)) = v.store.unused_for(&e) else {
                continue;
            };
            if unused >= age && !self.leased(&e.sha256) {
                old.push((unused, blob, e));
            } else {
                v.loose.sizes.insert(e.sha256, size);
            }
        }
        old.sort_by_key(|(unused, ..)| std::cmp::Reverse(*unused));
        let (mut files, mut freed) = (0, 0);
        for (_, blob, e) in old {
            if freed < need && std::fs::remove_file(&blob).is_ok() {
                v.store.remove_packed(&e.sha256, pieces::count(e.size));
                v.sizes.remove(&e.sha256);
                files += 1;
                freed += e.size;
            } else {
                v.loose.sizes.insert(e.sha256, e.size);
            }
        }
        if v.loose.sizes.len() != before {
            v.loose.write();
        }
        if files > 0 {
            log::info!(
                "vehicles: {files} files of buses never finished removed ({:.1} MB)",
                freed as f64 / 1e6
            );
        }
        freed
    }
}
