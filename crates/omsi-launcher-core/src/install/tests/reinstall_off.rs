//! A mod installed again while it is switched off: it is on with the new files, and its old
//! copy neither stands in the way of switching it off nor takes another mod's file (#4693).

use super::*;

/// A mod installed again while it is switched off is on again with the new files, keeps
/// what only its old copy had, and can be switched off and on again: its old copy no longer
/// waits in `Mods/disabled`, in the way of switching it off.
#[test]
fn a_switched_off_mod_installed_again_can_be_switched_off() {
    use crate::mods;
    let dir = tmp("reinstall-off");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let install = |files: &[(&str, usize)]| {
        let zip = dir.join("Pack.zip");
        write_zip(&zip, files);
        let p = run_blocking(
            content.clone(),
            None,
            zip,
            InstallMode::Extract,
            None,
            false,
        );
        assert_eq!(p.state, "done", "{p:?}");
    };
    install(&[("Pack/Fonts/a.oft", 10), ("Pack/Fonts/old.oft", 10)]);
    let id = mods::list(&content)
        .into_iter()
        .find(|m| m.name == "Pack")
        .unwrap()
        .id;
    let size = |f: &str| {
        std::fs::metadata(content.join("Fonts").join(f))
            .map(|m| m.len())
            .ok()
    };
    mods::set_enabled(&content, &id, false).unwrap();
    assert_eq!((size("a.oft"), size("old.oft")), (None, None));

    install(&[("Pack/Fonts/a.oft", 20)]);
    assert_eq!(
        (size("a.oft"), size("old.oft")),
        (Some(20), Some(10)),
        "the new version, and what only the old one had"
    );
    assert!(
        !content.join("Mods").join(mods::DISABLED).join(&id).exists(),
        "no old copy left aside"
    );
    mods::set_enabled(&content, &id, false).unwrap();
    assert_eq!((size("a.oft"), size("old.oft")), (None, None));
    mods::set_enabled(&content, &id, true).unwrap();
    assert_eq!((size("a.oft"), size("old.oft")), (Some(20), Some(10)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file only the old copy of a switched-off mod had, whose place another mod took while it
/// was off: installed again, the mod does not take that place, and its old file is kept as a
/// switched-off mod of its own rather than deleted (#4693 review).
#[test]
fn a_switched_off_mod_installed_again_leaves_another_mods_file_alone() {
    use crate::mods;
    let dir = tmp("reinstall-off-shared");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let install = |name: &str, files: &[(&str, usize)]| {
        let zip = dir.join(format!("{name}.zip"));
        write_zip(&zip, files);
        let p = run_blocking(
            content.clone(),
            None,
            zip,
            InstallMode::Extract,
            None,
            false,
        );
        assert_eq!(p.state, "done", "{p:?}");
    };
    let find = |name: &str| {
        mods::list(&content)
            .into_iter()
            .find(|m| m.name == name)
            .unwrap_or_else(|| panic!("{name} is not listed"))
    };
    let size = |f: &str| {
        std::fs::metadata(content.join("Fonts").join(f))
            .map(|m| m.len())
            .ok()
    };
    install(
        "Pack",
        &[("Pack/Fonts/a.oft", 10), ("Pack/Fonts/shared.oft", 10)],
    );
    let pack = find("Pack").id;
    mods::set_enabled(&content, &pack, false).unwrap();
    install("Other", &[("Other/Fonts/shared.oft", 30)]);
    install("Pack", &[("Pack/Fonts/a.oft", 20)]);
    assert_eq!((size("a.oft"), size("shared.oft")), (Some(20), Some(30)));
    let p = find("Pack");
    assert!(p.enabled);
    assert!(
        !p.paths
            .iter()
            .any(|x| x.eq_ignore_ascii_case("Fonts/shared.oft")),
        "{:?}",
        p.paths
    );
    let old = find("Pack (old copy)");
    assert!(!old.enabled);
    let kept = content.join("Mods").join(mods::DISABLED).join(&old.id);
    assert_eq!(
        std::fs::metadata(kept.join("Fonts/shared.oft"))
            .unwrap()
            .len(),
        10,
        "the old file is kept"
    );
    // switched off and on again: the other mod's file stays where it is
    mods::set_enabled(&content, &pack, false).unwrap();
    assert_eq!((size("a.oft"), size("shared.oft")), (None, Some(30)));
    mods::set_enabled(&content, &pack, true).unwrap();
    assert_eq!((size("a.oft"), size("shared.oft")), (Some(20), Some(30)));
    mods::remove(&content, &old.id).unwrap();
    assert_eq!(size("shared.oft"), Some(30));
    assert!(!kept.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The case above while the old copy cannot be moved as a whole (a file of it in use):
/// `refuse` are the moves that fail. Returns the content folder, Pack's id and the install's
/// warnings.
fn reinstall_off_with_refused(
    name: &str,
    refuse: impl Fn(&Path) -> Vec<PathBuf>,
) -> (PathBuf, PathBuf, String, Vec<String>) {
    use crate::mods;
    let dir = tmp(name);
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let install = |name: &str, files: &[(&str, usize)]| {
        let zip = dir.join(format!("{name}.zip"));
        write_zip(&zip, files);
        let p = run_blocking(
            content.clone(),
            None,
            zip,
            InstallMode::Extract,
            None,
            false,
        );
        assert_eq!(p.state, "done", "{p:?}");
        p.warnings
    };
    install(
        "Pack",
        &[("Pack/Fonts/a.oft", 10), ("Pack/Fonts/shared.oft", 10)],
    );
    let pack = mods::list(&content)
        .into_iter()
        .find(|m| m.name == "Pack")
        .unwrap()
        .id;
    mods::set_enabled(&content, &pack, false).unwrap();
    install("Other", &[("Other/Fonts/shared.oft", 30)]);
    let off = content.join("Mods").join(mods::DISABLED).join(&pack);
    let refused = refuse(&off);
    mods::old_copy::REFUSE
        .lock()
        .unwrap()
        .extend(refused.iter().cloned());
    let warnings = install("Pack", &[("Pack/Fonts/a.oft", 20)]);
    mods::old_copy::REFUSE
        .lock()
        .unwrap()
        .retain(|x| !refused.contains(x));
    (dir, content, pack, warnings)
}

/// The old copy's folder cannot move as a whole, its files can: they are kept as the old
/// copy all the same, and the mod can be switched off and on (#4693 review).
#[test]
fn an_old_copy_that_cannot_move_whole_is_kept_path_by_path() {
    use crate::mods;
    let (dir, content, pack, warnings) =
        reinstall_off_with_refused("reinstall-off-whole-refused", |off| vec![off.to_path_buf()]);
    assert!(warnings.is_empty(), "{warnings:?}");
    let old = mods::list(&content)
        .into_iter()
        .find(|m| m.name == "Pack (old copy)")
        .expect("the old copy is listed");
    let kept = content.join("Mods").join(mods::DISABLED).join(&old.id);
    assert_eq!(
        std::fs::metadata(kept.join("Fonts/shared.oft"))
            .unwrap()
            .len(),
        10
    );
    assert!(
        !content
            .join("Mods")
            .join(mods::DISABLED)
            .join(&pack)
            .exists()
    );
    mods::set_enabled(&content, &pack, false).unwrap();
    mods::set_enabled(&content, &pack, true).unwrap();
    let size = std::fs::metadata(content.join("Fonts/shared.oft"))
        .unwrap()
        .len();
    assert_eq!(size, 30, "the other mod's file stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file of the old copy that cannot move at all stays where it is, still the mod's, and
/// the install says so rather than claiming the mod is wholly on again (#4693 review).
#[test]
fn an_old_copy_file_that_cannot_move_is_kept_and_reported() {
    use crate::mods;
    let (dir, content, pack, warnings) =
        reinstall_off_with_refused("reinstall-off-file-refused", |off| {
            vec![off.to_path_buf(), off.join("Fonts/shared.oft")]
        });
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("Fonts/shared.oft"), "{warnings:?}");
    let off = content.join("Mods").join(mods::DISABLED).join(&pack);
    assert_eq!(
        std::fs::metadata(off.join("Fonts/shared.oft"))
            .unwrap()
            .len(),
        10,
        "the old file is not deleted"
    );
    let list = mods::list(&content);
    let p = list.iter().find(|m| m.name == "Pack").unwrap();
    assert!(
        p.paths
            .iter()
            .any(|x| x.eq_ignore_ascii_case("Fonts/shared.oft")),
        "still the mod's: {:?}",
        p.paths
    );
    assert!(!list.iter().any(|m| m.name == "Pack (old copy)"));
    // (switching off stops before anything moves: the other mod's file stays)
    assert!(mods::set_enabled(&content, &pack, false).is_err());
    let size = std::fs::metadata(content.join("Fonts/shared.oft"))
        .unwrap()
        .len();
    assert_eq!(size, 30);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The size of `rel` in the content folder.
fn size(content: &Path, rel: &str) -> Option<u64> {
    std::fs::metadata(content.join(rel)).map(|m| m.len()).ok()
}

fn switch(content: &Path, name: &str, on: bool) {
    crate::mods::set_enabled(content, &mod_id(content, name), on).unwrap();
}

fn names(content: &Path) -> Vec<String> {
    crate::mods::list(content)
        .into_iter()
        .map(|m| m.name)
        .collect()
}

fn new_content(name: &str) -> (PathBuf, PathBuf) {
    let dir = tmp(name);
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    (dir, content)
}

/// Over had replaced Base's font; installed again while off in a version without it, its old
/// version of that font is not deleted with the old copy: it is kept as a switched-off mod,
/// which replaces the font and gives it back like any other.
#[test]
fn a_version_of_another_mods_file_the_new_one_lacks_is_kept() {
    let (dir, c) = new_content("reinstall-off-version");
    let x = "Fonts/x.oft";
    install_all(
        &dir,
        &c,
        &[
            ("Base", &[("Base/Fonts/x.oft", 10)]),
            (
                "Over",
                &[("Over/Fonts/x.oft", 20), ("Over/Fonts/o.oft", 20)],
            ),
        ],
    );
    switch(&c, "Over", false);
    install_all(&dir, &c, &[("Over", &[("Over/Fonts/o.oft", 30)])]);
    assert_eq!((size(&c, x), size(&c, "Fonts/o.oft")), (Some(10), Some(30)));
    switch(&c, "Over (old copy)", true);
    assert_eq!(size(&c, x), Some(20));
    switch(&c, "Over (old copy)", false);
    assert_eq!(size(&c, x), Some(10));
    switch(&c, "Over", false);
    switch(&c, "Over", true);
    assert_eq!((size(&c, x), size(&c, "Fonts/o.oft")), (Some(10), Some(30)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file the new version has again leaves no old copy behind: neither the one it replaces
/// again, nor one whose other mod is gone, nor its own that another mod took meanwhile.
#[test]
fn what_the_new_version_has_again_leaves_no_old_copy() {
    let x = "Fonts/x.oft";
    let over: &[(&str, usize)] = &[("Over/Fonts/x.oft", 20)];
    let again: &[(&str, usize)] = &[("Over/Fonts/x.oft", 30)];
    for case in ["again", "gone", "taken"] {
        let (dir, c) = new_content(&format!("reinstall-off-{case}"));
        if case != "taken" {
            install_all(&dir, &c, &[("Base", &[("Base/Fonts/x.oft", 10)])]);
        }
        install_all(&dir, &c, &[("Over", over)]);
        switch(&c, "Over", false);
        match case {
            "gone" => drop(crate::mods::remove(&c, &mod_id(&c, "Base")).unwrap()),
            "taken" => install_all(&dir, &c, &[("Base", &[("Base/Fonts/x.oft", 10)])]),
            _ => {}
        }
        install_all(&dir, &c, &[("Over", again)]);
        assert_eq!(size(&c, x), Some(30), "{case}");
        assert!(!names(&c).iter().any(|n| n.contains("old copy")), "{case}");
        let base = (case != "gone").then_some(10);
        switch(&c, "Over", false);
        assert_eq!(size(&c, x), base, "{case}");
        switch(&c, "Over", true);
        assert_eq!(size(&c, x), Some(30), "{case}");
        crate::mods::remove(&c, &mod_id(&c, "Over")).unwrap();
        assert_eq!(size(&c, x), base, "{case}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Skin replaced a file of Bus's folder and one of its fonts, and stayed on while Bus was
/// off: the folder there is only Skin's versions. Installed again, Bus has its folder back,
/// Skin's versions stay on top, and what only Bus's old copy had waits under them.
#[test]
fn a_mod_installed_again_goes_under_the_versions_another_mod_has_of_its_files() {
    let (cfg, own, font) = (
        "Vehicles/Bus/Texture/a.dds",
        "Vehicles/Bus/b.bus",
        "Fonts/f.oft",
    );
    for (again, original) in [(true, 11), (false, 10)] {
        let (dir, c) = new_content(&format!("reinstall-off-skin-{again}"));
        let first: &[(&str, usize)] = &[
            ("Bus/Vehicles/Bus/Texture/a.dds", 10),
            ("Bus/Vehicles/Bus/b.bus", 10),
            ("Bus/Fonts/f.oft", 10),
        ];
        let skin: &[(&str, usize)] = &[
            ("Skin/Vehicles/Bus/Texture/a.dds", 20),
            ("Skin/Fonts/f.oft", 20),
        ];
        let mut second = vec![("Bus/Vehicles/Bus/b.bus", 11)];
        if again {
            second.push(("Bus/Vehicles/Bus/Texture/a.dds", 11));
        }
        install_all(&dir, &c, &[("Bus", first), ("Skin", skin)]);
        switch(&c, "Bus", false);
        assert_eq!((size(&c, cfg), size(&c, own)), (Some(20), None));
        install_all(&dir, &c, &[("Bus", &second)]);
        let all = || (size(&c, cfg), size(&c, own), size(&c, font));
        assert_eq!(all(), (Some(20), Some(11), Some(20)), "{again}");
        assert!(!names(&c).iter().any(|n| n.contains("old copy")), "{again}");
        switch(&c, "Bus", false);
        assert_eq!(all(), (Some(20), None, Some(20)), "{again}");
        switch(&c, "Bus", true);
        switch(&c, "Skin", false);
        assert_eq!(all(), (Some(original), Some(11), Some(10)), "{again}");
        switch(&c, "Skin", true);
        crate::mods::remove(&c, &mod_id(&c, "Bus")).unwrap();
        assert_eq!(all(), (Some(20), None, Some(20)), "{again}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The old copy's file that could not be moved stays the mod's while another mod has its
/// place: deleting the mod deletes that copy, not the other mod's file, whether that one is
/// in its place or waits under a third mod's version.
#[test]
fn deleting_a_mod_whose_old_file_is_stuck_leaves_the_other_mods_file() {
    let x = "Fonts/shared.oft";
    for skin in [false, true] {
        let (dir, c, pack, _) =
            reinstall_off_with_refused(&format!("reinstall-off-delete-{skin}"), |off| {
                vec![off.to_path_buf(), off.join(x)]
            });
        if skin {
            install_all(&dir, &c, &[("Skin", &[("Skin/Fonts/shared.oft", 40)])]);
        }
        crate::mods::remove(&c, &pack).unwrap();
        assert_eq!(size(&c, "Fonts/a.oft"), None, "its own file goes");
        assert_eq!(size(&c, x), Some(if skin { 40 } else { 30 }));
        let off = c.join("Mods").join(crate::mods::DISABLED).join(&pack);
        assert!(!off.exists(), "and its old copy");
        if skin {
            switch(&c, "Skin", false);
        }
        assert_eq!(size(&c, x), Some(30), "Other's file is there");
        switch(&c, "Other", false);
        assert_eq!(size(&c, x), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
