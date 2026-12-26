//! Several mods with the same file, and mods installed again or deleted half-way: no version
//! of a file is lost, and each goes with its own mod (#4686). The versions of `Fonts/x.oft`
//! are told by their sizes.

use super::*;
use crate::mods::{self, replaced};

const X: &str = "Fonts/x.oft";

/// A content folder with the mods `(name, size)` installed in turn, each with its version of
/// `x.oft` and a file of its own.
fn content_with(tag: &str, mods: &[(&str, usize)]) -> (PathBuf, PathBuf) {
    let dir = tmp(tag);
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    for (name, size) in mods {
        put(&dir, &content, name, &[("x.oft", *size), (name, 5)]);
    }
    (dir, content)
}

/// Install the mod `name` with the fonts `(file, size)`.
fn put(dir: &Path, content: &Path, name: &str, fonts: &[(&str, usize)]) {
    let files: Vec<(String, usize)> = fonts
        .iter()
        .map(|(f, n)| (format!("{name}/Fonts/{}", font(f)), *n))
        .collect();
    let files: Vec<(&str, usize)> = files.iter().map(|(f, n)| (f.as_str(), *n)).collect();
    install_all(dir, content, &[(name, &files)]);
}

fn font(f: &str) -> String {
    if f.ends_with(".oft") {
        f.to_string()
    } else {
        format!("{f}.oft")
    }
}

fn size(content: &Path, rel: &str) -> Option<u64> {
    std::fs::metadata(content.join(rel)).map(|m| m.len()).ok()
}

fn switch(content: &Path, name: &str, on: bool) {
    mods::set_enabled(content, &mod_id(content, name), on).unwrap();
}

fn delete(content: &Path, name: &str) {
    mods::remove(content, &mod_id(content, name)).unwrap();
}

/// What is left in `Mods/replaced`.
fn aside(content: &Path) -> Vec<String> {
    std::fs::read_dir(content.join("Mods").join(replaced::REPLACED))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_mod_between_two_others_is_switched_off_and_on() {
    let (dir, c) = content_with("stack-off", &[("A", 10), ("B", 20), ("C", 30)]);
    assert_eq!(size(&c, X), Some(30));
    switch(&c, "B", false);
    assert_eq!(size(&c, X), Some(30), "C is on top: its version stays");
    switch(&c, "C", false);
    assert_eq!(size(&c, X), Some(10), "B is off: the original, not B's");
    switch(&c, "C", true);
    switch(&c, "B", true);
    assert_eq!(size(&c, X), Some(20), "B switched on last: it is on top");
    switch(&c, "C", false);
    assert_eq!(size(&c, X), Some(20));
    switch(&c, "B", false);
    assert_eq!(size(&c, X), Some(10));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mod_between_two_others_is_deleted() {
    let (dir, c) = content_with("stack-delete", &[("A", 10), ("B", 20), ("C", 30)]);
    delete(&c, "B");
    assert_eq!(size(&c, X), Some(30), "C's version stays");
    delete(&c, "C");
    assert_eq!(size(&c, X), Some(10), "the original is back");
    assert!(aside(&c).is_empty(), "{:?}", aside(&c));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_mod_under_two_others_goes_and_comes_back() {
    let (dir, c) = content_with("stack-base", &[("A", 10), ("B", 20), ("C", 30)]);
    switch(&c, "A", false);
    assert_eq!(size(&c, X), Some(30));
    switch(&c, "A", true);
    assert_eq!(size(&c, X), Some(30));
    switch(&c, "C", false);
    assert_eq!(size(&c, X), Some(20));
    switch(&c, "B", false);
    assert_eq!(size(&c, X), Some(10));
    switch(&c, "B", true);
    switch(&c, "C", true);
    delete(&c, "A");
    assert_eq!(size(&c, X), Some(30), "C's version stays");
    switch(&c, "C", false);
    assert_eq!(size(&c, X), Some(20), "then B's");
    switch(&c, "B", false);
    assert_eq!(size(&c, X), None, "A's went with it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every order of switching three mods off and on again: each time, the version there is the
/// one of the mod last switched on among those that are on, and the original when none is.
#[test]
fn any_order_of_switching_three_mods_keeps_every_version() {
    let (dir, c) = content_with("stack-orders", &[("A", 10), ("B", 20), ("C", 30)]);
    let of = |n: &str| match n {
        "A" => 10,
        "B" => 20,
        _ => 30,
    };
    // (the replacing mods that are on, the top one last)
    let mut on = vec!["B", "C"];
    let mut base = true;
    let mut seed = 7u32;
    for step in 0..120 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let n = ["A", "B", "C"][(seed >> 16) as usize % 3];
        if n == "A" {
            base = !base;
            switch(&c, n, base);
        } else if on.contains(&n) {
            on.retain(|x| *x != n);
            switch(&c, n, false);
        } else {
            on.push(n);
            switch(&c, n, true);
        }
        let want = on.last().copied().or(base.then_some("A")).map(of);
        assert_eq!(size(&c, X), want, "step {step}: {n}; on: {on:?}, A: {base}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Installed again, a replacing mod goes to the top with its new version, and the mod that
/// lay on it keeps its own.
#[test]
fn a_mod_between_two_others_installed_again_goes_to_the_top() {
    let (dir, c) = content_with("stack-again", &[("A", 10), ("B", 20), ("C", 30)]);
    put(&dir, &c, "B", &[("x.oft", 25)]);
    assert_eq!(size(&c, X), Some(25));
    switch(&c, "B", false);
    assert_eq!(size(&c, X), Some(30), "C's version is not lost");
    switch(&c, "C", false);
    assert_eq!(size(&c, X), Some(10));
    switch(&c, "B", true);
    assert_eq!(size(&c, X), Some(25), "the new version, not the first");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The mod whose file was replaced, installed again: its new version goes under the replacing
/// mod's, which was lost.
#[test]
fn the_replaced_mod_installed_again_leaves_the_replacing_version_on_top() {
    let (dir, c) = content_with("stack-base-again", &[("A", 10), ("B", 20), ("C", 30)]);
    put(&dir, &c, "A", &[("x.oft", 15)]);
    assert_eq!(size(&c, X), Some(30));
    switch(&c, "C", false);
    assert_eq!(size(&c, X), Some(20));
    switch(&c, "B", false);
    assert_eq!(size(&c, X), Some(15), "the new version of the original");
    switch(&c, "B", true);
    assert_eq!(size(&c, X), Some(20));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A replacing mod installed again while it is off, in a version without the file: the file
/// is the other mod's alone now, and neither switching the mod off nor deleting it takes it.
#[test]
fn a_new_version_without_the_replaced_file_leaves_it_alone() {
    for remove in [false, true] {
        let (dir, c) = content_with("stack-dropped", &[("A", 10), ("B", 20)]);
        switch(&c, "B", false);
        put(&dir, &c, "B", &[("d.oft", 40)]);
        assert_eq!((size(&c, X), size(&c, "Fonts/d.oft")), (Some(10), Some(40)));
        if remove {
            delete(&c, "B");
        } else {
            switch(&c, "B", false);
        }
        assert_eq!((size(&c, X), size(&c, "Fonts/d.oft")), (Some(10), None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A mod switched off whose place another one took, then installed again: the other mod's
/// file is put aside and comes back.
#[test]
fn a_mod_installed_again_over_the_one_that_took_its_place_gives_it_back() {
    let (dir, c) = content_with("stack-taken", &[("A", 10)]);
    switch(&c, "A", false);
    put(&dir, &c, "B", &[("x.oft", 20)]);
    put(&dir, &c, "A", &[("x.oft", 15)]);
    assert_eq!(size(&c, X), Some(15));
    delete(&c, "A");
    assert_eq!(size(&c, X), Some(20), "B's file was not lost");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The launcher closed while the folder of a deleted mod was being removed: the next one
/// removes the rest, and the mod can be installed and deleted again.
#[test]
fn a_delete_cut_short_at_the_end_is_finished_by_the_next_launcher() {
    let (dir, c) = content_with("deleted-left", &[("A", 10)]);
    delete(&c, "A");
    let left = c
        .join("Mods")
        .join(replaced::REPLACED)
        .join(".deleted-1-A/on/Fonts");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("x.oft"), [0u8; 10]).unwrap();
    put(&dir, &c, "A", &[("x.oft", 15)]);
    delete(&c, "A");
    put(&dir, &c, "A", &[("x.oft", 15)]);
    cleanup_stale(&dir.join("data"), Some(&c));
    assert!(aside(&c).is_empty(), "{:?}", aside(&c));
    assert_eq!(size(&c, X), Some(15), "the mod installed since stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The launcher closed before a delete was through: the mod is still listed, its files go
/// back into their places, and it can be deleted.
#[test]
fn a_delete_cut_short_before_its_end_is_put_back_by_the_next_launcher() {
    let (dir, c) = content_with("deleting-left", &[("A", 10), ("B", 20)]);
    let (own, b) = ("Fonts/B.oft", mod_id(&c, "B"));
    // (a process that is gone; B's paths and versions are aside, A's file is back)
    let trash = c
        .join("Mods")
        .join(replaced::REPLACED)
        .join(format!(".deleting-{}-{b}", u32::MAX - 1));
    let kept = c.join("Mods").join(replaced::REPLACED).join(&b).join(X);
    for (from, to) in [
        (c.join(own), trash.join("on").join(own)),
        (c.join(X), trash.join("versions").join(X)),
        (kept, c.join(X)),
    ] {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(from, to).unwrap();
    }
    assert_eq!(mod_id(&c, "B"), b, "still listed");
    cleanup_stale(&dir.join("data"), Some(&c));
    assert!(!trash.exists());
    assert_eq!((size(&c, X), size(&c, own)), (Some(20), Some(5)));
    delete(&c, "B");
    assert_eq!((size(&c, X), size(&c, own)), (Some(10), None));
    let _ = std::fs::remove_dir_all(&dir);
}
