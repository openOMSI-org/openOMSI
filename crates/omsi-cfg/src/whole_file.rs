//! Writing a file whole or not at all (#4516).
//!
//! `std::fs::write` empties the file before it writes: on a full disk the launcher's
//! `launcher.json` and `settings.cfg` were left empty, and the next start read every setting
//! (language, folders, graphics) as its default.

use std::io::Write;
use std::path::Path;
use std::sync::mpsc::{SendError, Sender, channel};

/// Write `bytes` to `path` through a file beside it that is moved into place once it is
/// complete; on any error the old file is left as it was and the half-written one removed.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tmp{}", std::process::id()));
    let tmp = path.with_file_name(name);
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        // (a full disk can report itself only when the data is flushed)
        f.sync_all()
    })();
    let moved = written.and_then(|()| std::fs::rename(&tmp, path));
    if moved.is_err() {
        let _ = std::fs::remove_file(&tmp);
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
        // the file beside it cannot be made (a folder is in the way), as on a full disk
        let tmp = d.join(format!("launcher.json.tmp{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(write_whole(&p, b"").is_err());
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "{\"language\":\"zh\"}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
