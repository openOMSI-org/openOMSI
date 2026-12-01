//! Writing a settings file whole or not at all (#4516).
//!
//! `std::fs::write` empties the file before it writes: on a full disk the launcher's
//! `launcher.json` and `settings.cfg` were left empty, and the next start read every setting
//! (language, folders, graphics) as its default.

use std::io::Write;
use std::path::Path;

/// Write `bytes` to `path` through a file beside it that is moved into place once it is
/// complete; on any error the old file is left as it was and the half-written one removed.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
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
