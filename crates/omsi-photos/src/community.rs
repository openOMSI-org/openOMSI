//! The public community catalog and the three-slot offline cache.

use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};

use rustls::pki_types::{CertificateDer, pem::PemObject};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Format, MAX_FILES, Photo, photo_credit};

/// The community catalog: `manifest.json` and `photos/<sha256>.webp`.
pub const CATALOG: &str = "https://raw.githubusercontent.com/openOMSI-org/GameImages/catalog";
const MAX_MANIFEST_BYTES: u64 = 128 * 1024;
const MAX_PHOTO_BYTES: usize = 1_000_000;
const CACHE_SLOTS: usize = 3;
const CACHE_HEADER_BYTES: u64 = 2048;

#[derive(Clone, Deserialize, Serialize)]
struct Entry {
    name: String,
    sha256: String,
    size: usize,
}

impl Entry {
    fn valid(&self) -> bool {
        !self.name.is_empty()
            && self.name.len() <= 255
            && !self
                .name
                .chars()
                .any(|ch| ch.is_control() || ch == '/' || ch == '\\')
            && self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && (1..=MAX_PHOTO_BYTES).contains(&self.size)
    }

    /// The photo, when `data` has the published size and SHA-256.
    fn verify(&self, data: Vec<u8>) -> Option<Photo> {
        let digest: String = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if data.len() != self.size || digest != self.sha256 {
            return None;
        }
        Some(Photo {
            bytes: data,
            format: Format::WebP,
            credit: photo_credit(Path::new(&self.name)),
        })
    }
}

#[derive(Deserialize)]
struct Manifest {
    version: u32,
    photos: Vec<Entry>,
}

fn photo_order(data: &[u8]) -> Option<Vec<Entry>> {
    let manifest: Manifest = serde_json::from_slice(data).ok()?;
    if manifest.version != 1 {
        return None;
    }
    let mut fingerprints = HashSet::new();
    let mut photos: Vec<_> = manifest
        .photos
        .into_iter()
        .filter(|entry| entry.valid() && fingerprints.insert(entry.sha256.clone()))
        .take(MAX_FILES)
        .collect();
    fastrand::shuffle(&mut photos);
    Some(photos)
}

fn photo_agent() -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .https_only(true)
        .redirects(0)
        .try_proxy_from_env(true)
        .timeout_connect(Duration::from_secs(1))
        .timeout(Duration::from_secs(2))
        .user_agent("openOMSI/loading-photos");

    // Some proxies use a CA explicitly supplied by the operator. Keep the public
    // trust roots and use the configured bundle only for this photo client.
    if let Some(file) = std::env::var_os("SSL_CERT_FILE")
        && let Ok(certificates) = CertificateDer::pem_file_iter(file)
    {
        let mut roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let (added, _) = roots.add_parsable_certificates(certificates.filter_map(Result::ok));
        if added != 0 {
            // rustls 0.23.49 deprecates every way to build this with ring
            #[allow(deprecated)]
            let tls = rustls::ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth();
            builder = builder.tls_config(std::sync::Arc::new(tls));
        }
    }
    builder.build()
}

fn fetch(request: ureq::Request, limit: u64) -> Option<Vec<u8>> {
    let response = request.call().ok()?;
    if response.status() != 200 {
        return None;
    }
    let mut body = Vec::new();
    response
        .into_reader()
        .take(limit + 1)
        .read_to_end(&mut body)
        .ok()?;
    (body.len() as u64 <= limit).then_some(body)
}

pub(super) struct Community {
    agent: ureq::Agent,
    online: std::vec::IntoIter<Entry>,
    offline: std::vec::IntoIter<PathBuf>,
    cache: PathBuf,
    seen: HashSet<String>,
    use_offline: bool,
}

impl Community {
    pub(super) fn new(root: &Path, cache: Option<&Path>) -> Self {
        let agent = photo_agent();
        let online = fetch(
            agent
                .get(&format!("{CATALOG}/manifest.json"))
                .set("Cache-Control", "no-cache"),
            MAX_MANIFEST_BYTES,
        )
        .and_then(|data| photo_order(&data))
        .unwrap_or_default()
        .into_iter();
        let use_offline = online.len() == 0;
        let cache = cache
            .map_or_else(|| root.join("cache"), Path::to_path_buf)
            .join("loading-photos");
        let mut offline: Vec<_> = cache_paths(&cache).collect();
        fastrand::shuffle(&mut offline);
        Self {
            agent,
            online,
            offline: offline.into_iter(),
            cache,
            seen: HashSet::new(),
            use_offline,
        }
    }

    pub(super) fn next<T>(
        &mut self,
        cancelled: &AtomicBool,
        accept: &mut impl FnMut(&Photo) -> Option<T>,
    ) -> Option<T> {
        let mut failed = 0;
        while !cancelled.load(Ordering::Relaxed) {
            let Some(entry) = self.online.next() else {
                break;
            };
            if let Some(value) = cache_paths(&self.cache).find_map(|path| {
                let (_, photo) = load_cached(&path, Some(&entry))?;
                accept(&photo)
            }) {
                self.seen.insert(entry.sha256);
                return Some(value);
            }

            let url = format!("{CATALOG}/photos/{}.webp", entry.sha256);
            if let Some(data) = fetch(self.agent.get(&url), entry.size as u64)
                && let Some(photo) = entry.verify(data)
                && let Some(value) = accept(&photo)
            {
                if cancelled.load(Ordering::Relaxed) {
                    return None;
                }
                if let Err(error) = store(&self.cache, &entry, &photo.bytes) {
                    log::debug!("background photos: could not cache community photo: {error}");
                }
                self.seen.insert(entry.sha256);
                return Some(value);
            }
            self.use_offline = true;
            failed += 1;
            if failed == 2 {
                // Fall back promptly if the connection stops working mid-load.
                self.online = Vec::new().into_iter();
                break;
            }
        }
        if !self.use_offline || cancelled.load(Ordering::Relaxed) {
            return None;
        }
        self.offline.find_map(|path| {
            let (entry, photo) = load_cached(&path, None)?;
            let value = accept(&photo)?;
            self.seen.insert(entry.sha256).then_some(value)
        })
    }
}

fn cache_paths(cache: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    (0..CACHE_SLOTS).map(|slot| cache.join(format!("{slot}.photo")))
}

fn open_cached(path: &Path) -> Option<(Entry, BufReader<File>)> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut file = BufReader::new(File::open(path).ok()?);
    let mut header = String::new();
    (&mut file)
        .take(CACHE_HEADER_BYTES)
        .read_line(&mut header)
        .ok()?;
    if !header.ends_with('\n') {
        return None;
    }
    let entry: Entry = serde_json::from_str(&header).ok()?;
    entry.valid().then_some((entry, file))
}

fn load_cached(path: &Path, expected: Option<&Entry>) -> Option<(Entry, Photo)> {
    let (cached, file) = open_cached(path)?;
    let entry = expected.unwrap_or(&cached);
    if entry.sha256 != cached.sha256 || entry.size != cached.size {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(entry.size as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    Some((entry.clone(), entry.verify(bytes)?))
}

fn store(cache: &Path, entry: &Entry, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(cache)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(cache.join(".lock"))?;
    if lock.try_lock().is_err() {
        return Ok(());
    }

    let slot = cache_paths(cache)
        .min_by_key(|path| {
            let existing = open_cached(path).map(|(photo, _)| photo);
            match existing {
                Some(photo) if photo.sha256 == entry.sha256 => (0, SystemTime::UNIX_EPOCH),
                None => (1, SystemTime::UNIX_EPOCH),
                Some(_) => (
                    2,
                    path.metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH),
                ),
            }
        })
        .expect("three reserved photo slots");

    let pending = cache.join(".incoming");
    match fs::remove_file(&pending) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&pending)?;
        serde_json::to_writer(&mut file, entry)?;
        file.write_all(b"\n")?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&pending, &slot)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&pending);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(index: u8) -> (Entry, Vec<u8>) {
        let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([index, 0, 0, 255]));
        let mut output = io::Cursor::new(Vec::new());
        image
            .write_to(&mut output, image::ImageFormat::WebP)
            .unwrap();
        let data = output.into_inner();
        let entry = Entry {
            name: format!("author{index}.webp"),
            sha256: Sha256::digest(&data)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            size: data.len(),
        };
        (entry, data)
    }

    #[test]
    fn keeps_three_downloads_and_reads_them_offline() {
        let directory = tempfile::tempdir().unwrap();
        let cache = directory.path();
        for i in 0..=5 {
            let (entry, data) = photo(i);
            store(cache, &entry, &data).unwrap();
        }
        let cached: Vec<_> = cache_paths(cache)
            .filter_map(|path| load_cached(&path, None))
            .collect();
        assert_eq!(cached.len(), 3);
        assert_eq!(
            cached
                .iter()
                .map(|(entry, _)| &entry.sha256)
                .collect::<HashSet<_>>()
                .len(),
            3
        );
        let (_, newest) = photo(5);
        assert!(cached.iter().any(|(_, photo)| {
            photo.bytes == newest && photo.credit.as_deref() == Some("author5")
        }));
        assert!(!cache.join(".incoming").exists());
    }

    #[test]
    fn catalog_deduplicates_and_rejects_invalid_entries() {
        let (good, data) = photo(1);
        let mut invalid = good.clone();
        invalid.sha256 = "../wrong".into();
        let manifest = serde_json::json!({"version":1,"photos":[good.clone(), good, invalid]});
        let photos = photo_order(&serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(photos.len(), 1);
        assert!(photos[0].verify(data.clone()).is_some());
        assert!(photos[0].verify(vec![0; data.len()]).is_none());
    }
}
