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
/// A paint the bus did not have is looked for again after this long: it may have been installed.
const LOOK_AGAIN: Duration = Duration::from_secs(120);

/// The parts coupled behind a bus, each with whether it is turned round.
type Rear = Vec<(Arc<VehicleType>, bool)>;

/// A paint of a bus, by its place in the bus's list (None: the bus as it is without one).
type Paint = Option<usize>;

enum State {
    Reading,
    Ready(Bus),
    Failed(String, Instant),
}

struct Bus {
    ty: Arc<VehicleType>,
    rear: Rear,
    /// What reading it read (`mods::vehicles::audit`).
    reads: Vec<PathBuf>,
    /// When it was last asked for.
    at: Instant,
    /// The paints read ahead, and when each was last asked for; None while it is being read.
    paints: HashMap<Paint, Option<Instant>>,
    /// When its paints were last listed; None while they are again.
    listed: Option<Instant>,
}

/// What a paint still needs before the bus is drawn in it.
enum Ahead {
    Done,
    Reading,
    ToRead,
    /// The bus has no such paint, or had none when it was read.
    ToLookFor,
}

impl Bus {
    fn ahead(&self, name: &str, paint: Paint) -> Ahead {
        // (a bus fetched by its content has the paints it came with)
        if paint.is_none()
            && !name.is_empty()
            && crate::mods::vehicles::mounted(&self.ty.def.path).is_none()
        {
            match self.listed {
                None => return Ahead::Reading,
                Some(at) if at.elapsed() >= LOOK_AGAIN => return Ahead::ToLookFor,
                Some(_) => {}
            }
        }
        match self.paints.get(&paint) {
            Some(None) => Ahead::Reading,
            Some(Some(at)) if at.elapsed() < KEEP => Ahead::Done,
            _ if !has_prefetcher() => Ahead::Done,
            _ => Ahead::ToRead,
        }
    }
}

/// By the bus file: one bus, however many paints of it are driven.
static BUSES: Mutex<Option<HashMap<PathBuf, State>>> = Mutex::new(None);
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
    let a_turn = || READING.load(Ordering::Acquire) < AT_ONCE;
    match BUSES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(path))
    {
        Some(State::Reading) => false,
        Some(State::Ready(bus)) => match bus.ahead(paint, paint_of(&bus.ty, paint)) {
            Ahead::Done => true,
            Ahead::Reading => false,
            Ahead::ToRead | Ahead::ToLookFor => a_turn(),
        },
        Some(State::Failed(..)) => true,
        None => a_turn(),
    }
}

/// The count of buses that became ready (see `READY`).
pub fn generation() -> u64 {
    READY.load(Ordering::Acquire)
}

/// The bus `path` (under the game's `root`) in `paint`: read already, or started now.
pub fn get(root: &Path, path: &Path, paint: &str) -> Got {
    let mut g = BUSES.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    let_go_of_unused(map);
    match map.get_mut(path) {
        Some(State::Ready(bus)) => {
            bus.at = Instant::now();
            let scheme = paint_of(&bus.ty, paint);
            let a_turn = READING.load(Ordering::Acquire) < AT_ONCE;
            match bus.ahead(paint, scheme) {
                Ahead::Done => {
                    bus.paints.insert(scheme, Some(Instant::now()));
                    return Got::Ready(bus.ty.clone(), bus.reads.clone());
                }
                Ahead::ToRead if a_turn => {
                    if !read_another_paint(path, bus, scheme) {
                        return Got::Ready(bus.ty.clone(), bus.reads.clone());
                    }
                }
                Ahead::ToLookFor if a_turn => {
                    if !look_for_paint(root, path, bus, paint) {
                        return Got::Ready(bus.ty.clone(), bus.reads.clone());
                    }
                }
                _ => {}
            }
            return Got::Reading;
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
    map.insert(path.to_path_buf(), State::Reading);
    drop(g);
    let (root_buf, key, paint_s) = (root.to_path_buf(), path.to_path_buf(), paint.to_string());
    let spawned = std::thread::Builder::new()
        .name("remote-bus".into())
        .spawn(move || {
            let state = read(&root_buf, &key, &paint_s);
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
                path.to_path_buf(),
                State::Failed(format!("no thread: {e}"), Instant::now()),
            );
    }
    Got::Reading
}

/// Which of the bus's paints is called `name`.
fn paint_of(ty: &VehicleType, name: &str) -> Paint {
    (!name.is_empty())
        .then(|| {
            ty.paint_schemes
                .iter()
                .position(|s| s.name.eq_ignore_ascii_case(name))
        })
        .flatten()
}

/// A bus that is here read ahead in another of its paints, on a thread. False without one.
fn read_another_paint(path: &Path, bus: &mut Bus, paint: Paint) -> bool {
    let (path, ty, rear) = (path.to_path_buf(), bus.ty.clone(), bus.rear.clone());
    READING.fetch_add(1, Ordering::AcqRel);
    let spawned = std::thread::Builder::new()
        .name("remote-paint".into())
        .spawn(move || {
            read_ahead(&ty, &rear, paint);
            let mut g = BUSES.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(State::Ready(bus)) = g.as_mut().and_then(|m| m.get_mut(&path)) {
                bus.paints.insert(paint, Some(Instant::now()));
            }
            drop(g);
            READING.fetch_sub(1, Ordering::AcqRel);
            READY.fetch_add(1, Ordering::AcqRel);
        });
    if spawned.is_err() {
        READING.fetch_sub(1, Ordering::AcqRel);
        return false;
    }
    bus.paints.insert(paint, None);
    true
}

/// The bus read again for a paint it did not have, on a thread: it takes the place of the one
/// that is here only if it has it. False without a thread.
fn look_for_paint(root: &Path, path: &Path, bus: &mut Bus, name: &str) -> bool {
    let (root, path, name) = (root.to_path_buf(), path.to_path_buf(), name.to_string());
    READING.fetch_add(1, Ordering::AcqRel);
    let spawned = std::thread::Builder::new()
        .name("remote-paint".into())
        .spawn(move || {
            let again = read(&root, &path, &name);
            let found = matches!(&again, State::Ready(new) if paint_of(&new.ty, &name).is_some());
            let mut g = BUSES.lock().unwrap_or_else(|e| e.into_inner());
            let map = g.get_or_insert_with(HashMap::new);
            let spare = if found {
                map.insert(path, again)
            } else {
                if let Some(State::Ready(bus)) = map.get_mut(&path) {
                    let now = Some(Instant::now());
                    bus.listed = now;
                    // (what was read ahead is the bus without a paint)
                    bus.paints.insert(None, now);
                }
                Some(again)
            };
            drop(g);
            // (freeing a bus takes a while, and the frame waits for the lock)
            drop(spare);
            READING.fetch_sub(1, Ordering::AcqRel);
            READY.fetch_add(1, Ordering::AcqRel);
        });
    if spawned.is_err() {
        READING.fetch_sub(1, Ordering::AcqRel);
        return false;
    }
    bus.listed = None;
    true
}

/// The rear sections read with the bus `ty`; None for a bus that was not read here.
pub fn rear_of(ty: &Arc<VehicleType>) -> Option<Rear> {
    let buses = BUSES.lock().unwrap_or_else(|e| e.into_inner());
    buses.as_ref()?.values().find_map(|s| match s {
        State::Ready(bus) if Arc::ptr_eq(&bus.ty, ty) => Some(bus.rear.clone()),
        _ => None,
    })
}

/// The buses nobody drives any more go; one that failed is tried again.
fn let_go_of_unused(map: &mut HashMap<PathBuf, State>) -> usize {
    let before = map.len();
    map.retain(|_, s| match s {
        State::Ready(bus) => Arc::strong_count(&bus.ty) > 1 || bus.at.elapsed() < KEEP,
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
    let scheme = paint_of(&ty, paint);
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
    read_ahead(&ty, &rear, scheme);
    log::info!(
        "LAN: {} read off the frame in {:.0} ms, its paint in {:.0} ms",
        path.file_name().unwrap_or_default().to_string_lossy(),
        (t1 - t0).as_secs_f64() * 1000.0,
        t1.elapsed().as_secs_f64() * 1000.0
    );
    let now = Instant::now();
    State::Ready(Bus {
        ty,
        rear,
        reads,
        at: now,
        paints: HashMap::from([(scheme, Some(now))]),
        listed: Some(now),
    })
}

/// The bus's pictures and meshes in `paint` put on the GPU.
fn read_ahead(ty: &VehicleType, rear: &Rear, paint: Paint) {
    let prefetcher = PREFETCHER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(p) = prefetcher {
        // (a picture that would stop the reader leaves it to the frame's upload, as before)
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            p(ty, paint);
            for (part, _) in rear {
                p(part, paint.filter(|i| *i < part.paint_schemes.len()));
            }
        }));
    }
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

    /// One bus in several paints is read once: each paint it has is read ahead, and a name it
    /// does not have is the bus as it is.
    #[test]
    fn a_bus_is_read_once_for_all_its_paints() {
        let root =
            std::env::temp_dir().join(format!("openomsi-remote-paints-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paints = root.join("Vehicles/Painted/Texture/Paints");
        std::fs::create_dir_all(&paints).unwrap();
        let bus = root.join("Vehicles/Painted/painted.bus");
        std::fs::write(&bus, "[model]\nnone.cfg\n").unwrap();
        let model = "[CTC]\nPaint\nTexture\\Paints\n0\n";
        std::fs::write(bus.with_file_name("none.cfg"), model).unwrap();
        for name in ["Red", "Blue"] {
            let item = format!("[item]\n{name}\nbody.bmp\n{name}.bmp\n");
            std::fs::write(paints.join(format!("{name}.cti")), item).unwrap();
        }
        static AHEAD: Mutex<Vec<Paint>> = Mutex::new(Vec::new());
        let of = bus.clone();
        let _lent = lend_prefetcher(Arc::new(move |ty, paint| {
            if ty.def.path == of {
                AHEAD.lock().unwrap().push(paint);
            }
        }));
        let t0 = Instant::now();
        let drawn = |paint: &str| loop {
            match get(&root, &bus, paint) {
                Got::Ready(ty, _) => break ty,
                Got::Failed(why) => panic!("{why}"),
                Got::Reading => assert!(t0.elapsed() < Duration::from_secs(20), "{paint}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let red = drawn("red");
        assert_eq!(red.paint_schemes.len(), 2);
        let blue = drawn("Blue");
        assert!(due(&bus, "blue"));
        assert!(Arc::ptr_eq(&red, &blue));
        for n in 0..20 {
            assert!(Arc::ptr_eq(&red, &drawn(&format!("no such paint {n}"))));
        }
        drawn("RED");
        let [red_at, blue_at] = ["red", "blue"].map(|p| paint_of(&red, p));
        assert!(red_at.is_some() && blue_at.is_some() && red_at != blue_at);
        assert_eq!(*AHEAD.lock().unwrap(), [red_at, blue_at, None]);
        let buses = BUSES.lock().unwrap();
        let kept = buses.as_ref().unwrap().keys().filter(|p| **p == bus);
        assert_eq!(kept.count(), 1);
        drop(buses);
        // a paint installed since is found; one that is still missing leaves the bus as it is
        let long_ago = || {
            let mut buses = BUSES.lock().unwrap();
            if let Some(State::Ready(b)) = buses.as_mut().unwrap().get_mut(&bus) {
                b.listed = Instant::now().checked_sub(LOOK_AGAIN);
            }
        };
        long_ago();
        assert!(Arc::ptr_eq(&red, &drawn("Green")));
        let item = "[item]\nGreen\nbody.bmp\nGreen.bmp\n";
        std::fs::write(paints.join("Green.cti"), item).unwrap();
        long_ago();
        let green = drawn("Green");
        assert!(paint_of(&green, "green").is_some());
        assert!(Arc::ptr_eq(&green, &drawn("Red")));
        let _ = std::fs::remove_dir_all(&root);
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
