//! Writing a file whole or not at all (#4516).
//!
//! `std::fs::write` empties the file before it writes: on a full disk the launcher's
//! `launcher.json` and `settings.cfg` were left empty, and the next start read every setting
//! (language, folders, graphics) as its default.

use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SendError, Sender, channel};

/// Write `bytes` to `path` through a file beside it that is moved into place once it is
/// complete; on any error the old file is left as it was and the half-written one removed.
/// The new file has the permissions of the old one.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let (file, tmp) = new_beside(path)?;
    #[cfg(unix)]
    if let Ok(old) = std::fs::metadata(path) {
        use std::os::unix::fs::PermissionsExt;
        let mode = old.permissions().mode() & 0o777 | 0o600;
        // (a phone's shared storage has no permissions to set)
        let _ = file.set_permissions(std::fs::Permissions::from_mode(mode));
    }
    publish(file, &tmp, path, bytes)
}

/// A new file beside `path`, this call's own: the launcher's requests write from several threads.
fn new_beside(path: &Path) -> std::io::Result<(File, PathBuf)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        name.push(format!(".tmp{}-{n}", std::process::id()));
        let tmp = path.with_file_name(name);
        match File::create_new(&tmp) {
            Ok(file) => return Ok((file, tmp)),
            // (left by a program that was killed and had the same process id)
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

fn publish(mut file: File, tmp: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // (a full disk can report itself only when the data is flushed)
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let moved = written.and_then(|()| std::fs::rename(tmp, path));
    if moved.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    moved
}

type Job = Box<dyn FnOnce() + Send>;

/// Runs `job` on the one thread that writes for the frame's thread, after the jobs handed
/// over before it: a flush to a hard disk takes tens of milliseconds.
pub fn write_later(job: impl FnOnce() + Send + 'static) {
    static JOBS: std::sync::LazyLock<Sender<Job>> = std::sync::LazyLock::new(|| {
        let (jobs, queued) = channel::<Job>();
        // (no thread: the channel is closed, and each job runs where it was handed over)
        let _ = std::thread::Builder::new()
            .name("file writes".into())
            .spawn(move || queued.into_iter().for_each(|job| job()));
        jobs
    });
    if let Err(SendError(job)) = JOBS.send(Box::new(job)) {
        job();
    }
}

/// Waits for the jobs handed to [`write_later`] so far: before their files are read again,
/// and before the game ends or goes into the background. Not for a job itself.
pub fn writes_done() {
    let (done, wait) = channel();
    write_later(move || {
        let _ = done.send(());
    });
    let _ = wait.recv();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("omsi-whole-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn replaces_the_old_file() {
        let d = dir("replace");
        let p = d.join("settings.cfg");
        std::fs::write(&p, "language=zh\n").unwrap();
        write_whole(&p, b"language=en\n").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "language=en\n");
        assert_eq!(
            std::fs::read_dir(&d).unwrap().count(),
            1,
            "no file left beside it"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_written_again_keeps_its_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("mode");
        let p = d.join("server.cfg");
        let mode = || std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        write_whole(&p, b"a").unwrap();
        for wanted in [0o600, 0o640, 0o664] {
            std::fs::set_permissions(&p, PermissionsExt::from_mode(wanted)).unwrap();
            write_whole(&p, b"b").unwrap();
            assert_eq!(mode(), wanted, "{:o}", mode());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn later_writes_keep_their_order_and_are_waited_for() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        for i in 0..20 {
            let seen = seen.clone();
            write_later(move || {
                // (slow as a flush is: a later job may not overtake it)
                let ms = if i < 3 { 20 } else { 0 };
                std::thread::sleep(std::time::Duration::from_millis(ms));
                seen.lock().unwrap().push(i);
            });
        }
        writes_done();
        assert_eq!(*seen.lock().unwrap(), (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let d = dir("fail");
        let p = d.join("launcher.json");
        std::fs::write(&p, "{\"language\":\"zh\"}").unwrap();
        let (file, tmp) = new_beside(&p).unwrap();
        drop(file);
        // (opened for reading: the write fails, as on a full disk)
        assert!(publish(File::open(&tmp).unwrap(), &tmp, &p, b"{}").is_err());
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "{\"language\":\"zh\"}"
        );
        assert!(!tmp.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn writes_that_overlap_each_publish_a_whole_file() {
        let d = dir("overlap");
        let p = d.join("launcher.json");
        let (a, a_tmp) = new_beside(&p).unwrap();
        let (b, b_tmp) = new_beside(&p).unwrap();
        publish(a, &a_tmp, &p, b"{\"root\":\"AAAA\"}\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "{\"root\":\"AAAA\"}\n"
        );
        publish(b, &b_tmp, &p, b"{}\n").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{}\n");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failed_write_leaves_another_writers_file_alone() {
        let d = dir("others");
        let p = d.join("launcher.json");
        let (a, a_tmp) = new_beside(&p).unwrap();
        let (b, b_tmp) = new_beside(&p).unwrap();
        drop(b);
        assert!(publish(File::open(&b_tmp).unwrap(), &b_tmp, &p, b"{}").is_err());
        assert!(!b_tmp.exists() && a_tmp.exists());
        publish(a, &a_tmp, &p, b"whole").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "whole");
        let _ = std::fs::remove_dir_all(&d);
    }
}
