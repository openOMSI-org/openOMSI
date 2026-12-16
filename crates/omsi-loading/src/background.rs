//! Loading-only backgrounds. Providers deliver validated decoded images to a bounded mailbox.

mod community;

use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender, TryRecvError},
};
use std::time::{Duration, Instant};

const MAX_FILES: usize = 64;
const MAX_SIDE: u32 = 2048;
const MAX_BYTES: u64 = 12 * 1024 * 1024;
const DISPLAY_TIME: Duration = Duration::from_secs(6);
const FADE_TIME: Duration = Duration::from_millis(750);

pub(super) struct Background {
    pub(super) image: RgbaImage,
    pub(super) credit: Option<String>,
}

trait BackgroundProvider {
    fn next_image(&mut self) -> Option<Background>;
}

fn photo_credit(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?.trim();
    let author = stem.strip_suffix("_1").unwrap_or(stem).trim_end();
    (!author.is_empty()).then(|| author.to_owned())
}

struct LocalBackgroundProvider {
    files: std::vec::IntoIter<PathBuf>,
    /// Photos name their author in the file name; a map's own pictures do not.
    credited: bool,
}

/// A map's own loading pictures (#4813): `loading.png` and `loading_<anything>.png` (or JPEG,
/// WebP) in the folder of its `global.cfg`.
pub(crate) fn map_pictures(map_dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(map_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            (stem == "loading" || stem.starts_with("loading_"))
                && format_of(path).is_some()
                && path.is_file()
        })
        .take(MAX_FILES)
        .collect();
    files.sort();
    files
}

impl LocalBackgroundProvider {
    fn new(dir: Option<&Path>) -> Self {
        let mut files = Vec::new();
        if let Some(entries) = dir.and_then(|dir| std::fs::read_dir(dir).ok()) {
            for entry in entries.flatten() {
                let path = entry.path();
                if format_of(&path).is_some() && entry.file_type().is_ok_and(|kind| kind.is_file())
                {
                    files.push(path);
                    if files.len() >= MAX_FILES {
                        break;
                    }
                }
            }
        }
        Self::of(files, true)
    }

    fn of(mut files: Vec<PathBuf>, credited: bool) -> Self {
        fastrand::shuffle(&mut files);
        Self {
            files: files.into_iter(),
            credited,
        }
    }
}

impl BackgroundProvider for LocalBackgroundProvider {
    fn next_image(&mut self) -> Option<Background> {
        self.files.find_map(|path| {
            if let Some(image) = read_image(&path) {
                return Some(Background {
                    image,
                    credit: if self.credited {
                        photo_credit(&path)
                    } else {
                        None
                    },
                });
            }
            log::debug!("loading screen: skipping background {}", path.display());
            None
        })
    }
}

type BundledPhoto = (&'static str, &'static [u8]);

const BUNDLED: &[BundledPhoto] = include!(concat!(env!("OUT_DIR"), "/backgrounds.rs"));

struct EmbeddedBackgroundProvider {
    photos: std::vec::IntoIter<BundledPhoto>,
}

impl EmbeddedBackgroundProvider {
    fn new() -> Self {
        let mut photos = BUNDLED.to_vec();
        fastrand::shuffle(&mut photos);
        Self {
            photos: photos.into_iter(),
        }
    }
}

impl BackgroundProvider for EmbeddedBackgroundProvider {
    fn next_image(&mut self) -> Option<Background> {
        self.photos.find_map(|(name, data)| {
            let path = Path::new(name);
            if let Some(image) = format_of(path).and_then(|format| decode(data, format)) {
                return Some(Background {
                    image,
                    credit: photo_credit(path),
                });
            }
            log::debug!("loading screen: skipping bundled background {name}");
            None
        })
    }
}

fn format_of(path: &Path) -> Option<ImageFormat> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::WebP),
        _ => None,
    }
}

fn read_image(path: &Path) -> Option<RgbaImage> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES {
        return None;
    }
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > MAX_BYTES {
        return None;
    }
    decode(&data, format_of(path)?)
}

fn decode(data: &[u8], format: ImageFormat) -> Option<RgbaImage> {
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(4 * u64::from(MAX_SIDE).pow(2));
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
    (image.width().max(image.height()) <= MAX_SIDE).then_some(image)
}

struct Worker {
    request: SyncSender<()>,
    result: Receiver<Option<Background>>,
    cancelled: Arc<AtomicBool>,
}

impl Worker {
    fn start(root: Option<PathBuf>, cache: Option<PathBuf>, map: Vec<PathBuf>) -> Option<Self> {
        if root.is_none() && BUNDLED.is_empty() && map.is_empty() {
            return None;
        }
        let (request, requests) = mpsc::sync_channel(1);
        let (results, result) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        std::thread::Builder::new()
            .name("loading backgrounds".into())
            .spawn(move || {
                // (a map's own pictures come first and alone; when none of them can be read,
                // the player's own, as for a map without pictures)
                let players = || {
                    let directory = root.as_ref().map(|path| path.join("LoadingBackgrounds"));
                    LocalBackgroundProvider::new(directory.as_deref())
                };
                let (mut local, mut fallback) = if map.is_empty() {
                    (players(), None)
                } else {
                    (LocalBackgroundProvider::of(map, false), Some(players()))
                };
                let mut embedded = EmbeddedBackgroundProvider::new();
                let mut community = None;
                let mut using_local = false;
                let mut using_community = false;
                while requests.recv().is_ok() && !stop.load(Ordering::Relaxed) {
                    let mut next = local.next_image();
                    if next.is_none()
                        && !using_local
                        && let Some(players) = fallback.take()
                    {
                        log::info!("loading screen: none of the map's pictures can be read");
                        local = players;
                        next = local.next_image();
                    }
                    let next = match next {
                        Some(image) => {
                            using_local = true;
                            Some(image)
                        }
                        None if !using_local => {
                            let online_or_cached = root.as_deref().and_then(|root| {
                                community
                                    .get_or_insert_with(|| {
                                        community::Community::new(root, cache.as_deref())
                                    })
                                    .next_image(&stop)
                            });
                            if online_or_cached.is_some() {
                                using_community = true;
                                online_or_cached
                            } else if using_community {
                                None
                            } else {
                                embedded.next_image()
                            }
                        }
                        None => None,
                    };
                    let exhausted = next.is_none();
                    if stop.load(Ordering::Relaxed) || results.send(next).is_err() || exhausted {
                        break;
                    }
                }
            })
            .ok()?;
        request.try_send(()).ok()?;
        Some(Self {
            request,
            result,
            cancelled,
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub struct Backgrounds {
    worker: Option<Worker>,
    current: Option<Background>,
    changed: Instant,
    waiting: bool,
    revision: u64,
}

impl Backgrounds {
    /// `cache`: the cache folder when one was chosen (#2906), else `<root>/cache`. `map`: the
    /// loading map's own pictures (`map_pictures`), shown instead of any other.
    pub fn new(
        root: Option<PathBuf>,
        cache: Option<PathBuf>,
        map: Vec<PathBuf>,
        now: Instant,
    ) -> Self {
        let worker = Worker::start(root, cache, map);
        Self {
            waiting: worker.is_some(),
            worker,
            current: None,
            changed: now,
            revision: 0,
        }
    }

    pub(super) fn frame(&mut self, now: Instant) -> (Option<&Background>, f32, u64) {
        let elapsed = now.saturating_duration_since(self.changed);
        if let Some(worker) = &self.worker {
            if self.waiting {
                match worker.result.try_recv() {
                    Ok(Some(image)) => {
                        self.current = Some(image);
                        self.changed = now;
                        self.revision += 1;
                        self.waiting = false;
                    }
                    Ok(None) | Err(TryRecvError::Disconnected) => {
                        self.worker = None;
                        self.waiting = false;
                    }
                    Err(TryRecvError::Empty) => {}
                }
            } else if elapsed >= DISPLAY_TIME {
                self.waiting = worker.request.try_send(()).is_ok();
            }
        }
        let fraction =
            now.saturating_duration_since(self.changed).as_secs_f32() / FADE_TIME.as_secs_f32();
        (
            self.current.as_ref(),
            self.current.as_ref().map_or(1.0, |_| fraction.min(1.0)),
            self.revision,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continues_requesting_photos_until_the_provider_is_exhausted() {
        let (request, requests) = mpsc::sync_channel(1);
        let (results, result) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut now = Instant::now();
        let mut photos = Backgrounds {
            worker: Some(Worker {
                request,
                result,
                cancelled: cancelled.clone(),
            }),
            current: None,
            changed: now,
            waiting: false,
            revision: 0,
        };
        for number in 1..=7u8 {
            now += DISPLAY_TIME;
            photos.frame(now);
            assert_eq!(requests.try_recv(), Ok(()));
            results
                .send(Some(Background {
                    image: RgbaImage::from_pixel(1, 1, image::Rgba([number, 0, 0, 255])),
                    credit: None,
                }))
                .unwrap();
            let (photo, _, _) = photos.frame(now);
            assert_eq!(photo.unwrap().image.get_pixel(0, 0)[0], number);
        }

        now += DISPLAY_TIME;
        photos.frame(now);
        assert_eq!(requests.try_recv(), Ok(()));
        results.send(None).unwrap();

        let (photo, mix, revision) = photos.frame(now);
        assert_eq!(photo.unwrap().image.get_pixel(0, 0)[0], 7);
        assert_eq!(mix, 1.0);
        assert_eq!(revision, 7);
        assert_eq!(requests.try_recv(), Err(TryRecvError::Disconnected));
        assert!(cancelled.load(Ordering::Relaxed));
    }

    #[test]
    fn bundled_photos_decode_and_have_display_names() {
        for &(name, data) in BUNDLED {
            let path = Path::new(name);
            assert!(photo_credit(path).is_some(), "{name}");
            assert!(
                format_of(path)
                    .and_then(|format| decode(data, format))
                    .is_some(),
                "{name}"
            );
        }
    }

    #[test]
    fn captions_keep_the_nick_and_remove_only_the_duplicate_suffix() {
        for (name, nick) in [
            ("nick.png", "nick"),
            ("nick_1.png", "nick"),
            ("Nïck_do_Bus_1.webp", "Nïck_do_Bus"),
            ("solaris_1261.webp", "solaris_1261"),
            ("mikedyson__1.webp", "mikedyson_"),
            ("nick_azul.jpeg", "nick_azul"),
        ] {
            assert_eq!(photo_credit(Path::new(name)), Some(nick.to_owned()),);
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("omsi-loading-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn png_bytes(red: u8) -> Vec<u8> {
        let mut data = Cursor::new(Vec::new());
        RgbaImage::from_pixel(2, 1, image::Rgba([red, 0, 0, 255]))
            .write_to(&mut data, ImageFormat::Png)
            .unwrap();
        data.into_inner()
    }

    #[test]
    fn a_maps_pictures_are_its_loading_images_in_order() {
        let dir = temp_dir("map-pictures");
        for name in [
            "loading_2.png",
            "loading.png",
            "Loading_1.JPG",
            "other.png",
            "loading.gif",
            "loading_notes.txt",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        std::fs::create_dir(dir.join("loading_sub.png")).unwrap();
        let pictures = map_pictures(&dir);
        let names: Vec<String> = pictures
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["Loading_1.JPG", "loading.png", "loading_2.png"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A map whose pictures cannot be read at all falls back to the player's own
    /// photos, as a map without pictures does (#4813).
    #[test]
    fn a_map_with_only_corrupt_pictures_falls_back_to_the_players_photos() {
        let root = temp_dir("corrupt-root");
        let players = root.join("LoadingBackgrounds");
        std::fs::create_dir_all(&players).unwrap();
        std::fs::write(players.join("nick.png"), png_bytes(200)).unwrap();
        let map_dir = temp_dir("corrupt-map");
        std::fs::write(map_dir.join("loading.png"), b"not a png").unwrap();
        std::fs::write(map_dir.join("loading_2.png"), b"also not a png").unwrap();

        let worker = Worker::start(Some(root.clone()), None, map_pictures(&map_dir))
            .expect("the worker starts");
        let image = worker
            .result
            .recv_timeout(Duration::from_secs(10))
            .expect("an answer")
            .expect("a picture");
        assert_eq!(image.credit.as_deref(), Some("nick"));
        assert_eq!(image.image.get_pixel(0, 0)[0], 200);
        drop(worker);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&map_dir);
    }

    #[test]
    fn background_decode_accepts_only_supported_bounded_images() {
        let encode = |width| {
            let mut data = Cursor::new(Vec::new());
            RgbaImage::new(width, 1)
                .write_to(&mut data, ImageFormat::Png)
                .unwrap();
            data.into_inner()
        };
        assert!(decode(&encode(1), ImageFormat::Png).is_some());
        assert!(decode(&encode(MAX_SIDE + 1), ImageFormat::Png).is_none());
        assert!(decode(&encode(1), ImageFormat::Jpeg).is_none());
        assert_eq!(format_of(Path::new("road.WebP")), Some(ImageFormat::WebP));
        assert_eq!(format_of(Path::new("road.gif")), None);
    }
}
