//! Loading-only backgrounds. Providers deliver validated decoded images to a bounded mailbox.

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
    (!author.is_empty()).then(|| format!("Foto da Comunidade by: \"{author}\""))
}

fn starting_photo(count: usize, offset: usize) -> usize {
    offset.checked_rem(count).unwrap_or(0)
}

struct LocalBackgroundProvider {
    files: Vec<PathBuf>,
    next: usize,
}

impl LocalBackgroundProvider {
    fn new(dir: Option<&Path>, offset: usize) -> Self {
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
        files.sort_unstable();
        let next = starting_photo(files.len(), offset);
        Self { files, next }
    }
}

impl BackgroundProvider for LocalBackgroundProvider {
    fn next_image(&mut self) -> Option<Background> {
        for _ in 0..self.files.len() {
            let path = &self.files[self.next];
            self.next = (self.next + 1) % self.files.len();
            if let Some(image) = read_image(path) {
                return Some(Background {
                    image,
                    credit: photo_credit(path),
                });
            }
            log::debug!("loading screen: skipping background {}", path.display());
        }
        None
    }
}

const BUNDLED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/backgrounds.rs"));

struct EmbeddedBackgroundProvider {
    next: usize,
}

impl BackgroundProvider for EmbeddedBackgroundProvider {
    fn next_image(&mut self) -> Option<Background> {
        for _ in BUNDLED {
            let (name, data) = BUNDLED[self.next];
            self.next = (self.next + 1) % BUNDLED.len();
            let path = Path::new(name);
            if let Some(image) = format_of(path).and_then(|format| decode(data, format)) {
                return Some(Background {
                    image,
                    credit: photo_credit(path),
                });
            }
            log::debug!("loading screen: skipping bundled background {name}");
        }
        None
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
    fn start(directory: Option<PathBuf>, offset: usize) -> Option<Self> {
        if directory.is_none() && BUNDLED.is_empty() {
            return None;
        }
        let (request, requests) = mpsc::sync_channel(1);
        let (results, result) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        std::thread::Builder::new()
            .name("loading backgrounds".into())
            .spawn(move || {
                let mut local = LocalBackgroundProvider::new(directory.as_deref(), offset);
                let mut embedded = EmbeddedBackgroundProvider {
                    next: starting_photo(BUNDLED.len(), offset),
                };
                while requests.recv().is_ok() && !stop.load(Ordering::Relaxed) {
                    let next = local.next_image().or_else(|| embedded.next_image());
                    if stop.load(Ordering::Relaxed) || results.send(next).is_err() {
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
    pub fn new(root: Option<PathBuf>, now: Instant, offset: usize) -> Self {
        let worker = Worker::start(root, offset);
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
            assert_eq!(
                photo_credit(Path::new(name)),
                Some(format!("Foto da Comunidade by: \"{nick}\"")),
            );
        }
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
