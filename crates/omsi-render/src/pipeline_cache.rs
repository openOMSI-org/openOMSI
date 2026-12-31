//! The driver's compiled pipelines kept between runs (`~/.openomsi/cache/pipelines-*.bin`).
//!
//! Vulkan, OpenGL (including ANGLE) and supported Direct3D 12 adapters expose
//! `PIPELINE_CACHE` through the wgpu fork. DX12 retains compiled FXC/DXC shaders
//! and native PSO blobs; other backends retain their existing driver cache behavior.
//! Metal uses its own system caches. Data from another driver or GPU is refused by wgpu
//! (`fallback`), so a driver update only costs one slow start. OMSI_NO_PIPELINE_CACHE=1 leaves it
//! out.
//!
//! A driver never takes a pipeline out of its cache, and all of it stays in memory: `start_over`
//! drops the file once it holds the shaders of too many versions of the game.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

struct Slot {
    device: wgpu::Device,
    cache: wgpu::PipelineCache,
    path: PathBuf,
    /// When the cache was last written (or opened): see `get`.
    written: Instant,
    checkpoint: Duration,
    /// Digest of what the file holds, as read at `open` or as last written by this run. `save`
    /// writes when the driver's data differs from it - not when only its size does, which says
    /// nothing: a recompiled pipeline can change a blob and leave its length alone.
    on_disk: Arc<Mutex<Option<u64>>>,
}

/// One write of a cache to its file, made without holding `SLOTS`.
struct Write {
    cache: wgpu::PipelineCache,
    path: PathBuf,
    on_disk: Arc<Mutex<Option<u64>>>,
    /// The other slot's cache, when it shares the file.
    other: Option<wgpu::PipelineCache>,
}

/// How often the cache is written while pipelines are being made (see `get`).
const CHECKPOINT: Duration = Duration::from_secs(2);
/// The same once the renderer stands: the later sets are made beside the running game, and each
/// write is the whole cache, tens of MB.
const LATER_CHECKPOINT: Duration = Duration::from_secs(15);

/// The cache of the device last opened (one game renderer at a time; a device opened again after
/// a fallback, or a second renderer, replaces it - the other one's pipelines are made without).
/// (Devices compare with their instance since the fork's oo/device-eq: two instances' devices
/// had the same ids, and a test's device took another's cache, "PipelineCache does not exist".)
static SLOTS: Mutex<Slots> = Mutex::new(Slots([None, None]));

/// Held for as long as a write takes, so that `SLOTS`, which each new pipeline needs, is not.
static WRITING: Mutex<()> = Mutex::new(());

/// The window's renderer and one without a window: the phone's launcher keeps its preview while
/// the game is driven, and with one place for both the game's later shaders were never kept.
struct Slots([Option<Slot>; 2]);

impl Slots {
    fn of(&mut self, device: &wgpu::Device) -> Option<usize> {
        self.0
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| &s.device == device))
    }

    /// What to write of `i`'s cache.
    fn write(&mut self, i: usize) -> Option<Write> {
        let other = self.0[1 - i]
            .as_ref()
            .map(|o| (o.path.clone(), o.cache.clone()));
        let s = self.0[i].as_mut()?;
        s.written = Instant::now();
        Some(Write {
            cache: s.cache.clone(),
            path: s.path.clone(),
            on_disk: s.on_disk.clone(),
            other: other.filter(|o| o.0 == s.path).map(|o| o.1),
        })
    }
}

/// Whether to ask the device for the feature.
pub(crate) fn wanted(adapter: &wgpu::Adapter) -> wgpu::Features {
    if omsi_cfg::flags::OMSI_NO_PIPELINE_CACHE.is_set() {
        return wgpu::Features::empty();
    }
    adapter.features() & wgpu::Features::PIPELINE_CACHE
}

fn path(info: &wgpu::AdapterInfo, studio: bool) -> Option<PathBuf> {
    let dir = omsi_cfg::folders::cache_dir()?;
    let mut name = file_name(info.backend, info.vendor, info.device);
    if studio {
        // (the game's file grows past 100 MB: too much to read for the preview's few shaders)
        name.insert_str(0, "preview-");
    }
    dir.is_absolute().then(|| dir.join(name))
}

// (one file per GPU: a laptop's two GPUs would throw each other's data away)
fn file_name(backend: wgpu::Backend, vendor: u32, device: u32) -> String {
    format!(
        "pipelines-{}-{vendor:04x}-{device:04x}.bin",
        format!("{backend:?}").to_lowercase()
    )
}

/// How many versions of the game's shaders one file holds before it starts over. An update often
/// leaves most of them as they were, so the file is not dropped at each one.
const VERSIONS: usize = 3;

/// Whether the cache at `path` starts from nothing for the shaders `version`. The versions it was
/// used with are listed beside it; without a list (as before there was one) nobody knows how many.
fn start_over(path: &Path, version: u64) -> bool {
    let list = path.with_extension("versions");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // (a list that cannot be written would have the file dropped at every start)
    let writable = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&list);
    if let Err(e) = writable {
        log::warn!("pipeline cache: {}: {e}", list.display());
        return false;
    }
    let version = format!("{version:016x}");
    let seen = std::fs::read_to_string(&list).unwrap_or_default();
    let mut seen: Vec<&str> = seen.lines().collect();
    if seen.contains(&version.as_str()) {
        return false;
    }
    let over = seen.is_empty() || seen.len() >= VERSIONS;
    if over {
        // (first the file: a list without it is right, the file with a shorter list is not)
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                log::warn!("pipeline cache: {} stays: {e}", path.display());
                return false;
            }
            _ => seen.clear(),
        }
    }
    seen.push(&version);
    if let Err(e) = std::fs::write(&list, seen.join("\n")) {
        log::warn!("pipeline cache: {}: {e}", list.display());
    }
    over
}

/// The version of the large shaders this game is built with.
fn shaders_version() -> u64 {
    let mut h = DefaultHasher::new();
    let cab = include_str!("shaders/scene/10_dashboard.wgsl");
    (crate::shaders::SCENE, crate::shaders::ENHANCED, cab).hash(&mut h);
    h.finish()
}

/// Open the cache of a device made with [`wanted`]'s feature, from last run's file.
pub(crate) fn open(device: &wgpu::Device, info: &wgpu::AdapterInfo, window: bool, studio: bool) {
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    let slot = &mut slots.0[usize::from(!window)];
    *slot = None;
    if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        return;
    }
    let Some(path) = path(info, studio) else {
        return;
    };
    if start_over(&path, shaders_version()) {
        log::info!("pipeline cache: started over, the shaders of older versions are dropped");
    }
    // (a cache is a few MB; anything far bigger is not ours)
    let data = std::fs::metadata(&path)
        .ok()
        .filter(|m| m.len() < 256 << 20)
        .and_then(|_| std::fs::read(&path).ok());
    // SAFETY: the data was written by `save` from `get_data` of a cache of this backend; wgpu
    // checks its header against the adapter and driver and starts empty on a mismatch
    // (`fallback`), and a file cut short fails the same check.
    let cache = unsafe {
        device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
            label: Some("omsi pipelines"),
            data: data.as_deref(),
            fallback: true,
        })
    };
    log::info!(
        "pipeline cache: {} ({})",
        path.display(),
        match &data {
            Some(d) => format!("{} KB from the last run", d.len() / 1024),
            None => "new".into(),
        }
    );
    remove_stale_temporaries(&path);
    let on_disk = Arc::new(Mutex::new(data.as_deref().map(digest)));
    *slot = Some(Slot {
        device: device.clone(),
        cache,
        path,
        written: Instant::now(),
        checkpoint: CHECKPOINT,
        on_disk,
    });
}

/// The cache to build `device`'s pipelines with, if it has one. While they are being made it
/// is also written to its file every couple of seconds: a phone's first start compiles for
/// half a minute and more, and when Android ended the app meanwhile (a start that seemed to
/// hang, #1708) nothing of it was kept - the cache was written only once every pipeline was
/// there, and each start began from nothing again.
pub(crate) fn get(device: &wgpu::Device) -> Option<wgpu::PipelineCache> {
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    let i = slots.of(device)?;
    let s = slots.0[i].as_ref()?;
    let cache = s.cache.clone();
    if s.written.elapsed() >= s.checkpoint && WRITING.try_lock().is_ok() {
        let write = slots.write(i);
        drop(slots);
        // (the drawing thread asks as well, for the first rain's pipelines)
        let thread = std::thread::Builder::new().name("pipeline cache".into());
        if let Err(e) = thread.spawn(move || write.map(Write::run)) {
            log::warn!("pipeline cache: no thread to write it: {e}");
        }
    }
    Some(cache)
}

/// Write the cache to its file (after the pipelines were made, and at the end of the game, for
/// the ones made later: puddles, Enhanced+). Nothing happens without a cache.
pub fn save() {
    let writes = {
        let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        for s in slots.0.iter_mut().flatten() {
            s.checkpoint = LATER_CHECKPOINT;
        }
        [slots.write(0), slots.write(1)]
    };
    writes.into_iter().flatten().for_each(Write::run);
}

impl Write {
    fn run(self) {
        let _one_at_a_time = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let other = self.other.as_ref().and_then(|o| o.get_data());
        self.unless_smaller_than(other.map_or(0, |d| d.len()));
    }

    /// Write the cache, unless the other one, which shares its file, holds more (`other` bytes).
    fn unless_smaller_than(&self, other: usize) {
        let mut on_disk = self.on_disk.lock().unwrap_or_else(|e| e.into_inner());
        let Some(data) = self.cache.get_data() else {
            return;
        };
        if data.is_empty() || data.len() < other {
            return;
        }
        match write_if_changed(&self.path, &data, &mut on_disk) {
            Ok(true) => log::info!("pipeline cache saved: {} KB", data.len() / 1024),
            Ok(false) => {}
            Err(e) => log::warn!("pipeline cache not saved to {}: {e}", self.path.display()),
        }
    }
}

fn digest(data: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

/// Put `data` in `path` unless the file already holds it (`on_disk`, the digest of what it held
/// when last seen by this run, and its length - a file deleted or cut meanwhile is written
/// again). Returns whether it was written.
fn write_if_changed(path: &Path, data: &[u8], on_disk: &mut Option<u64>) -> std::io::Result<bool> {
    let sum = digest(data);
    if *on_disk == Some(sum) && std::fs::metadata(path).is_ok_and(|m| m.len() == data.len() as u64)
    {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // written beside and renamed over: a game ended mid-write leaves the old file whole. The
    // temporary is this process's own: two games started together (or a second launcher
    // window) would otherwise write into the same file and rename a mixture of both.
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let done = std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done?;
    *on_disk = Some(sum);
    Ok(true)
}

/// A game killed while it wrote (Android does that) leaves its temporary file, which no later
/// run - with another process id - would ever overwrite. Those a while old are removed; a
/// younger one may be another game's, writing right now.
fn remove_stale_temporaries(path: &Path) {
    const OLD: Duration = Duration::from_secs(3600);
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().and_then(|s| s.to_str())) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        // (the dot after the stem: a device id has no fixed width, "…-4305" begins "…-43050a01")
        if !(name
            .strip_prefix(stem)
            .is_some_and(|rest| rest.starts_with('.'))
            && name.ends_with(".tmp"))
        {
            continue;
        }
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
            SystemTime::now()
                .duration_since(t)
                .is_ok_and(|age| age >= OLD)
        });
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Forget `device`'s cache (the device is lost or failed to make the renderer).
pub(crate) fn close(device: &wgpu::Device) {
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = slots.of(device) {
        slots.0[i] = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own under the system's temporary one, removed at its end.
    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir()
                .join(format!("omsi-pipeline-cache-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temporaries(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn the_shaders_of_a_few_versions_are_kept_and_then_dropped() {
        let d = Dir::new("versions");
        let file = d.0.join("pipelines-vulkan-0001-0002.bin");
        let kept = |version: u64| {
            std::fs::write(&file, b"pipelines").unwrap();
            let over = start_over(&file, version);
            assert_eq!(over, !file.exists());
            !over
        };
        assert!(!kept(1), "a file from before the list");
        assert!(kept(1) && kept(2) && kept(3), "up to `VERSIONS`");
        assert!(kept(1) && kept(3), "a version seen before");
        assert!(!kept(4));
        assert!(kept(4) && kept(5) && kept(6));
        assert!(!kept(1));
    }

    #[test]
    fn a_list_that_cannot_be_written_leaves_the_file() {
        let d = Dir::new("no-list");
        let file = d.0.join("pipelines-vulkan-0001-0002.bin");
        std::fs::write(&file, b"pipelines").unwrap();
        std::fs::create_dir(file.with_extension("versions")).unwrap();
        assert!(!start_over(&file, 1));
        assert!(file.exists());
    }

    #[test]
    fn the_first_start_ever_makes_the_list() {
        let d = Dir::new("first");
        let file = d.0.join("cache").join("pipelines-vulkan-0001-0002.bin");
        assert!(start_over(&file, 7));
        assert!(!start_over(&file, 7));
    }

    #[test]
    fn a_blob_of_the_same_size_but_other_content_is_written() {
        let d = Dir::new("same-size");
        let file = d.0.join("pipelines-gl-0001-0002.bin");
        let (a, b) = (vec![1u8; 4096], vec![2u8; 4096]);
        let mut on_disk = None;
        assert!(write_if_changed(&file, &a, &mut on_disk).unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), a);
        assert!(
            write_if_changed(&file, &b, &mut on_disk).unwrap(),
            "same length, other bytes: must be written"
        );
        assert_eq!(std::fs::read(&file).unwrap(), b);
        assert!(temporaries(&d.0).is_empty());
    }

    #[test]
    fn the_same_content_is_not_written_again() {
        let d = Dir::new("unchanged");
        let file = d.0.join("pipelines-gl-0001-0002.bin");
        let data = vec![7u8; 1000];
        let mut on_disk = None;
        assert!(write_if_changed(&file, &data, &mut on_disk).unwrap());
        assert!(!write_if_changed(&file, &data, &mut on_disk).unwrap());
        // what `open` read from the last run counts as already on disk
        let mut from_open = Some(digest(&data));
        assert!(!write_if_changed(&file, &data, &mut from_open).unwrap());
    }

    #[test]
    fn a_file_deleted_or_cut_is_written_again() {
        let d = Dir::new("deleted");
        let file = d.0.join("pipelines-gl-0001-0002.bin");
        let data = vec![9u8; 1000];
        let mut on_disk = None;
        write_if_changed(&file, &data, &mut on_disk).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert!(write_if_changed(&file, &data, &mut on_disk).unwrap());
        std::fs::write(&file, &data[..10]).unwrap();
        assert!(write_if_changed(&file, &data, &mut on_disk).unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), data);
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_and_leaves_no_temporary() {
        let d = Dir::new("failed");
        let file = d.0.join("pipelines-gl-0001-0002.bin");
        let old = vec![1u8; 100];
        let mut on_disk = None;
        write_if_changed(&file, &old, &mut on_disk).unwrap();
        let before = on_disk;
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::create_dir_all(tmp.join("inside")).unwrap();
        assert!(write_if_changed(&file, &[5u8; 100], &mut on_disk).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
        assert!(temporaries(&d.0).is_empty());
        assert_eq!(std::fs::read(&file).unwrap(), old);
        assert_eq!(before, on_disk);
    }

    #[test]
    fn the_temporary_belongs_to_the_process() {
        let d = Dir::new("pid");
        let file = d.0.join("pipelines-gl-0001-0002.bin");
        std::fs::create_dir_all(file.with_extension("tmp").join("reserved")).unwrap();
        // a temporary of another process is left alone by a write
        let other = d.0.join("pipelines-gl-0001-0002.1.tmp");
        std::fs::write(&other, b"someone else's").unwrap();
        write_if_changed(&file, &[3u8; 10], &mut None).unwrap();
        assert_eq!(std::fs::read(&other).unwrap(), b"someone else's");
    }

    #[test]
    fn only_old_temporaries_of_the_cache_are_removed() {
        let d = Dir::new("stale");
        let file = d.0.join("pipelines-gl-0001-0002.bin");
        let old_time = SystemTime::now() - Duration::from_secs(2 * 3600);
        let make = |name: &str, old: bool| {
            let f = std::fs::File::create(d.0.join(name)).unwrap();
            if old {
                f.set_modified(old_time).unwrap();
            }
        };
        make("pipelines-gl-0001-0002.4242.tmp", true); // dead process
        make("pipelines-gl-0001-0002.tmp", true); // the name this file used to be written with
        make("pipelines-gl-0001-0002.77.tmp", false); // maybe a game writing right now
        make("pipelines-vulkan-0001-0002.5.tmp", true); // another backend's cache
        make("pipelines-gl-0001-00020a01.5.tmp", true); // another GPU whose id begins like this one's
        make("pipelines-gl-0001-0002.bin", true); // the cache itself
        remove_stale_temporaries(&file);
        assert_eq!(
            temporaries(&d.0),
            [
                "pipelines-gl-0001-0002.77.tmp",
                "pipelines-gl-0001-00020a01.5.tmp",
                "pipelines-vulkan-0001-0002.5.tmp"
            ]
        );
        assert!(file.exists());
    }

    /// Skipped on an adapter without the feature.
    #[test]
    fn the_preview_and_the_game_keep_a_cache_each() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        if super::wanted(&adapter).is_empty() {
            return;
        }
        let dir = Dir::new("two-devices");
        let path = dir.0.join("p.bin");
        let slot = || {
            let (device, _) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: super::wanted(&adapter),
                ..Default::default()
            }))
            .expect("device");
            // SAFETY: no data
            let cache = unsafe {
                device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                    label: None,
                    data: None,
                    fallback: true,
                })
            };
            Slot {
                device,
                cache,
                path: path.clone(),
                written: Instant::now(),
                checkpoint: CHECKPOINT,
                on_disk: Default::default(),
            }
        };
        let (game, preview) = (slot(), slot());
        let (a, b) = (game.device.clone(), preview.device.clone());
        let mut slots = Slots([Some(game), Some(preview)]);
        assert_eq!((slots.of(&a), slots.of(&b)), (Some(0), Some(1)));
        slots.write(1).unwrap().unless_smaller_than(usize::MAX);
        assert!(!path.exists(), "the fuller cache of the other stays");
    }

    #[test]
    fn a_pipeline_does_not_wait_for_the_file_to_be_written() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        let (device, _) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let saving = std::thread::spawn(save);
        std::thread::sleep(Duration::from_millis(200));
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(get(&device).is_some()));
        let asked = receive.recv_timeout(Duration::from_secs(10));
        drop(writing);
        saving.join().unwrap();
        assert_eq!(asked, Ok(false));
    }

    #[test]
    fn file_names_backend_and_gpu() {
        assert_eq!(
            super::file_name(wgpu::Backend::Gl, 0x5143, 0x43050a01),
            "pipelines-gl-5143-43050a01.bin"
        );
        assert_eq!(
            super::file_name(wgpu::Backend::Vulkan, 0x10de, 0x2684),
            "pipelines-vulkan-10de-2684.bin"
        );
    }
}
