//! The previews that took the launcher down, left out until the next version.

use std::path::{Path, PathBuf};

/// Names the bus whose preview is being read and placed, until it is in the picture.
pub(super) fn placing_mark() -> PathBuf {
    preview_guard_path(
        &omsi_launcher_lib::data_dir(),
        "placing",
        omsi_platform::VERSION,
    )
}

/// There while a bus is read beside the shaders: an end then may be the driver's or the bus's.
pub(super) fn ahead_mark() -> PathBuf {
    preview_guard_path(
        &omsi_launcher_lib::data_dir(),
        "ahead",
        omsi_platform::VERSION,
    )
}

fn preview_guard_path(dir: &Path, kind: &str, version: &str) -> PathBuf {
    // A newer renderer or loader must get a chance to retry previews an older one failed.
    dir.join(format!("showroom-{kind}-{version}.txt"))
}

/// A computer switched off or a launcher closed by force is no hang: it takes two.
const TRIES: usize = 2;

pub(super) fn preview_is_skipped(dir: &Path, version: &str, bus: &str) -> bool {
    let mark = preview_guard_path(dir, "placing", version);
    let skip = preview_guard_path(dir, "skip", version);
    if std::fs::read_to_string(&mark).is_ok_and(|b| b.trim() == bus.trim()) {
        log::warn!(
            "showroom: the preview of {bus} did not finish when it was last tried; after {TRIES} times it is left out for this version ({})",
            skip.display()
        );
        let _ = std::fs::remove_file(mark);
        let mut list = std::fs::read_to_string(&skip).unwrap_or_default();
        list.push_str(bus.trim());
        list.push('\n');
        let _ = std::fs::write(&skip, list);
    }
    std::fs::read_to_string(skip)
        .is_ok_and(|t| t.lines().filter(|b| b.trim() == bus.trim()).count() >= TRIES)
}

/// The bus is in the picture: what stopped it before was not the bus.
pub(super) fn preview_worked(dir: &Path, version: &str, bus: &str) {
    let skip = preview_guard_path(dir, "skip", version);
    let Ok(list) = std::fs::read_to_string(&skip) else {
        return;
    };
    let left: String = list
        .lines()
        .filter(|b| b.trim() != bus.trim())
        .map(|b| format!("{b}\n"))
        .collect();
    if left != list {
        let _ = std::fs::write(&skip, left);
    }
}

/// The launcher ends in order, leaves the screen or starts a drive while a preview is being
/// placed: that is no hang, and the bus must not be left out of the previews from then on.
pub(crate) fn clear_placing_mark() {
    let _ = std::fs::remove_file(placing_mark());
    let _ = std::fs::remove_file(ahead_mark());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_preview_failures_do_not_block_a_new_version() {
        let dir = std::env::temp_dir().join(format!(
            "openomsi-preview-old-failures-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bus = "Vehicles/test/bus.bus";
        std::fs::write(dir.join("showroom-skip.txt"), bus).unwrap();
        std::fs::write(dir.join("showroom-placing.txt"), bus).unwrap();
        std::fs::write(preview_guard_path(&dir, "skip", "0.1.1"), bus).unwrap();
        std::fs::write(preview_guard_path(&dir, "placing", "0.1.1"), bus).unwrap();

        assert!(!preview_is_skipped(&dir, "0.1.2", bus));
        assert!(!preview_guard_path(&dir, "skip", "0.1.2").exists());
        assert!(preview_guard_path(&dir, "placing", "0.1.1").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_preview_unfinished_twice_is_blocked_in_the_same_version() {
        let dir = std::env::temp_dir().join(format!(
            "openomsi-preview-current-failure-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bus = "Vehicles/test/bus.bus";
        let mark = preview_guard_path(&dir, "placing", "0.1.1");
        std::fs::write(&mark, bus).unwrap();
        assert!(!preview_is_skipped(&dir, "0.1.1", bus), "once is no hang");
        assert!(!mark.exists());
        preview_worked(&dir, "0.1.1", bus);
        std::fs::write(&mark, bus).unwrap();
        assert!(!preview_is_skipped(&dir, "0.1.1", bus), "it worked since");
        std::fs::write(&mark, bus).unwrap();

        assert!(preview_is_skipped(&dir, "0.1.1", bus));
        assert!(!mark.exists());
        assert!(preview_is_skipped(&dir, "0.1.1", bus));
        assert!(!preview_is_skipped(
            &dir,
            "0.1.1",
            "Vehicles/test/other.bus"
        ));
        assert!(!preview_is_skipped(&dir, "0.1.2", bus));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
