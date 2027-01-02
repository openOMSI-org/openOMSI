//! Buses by their content (see `identity`): every version of every bus players sent, side by
//! side. A file is kept once, sealed in the store by its SHA-256 (`store`), however many
//! buses use it; a bus is its manifest, kept by its fingerprint in `vehicles/<fp>.json` beside
//! the store. Two players with two versions of the same mod are two manifests, and each is
//! served and mounted as itself - nothing is kept by its path, so no version takes the
//! place of another (what Git, Nix and an OCI registry do with their objects).
//!
//! A bus is mounted on its own (`mount`): its files under `lan-vehicles/<fp>`, at the paths of
//! its manifest, a sealed mount that is no content root - nothing of another bus or of the
//! machine's own mods is seen through it.

use super::Entry;
use super::identity::{self, VehicleManifest};
use super::pieces;
use super::store::Store;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

struct Vehicles {
    store: Store,
    /// `vehicles/` beside the store: one `<fp>.json` per bus.
    dir: PathBuf,
    /// By fingerprint, in the order they came (the oldest first).
    manifests: Vec<(String, VehicleManifest)>,
    /// The size of each kept file by its SHA-256 (what a blob is asked for by).
    sizes: HashMap<String, u64>,
    mounted: HashSet<String>,
    /// Files refused for what they are (`quarantine`), by their content and kind
    /// (`held_key`): why. A bus is kept and drawn without them (`withhold`).
    withheld: HashMap<String, String>,
    /// By fingerprint: the files a kept bus is without (`<fp>.withheld.json` beside its list).
    withheld_of: HashMap<String, Vec<Withheld>>,
    /// The admins' words on the buses (`approval`).
    words: approval::Words,
    /// Files players sent of buses not kept yet (`waiting`).
    loose: waiting::Loose,
}

/// A file a bus is kept and drawn without: its path in the bus's list, and why it was refused
/// (`quarantine`). One bad font costs a bus its destination sign, not the whole bus; the file
/// itself reaches nobody.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Withheld {
    pub path: String,
    pub why: String,
}

/// The files a host's list says its bus is without (the `withheld` beside the list in the
/// answer to `MANIFEST`; a host before them says none).
#[derive(Default, serde::Deserialize)]
struct HeldBack {
    #[serde(default)]
    withheld: Vec<Withheld>,
}

/// The buses kept here, and what goes with keeping them: the files served last, the buses on
/// their way, the hashes of this machine's own files, the files to pack at their smallest
/// and the files the uploads under way hold. The game has one (`buses`, behind this module's
/// functions); a test of the store alone makes its own.
pub(in crate::mods) struct Buses {
    /// None before the store is opened (`open`).
    kept: Mutex<Option<Vehicles>>,
    /// The files served last, unsealed (`served`): a file asked for piece by piece is opened
    /// once, not once a piece. At most `SERVED_BYTES` of them, each with when it was last
    /// asked for (`forget_served`).
    served_last: Mutex<VecDeque<(String, Arc<Vec<u8>>, std::time::Instant)>>,
    /// One file is opened at a time to be served (`served`).
    opening: Mutex<()>,
    /// One file at a time is put together from its pieces (`finish`).
    finishing: Mutex<()>,
    /// A bus has been kept (`commit`): a count, and the waiters on it.
    arrived: (Mutex<u64>, Condvar),
    /// The fingerprints the session's players announce now (`announce`); None before the first.
    announced: Mutex<Option<HashSet<String>>>,
    /// Buses their players' games do not send (`staying`), and since when that is known.
    staying: Mutex<HashMap<String, std::time::Instant>>,
    /// One offer at a time is compared with this machine's own files (`adopt_local`).
    adopting: Mutex<()>,
    /// Hashes of this machine's own files (`local_sha`).
    local_shas: Mutex<LocalShas>,
    /// The files to pack at their smallest (`recompress_later`).
    recompressing: Mutex<recompress::Recompressing>,
    /// How long a bus nobody has used is kept (`keep_for_days`).
    keep: Mutex<std::time::Duration>,
    /// Files an upload under way holds (by SHA-256, how many uploads): a collection passes
    /// them by (`lease`).
    leases: Mutex<HashMap<String, u32>>,
    /// The buses the store was opened with are not checked yet (`purge_kept_back`): set before
    /// an opened store is seen, cleared once the check removed what it keeps back. Nothing
    /// kept is served meanwhile (`vetted`).
    unvetted: AtomicBool,
    /// The check is under way (one at a time).
    vetting: AtomicBool,
    /// Files whose pieces, put together, were another file (`pieces_of`).
    mixed: Mutex<HashSet<String>>,
    /// When the files of buses never finished were last looked through (`tidy_unused`).
    tidied: Mutex<Option<std::time::Instant>>,
    /// A bus goes to others only with an admin's word (`approval`): always, but in the tests of
    /// how files travel.
    approval: AtomicBool,
}

impl Default for Buses {
    fn default() -> Self {
        Buses {
            kept: Mutex::default(),
            served_last: Mutex::default(),
            opening: Mutex::default(),
            finishing: Mutex::default(),
            arrived: Default::default(),
            announced: Mutex::default(),
            staying: Mutex::default(),
            adopting: Mutex::default(),
            local_shas: Mutex::default(),
            recompressing: Mutex::default(),
            keep: Mutex::new(KEEP),
            leases: Mutex::default(),
            unvetted: AtomicBool::new(false),
            vetting: AtomicBool::new(false),
            mixed: Mutex::default(),
            tidied: Mutex::default(),
            approval: AtomicBool::new(!cfg!(test)),
        }
    }
}

static BUSES: std::sync::LazyLock<Buses> = std::sync::LazyLock::new(Buses::default);

/// The game's own `Buses`.
pub(in crate::mods) fn buses() -> &'static Buses {
    &BUSES
}

impl Buses {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Vehicles>> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Where the buses are mounted (no folder on the disk).
fn mounts() -> Option<PathBuf> {
    super::sandbox_base().map(|b| b.with_file_name("lan-vehicles"))
}

/// The kept bus `path` is a file of (it lies in that bus's mount): the bus's fingerprint,
/// and the file as the bus's list names it.
pub(crate) fn mounted(path: &Path) -> Option<(String, String)> {
    let rel = path
        .strip_prefix(mounts()?)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    let (fp, file) = rel.split_once('/')?;
    omsi_net::is_fingerprint(fp).then(|| (fp.to_string(), file.to_string()))
}

mod approval;
mod kept;
mod local_files;
mod recompress;
mod room;
mod staying;
mod viewer;
mod waiting;

// (each part's items, as reachable as they were when this was one file)
#[cfg(test)]
pub(in crate::mods) use approval::ask_for_test;
pub(in crate::mods) use approval::{came, file_may_go, may_go, word_on};
pub use approval::{decide, mods};
pub(crate) use kept::*;
pub(in crate::mods) use local_files::*;
pub(in crate::mods) use recompress::*;
pub use room::*;
pub(in crate::mods) use staying::{stays_away, stays_with_player};
pub use viewer::SharedFonts;
pub(crate) use viewer::*;
pub(in crate::mods) use waiting::{place_for, tidy_unused};

/// What the player's Retry bus sync started (#4386).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retried {
    /// Other players' buses that could not be had, asked for again.
    pub downloads: usize,
    /// Our own bus is offered to the host again (or is on its way to it already).
    pub upload: bool,
}

/// The Online menu's Retry bus sync (#4386): the other players' buses that could not be had
/// are asked for again, going on with the pieces already here, and our own bus is offered to
/// the host again. Nothing under way is started twice; the session goes on.
pub fn retry_sync() -> Retried {
    Retried {
        downloads: retry_failed(),
        upload: crate::mods::upload::retry_upload(),
    }
}

/// The files a server keeps of what it served last: how many, and their bytes (its memory
/// report, `kept::served`).
pub fn served_files_held() -> (usize, usize) {
    kept::served_held()
}

#[cfg(test)]
pub(super) fn open_for_test(dir: &Path) {
    buses().open_in(dir).unwrap();
    // (a test's store is as the current version keeps it: checked)
    buses().unvetted.store(false, Ordering::SeqCst);
}

/// The store opened as an upgraded server opens it: what it kept before is not checked yet.
#[cfg(test)]
pub(super) fn open_unvetted_for_test(dir: &Path) {
    buses().open_in(dir).unwrap();
}

/// The tests that open the game's own store (`buses`, one per process) take turns; a test of
/// the store alone makes its own `Buses` and takes no turn.
#[cfg(test)]
pub(super) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests;

/// A stock bus of an OMSI 2 installation (`OMSI_ROOT`), kept and mounted as a fetched bus is:
/// loading it reads nothing but its own files, its textures are found among them, and its
/// displays' fonts too.
#[cfg(test)]
mod mounted_stock_bus;
