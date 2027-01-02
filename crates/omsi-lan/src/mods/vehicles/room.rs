//! Keeping the store within the disk: buses nobody uses go (no size is ever refused).

use super::*;

/// Room left free on the disk after a file is kept.
pub(super) const KEEP_FREE: u64 = 3 << 30;
/// A bus a connected player drives counts as in use for this long after it was seen.
pub(super) const IN_USE: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// What a player sends makes room only of buses nobody has used for this long: a player
/// sending big buses of no use pushed the buses played that day out, one after the other.
pub(super) const SENT_MAKES_ROOM_OF: std::time::Duration = std::time::Duration::from_secs(86_400);
/// Pieces of a file left unfinished this long go (its player gone): they took room nothing
/// counted, kept as long as buses were.
pub(super) const PIECES_KEEP: std::time::Duration = std::time::Duration::from_secs(6 * 3600);
/// A loose piece younger than this is spared when room is made (an upload under way is still
/// writing its file's pieces); older ones go before any bus does.
pub(super) const PIECES_GRACE: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// How long a bus nobody has used is kept, unless told otherwise (`keep_for_days`).
pub(super) const KEEP: std::time::Duration = std::time::Duration::from_secs(30 * 86_400);

/// How long a bus nobody has used is kept (`uploads_keep_days` of `server.cfg`).
pub fn keep_for_days(days: u64) {
    buses().keep_for_days(days)
}

/// A server starts: the buses it kept that `guard` keeps back now (a protected payware bus,
/// one its author marked, kept before the rule) are removed, list and files.
#[cfg(test)]
pub(in crate::mods) fn purge_kept_back() -> Collected {
    buses().purge_kept_back()
}

/// May what the store keeps be served? Not until the buses it was opened with are checked
/// (`purge_kept_back`): an upgraded server's store may hold a protected bus an older version
/// kept, and the check reads every bus before it removes any. Asked while it is not, the check
/// is started (once, in the background). A request asks before it reads the store and again
/// before it answers: a store opened in between is unchecked, and is seen to be.
pub(in crate::mods) fn vetted() -> bool {
    buses().vetted()
}

/// A test's hold on the check of the game's own store (`vetted`), at a known point: once it
/// has taken the store's lists, before it reads any bus. The test sees a check arrive there,
/// lets it go, and waits for it to finish - no sleeping, no guessing how long it takes.
#[cfg(test)]
pub(in crate::mods) mod vet_gate {
    use std::sync::{Condvar, Mutex, MutexGuard};
    use std::time::Duration;

    struct State {
        held: bool,
        arrived: usize,
        finished: usize,
    }

    static STATE: Mutex<State> = Mutex::new(State {
        held: false,
        arrived: 0,
        finished: 0,
    });
    static MOVED: Condvar = Condvar::new();
    /// (a check that never comes is a failed test, not a hung one)
    const DEADLINE: Duration = Duration::from_secs(60);

    fn state() -> MutexGuard<'static, State> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait_for(what: &str, done: impl Fn(&State) -> bool) {
        let g = state();
        let (_g, timeout) = MOVED
            .wait_timeout_while(g, DEADLINE, |s| !done(s))
            .unwrap_or_else(|e| e.into_inner());
        assert!(!timeout.timed_out(), "{what}");
    }

    /// Checks stop at the gate until the hold is dropped.
    pub(in crate::mods) struct Held {
        arrived: usize,
        finished: usize,
    }

    pub(in crate::mods) fn hold() -> Held {
        let mut s = state();
        s.held = true;
        Held {
            arrived: s.arrived,
            finished: s.finished,
        }
    }

    impl Held {
        /// Waits until a check stands at the gate.
        pub(in crate::mods) fn arrived(&self) {
            let n = self.arrived;
            wait_for("a check came to the gate", |s| s.arrived > n);
        }

        /// Lets the check go and waits until it finished.
        pub(in crate::mods) fn release_and_wait(self) {
            let n = self.finished;
            drop(self);
            wait_for("the check finished", |s| s.finished > n);
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            state().held = false;
            MOVED.notify_all();
        }
    }

    pub(super) fn pass() {
        let mut s = state();
        s.arrived += 1;
        MOVED.notify_all();
        while s.held {
            s = MOVED.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub(super) fn finished() {
        state().finished += 1;
        MOVED.notify_all();
    }
}

/// The check of the buses the store was opened with, in the background (`vetted`).
pub(in crate::mods) fn vet_in_background() {
    buses().vet_in_background();
}

/// The files of a bus that was refused, which no kept bus uses, removed.
pub(in crate::mods) fn drop_files_of(m: &VehicleManifest) {
    buses().drop_files_of(m);
}

pub(in crate::mods) fn lease(m: &VehicleManifest) -> Lease<'static> {
    buses().lease(m)
}

pub(crate) fn in_use<'a>(fps: impl Iterator<Item = &'a str>) {
    buses().in_use(fps)
}

/// A bus being sent - its fingerprint and its files - held from its offer to the end of its
/// connection: neither its list nor its files go meanwhile (another bus that shares a file
/// with it may go; the file stays).
pub(in crate::mods) struct Lease<'a>(&'a Buses, Vec<String>);

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        let mut map = self.0.leases();
        for s in &self.1 {
            if let Some(n) = map.get_mut(s) {
                *n -= 1;
                if *n == 0 {
                    map.remove(s);
                }
            }
        }
    }
}

/// When the bus `fp` was last used: its list's time (touched by `in_use`).
pub(super) fn last_used(v: &Vehicles, fp: &str) -> std::time::SystemTime {
    std::fs::metadata(v.dir.join(format!("{fp}.json")))
        .and_then(|m| m.modified())
        .unwrap_or(std::time::UNIX_EPOCH)
}

/// What a collection did.
#[derive(Debug, Default, PartialEq)]
pub(in crate::mods) struct Collected {
    pub buses: usize,
    pub files: usize,
    pub bytes: u64,
}

impl Buses {
    pub(super) fn vetted(&'static self) -> bool {
        if !self.unvetted.load(Ordering::SeqCst) {
            return true;
        }
        self.vet_in_background();
        false
    }

    pub(super) fn vet_in_background(&'static self) {
        if !self.unvetted.load(Ordering::SeqCst) || self.vetting.swap(true, Ordering::SeqCst) {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("lan-store-purge".into())
            .spawn(move || {
                self.purge_kept_back();
            });
        if spawned.is_err() {
            // (no thread: checked here, the asker waits - never served unchecked)
            self.purge_kept_back();
        }
    }

    pub(super) fn purge_kept_back(&self) -> Collected {
        let out = self.remove_kept_back();
        // (cleared only once what it keeps back is gone: a check that failed half-way leaves
        // the store unserved - a later request starts it again)
        if self.is_open() {
            self.unvetted.store(false, Ordering::SeqCst);
        }
        self.vetting.store(false, Ordering::SeqCst);
        #[cfg(test)]
        if std::ptr::eq(self, buses()) {
            vet_gate::finished();
        }
        out
    }

    fn remove_kept_back(&self) -> Collected {
        // (judged outside the lock: their meshes are read from the store)
        let (store, lists) = match self.lock().as_ref() {
            Some(v) => (v.store.clone(), v.manifests.clone()),
            None => return Collected::default(),
        };
        // (a test holds the game's own store's check here, half-way: `vet_gate`)
        #[cfg(test)]
        if std::ptr::eq(self, buses()) {
            vet_gate::pass();
        }
        let packs = crate::mods::guard::Packs::installed();
        let refused: Vec<(String, String)> = lists
            .iter()
            .filter_map(|(fp, m)| {
                crate::mods::guard::came_kept(m, &packs, |e| store.read(e).ok())
                    .map(|why| (fp.clone(), format!("{}: {why}", m.bus)))
            })
            .collect();
        if refused.is_empty() {
            return Collected::default();
        }
        let mut g = self.lock();
        let Some(v) = g.as_mut() else {
            return Collected::default();
        };
        let mut gone = Vec::new();
        for (fp, why) in &refused {
            if let Some(m) = Self::remove_list(v, fp) {
                log::info!("vehicles: removed, not passed on any more: {why}");
                gone.push(m);
            }
        }
        let mut out = self.remove_unused_files(v, &gone);
        out.buses = gone.len();
        write_cache_pins(v);
        log::info!(
            "vehicles: {} kept buses are protected or kept back by their authors and were removed - {} files, {:.1} MB",
            out.buses,
            out.files,
            out.bytes as f64 / 1e6
        );
        out
    }

    /// The list of the kept bus `fp` taken out (its file, what it is kept without, its
    /// mount): the list, if it was kept.
    fn remove_list(v: &mut Vehicles, fp: &str) -> Option<VehicleManifest> {
        let k = v.manifests.iter().position(|(f, _)| f == fp)?;
        let (_, m) = v.manifests.remove(k);
        v.judge_again();
        let _ = std::fs::remove_file(v.dir.join(format!("{fp}.json")));
        if v.withheld_of.remove(fp).is_some() {
            let _ = std::fs::remove_file(v.dir.join(format!("{fp}.withheld.json")));
        }
        if v.mounted.remove(fp) {
            if let Some(base) = mounts() {
                omsi_cfg::vfs::unmount_sealed(&base.join(fp));
            }
        }
        Some(m)
    }

    pub(super) fn forget_bus(&self, fp: &str) -> Collected {
        let mut g = self.lock();
        let Some(v) = g.as_mut() else {
            return Collected::default();
        };
        let Some(m) = Self::remove_list(v, fp) else {
            return Collected::default();
        };
        let mut out = self.remove_unused_files(v, std::slice::from_ref(&m));
        out.buses = 1;
        write_cache_pins(v);
        log::info!(
            "vehicles: {} is not shared any more: its list and {} files ({:.1} MB) removed",
            m.bus,
            out.files,
            out.bytes as f64 / 1e6
        );
        out
    }

    pub(super) fn drop_files_of(&self, m: &VehicleManifest) {
        let mut g = self.lock();
        if let Some(v) = g.as_mut() {
            let out = self.remove_unused_files(v, std::slice::from_ref(m));
            if out.files > 0 {
                log::info!(
                    "vehicles: {} files of {} removed ({:.1} MB): it is not kept",
                    out.files,
                    m.bus,
                    out.bytes as f64 / 1e6
                );
            }
        }
    }

    /// The files of `gone` that no kept bus uses and no upload holds, removed.
    fn remove_unused_files(&self, v: &mut Vehicles, gone: &[VehicleManifest]) -> Collected {
        let kept: HashSet<String> = v
            .manifests
            .iter()
            .flat_map(|(_, m)| m.entries.iter().map(|e| e.sha256.to_ascii_lowercase()))
            .collect();
        let mut out = Collected::default();
        let mut done: HashSet<String> = HashSet::new();
        for e in gone.iter().flat_map(|m| m.entries.iter()) {
            let sha = e.sha256.to_ascii_lowercase();
            if kept.contains(&sha) || self.leased(&sha) || !done.insert(sha.clone()) {
                continue;
            }
            if let Some(f) = v.store.has(e) {
                if std::fs::remove_file(&f.blob).is_ok() {
                    v.store.remove_packed(&sha, pieces::count(e.size));
                    v.sizes.remove(&sha);
                    out.files += 1;
                    out.bytes += e.size;
                }
            }
        }
        // (nor from the files served last: a removed file is served from nowhere)
        if !done.is_empty() {
            self.served_last
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(sha, _, _)| !done.contains(sha) || v.sizes.contains_key(sha));
        }
        out
    }

    pub(super) fn keep_for_days(&self, days: u64) {
        *self.keep.lock().unwrap_or_else(|e| e.into_inner()) =
            std::time::Duration::from_secs(days.max(1) * 86_400);
    }

    pub(super) fn leases(&self) -> std::sync::MutexGuard<'_, HashMap<String, u32>> {
        self.leases.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `m` held against a collection while it is being sent (`Lease`).
    pub(super) fn lease(&self, m: &VehicleManifest) -> Lease<'_> {
        let shas: Vec<String> = m
            .entries
            .iter()
            .map(|e| e.sha256.to_ascii_lowercase())
            .chain(std::iter::once(m.fingerprint()))
            .collect();
        // (taken with the store held, in the order a collection takes them - store, then
        // leases: a collection under way finishes first, and one that comes after sees the
        // lease. Taken beside it, a collection could pass a file by as unleased and drop it
        // while the upload was being told the server has it.)
        let _store = self.lock();
        let mut map = self.leases();
        for s in &shas {
            *map.entry(s.clone()).or_insert(0) += 1;
        }
        Lease(self, shas)
    }

    pub(super) fn leased(&self, sha: &str) -> bool {
        self.leases().contains_key(sha)
    }

    /// The buses the connected players drive (their fingerprints): in use now. Asked from
    /// the host's frame (once a minute), it never waits for the store: while an upload or a
    /// collection holds it, it looks again next time. (Their lists are touched with the store
    /// let go: a list a collection took meanwhile is simply not there.)
    pub(super) fn in_use<'a>(&self, fps: impl Iterator<Item = &'a str>) {
        let files: Vec<std::path::PathBuf> = {
            let g = match self.kept.try_lock() {
                Ok(g) => g,
                Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => return,
            };
            let Some(v) = g.as_ref() else { return };
            fps.filter(|fp| v.manifests.iter().any(|(f, _)| f == fp))
                .map(|fp| v.dir.join(format!("{fp}.json")))
                .collect()
        };
        for file in files {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&file) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
        }
    }

    /// Let go of the buses nobody has used for longer than they are kept - and, when `need`
    /// bytes must be freed, of more, the least lately used first, of those unused for
    /// `unused_for` at least (never one in use now) - never a file an upload under way holds.
    /// A bus's list goes before its files (a collection broken off leaves no list without its
    /// files); a file goes only when no bus kept uses it.
    pub(super) fn collect(&self, need: u64, unused_for: std::time::Duration) -> Collected {
        let keep = *self.keep.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::SystemTime::now();
        let mut g = self.lock();
        let Some(v) = g.as_mut() else {
            return Collected::default();
        };
        // (pieces of a file left unfinished that long - its player gone - go too)
        let stale = v.store.remove_stale_pieces(keep.min(PIECES_KEEP));
        if stale > 0 {
            log::info!("vehicles: {stale} pieces of files never finished removed");
        }
        let mut by_age: Vec<(std::time::SystemTime, String)> = v
            .manifests
            .iter()
            .map(|(f, _)| (last_used(v, f), f.clone()))
            .collect();
        by_age.sort();
        let age = |t: std::time::SystemTime| now.duration_since(t).unwrap_or_default();
        let mut gone: Vec<VehicleManifest> = Vec::new();
        let mut freed = 0u64;
        for (t, fp) in by_age {
            let expired = age(t) > keep;
            let wanted_room = need > 0 && freed < need && age(t) > unused_for.max(IN_USE);
            if !(expired || wanted_room) {
                continue;
            }
            let Some(k) = v.manifests.iter().position(|(f, _)| *f == fp) else {
                continue;
            };
            if self.leased(&fp) {
                continue;
            }
            let (_, m) = v.manifests.remove(k);
            v.judge_again();
            let _ = std::fs::remove_file(v.dir.join(format!("{fp}.json")));
            if v.withheld_of.remove(&fp).is_some() {
                let _ = std::fs::remove_file(v.dir.join(format!("{fp}.withheld.json")));
            }
            if v.mounted.remove(&fp) {
                if let Some(base) = mounts() {
                    omsi_cfg::vfs::unmount_sealed(&base.join(&fp));
                }
            }
            freed += m.size();
            gone.push(m);
        }
        let kept: HashSet<String> = v
            .manifests
            .iter()
            .flat_map(|(_, m)| m.entries.iter().map(|e| e.sha256.to_ascii_lowercase()))
            .collect();
        let mut out = Collected {
            buses: gone.len(),
            ..Default::default()
        };
        let mut done: HashSet<String> = HashSet::new();
        for e in gone.iter().flat_map(|m| m.entries.iter()) {
            let sha = e.sha256.to_ascii_lowercase();
            if kept.contains(&sha) || self.leased(&sha) || !done.insert(sha.clone()) {
                continue;
            }
            if let Some(f) = v.store.has(e) {
                if std::fs::remove_file(&f.blob).is_ok() {
                    v.store.remove_packed(&sha, pieces::count(e.size));
                    v.sizes.remove(&sha);
                    out.files += 1;
                    out.bytes += e.size;
                }
            }
        }
        if out.buses > 0 {
            write_cache_pins(v);
            log::info!(
                "vehicles: {} buses nobody uses let go - {} files, {:.1} MB",
                out.buses,
                out.files,
                out.bytes as f64 / 1e6
            );
        }
        out
    }

    /// Room on the disk for a file of `size`: the buses nobody has used for `unused_for` go
    /// until there is; an error only when even then the disk cannot hold it.
    pub(super) fn make_room(
        &self,
        size: u64,
        unused_for: std::time::Duration,
    ) -> Result<(), String> {
        let Some(dir) = self.lock().as_ref().map(|v| v.store.dir().to_path_buf()) else {
            return Ok(());
        };
        let free = || crate::mods::store::free_space(&dir);
        let Some(have) = free() else { return Ok(()) };
        if have >= size + KEEP_FREE {
            return Ok(());
        }
        // loose pieces first - kept before their file could be checked, so the cheapest to
        // lose (a transfer that loses one sends it again): without this a player filled the
        // disk with pieces of files never finished, which only went after `PIECES_KEEP`
        let store = self.lock().as_ref().map(|v| v.store.clone());
        if let Some(store) = store {
            let freed = store.remove_pieces_for_room(size + KEEP_FREE - have, PIECES_GRACE);
            if freed > 0 {
                log::info!(
                    "vehicles: {:.1} MB of loose pieces let go to make room",
                    freed as f64 / 1e6
                );
            }
        }
        // (then files of buses never finished, before any kept bus)
        if let Some(have) = free().filter(|h| *h < size + KEEP_FREE) {
            self.drop_loose(size + KEEP_FREE - have, waiting::LOOSE_GRACE);
        }
        if let Some(have) = free().filter(|h| *h < size + KEEP_FREE) {
            self.collect(size + KEEP_FREE - have, unused_for);
        }
        match free() {
            Some(now) if now < size + KEEP_FREE => Err(format!(
                "the server's disk is full ({:.1} GB free)",
                now as f64 / 1e9
            )),
            _ => Ok(()),
        }
    }
}
