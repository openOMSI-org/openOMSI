//! The host's list of its session's files (`collect`) as the player's `upload::sharing` has it
//! now, not as it was when the session was opened: turned off while hosting, the next `LIST`
//! has nothing of the host's bus, and a file of a list a player fetched before is served only
//! if the list without the bus has it too.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// One list of the host's files and where each is read from (`collect`).
pub(super) type Listed = Arc<(Manifest, Vec<PathBuf>)>;

/// The files of one list, to look a file up in: one per list, shared by every connection.
pub(super) type Index = Arc<HashSet<PathBuf>>;

type Make = dyn Fn(bool) -> (Manifest, Vec<PathBuf>) + Send + Sync;
type Choice = dyn Fn() -> bool + Send + Sync;

/// The host's lists: one with its bus, one without, each made once when it is first wanted.
pub(super) struct Listing {
    /// Makes the list, with the host's bus or without it.
    make: Option<Box<Make>>,
    /// The session has a bus of the host's to list at all.
    has_bus: bool,
    /// The player's choice (`upload::sharing`).
    sharing: Box<Choice>,
    lists: Mutex<[Option<Listed>; 2]>,
    making: [AtomicBool; 2],
    /// Each list's files to look up (`serves`), gathered once, when a connection whose list was
    /// the other one first needs it - not once per connection: a map of 400 000 files and 160
    /// players would hold 160 copies.
    indexes: Mutex<[Option<Index>; 2]>,
}

/// How long a request waits for a list being made (a big map takes a while to hash).
const WAIT: Duration = Duration::from_secs(600);

impl Listing {
    pub(super) fn new(
        has_bus: bool,
        make: impl Fn(bool) -> (Manifest, Vec<PathBuf>) + Send + Sync + 'static,
    ) -> Arc<Listing> {
        Self::with_choice(has_bus, make, upload::sharing)
    }

    fn with_choice(
        has_bus: bool,
        make: impl Fn(bool) -> (Manifest, Vec<PathBuf>) + Send + Sync + 'static,
        sharing: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Arc<Listing> {
        Arc::new(Listing {
            make: Some(Box::new(make)),
            has_bus,
            sharing: Box::new(sharing),
            lists: Mutex::default(),
            making: Default::default(),
            indexes: Mutex::default(),
        })
    }

    /// One list whatever the player's choice (a test's host, a dedicated server's list).
    #[cfg(test)]
    pub(super) fn fixed(list: (Manifest, Vec<PathBuf>)) -> Arc<Listing> {
        Arc::new(Listing {
            make: None,
            has_bus: false,
            sharing: Box::new(|| false),
            lists: Mutex::new([Some(Arc::new(list)), None]),
            making: Default::default(),
            indexes: Mutex::default(),
        })
    }

    /// Which list the player's choice wants now: 1 with the host's bus, 0 without.
    pub(super) fn slot(&self) -> usize {
        usize::from(self.has_bus && (self.sharing)())
    }

    /// The list the player's choice wants now, with its `slot`, if it is made; its making
    /// started if not.
    pub(super) fn current(self: &Arc<Self>) -> Option<(usize, Listed)> {
        let k = self.slot();
        if let Some(l) = self.lists.lock().unwrap_or_else(|e| e.into_inner())[k].clone() {
            return Some((k, l));
        }
        if self.make.is_some() && !self.making[k].swap(true, Ordering::AcqRel) {
            let me = self.clone();
            let spawned = std::thread::Builder::new()
                .name("lan-mods-list".into())
                .spawn(move || {
                    let made = (me.make.as_ref().expect("a list to make"))(k == 1);
                    me.lists.lock().unwrap_or_else(|e| e.into_inner())[k] = Some(Arc::new(made));
                });
            if spawned.is_err() {
                // (asked for again on the next try)
                self.making[k].store(false, Ordering::Release);
            }
        }
        None
    }

    /// The list the player's choice wants now, with its `slot`, waited for while it is made:
    /// none when the session stopped meanwhile (`Err(false)`) or it took too long (`Err(true)`).
    pub(super) fn wait(self: &Arc<Self>, stopped: &AtomicBool) -> Result<(usize, Listed), bool> {
        let t0 = Instant::now();
        loop {
            if stopped.load(Ordering::Acquire) {
                return Err(false);
            }
            if let Some(l) = self.current() {
                return Ok(l);
            }
            if t0.elapsed() > WAIT {
                return Err(true);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// `wait`, and a list that took too long told to the asker: None, the request is over.
    pub(super) fn wait_or_say(
        self: &Arc<Self>,
        stopped: &AtomicBool,
        out: &mut impl std::io::Write,
    ) -> std::io::Result<Option<(usize, Listed)>> {
        match self.wait(stopped) {
            Ok(l) => Ok(Some(l)),
            Err(late) => {
                if late {
                    writeln!(out, "ERR the host has no list")?;
                }
                Ok(None)
            }
        }
    }

    /// The files of the list made for `slot` to look up, shared: gathered by the first to ask.
    fn index(&self, slot: usize, list: &Listed) -> Index {
        // (gathered under the lock: two connections asking at once gather it once)
        let mut indexes = self.indexes.lock().unwrap_or_else(|e| e.into_inner());
        indexes[slot]
            .get_or_insert_with(|| Arc::new(list.1.iter().cloned().collect()))
            .clone()
    }

    /// May `src`, a file of a list made for `slot`, be served now? Yes while the player's
    /// choice is still that one; otherwise only when the list it wants now has it too (that
    /// list's files looked up in its `index`, which the connection keeps in `now`).
    pub(super) fn serves(
        self: &Arc<Self>,
        slot: usize,
        src: &Path,
        stopped: &AtomicBool,
        now: &mut Option<(usize, Index)>,
    ) -> bool {
        let k = self.slot();
        if k == slot {
            return true;
        }
        if now.as_ref().is_none_or(|(s, _)| *s != k) {
            let Ok((k, list)) = self.wait(stopped) else {
                return false;
            };
            *now = Some((k, self.index(k, &list)));
        }
        // (the choice may have turned back to `slot` while that list was waited for)
        now.as_ref()
            .is_some_and(|(s, files)| *s == slot || files.contains(src))
    }
}

/// One spelling for each place: a name `find_in_roots` leaves out (`x:`, `...`) would make the
/// same folder a new one each time it is named.
pub(super) fn norm(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in omsi_cfg::windows_components(p) {
        if c.trim() == ".." {
            parts.pop();
            continue;
        }
        let c = c.trim_start().trim_end_matches(['.', ' ']);
        if !c.is_empty() {
            parts.push(c);
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(files: &[&str]) -> (Manifest, Vec<PathBuf>) {
        (
            Manifest {
                map: "maps/M/global.cfg".into(),
                bus: "Vehicles/B/b.bus".into(),
                entries: files
                    .iter()
                    .map(|f| Entry {
                        path: f.to_string(),
                        size: 1,
                        sha256: "0".repeat(64),
                    })
                    .collect(),
                allowed_only: true,
            },
            files.iter().map(PathBuf::from).collect(),
        )
    }

    /// Greptile on #4942: turning `upload::sharing` off while hosting withdraws the host's bus -
    /// the list asked for after it has none of it, and a file of the list fetched before is no
    /// longer served; the map's files still are. Turned on again, the bus is listed again.
    #[test]
    fn turning_sharing_off_while_hosting_withdraws_the_bus() {
        let sharing = Arc::new(AtomicBool::new(true));
        let choice = sharing.clone();
        let listing = Listing::with_choice(
            true,
            |with_bus| {
                if with_bus {
                    list(&[
                        "maps/M/tile.map",
                        "Vehicles/B/b.bus",
                        "Vehicles/B/model/m.o3d",
                    ])
                } else {
                    list(&["maps/M/tile.map"])
                }
            },
            move || choice.load(Ordering::SeqCst),
        );
        let stopped = AtomicBool::new(false);
        let (slot, before) = listing.wait(&stopped).unwrap();
        assert_eq!(before.0.entries.len(), 3, "sharing: the bus is listed");
        let mut now = None;
        let bus_file = Path::new("Vehicles/B/model/m.o3d");
        assert!(listing.serves(slot, bus_file, &stopped, &mut now));

        sharing.store(false, Ordering::SeqCst);
        let (_, after) = listing.wait(&stopped).unwrap();
        assert!(
            after
                .0
                .entries
                .iter()
                .all(|e| !e.path.starts_with("Vehicles/")),
            "the next list has nothing of the bus"
        );
        assert!(
            !listing.serves(slot, bus_file, &stopped, &mut now),
            "a bus file of the list fetched before is not served any more"
        );
        assert!(!listing.serves(slot, Path::new("Vehicles/B/b.bus"), &stopped, &mut now));
        assert!(
            listing.serves(slot, Path::new("maps/M/tile.map"), &stopped, &mut now),
            "the map's files still are"
        );

        sharing.store(true, Ordering::SeqCst);
        assert_eq!(listing.wait(&stopped).unwrap().1.0.entries.len(), 3);
        assert!(listing.serves(slot, bus_file, &stopped, &mut now));
    }

    /// Greptile on #4942: after a sharing change every connection looks its files up in the
    /// same index of the list wanted now - one per list, not one copy per connection.
    #[test]
    fn connections_share_one_index_of_a_list() {
        let sharing = Arc::new(AtomicBool::new(true));
        let choice = sharing.clone();
        let made = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = made.clone();
        let listing = Listing::with_choice(
            true,
            move |with_bus| {
                count.fetch_add(1, Ordering::SeqCst);
                if with_bus {
                    list(&["maps/M/tile.map", "Vehicles/B/b.bus"])
                } else {
                    list(&["maps/M/tile.map"])
                }
            },
            move || choice.load(Ordering::SeqCst),
        );
        let stopped = AtomicBool::new(false);
        let (slot, _) = listing.wait(&stopped).unwrap();
        sharing.store(false, Ordering::SeqCst);
        let map = Path::new("maps/M/tile.map");
        let connections: Vec<_> = (0..8)
            .map(|_| {
                let mut now = None;
                assert!(listing.serves(slot, map, &stopped, &mut now));
                assert!(!listing.serves(slot, Path::new("Vehicles/B/b.bus"), &stopped, &mut now));
                now.expect("an index looked up").1
            })
            .collect();
        assert!(
            connections.iter().all(|i| Arc::ptr_eq(i, &connections[0])),
            "every connection holds the same index"
        );
        // (the one the listing keeps, and one handle per connection - no copy)
        assert_eq!(Arc::strong_count(&connections[0]), connections.len() + 1);
        assert_eq!(made.load(Ordering::SeqCst), 2, "each list made once");
    }

    /// A host without a bus of its own (a dedicated server) has one list, whatever the setting.
    #[test]
    fn a_host_without_a_bus_has_one_list() {
        let sharing = Arc::new(AtomicBool::new(true));
        let choice = sharing.clone();
        let listing = Listing::with_choice(
            false,
            |with_bus| {
                assert!(!with_bus, "never listed with a bus it has not");
                list(&["maps/M/tile.map"])
            },
            move || choice.load(Ordering::SeqCst),
        );
        let stopped = AtomicBool::new(false);
        let (slot, _) = listing.wait(&stopped).unwrap();
        sharing.store(false, Ordering::SeqCst);
        assert_eq!(listing.slot(), slot);
        let mut now = None;
        assert!(listing.serves(slot, Path::new("maps/M/tile.map"), &stopped, &mut now));
    }
}
