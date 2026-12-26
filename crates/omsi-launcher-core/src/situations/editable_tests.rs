//! Which saved situations may be changed: judged where each file really lies (#4898).

use super::*;

/// A folder of its own for one test, removed afterwards.
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("omsi-situations-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn file(&self, rel: &str) -> PathBuf {
        let f = self.0.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "[name]\nslot\n").unwrap();
        f
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_content_save_is_editable_and_an_original_one_is_not() {
    let d = Dir::new("plain");
    let (content, original) = (d.0.join("content"), d.0.join("OMSI 2"));
    let mine = d.file("content/maps/Grundorf/Saves/a.osn");
    let theirs = d.file("OMSI 2/maps/Grundorf/Saves/b.osn");
    let editable = [content.clone()];
    assert!(editable_file(&mine, &editable, Some(&original)));
    assert!(!editable_file(&theirs, &editable, Some(&original)));
    // (a content folder that is the installation makes nothing in it editable)
    assert!(!editable_file(
        &theirs,
        &[original.clone()],
        Some(&original)
    ));
    // (a file that cannot be resolved stays read-only)
    let gone = content.join("maps/Grundorf/Saves/gone.osn");
    assert!(!editable_file(&gone, &editable, Some(&original)));
}

#[test]
fn nested_folders_are_judged_by_where_the_file_lies() {
    // the content folder inside the installation: its own saves stay the player's
    let d = Dir::new("nested");
    let original = d.0.join("OMSI 2");
    let content = original.join("openOMSI content");
    let mine = d.file("OMSI 2/openOMSI content/maps/G/Saves/a.osn");
    let theirs = d.file("OMSI 2/maps/G/Saves/b.osn");
    assert!(editable_file(&mine, &[content.clone()], Some(&original)));
    assert!(!editable_file(&theirs, &[content], Some(&original)));
    // the installation inside the content folder: its saves stay read-only
    let d2 = Dir::new("around");
    let content = d2.0.clone();
    let original = d2.0.join("OMSI 2");
    let theirs = d2.file("OMSI 2/maps/G/Saves/b.osn");
    let mine = d2.file("maps/G/Saves/a.osn");
    assert!(!editable_file(&theirs, &[content.clone()], Some(&original)));
    assert!(editable_file(&mine, &[content], Some(&original)));
}

/// A content `Saves` folder linked into the installation (where the system lets a test make
/// a link): the original saves reached through it stay read-only.
#[test]
fn a_linked_saves_folder_does_not_open_the_originals() {
    let d = Dir::new("linked");
    let original = d.0.join("OMSI 2");
    let theirs = d.file("OMSI 2/maps/G/Saves/b.osn");
    let content = d.0.join("content");
    std::fs::create_dir_all(content.join("maps/G")).unwrap();
    let link = content.join("maps/G/Saves");
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(theirs.parent().unwrap(), &link);
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(theirs.parent().unwrap(), &link);
    if made.is_err() {
        eprintln!("no symbolic link could be made here; skipped");
        return;
    }
    let through = link.join("b.osn");
    assert!(through.is_file());
    assert!(!editable_file(&through, &[content], Some(&original)));
}
