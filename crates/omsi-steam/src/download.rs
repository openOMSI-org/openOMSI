//! Downloading depots from Steam's content servers into a folder.
//!
//! Every chunk is fetched over HTTP, decrypted, decompressed, checked against the manifest and
//! written at its place in its file. A chunk already on disk with the right checksum is not
//! fetched again, so a stopped download goes on where it was and a finished one is verified.

use crate::cm::Cm;
use crate::content::{self, Chunk, FLAG_DIRECTORY, FLAG_SYMLINK, Manifest};
use crate::proto::{Msg, Writer};
use anyhow::{Context, Result, anyhow, bail};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

/// Steam's content servers for this client's cell, least loaded first (base URLs).
pub fn content_servers(cm: &mut Cm) -> Result<Vec<String>> {
    let mut w = Writer::new();
    w.uint(1, cm.cell_id as u64).uint(2, 20);
    let body = cm.service("ContentServerDirectory.GetServersForSteamPipe#1", &w, true)?;
    let m = Msg::parse(&body)?;
    // (CContentServerDirectory_ServerInfo: 1 type, 5 weighted_load, 7 steam_china_only,
    // 8 host, 9 vhost, 12 https_support)
    let mut list: Vec<(f32, String)> = m
        .msgs(1)?
        .iter()
        // HTTPS only: the manifests (which chunk makes which file) are not signed in a way
        // checked here, so a plain HTTP server on the way could hand a changed one
        .filter(|s| {
            matches!(s.str(1).as_str(), "CDN" | "SteamCache")
                && !s.bool(7)
                && matches!(s.str(12).as_str(), "mandatory" | "optional")
        })
        .map(|s| {
            let host = if s.str(9).is_empty() {
                s.str(8)
            } else {
                s.str(9)
            };
            (s.f32(5), format!("https://{host}"))
        })
        .collect();
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<String> = list.into_iter().map(|(_, u)| u).collect();
    // Valve's own CDN in front of them all, as a last resort
    out.push("https://steampipe.akamaized.net".into());
    Ok(out)
}

/// An HTTP client that goes round the content servers when one fails.
pub struct Cdn {
    agent: ureq::Agent,
    servers: Vec<String>,
    next: AtomicUsize,
}

impl Cdn {
    pub fn new(servers: Vec<String>) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(60))
            .user_agent("Valve/Steam HTTP Client 1.0")
            .build();
        Self {
            agent,
            servers,
            next: AtomicUsize::new(0),
        }
    }

    fn get(&self, path: &str) -> Result<Vec<u8>> {
        let mut last = anyhow!("no content servers");
        for attempt in 0..self.servers.len().clamp(3, 6) {
            let base =
                &self.servers[(self.next.load(Ordering::Relaxed) + attempt) % self.servers.len()];
            match self.agent.get(&format!("{base}{path}")).call() {
                Ok(r) => {
                    let mut out = Vec::new();
                    match r.into_reader().take(256 << 20).read_to_end(&mut out) {
                        Ok(_) => return Ok(out),
                        Err(e) => last = anyhow!("{base}{path}: {e}"),
                    }
                }
                Err(ureq::Error::Status(code, _)) if code == 404 || code == 403 => {
                    last = anyhow!("{base}{path}: HTTP {code}");
                }
                Err(e) => last = anyhow!("{base}{path}: {e}"),
            }
            // this server failed: the next request starts at the one after it
            self.next.fetch_add(1, Ordering::Relaxed);
        }
        Err(last)
    }

    pub fn manifest(
        &self,
        depot: u32,
        manifest: u64,
        request_code: u64,
        key: &[u8; 32],
    ) -> Result<Manifest> {
        let path = if request_code == 0 {
            format!("/depot/{depot}/manifest/{manifest}/5")
        } else {
            format!("/depot/{depot}/manifest/{manifest}/5/{request_code}")
        };
        Manifest::parse(&self.get(&path)?, key)
            .with_context(|| format!("manifest {manifest} of depot {depot}"))
    }

    fn chunk(&self, depot: u32, key: &[u8; 32], chunk: &Chunk) -> Result<Vec<u8>> {
        let mut last = anyhow!("not tried");
        for _ in 0..3 {
            match self
                .get(&format!("/depot/{depot}/chunk/{}", chunk.id()))
                .and_then(|d| content::unpack_chunk(key, &d, chunk))
            {
                Ok(v) => return Ok(v),
                Err(e) => {
                    last = e;
                    self.next.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        Err(last.context(format!("chunk {} of depot {depot}", chunk.id())))
    }
}

/// A depot ready to download: its manifest and key.
#[derive(Debug, Clone)]
pub struct DepotJob {
    pub depot_id: u32,
    pub manifest: Manifest,
    pub key: [u8; 32],
}

/// How far a download is; read from another thread to show it.
#[derive(Default)]
pub struct Progress {
    /// Bytes of all the files.
    pub total: AtomicU64,
    /// Bytes on disk and checked (fetched or found already there).
    pub done: AtomicU64,
    /// Bytes actually fetched (compressed size).
    pub fetched: AtomicU64,
    /// Set to stop at the next chunk.
    pub cancel: AtomicBool,
}

/// A depot path made safe to join to the target folder: relative and without `..`.
fn safe_rel(name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => bail!("depot path {name:?} leaves the folder"),
        }
    }
    if out.as_os_str().is_empty() {
        bail!("empty depot path");
    }
    Ok(out)
}

#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], off: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, off)
}

#[cfg(windows)]
fn write_at(f: &File, mut buf: &[u8], mut off: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(f, buf, off)?;
        buf = &buf[n..];
        off += n as u64;
    }
    Ok(())
}

#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, buf, off)
}

#[cfg(windows)]
fn read_at(f: &File, mut buf: &mut [u8], mut off: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_read(f, buf, off)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buf = &mut buf[n..];
        off += n as u64;
    }
    Ok(())
}

/// Free bytes on the disk of `dir` (None when it cannot be told).
pub fn free_space(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        Some(s.f_bavail as u64 * s.f_frsize as u64)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(
                dir: *const u16,
                free_to_caller: *mut u64,
                total: *mut u64,
                free: *mut u64,
            ) -> i32;
        }
        let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(free)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = dir;
        None
    }
}

/// What a finished download did.
#[derive(Debug, Default)]
pub struct Report {
    pub files: usize,
    pub chunks_fetched: usize,
    pub chunks_kept: usize,
    pub bytes_fetched: u64,
}

struct Task<'a> {
    depot: u32,
    key: &'a [u8; 32],
    path: PathBuf,
    /// The file was there at its full size before: check the chunk before fetching it.
    existed: bool,
    chunk: &'a Chunk,
}

/// In a folder this download made: only there are files written over.
const MARK: &str = ".openomsi-download";

/// `out` is ours to write in.
pub fn mark(out: &Path) -> Result<()> {
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join(MARK), "")?;
    Ok(())
}

/// Refuses a folder with files that no download of ours put there: an OMSI 2 with mods would
/// get every file of the same name written over.
pub fn check_target(out: &Path) -> Result<()> {
    if out.join(MARK).is_file() {
        return Ok(());
    }
    match std::fs::read_dir(out) {
        Ok(files) => {
            // (Finder and Explorer leave files of their own in an empty folder)
            let own = |n: &std::ffi::OsStr| {
                n.to_string_lossy().starts_with('.') || n.eq_ignore_ascii_case("desktop.ini")
            };
            if files.flatten().any(|f| !own(&f.file_name())) {
                bail!(
                    "{} has files in it already: choose an empty folder for the download",
                    out.display()
                );
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Downloads the depots into `out` (the OMSI 2 folder), `threads` chunks at a time.
pub fn download(
    cdn: &Cdn,
    jobs: &[DepotJob],
    out: &Path,
    threads: usize,
    progress: &Progress,
) -> Result<Report> {
    check_target(out)?;
    mark(out)?;
    // lay the files out: folders, and every file at its final size
    let mut tasks = Vec::new();
    let mut report = Report::default();
    let mut needed = 0u64;
    let total: u64 = jobs.iter().map(|j| j.manifest.size).sum();
    progress.total.store(total, Ordering::Relaxed);
    let mut plans = Vec::new();
    for job in jobs {
        for f in &job.manifest.files {
            let path = out.join(safe_rel(&f.name)?);
            if f.flags & FLAG_DIRECTORY != 0 {
                std::fs::create_dir_all(&path)?;
                continue;
            }
            if f.flags & FLAG_SYMLINK != 0 {
                // (OMSI's depots have none; a link's target is not downloaded)
                continue;
            }
            let existed = std::fs::metadata(&path)
                .map(|m| m.is_file() && m.len() == f.size)
                .unwrap_or(false);
            if !existed {
                needed += f.size;
            }
            plans.push((job, f, path, existed));
        }
    }
    if let Some(free) = free_space(out)
        && free < needed + (512 << 20)
    {
        bail!(
            "not enough space: the download needs {} MB more, the disk has {} MB free",
            needed >> 20,
            free >> 20
        );
    }
    for (job, f, path, existed) in plans {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("creating {}", path.display()))?;
        if file.metadata()?.len() != f.size {
            file.set_len(f.size)?;
        }
        report.files += 1;
        if f.chunks.is_empty() {
            continue;
        }
        for chunk in &f.chunks {
            tasks.push(Task {
                depot: job.depot_id,
                key: &job.key,
                path: path.clone(),
                existed,
                chunk,
            });
        }
    }
    // the chunks, several at a time
    let next = AtomicUsize::new(0);
    let fetched = AtomicUsize::new(0);
    let kept = AtomicUsize::new(0);
    let failure: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                loop {
                    if progress.cancel.load(Ordering::Relaxed) || failure.lock().unwrap().is_some()
                    {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(t) = tasks.get(i) else { return };
                    match run_task(cdn, t) {
                        Ok(true) => {
                            fetched.fetch_add(1, Ordering::Relaxed);
                            progress
                                .fetched
                                .fetch_add(t.chunk.compressed as u64, Ordering::Relaxed);
                            progress
                                .done
                                .fetch_add(t.chunk.original as u64, Ordering::Relaxed);
                        }
                        Ok(false) => {
                            kept.fetch_add(1, Ordering::Relaxed);
                            progress
                                .done
                                .fetch_add(t.chunk.original as u64, Ordering::Relaxed);
                        }
                        Err(e) => {
                            failure.lock().unwrap().get_or_insert(e);
                            return;
                        }
                    }
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().unwrap() {
        return Err(e);
    }
    if progress.cancel.load(Ordering::Relaxed) {
        bail!("download stopped");
    }
    report.chunks_fetched = fetched.into_inner();
    report.chunks_kept = kept.into_inner();
    report.bytes_fetched = progress.fetched.load(Ordering::Relaxed);
    Ok(report)
}

/// Fetches one chunk unless it is already on disk; true when it was fetched.
fn run_task(cdn: &Cdn, t: &Task) -> Result<bool> {
    if t.existed {
        let f = File::open(&t.path)?;
        let mut buf = vec![0u8; t.chunk.original as usize];
        if read_at(&f, &mut buf, t.chunk.offset).is_ok() && content::adler(&buf) == t.chunk.crc {
            return Ok(false);
        }
    }
    let data = cdn.chunk(t.depot, t.key, t.chunk)?;
    let f = OpenOptions::new().write(true).open(&t.path)?;
    write_at(&f, &data, t.chunk.offset).with_context(|| format!("writing {}", t.path.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_other_files_is_not_written_in() {
        let d = std::env::temp_dir().join(format!("openomsi_steam_target_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(check_target(&d).is_ok(), "not there yet");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(".DS_Store"), "").unwrap();
        assert!(check_target(&d).is_ok(), "empty");
        std::fs::write(d.join("Omsi.exe"), "mine").unwrap();
        assert!(check_target(&d).is_err());
        mark(&d).unwrap();
        assert!(check_target(&d).is_ok(), "a download of ours goes on");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn paths_stay_inside() {
        assert_eq!(
            safe_rel("Vehicles/MAN_SD202/SD202.bus").unwrap(),
            PathBuf::from("Vehicles/MAN_SD202/SD202.bus")
        );
        assert!(safe_rel("../x").is_err());
        assert!(safe_rel("/etc/x").is_err());
        assert!(safe_rel("maps/../../x").is_err());
    }
}
