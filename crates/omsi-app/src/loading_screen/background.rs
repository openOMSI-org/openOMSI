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
const DISPLAY_TIME: Duration = Duration::from_secs(7);
const FADE_TIME: Duration = Duration::from_millis(550);

trait BackgroundProvider {
    fn next_image(&mut self) -> Option<RgbaImage>;
}

struct LocalBackgroundProvider {
    files: Vec<PathBuf>,
    next: usize,
}

impl LocalBackgroundProvider {
    fn new(dir: &Path) -> Self {
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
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
        Self { files, next: 0 }
    }
}

impl BackgroundProvider for LocalBackgroundProvider {
    fn next_image(&mut self) -> Option<RgbaImage> {
        for _ in 0..self.files.len() {
            let path = &self.files[self.next];
            self.next = (self.next + 1) % self.files.len();
            if let Some(image) = read_image(path) {
                return Some(image);
            }
            log::debug!("loading screen: skipping background {}", path.display());
        }
        None
    }
}

struct EmbeddedBackgroundProvider(Option<(&'static [u8], ImageFormat)>);

impl BackgroundProvider for EmbeddedBackgroundProvider {
    fn next_image(&mut self) -> Option<RgbaImage> {
        let (data, format) = self.0.take()?;
        decode(data, format)
    }
}

// This is the single offline provider set. The image manifest for a future remote provider
// can be resolved to validated cached files and implement BackgroundProvider as well.
fn offline_providers(dir: &Path) -> (LocalBackgroundProvider, EmbeddedBackgroundProvider) {
    (
        LocalBackgroundProvider::new(dir),
        EmbeddedBackgroundProvider(None),
    )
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
    result: Receiver<Option<RgbaImage>>,
    cancelled: Arc<AtomicBool>,
}

impl Worker {
    fn start(directory: PathBuf) -> Option<Self> {
        let (request, requests) = mpsc::sync_channel(1);
        let (results, result) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        std::thread::Builder::new()
            .name("loading backgrounds".into())
            .spawn(move || {
                let (mut local, mut embedded) = offline_providers(&directory);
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

pub(super) struct Backgrounds {
    worker: Option<Worker>,
    current: Option<RgbaImage>,
    previous: Option<RgbaImage>,
    changed: Instant,
    waiting: bool,
}

impl Backgrounds {
    pub(super) fn new(root: Option<PathBuf>, now: Instant) -> Self {
        let worker = root.and_then(Worker::start);
        Self {
            waiting: worker.is_some(),
            worker,
            current: None,
            previous: None,
            changed: now,
        }
    }

    pub(super) fn frame(&mut self, now: Instant) -> (Option<&RgbaImage>, Option<&RgbaImage>, f32) {
        let elapsed = now.saturating_duration_since(self.changed);
        if elapsed >= FADE_TIME {
            self.previous = None;
        }
        if let Some(worker) = &self.worker {
            if self.waiting {
                match worker.result.try_recv() {
                    Ok(Some(image)) => {
                        self.previous = self.current.replace(image);
                        self.changed = now;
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
            self.previous.as_ref(),
            self.current.as_ref(),
            fraction.min(1.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
