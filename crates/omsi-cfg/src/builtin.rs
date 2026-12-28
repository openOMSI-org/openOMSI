//! The content openOMSI brings itself: an empty, flat map for trying vehicles out (#712) and
//! a test track with a training yard. It is written into `builtin` in the settings folder and
//! searched after everything else, so a map of the same name the player has installed wins.
//! Its files name roads, objects and textures of the OMSI 2 installation; nothing of OMSI's is
//! in them.

use std::path::{Path, PathBuf};

/// The files of `src/builtin`, by their place under the content root (see `build.rs`).
const FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/builtin.rs"));

/// The content root with openOMSI's own content, written there the first time it is asked
/// for. None (logged once) where the settings folder cannot be written.
pub fn content_root() -> Option<PathBuf> {
    static ROOT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = crate::folders::user_dir()?.join("builtin");
        match write_to(&dir) {
            Ok(()) => Some(dir),
            Err(e) => {
                log::warn!("openOMSI's own content in {}: {e}", dir.display());
                None
            }
        }
    })
    .clone()
}

/// Is `path` a file of openOMSI's own content?
pub fn is_ours(path: &Path) -> bool {
    content_root().is_some_and(|root| path.starts_with(root))
}

/// Write the files into `dir`; one that is there as it should be is left alone. Every byte is
/// compared at every start, so a damaged file of the right size is put right too. What another
/// version wrote and this one does not have is removed, by the list that version left.
fn write_to(dir: &Path) -> std::io::Result<()> {
    let list = dir.join("files.txt");
    let before = std::fs::read_to_string(&list).unwrap_or_default();
    for old in before.lines() {
        let ours = FILES.binary_search_by_key(&old, |f| f.0).is_ok();
        let inside = Path::new(old)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !ours && inside {
            std::fs::remove_file(dir.join(old)).ok();
        }
    }
    for (rel, bytes) in FILES {
        let path = dir.join(rel);
        if std::fs::read(&path).is_ok_and(|b| b == *bytes) {
            continue;
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&path, bytes)?;
    }
    let now: String = FILES.iter().map(|f| format!("{}\n", f.0)).collect();
    if before != now {
        std::fs::write(&list, now)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_are_written_and_a_damaged_one_is_put_right() {
        let dir = std::env::temp_dir().join(format!("openomsi-builtin-{}", std::process::id()));
        write_to(&dir).unwrap();
        for (rel, bytes) in FILES {
            assert_eq!(std::fs::read(dir.join(rel)).unwrap(), *bytes, "{rel}");
        }
        let cfg = dir.join("maps/openOMSI Test Area/global.cfg");
        let whole = std::fs::read(&cfg).unwrap();
        std::fs::write(&cfg, "cut short").unwrap();
        write_to(&dir).unwrap();
        assert_eq!(std::fs::read(&cfg).unwrap(), whole);
        // damage that keeps the length is seen as well
        std::fs::write(&cfg, vec![b'x'; whole.len()]).unwrap();
        write_to(&dir).unwrap();
        assert_eq!(std::fs::read(&cfg).unwrap(), whole);
        // a file of another version goes, one the player put there stays
        let list = dir.join("files.txt");
        let (old, own) = (dir.join("maps/old.cti"), dir.join("maps/own.cti"));
        std::fs::write(&old, "old").unwrap();
        std::fs::write(&own, "own").unwrap();
        let names = std::fs::read_to_string(&list).unwrap();
        std::fs::write(&list, format!("{names}maps/old.cti\n")).unwrap();
        write_to(&dir).unwrap();
        assert!(!old.exists() && own.exists());
        assert_eq!(std::fs::read_to_string(&list).unwrap(), names);
        std::fs::remove_dir_all(&dir).ok();
    }
}
