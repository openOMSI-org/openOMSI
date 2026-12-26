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

/// Write the files into `dir`; one that is there as it should be is left alone. Files this
/// version wrote before are only checked by their size, not read again at every start.
fn write_to(dir: &Path) -> std::io::Result<()> {
    let stamp = dir.join("version");
    let known = std::fs::read_to_string(&stamp).is_ok_and(|s| s == env!("BUILTIN_HASH"));
    for (rel, bytes) in FILES {
        let path = dir.join(rel);
        let same = if known {
            std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64)
        } else {
            std::fs::read(&path).is_ok_and(|b| b == *bytes)
        };
        if same {
            continue;
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&path, bytes)?;
    }
    if !known {
        std::fs::create_dir_all(dir)?;
        std::fs::write(&stamp, env!("BUILTIN_HASH"))?;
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
        // another version's files of the same size are put right as well
        std::fs::write(&cfg, vec![b'x'; whole.len()]).unwrap();
        std::fs::write(dir.join("version"), "older").unwrap();
        write_to(&dir).unwrap();
        assert_eq!(std::fs::read(&cfg).unwrap(), whole);
        std::fs::remove_dir_all(&dir).ok();
    }
}
