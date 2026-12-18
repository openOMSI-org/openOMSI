//! Background photos, in the loading screen's order: the map's own when supplied; else the
//! player's own (`LoadingBackgrounds` in
//! the openOMSI user folder) when there are any; else the community catalog, shuffled, fetched
//! one at a time, checked against its size and SHA-256 and kept in three cache slots for an
//! offline start; else the bundled photos. The loading screen and the launcher both read them
//! here, so the two show photos by the same rules.
//!
//! A photo comes as its file's bytes: the caller decodes it (the loading screen with its size
//! limits, the launcher in its web view) and says, through `accept`, whether it could; a photo
//! it cannot use counts as not found, as it always did on the loading screen.

mod community;

use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub use community::CATALOG;

/// At most this many local files, or catalog entries, are taken.
pub const MAX_FILES: usize = 64;
/// A local photo of more bytes than this is skipped.
pub const MAX_BYTES: u64 = 12 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    WebP,
}

impl Format {
    /// The format a file name's extension says (any letter case).
    pub fn of(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::WebP),
            _ => None,
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::WebP => "image/webp",
        }
    }
}

/// One photo: its file's bytes, their format and the author shown under it.
pub struct Photo {
    pub bytes: Vec<u8>,
    pub format: Format,
    pub credit: Option<String>,
}

impl Photo {
    /// Whether the bytes begin as their format's files do: a cheap preliminary check.
    pub fn has_signature(&self) -> bool {
        let b = &self.bytes;
        match self.format {
            Format::Png => b.starts_with(b"\x89PNG\r\n\x1a\n"),
            Format::Jpeg => b.starts_with(&[0xff, 0xd8, 0xff]),
            Format::WebP => b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP",
        }
    }
    /// Validate a complete image before a source is accepted by the launcher.
    /// Use the loading screen's bounds to keep decoding work and memory limited.
    pub fn is_decodable(&self) -> bool {
        if !self.has_signature() {
            return false;
        }
        let format = match self.format {
            Format::Png => image::ImageFormat::Png,
            Format::Jpeg => image::ImageFormat::Jpeg,
            Format::WebP => image::ImageFormat::WebP,
        };
        const MAX_SIDE: u32 = 2048;
        let mut reader = image::ImageReader::with_format(std::io::Cursor::new(&self.bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_SIDE);
        limits.max_image_height = Some(MAX_SIDE);
        limits.max_alloc = Some(4 * u64::from(MAX_SIDE).pow(2));
        reader.limits(limits);
        reader
            .decode()
            .is_ok_and(|image| image.width().max(image.height()) <= MAX_SIDE)
    }
}

/// The author of a photo is its file's name without the extension or a final `_1`
/// (`sarkzin9.webp` and `sarkzin9_1.webp` are by the same author); it is never translated.
pub fn photo_credit(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?.trim();
    let author = stem.strip_suffix("_1").unwrap_or(stem).trim_end();
    (!author.is_empty()).then(|| author.to_owned())
}

type BundledPhoto = (&'static str, &'static [u8]);

/// The photos built in, for a first start offline (empty without the asset package).
pub const BUNDLED: &[BundledPhoto] = include!(concat!(env!("OUT_DIR"), "/backgrounds.rs"));

struct Local {
    files: std::vec::IntoIter<PathBuf>,
    credited: bool,
}

impl Local {
    fn new(dir: Option<&Path>) -> Self {
        let mut files = Vec::new();
        if let Some(entries) = dir.and_then(|dir| std::fs::read_dir(dir).ok()) {
            for entry in entries.flatten() {
                let path = entry.path();
                if Format::of(&path).is_some() && entry.file_type().is_ok_and(|kind| kind.is_file())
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

    fn next<T>(&mut self, accept: &mut impl FnMut(&Photo) -> Option<T>) -> Option<T> {
        self.files.find_map(|path| {
            if let Some(mut photo) = read_local(&path) {
                if !self.credited {
                    photo.credit = None;
                }
                if let Some(value) = accept(&photo) {
                    return Some(value);
                }
            }
            log::debug!("background photos: skipping {}", path.display());
            None
        })
    }
}

fn read_local(path: &Path) -> Option<Photo> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    Some(Photo {
        bytes,
        format: Format::of(path)?,
        credit: photo_credit(path),
    })
}

struct Bundled {
    photos: std::vec::IntoIter<BundledPhoto>,
}

impl Bundled {
    fn new() -> Self {
        let mut photos = BUNDLED.to_vec();
        fastrand::shuffle(&mut photos);
        Self {
            photos: photos.into_iter(),
        }
    }

    fn next<T>(&mut self, accept: &mut impl FnMut(&Photo) -> Option<T>) -> Option<T> {
        self.photos.find_map(|(name, data)| {
            let path = Path::new(name);
            let photo = Photo {
                bytes: data.to_vec(),
                format: Format::of(path)?,
                credit: photo_credit(path),
            };
            if let Some(value) = accept(&photo) {
                return Some(value);
            }
            log::debug!("background photos: skipping bundled {name}");
            None
        })
    }
}

/// The photos of one showing (a load, a launcher session), each at most once.
pub struct Photos {
    root: Option<PathBuf>,
    cache: Option<PathBuf>,
    local: Local,
    map: Option<Local>,
    using_map: bool,
    bundled: Bundled,
    community: Option<community::Community>,
    using_local: bool,
    using_community: bool,
}

impl Photos {
    /// `root`: the openOMSI user folder (its `LoadingBackgrounds`); `cache`: the cache folder
    /// when one was chosen (#2906), else `<root>/cache`. Nothing is read or fetched before the
    /// first `next`, and the catalog is fetched only when there is no photo of the player's own.
    pub fn new(root: Option<PathBuf>, cache: Option<PathBuf>) -> Self {
        let directory = root.as_ref().map(|path| path.join("LoadingBackgrounds"));
        Self {
            local: Local::new(directory.as_deref()),
            map: None,
            using_map: false,
            bundled: Bundled::new(),
            community: None,
            root,
            cache,
            using_local: false,
            using_community: false,
        }
    }

    /// Give a map's loading pictures priority, without author credits. If none can be
    /// decoded, fall back to the player's photos and the ordinary providers.
    pub fn with_map(root: Option<PathBuf>, cache: Option<PathBuf>, map: Vec<PathBuf>) -> Self {
        let mut photos = Self::new(root, cache);
        if !map.is_empty() {
            photos.map = Some(Local::of(map, false));
        }
        photos
    }

    /// Whether a showing without a user folder would find any photo at all.
    pub fn can_have_any(root: Option<&Path>) -> bool {
        root.is_some() || !BUNDLED.is_empty()
    }

    /// The next photo `accept` can use, or `None` once there is none left. Blocking: the
    /// catalog is fetched here, with short timeouts; `cancelled` stops it between photos.
    pub fn next<T>(
        &mut self,
        cancelled: &AtomicBool,
        mut accept: impl FnMut(&Photo) -> Option<T>,
    ) -> Option<T> {
        if let Some(map) = &mut self.map {
            if let Some(value) = map.next(&mut accept) {
                self.using_map = true;
                return Some(value);
            }
            if self.using_map {
                return None;
            }
            self.map = None;
            log::info!("loading screen: none of the map's pictures can be read");
        }
        match self.local.next(&mut accept) {
            Some(value) => {
                self.using_local = true;
                Some(value)
            }
            None if !self.using_local => {
                let (root, cache) = (self.root.as_deref(), self.cache.as_deref());
                let online_or_cached = root.and_then(|root| {
                    self.community
                        .get_or_insert_with(|| community::Community::new(root, cache))
                        .next(cancelled, &mut accept)
                });
                if online_or_cached.is_some() {
                    self.using_community = true;
                    online_or_cached
                } else if self.using_community {
                    None
                } else {
                    self.bundled.next(&mut accept)
                }
            }
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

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

    #[test]
    fn formats_follow_the_extension() {
        assert_eq!(Format::of(Path::new("road.WebP")), Some(Format::WebP));
        assert_eq!(Format::of(Path::new("road.JPG")), Some(Format::Jpeg));
        assert_eq!(Format::of(Path::new("road.gif")), None);
        assert_eq!(Format::Png.mime(), "image/png");
    }

    #[test]
    fn bundled_photos_have_display_names_and_formats() {
        for &(name, data) in BUNDLED {
            let path = Path::new(name);
            assert!(photo_credit(path).is_some(), "{name}");
            let photo = Photo {
                bytes: data.to_vec(),
                format: Format::of(path).unwrap(),
                credit: None,
            };
            assert!(photo.has_signature(), "{name}");
        }
    }

    #[test]
    fn corrupt_local_photo_does_not_prevent_bundled_fallback() {
        let user = tempfile::tempdir().unwrap();
        let own = user.path().join("LoadingBackgrounds");
        std::fs::create_dir(&own).unwrap();
        std::fs::write(own.join("broken.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(2, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let bytes: &'static [u8] = Box::leak(png.into_inner().into_boxed_slice());
        let mut photos = Photos::new(None, None);
        // Inject the local directory and a valid bundled fixture without contacting the catalog.
        photos.local = Local::new(Some(&own));
        photos.bundled.photos = vec![("fallback.png", bytes)].into_iter();
        let stop = AtomicBool::new(false);
        let accept = |p: &Photo| p.is_decodable().then(|| p.credit.clone());
        assert_eq!(
            photos.next(&stop, accept),
            Some(Some("fallback".to_owned()))
        );
        assert!(!photos.using_local);
        assert_eq!(photos.next(&stop, accept), None);
    }

    #[test]
    fn signatures_match_only_their_format() {
        let photo = |bytes: &[u8], format| Photo {
            bytes: bytes.to_vec(),
            format,
            credit: None,
        };
        assert!(photo(b"\x89PNG\r\n\x1a\nrest", Format::Png).has_signature());
        assert!(photo(&[0xff, 0xd8, 0xff, 0xe0], Format::Jpeg).has_signature());
        assert!(photo(b"RIFF\0\0\0\0WEBPVP8 ", Format::WebP).has_signature());
        assert!(!photo(b"RIFF\0\0\0\0WAVEfmt ", Format::WebP).has_signature());
        assert!(!photo(b"<html>", Format::Png).has_signature());
    }

    #[test]
    fn map_photos_come_first_and_alone_without_credit() {
        let user = tempfile::tempdir().unwrap();
        let own = user.path().join("LoadingBackgrounds");
        std::fs::create_dir(&own).unwrap();
        std::fs::write(own.join("mine.png"), b"own").unwrap();
        let map = user.path().join("loading.png");
        std::fs::write(&map, b"map").unwrap();
        let mut photos = Photos::with_map(Some(user.path().to_path_buf()), None, vec![map]);
        let stop = AtomicBool::new(false);
        let accept = |p: &Photo| Some((p.bytes.clone(), p.credit.clone()));
        assert_eq!(photos.next(&stop, accept), Some((b"map".to_vec(), None)));
        assert_eq!(photos.next(&stop, accept), None);
    }

    #[test]
    fn own_photos_come_first_and_alone_and_unusable_ones_are_skipped() {
        let user = tempfile::tempdir().unwrap();
        let own = user.path().join("LoadingBackgrounds");
        std::fs::create_dir(&own).unwrap();
        std::fs::write(own.join("mine.png"), b"good").unwrap();
        std::fs::write(own.join("broken.jpg"), b"bad").unwrap();
        std::fs::write(own.join("notes.txt"), b"good").unwrap();
        let stop = AtomicBool::new(false);
        let mut photos = Photos::new(Some(user.path().to_path_buf()), None);
        let accept = |p: &Photo| (p.bytes == b"good").then(|| (p.credit.clone(), p.format));
        assert_eq!(
            photos.next(&stop, accept),
            Some((Some("mine".to_owned()), Format::Png))
        );
        // (the player's own were shown: no catalog and no bundled photo after them)
        assert_eq!(photos.next(&stop, accept), None);
    }
}
