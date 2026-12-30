//! One path per file: on a file system that ignores case `Vehicles/a.dds` and
//! `vehicles/a.dds` are one picture, which would be loaded and drawn as two.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(crate) fn one_spelling(found: PathBuf) -> PathBuf {
    static SEEN: std::sync::OnceLock<Mutex<HashMap<Vec<u8>, PathBuf>>> = std::sync::OnceLock::new();
    let mut key = found.as_os_str().as_encoded_bytes().to_ascii_lowercase();
    if cfg!(windows) {
        key.iter_mut()
            .filter(|b| **b == b'\\')
            .for_each(|b| *b = b'/');
    }
    let mut seen = SEEN.get_or_init(Default::default).lock();
    let first = seen.entry(key).or_insert_with(|| found.clone());
    if *first == found {
        return found;
    }
    if same_file(first, &found) {
        return first.clone();
    }
    found
}

#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(a: &Path, _: &Path) -> bool {
    cfg!(windows) && a.exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_spellings_of_one_file_give_one_path() {
        let dir = std::env::temp_dir().join(format!("omsi-spelling-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Cars")).unwrap();
        std::fs::write(dir.join("Cars/red.dds"), b"1").unwrap();
        let (a, b) = (dir.join("Cars/red.dds"), dir.join("cars/RED.dds"));
        let ignores_case = b.exists();
        assert_eq!(one_spelling(a.clone()), a);
        // (two files of their own where case tells them apart)
        assert_eq!(
            one_spelling(b.clone()).as_os_str() == a.as_os_str(),
            ignores_case
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
