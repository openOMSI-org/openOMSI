//! Loading-only backgrounds. The photos come from `omsi-photos` (the launcher reads them there
//! too); a worker decodes them within the loading screen's limits into a bounded mailbox.

use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use omsi_photos::{Format, Photo, Photos};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender, TryRecvError},
};
use std::time::{Duration, Instant};

const MAX_SIDE: u32 = 2048;
const DISPLAY_TIME: Duration = Duration::from_secs(6);
const FADE_TIME: Duration = Duration::from_millis(750);

pub(super) struct Background {
    pub(super) image: RgbaImage,
    pub(super) credit: Option<String>,
}

fn image_format(format: Format) -> ImageFormat {
    match format {
        Format::Png => ImageFormat::Png,
        Format::Jpeg => ImageFormat::Jpeg,
        Format::WebP => ImageFormat::WebP,
    }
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

/// A photo as the loading screen shows it, when it decodes within the limits.
fn background(photo: &Photo) -> Option<Background> {
    Some(Background {
        image: decode(&photo.bytes, image_format(photo.format))?,
        credit: photo.credit.clone(),
    })
}

struct Worker {
    request: SyncSender<()>,
    result: Receiver<Option<Background>>,
    cancelled: Arc<AtomicBool>,
}

impl Worker {
    fn start(root: Option<PathBuf>, cache: Option<PathBuf>) -> Option<Self> {
        if !Photos::can_have_any(root.as_deref()) {
            return None;
        }
        let (request, requests) = mpsc::sync_channel(1);
        let (results, result) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        std::thread::Builder::new()
            .name("loading backgrounds".into())
            .spawn(move || {
                let mut photos = Photos::new(root, cache);
                while requests.recv().is_ok() && !stop.load(Ordering::Relaxed) {
                    let next = photos.next(&stop, background);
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
    /// `cache`: the cache folder when one was chosen (#2906), else `<root>/cache`.
    pub fn new(root: Option<PathBuf>, cache: Option<PathBuf>, now: Instant) -> Self {
        let worker = Worker::start(root, cache);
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
    fn bundled_photos_decode() {
        for &(name, data) in omsi_photos::BUNDLED {
            let format = Format::of(std::path::Path::new(name)).unwrap();
            assert!(decode(data, image_format(format)).is_some(), "{name}");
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
    }
}
