//! The content openOMSI brings itself: an empty, flat map for trying vehicles out (#712).
//! It is written into `builtin` in the settings folder and searched after everything else,
//! so a map of the same name the player has installed wins. Its files name textures of the
//! OMSI 2 installation; nothing of OMSI's is in them.

use std::path::{Path, PathBuf};

/// The files, by their place under the content root.
const FILES: [(&str, &str); 2] = [
    (
        "maps/openOMSI Test Area/global.cfg",
        include_str!("builtin/maps/openOMSI Test Area/global.cfg"),
    ),
    (
        "maps/openOMSI Test Area/flat.map",
        include_str!("builtin/maps/openOMSI Test Area/flat.map"),
    ),
];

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

/// Write the files into `dir`; one that is there as it should be is left alone.
fn write_to(dir: &Path) -> std::io::Result<()> {
    for (rel, text) in FILES {
        let path = dir.join(rel);
        if std::fs::read(&path).is_ok_and(|b| b == text.as_bytes()) {
            continue;
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&path, text)?;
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
        let cfg = dir.join(FILES[0].0);
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), FILES[0].1);
        std::fs::write(&cfg, "cut short").unwrap();
        write_to(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), FILES[0].1);
        assert!(dir.join(FILES[1].0).is_file());
        std::fs::remove_dir_all(&dir).ok();
    }
}
