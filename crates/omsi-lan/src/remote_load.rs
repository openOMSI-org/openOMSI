//! Other players' buses read off the frame. Reading a bus - its configuration, meshes and
//! scripts (`omsi_sim::VehicleType::load`) - and its paint's textures took the thread that
//! draws a good part of a second for a heavy coach: fifteen players coming one after the
//! other were fifteen frozen frames in a row. Here they are read on a thread of their own,
//! two at a time, the paint's textures and meshes put on the GPU there too (`lend_prefetcher`,
//! as the AI fleet's are), while a box of the bus's size stands in for it
//! (`mods::placeholder`); the bus takes the box's place once all of it is here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use omsi_sim::VehicleType;

/// What reads a bus's paint ahead (its textures and meshes, made on the GPU from a worker):
/// the app's renderer lends one (`lend_prefetcher`); without one (a server) nothing is.
pub type Prefetcher = Arc<dyn Fn(&VehicleType, Option<usize>) + Send + Sync>;

static PREFETCHER: Mutex<Option<Prefetcher>> = Mutex::new(None);

/// The renderer's reader of vehicle sets lent for this session: until the guard is dropped
/// (the session's world gone), when it is given back.
pub fn lend_prefetcher(p: Prefetcher) -> Lent {
    *PREFETCHER.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    Lent(())
}

/// The reader of `lend_prefetcher`, lent while this lives.
pub struct Lent(());

impl Drop for Lent {
    fn drop(&mut self) {
        *PREFETCHER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub fn has_prefetcher() -> bool {
    PREFETCHER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
}

/// Buses read at once, at most (each holds its files, and a coach's paints are pictures of
/// tens of MB).
const AT_ONCE: usize = 2;
/// A bus no player drives any more is let go after this long.
const KEEP: Duration = Duration::from_secs(120);
/// One that could not be read is tried again after this long.
pub const RETRY: Duration = Duration::from_secs(60);

/// The parts coupled behind a bus, each with whether it is turned round.
type Rear = Vec<(Arc<VehicleType>, bool)>;

enum State {
    Reading,
    /// The bus, its rear sections, what reading them read (`mods::vehicles::audit`), and when
    /// it was last asked for.
    Ready(Arc<VehicleType>, Rear, Vec<PathBuf>, Instant),
    Failed(String, Instant),
}

/// By (bus file, paint).
static BUSES: Mutex<Option<HashMap<(PathBuf, String), State>>> = Mutex::new(None);
static READING: AtomicUsize = AtomicUsize::new(0);
/// Counts the buses that became ready: a box that waits for one is made again when it changes.
static READY: AtomicU64 = AtomicU64::new(0);

/// Where the bus `path` in `paint` stands.
pub enum Got {
    /// Read: the bus, and what reading it read.
    Ready(Arc<VehicleType>, Vec<PathBuf>),
    /// Being read (or waiting for its turn): a box stands for it meanwhile.
    Reading,
    Failed(String),
}

/// Has a box that stands for the bus `path` in `paint` anything to be made again for: its
/// bus read (or not readable), or its turn to be read come? Every bus done made every box
/// that waited be made again - two dozen buses coming at once were three hundred boxes.
pub fn due(path: &Path, paint: &str) -> bool {
    let key = (path.to_path_buf(), paint.to_ascii_lowercase());
    match BUSES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&key))
    {
        Some(State::Reading) => false,
        Some(_) => true,
        None => READING.load(Ordering::Acquire) < AT_ONCE,
    }
}

/// The count of buses that became ready (see `READY`).
pub fn generation() -> u64 {
    READY.load(Ordering::Acquire)
}

/// The bus `path` (under the game's `root`) in `paint`: read already, or started now.
pub fn get(root: &Path, path: &Path, paint: &str) -> Got {
    let key = (path.to_path_buf(), paint.to_ascii_lowercase());
    let mut g = BUSES.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    let_go_of_unused(map);
    match map.get_mut(&key) {
        Some(State::Ready(ty, _, reads, at)) => {
            *at = Instant::now();
            return Got::Ready(ty.clone(), reads.clone());
        }
        Some(State::Reading) => return Got::Reading,
        Some(State::Failed(why, _)) => return Got::Failed(why.clone()),
        None => {}
    }
    // (its turn comes when one of the others is done)
    if READING.load(Ordering::Acquire) >= AT_ONCE {
        return Got::Reading;
    }
    READING.fetch_add(1, Ordering::AcqRel);
    map.insert(key.clone(), State::Reading);
    drop(g);
    let (root_buf, paint_s) = (root.to_path_buf(), paint.to_string());
    let spawned = std::thread::Builder::new()
        .name("remote-bus".into())
        .spawn(move || {
            let state = read(&root_buf, &key.0, &paint_s);
            BUSES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert_with(HashMap::new)
                .insert(key, state);
            READING.fetch_sub(1, Ordering::AcqRel);
            READY.fetch_add(1, Ordering::AcqRel);
        });
    if let Err(e) = spawned {
        READING.fetch_sub(1, Ordering::AcqRel);
        BUSES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(
                (path.to_path_buf(), paint.to_ascii_lowercase()),
                State::Failed(format!("no thread: {e}"), Instant::now()),
            );
    }
    Got::Reading
}

/// The rear sections read with the bus `ty`; None for a bus that was not read here.
pub fn rear_of(ty: &Arc<VehicleType>) -> Option<Rear> {
    let buses = BUSES.lock().unwrap_or_else(|e| e.into_inner());
    buses.as_ref()?.values().find_map(|s| match s {
        State::Ready(t, rear, ..) if Arc::ptr_eq(t, ty) => Some(rear.clone()),
        _ => None,
    })
}

/// The buses nobody drives any more go; one that failed is tried again.
fn let_go_of_unused(map: &mut HashMap<(PathBuf, String), State>) -> usize {
    let before = map.len();
    map.retain(|_, s| match s {
        State::Ready(ty, _, _, at) => Arc::strong_count(ty) > 1 || at.elapsed() < KEEP,
        State::Failed(_, at) => at.elapsed() < RETRY,
        State::Reading => true,
    });
    before - map.len()
}

/// Let go of the buses nobody drives any more (asked once a minute): `get` did it only
/// when a bus was asked for, so the last players' buses stayed read - meshes and all - for
/// as long as nobody else came.
pub fn let_go() {
    let mut g = BUSES.lock().unwrap_or_else(|e| e.into_inner());
    let gone = g.as_mut().map_or(0, let_go_of_unused);
    if gone > 0 {
        log::info!("LAN: {gone} buses no player drives any more let go");
    }
}

/// How many of the other players' buses are read and held now (a server's memory report).
pub fn held() -> usize {
    BUSES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or(0, |m| m.len())
}

/// Read the bus and its paint (on the bus's own thread).
fn read(root: &Path, path: &Path, paint: &str) -> State {
    let t0 = Instant::now();
    // (what reading it reads: a fetched bus should read nothing but its own files)
    let audit = omsi_cfg::vfs::Audit::begin();
    // (read under a guard: a file that would stop the reader makes the bus a box that says
    // so, not the end of this game)
    let loaded = std::panic::catch_unwind(|| {
        VehicleType::load(root, path).map(|t| {
            let ty = Arc::new(t);
            let rear = omsi_sim::vehicle::load_coupled_types(root, ty.clone());
            (ty, rear)
        })
    })
    .map_err(|_| "its files could not be read".to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));
    let reads = audit.end();
    let (ty, rear) = match loaded {
        Ok(t) => t,
        Err(why) => return State::Failed(why, Instant::now()),
    };
    let t1 = Instant::now();
    let scheme = if paint.is_empty() {
        None
    } else {
        ty.paint_schemes
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(paint))
    };
    if !paint.is_empty() && scheme.is_none() {
        let available: Vec<&str> = ty
            .paint_schemes
            .iter()
            .take(8)
            .map(|s| s.name.as_str())
            .collect();
        log::warn!(
            "LAN: requested repaint {:?} is missing from {} ({} schemes, first available: {:?}); using default paint, check mod fingerprint and download status",
            paint,
            path.display(),
            ty.paint_schemes.len(),
            available
        );
    }
    let prefetcher = PREFETCHER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(p) = prefetcher {
        // (a picture that would stop the reader leaves it to the frame's upload, as before)
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            p(&ty, scheme);
            for (part, _) in &rear {
                p(part, scheme.filter(|i| *i < part.paint_schemes.len()));
            }
        }));
    }
    log::info!(
        "LAN: {} read off the frame in {:.0} ms, its paint in {:.0} ms",
        path.file_name().unwrap_or_default().to_string_lossy(),
        (t1 - t0).as_secs_f64() * 1000.0,
        t1.elapsed().as_secs_f64() * 1000.0
    );
    State::Ready(ty, rear, reads, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_is_read_off_the_frame_and_then_handed_out() {
        // (no such bus: it is read on its thread all the same, and fails there)
        let root =
            std::env::temp_dir().join(format!("openomsi-remote-load-{}", std::process::id()));
        let path = root.join("Vehicles/None/none.bus");
        let before = generation();
        assert!(matches!(get(&root, &path, ""), Got::Reading));
        let t0 = Instant::now();
        while (generation() == before || !due(&path, "")) && t0.elapsed() < Duration::from_secs(10)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(generation() > before, "the box is told the bus is done");
        assert!(due(&path, ""), "and its own bus is the one done");
        assert!(
            matches!(get(&root, &path, ""), Got::Failed(_)),
            "a bus that cannot be read says why"
        );
    }

    #[test]
    fn a_bus_brings_the_rear_section_read_with_it() {
        let root =
            std::env::temp_dir().join(format!("openomsi-remote-rear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (front, rear) = (root.join("front.bus"), root.join("rear.bus"));
        std::fs::write(
            &front,
            "[couple_back]\nrear.bus\nfalse\n[model]\nnone.cfg\n",
        )
        .unwrap();
        std::fs::write(&rear, "[model]\nnone.cfg\n").unwrap();
        std::fs::write(root.join("none.cfg"), "").unwrap();
        let t0 = Instant::now();
        let ty = loop {
            match get(&root, &front, "") {
                Got::Ready(ty, _) => break ty,
                Got::Failed(why) => panic!("{why}"),
                Got::Reading => assert!(t0.elapsed() < Duration::from_secs(10)),
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        std::fs::remove_dir_all(&root).unwrap();
        let parts = rear_of(&ty).expect("read with the bus");
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].0.def.path, rear);
        assert!(!parts[0].1);
    }
}
