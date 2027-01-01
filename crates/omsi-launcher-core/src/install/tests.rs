use super::*;

mod reinstall_off;
mod replaced_stack;
mod seven_zip;

fn entries(names: &[&str]) -> Vec<Entry> {
    names
        .iter()
        .enumerate()
        .map(|(i, n)| Entry {
            rel: n.to_string(),
            size: 10,
            index: i,
        })
        .collect()
}

fn dests(p: &Plan) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = p.maps.iter().map(|m| (m.dest.clone(), m.aside)).collect();
    v.sort();
    v
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("omsi-launcher-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn plans() {
    let content = tmp("plans");
    std::fs::create_dir_all(content.join("Vehicles/MAN_SD202")).unwrap();
    let inst = Installed {
        content: &content,
        root: None,
    };
    // an OMSI-style pack one folder down, with a read-me
    let p = plan(
        &entries(&[
            "Pack/Vehicles/Foo/foo.bus",
            "Pack/Vehicles/Foo/Model/model.cfg",
            "Pack/Sceneryobjects/X/x.sco",
            "Pack/readme.txt",
        ]),
        "Pack",
        &inst,
    );
    assert_eq!(
        dests(&p),
        vec![
            ("Sceneryobjects".into(), false),
            ("Vehicles/Foo".into(), false)
        ]
    );
    assert!(
        p.notes.iter().any(|n| n.contains("1 file")),
        "{:?}",
        p.notes
    );
    // a lone bus folder: its Sound / Script / Texture are not the content folders
    let p = plan(
        &entries(&[
            "Foo/foo.bus",
            "Foo/Sound/a.wav",
            "Foo/Script/a.osc",
            "Foo/Texture/a.dds",
        ]),
        "Foo",
        &inst,
    );
    assert_eq!(dests(&p), vec![("Vehicles/Foo".into(), false)]);
    assert_eq!(p.maps[0].files.len(), 4);
    assert!(p.maps[0].files.iter().any(|f| f.1 == "Sound/a.wav"));
    // a bus folder at the top of the archive
    let p = plan(
        &entries(&[
            "foo.bus",
            "Model/model.cfg",
            "Sound/sound.cfg",
            "Script/main.osc",
            "Texture/a.dds",
        ]),
        "MyBus",
        &inst,
    );
    assert_eq!(dests(&p), vec![("Vehicles/MyBus".into(), false)]);
    // a map
    let p = plan(
        &entries(&[
            "Ahlheim/global.cfg",
            "Ahlheim/tile_0_0.map",
            "Ahlheim/texture/a.dds",
        ]),
        "AhlheimV5",
        &inst,
    );
    assert_eq!(dests(&p), vec![("maps/Ahlheim".into(), false)]);
    // repaints: for an installed bus (any case) merged, for a missing one kept aside
    let p = plan(
        &entries(&[
            "Vehicles/man_sd202/Texture/Repaint/x.dds",
            "Vehicles/man_sd202/Model/x.cti",
            "Vehicles/O305/Texture/y.dds",
        ]),
        "Repaints",
        &inst,
    );
    assert_eq!(
        dests(&p),
        vec![
            ("Vehicles/MAN_SD202".into(), false),
            ("Vehicles/O305".into(), true)
        ]
    );
    assert!(p.warnings.iter().any(|w| w.contains("O305")));
    // nothing recognisable
    let p = plan(&entries(&["docs/a.pdf", "b.txt"]), "Junk", &inst);
    assert!(p.maps.is_empty());
    let _ = std::fs::remove_dir_all(&content);
}

fn write_zip(path: &Path, files: &[(&str, usize)]) {
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let o = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, size) in files {
        z.start_file(*name, o).unwrap();
        let data: Vec<u8> = (0..*size).map(|i| (i * 7 % 251) as u8).collect();
        z.write_all(&data).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn install_zip_moves_into_place_and_cleans_up() {
    let dir = tmp("zip");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let zip = dir.join("Foo Bus.zip");
    write_zip(
        &zip,
        &[
            ("Foo/foo.bus", 100),
            ("Foo/Model/model.cfg", 2000),
            ("Foo/Texture/a.dds", 300_000),
            ("readme.txt", 10),
        ],
    );
    let p = run_blocking(
        content.clone(),
        None,
        zip.clone(),
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    assert_eq!(p.installed, vec!["Vehicles/Foo".to_string()]);
    assert_eq!(
        std::fs::metadata(content.join("Vehicles/Foo/Texture/a.dds"))
            .unwrap()
            .len(),
        300_000
    );
    assert!(!content.join(STAGING).exists(), "staging removed");
    // again: merged over the existing folder
    let p = run_blocking(
        content.clone(),
        None,
        zip.clone(),
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    assert!(
        p.report
            .iter()
            .any(|l| l.contains("3 existing file(s) replaced")),
        "{:?}",
        p.report
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A pack's fonts go into the shared Fonts folder: each of them is the mod's, beside its
/// bus, and a font that was there before is not.
#[test]
fn a_packs_fonts_are_noted_as_its_own() {
    let dir = tmp("fonts");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    std::fs::write(content.join("Fonts/old.oft"), b"x").unwrap();
    let zip = dir.join("Bus Pack.zip");
    write_zip(
        &zip,
        &[
            ("Pack/Vehicles/Foo/foo.bus", 100),
            ("Pack/Fonts/new.oft", 50),
            ("Pack/Fonts/new.bmp", 50),
            ("Pack/Fonts/old.oft", 50),
        ],
    );
    let p = run_blocking(
        content.clone(),
        None,
        zip,
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    let m = crate::mods::list(&content)
        .into_iter()
        .find(|m| m.noted)
        .expect("noted");
    let mut paths = m.paths.clone();
    paths.sort();
    assert_eq!(paths, ["Fonts/new.bmp", "Fonts/new.oft", "Vehicles/Foo"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_zip_is_used_in_place() {
    let dir = tmp("inplace");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    // laid out like OMSI 2 (one folder down, with a read-me beside it)
    let zip = dir.join("Big Map.zip");
    write_zip(
        &zip,
        &[
            ("OMSI 2/maps/Big/global.cfg", 100),
            ("OMSI 2/Sceneryobjects/Big/x.sco", 2000),
            ("readme.txt", 10),
        ],
    );
    let p = run_blocking(
        content.clone(),
        None,
        zip.clone(),
        InstallMode::InPlace,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    assert_eq!(p.mode, InstallMode::InPlace);
    let placed = content.join(ARCHIVES).join("Big Map.zip");
    assert_eq!(
        std::fs::metadata(&placed).unwrap().len(),
        std::fs::metadata(&zip).unwrap().len()
    );
    assert!(
        zip.exists(),
        "a linked or copied archive stays where it was"
    );
    assert!(!content.join("maps/Big").exists(), "nothing unpacked");
    assert!(!content.join(STAGING).exists(), "staging removed");
    assert!(
        p.installed
            .iter()
            .any(|i| i.starts_with("maps (in Archives/Big Map.zip)")),
        "{:?}",
        p.installed
    );
    // the game's reader finds the map in it
    let archive = omsi_cfg::vfs::ZipArchive::open(&placed).unwrap();
    assert_eq!(archive.prefix(), "OMSI 2/");
    // again: already there
    let p = run_blocking(
        content.clone(),
        None,
        zip.clone(),
        InstallMode::InPlace,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    // a lone bus folder cannot be read in place: explicit in-place fails, auto unpacks
    let lone = dir.join("Foo Bus.zip");
    write_zip(&lone, &[("Foo/foo.bus", 100), ("Foo/Texture/a.dds", 3000)]);
    let p = run_blocking(
        content.clone(),
        None,
        lone.clone(),
        InstallMode::InPlace,
        None,
        false,
    );
    assert_eq!(p.state, "failed", "{p:?}");
    assert!(p.message.contains("unpacked"), "{}", p.message);
    let p = run_blocking(
        content.clone(),
        None,
        lone.clone(),
        InstallMode::Auto,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    assert_eq!(p.mode, InstallMode::Extract);
    assert!(content.join("Vehicles/Foo/foo.bus").exists());
    // what the page is told before
    let info = inspect(&content, None, &zip).unwrap();
    assert!(
        info.is_zip && info.in_place_ok && info.unpacked_bytes == 2100,
        "{info:?}"
    );
    let info = inspect(&content, None, &lone).unwrap();
    assert!(!info.in_place_ok, "{info:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn downloaded_plugins_are_not_enabled() {
    let dir = tmp("plugins");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let zip = dir.join("Pack.zip");
    write_zip(
        &zip,
        &[
            ("Vehicles/Foo/foo.bus", 10),
            ("Plugins/evil.dll", 100),
            ("Plugins/evil.opl", 10),
        ],
    );
    let p = run_blocking(
        content.clone(),
        None,
        zip,
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    assert!(content.join("Vehicles/Foo/foo.bus").exists());
    assert!(
        !content.join("Plugins/evil.dll").exists(),
        "never where the game loads plugins"
    );
    assert!(
        content
            .join("Mods")
            .join(PLUGINS_HELD)
            .join("evil.dll")
            .exists()
    );
    assert!(
        p.warnings.iter().any(|w| w.contains("not enabled")),
        "{:?}",
        p.warnings
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_never_replaces_an_installed_folder() {
    let dir = tmp("file-over-folder");
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(to.join("Bus")).unwrap();
    std::fs::write(to.join("Bus").join("keep.bus"), b"x").unwrap();
    std::fs::create_dir_all(&from).unwrap();
    std::fs::write(from.join("Bus"), b"a file").unwrap();
    assert!(move_into(&from, &to, None).is_err());
    assert!(to.join("Bus").join("keep.bus").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_removes_partial_files() {
    let dir = tmp("cancel");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let zip = dir.join("Big.zip");
    let files: Vec<(String, usize)> = (0..4)
        .map(|i| (format!("Vehicles/Big/Texture/t{i}.dds"), 100))
        .collect();
    let refs: Vec<(&str, usize)> = files.iter().map(|(n, s)| (n.as_str(), *s)).collect();
    let mut with_bus = refs.clone();
    with_bus.push(("Vehicles/Big/big.bus", 10));
    write_zip(&zip, &with_bus);
    // Pause after a file is staged: a fast disk must not finish before the test
    // requests cancellation, and cancellation must clean up actual partial files.
    let job = start_inner(content.clone(), None, zip, InstallMode::Extract, false, 1);
    wait_for(&job, 1);
    assert_eq!(job.snapshot().files_done, 1);
    assert!(staging_dir(&content, job.id).exists());
    job.cancel();
    let p = wait_done(&job);
    assert_eq!(p.state, "cancelled", "{p:?}");
    assert!(!content.join("Vehicles/Big").exists());
    assert!(!content.join(STAGING).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// An inbox folder of `n` textures and a bus file.
fn inbox_bus(content: &Path, n: usize) -> PathBuf {
    let src = content.join("Mods").join("Big Bus");
    std::fs::create_dir_all(src.join("Texture")).unwrap();
    std::fs::write(src.join("big.bus"), b"[friendlyname]").unwrap();
    std::fs::write(src.join("readme.txt"), b"read me").unwrap();
    for i in 0..n {
        std::fs::write(src.join("Texture").join(format!("t{i}.dds")), [7u8; 64]).unwrap();
    }
    src
}

fn wait_for(job: &Job, files: u64) {
    while job.snapshot().files_done < files && job.snapshot().finished.is_none() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn wait_done(job: &Job) -> Progress {
    while job.snapshot().finished.is_none() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    job.snapshot()
}

#[cfg(unix)]
fn links(p: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).unwrap().nlink()
}

/// A bus installed from the inbox and then deleted from Mods/installed leaves the
/// lists: its folder goes to Mods/uninstalled (#819).
#[test]
fn a_bus_deleted_from_installed_is_uninstalled() {
    let dir = tmp("uninstall");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    // a bus that was there before, which the mod only adds to, stays
    std::fs::create_dir_all(content.join("Vehicles/Old")).unwrap();
    let src = inbox_bus(&content, 3);
    let p = wait_done(&start_inner(
        content.clone(),
        None,
        src,
        InstallMode::Extract,
        true,
        0,
    ));
    assert_eq!(p.state, "done", "{p:?}");
    assert!(content.join("Vehicles/Big Bus/big.bus").exists());
    assert!(content.join("Mods/installed/Big Bus").exists());
    // still in Mods/installed: nothing happens
    assert!(uninstall_removed_now(&content).is_empty());
    assert!(content.join("Vehicles/Big Bus/big.bus").exists());
    std::fs::remove_dir_all(content.join("Mods/installed/Big Bus")).unwrap();
    assert_eq!(uninstall_removed_now(&content), ["Big Bus"]);
    assert!(!content.join("Vehicles/Big Bus").exists());
    assert!(
        content
            .join("Mods")
            .join(UNINSTALLED)
            .join("Big Bus/Vehicles/Big Bus/big.bus")
            .exists()
    );
    assert!(content.join("Vehicles/Old").exists());
    // once only
    assert!(uninstall_removed_now(&content).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cancelled_inbox_folder_keeps_its_files() {
    let dir = tmp("inbox");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let src = inbox_bus(&content, 3000);
    let job = start_inner(
        content.clone(),
        None,
        src.clone(),
        InstallMode::Extract,
        true,
        1500,
    );
    wait_for(&job, 1500);
    assert_eq!(
        std::fs::read_dir(src.join("Texture")).unwrap().count(),
        3000,
        "linked, not moved: the inbox is whole while the job runs"
    );
    #[cfg(unix)]
    assert_eq!(
        links(&src.join("big.bus")),
        2,
        "big.bus is linked into the staging folder"
    );
    job.cancel();
    let p = wait_done(&job);
    assert_eq!(p.state, "cancelled", "{p:?}");
    assert_eq!(
        std::fs::read_dir(src.join("Texture")).unwrap().count(),
        3000,
        "every file is there"
    );
    #[cfg(unix)]
    assert_eq!(links(&src.join("big.bus")), 1, "the staged link is gone");
    assert!(src.join("big.bus").exists());
    assert!(!content.join("Vehicles/Big Bus").exists());
    assert!(!content.join(STAGING).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_killed_inbox_install_loses_nothing() {
    let dir = tmp("killed");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let src = inbox_bus(&content, 400);
    let job = start_inner(
        content.clone(),
        None,
        src.clone(),
        InstallMode::Extract,
        true,
        200,
    );
    wait_for(&job, 200);
    // the launcher "dies" half-way: its staging folder now belongs to a process that is
    // gone, and the next launcher's start-up removes it
    let staging = staging_dir(&content, job.id);
    let dead = content.join(STAGING).join(format!("999999-{}", job.id));
    std::fs::rename(&staging, &dead).unwrap();
    let removed = cleanup_stale(&dir.join("data"), Some(&content));
    assert!(removed.iter().any(|l| l.contains("999999")), "{removed:?}");
    assert!(!dead.exists());
    assert_eq!(
        std::fs::read_dir(src.join("Texture")).unwrap().count(),
        400,
        "every inbox file is still there"
    );
    assert_eq!(
        std::fs::read(src.join("big.bus")).unwrap(),
        b"[friendlyname]"
    );
    job.cancel();
    wait_done(&job);
    assert_eq!(std::fs::read_dir(src.join("Texture")).unwrap().count(), 400);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_inbox_folder_is_installed_and_leaves_the_inbox() {
    let dir = tmp("inbox-done");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let src = inbox_bus(&content, 20);
    let job = start(
        content.clone(),
        None,
        src.clone(),
        InstallMode::Extract,
        true,
    );
    let p = wait_done(&job);
    assert_eq!(p.state, "done", "{p:?}");
    assert_eq!(p.installed, vec!["Vehicles/Big Bus".to_string()]);
    assert_eq!(
        std::fs::read_dir(content.join("Vehicles/Big Bus/Texture"))
            .unwrap()
            .count(),
        20
    );
    #[cfg(unix)]
    assert_eq!(
        links(&content.join("Vehicles/Big Bus/big.bus")),
        1,
        "the inbox copy is gone"
    );
    assert!(!src.exists(), "the inbox folder was cleared");
    // the installed files left the inbox; only the empty folders went to Mods/installed
    assert!(content.join("Mods/installed/Big Bus").is_dir());
    assert!(
        !content
            .join("Mods/installed/Big Bus/Texture/t0.dds")
            .exists()
    );
    assert!(!content.join(STAGING).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_picked_archive_is_installed_and_its_copy_deleted() {
    let dir = tmp("picked");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let picked = content.join("Mods").join(PICKED);
    let copy = |n: u32, files: &[(&str, usize)]| {
        let own = picked.join(format!("{}-{n}", std::process::id()));
        std::fs::create_dir_all(&own).unwrap();
        write_zip(&own.join("Foo.zip"), files);
        own
    };
    let bus = [("Vehicles/Foo/foo.bus", 100)];
    for (n, files, mode, state) in [
        (1, &bus[..], InstallMode::Extract, "done"),
        (2, &[("notes.txt", 5)][..], InstallMode::Extract, "failed"),
        (3, &bus[..], InstallMode::InPlace, "done"),
    ] {
        let own = copy(n, files);
        let zip = own.join("Foo.zip");
        let inbox = is_inbox(&content, &zip);
        let p = wait_done(&start(content.clone(), None, zip, mode, inbox));
        assert_eq!(p.state, state, "{p:?}");
        assert!(!own.exists(), "{state}: the copy is gone");
    }
    assert!(content.join("Vehicles/Foo/foo.bus").exists());
    assert!(content.join(ARCHIVES).join("Foo.zip").exists());
    assert!(!content.join("Mods/installed/Foo.zip").exists());

    // cancelled half-way
    let own = copy(
        5,
        &[("Vehicles/Bar/bar.bus", 100), ("Vehicles/Bar/a.dds", 9)],
    );
    let zip = own.join("Foo.zip");
    let job = start_inner(content.clone(), None, zip, InstallMode::Extract, false, 1);
    wait_for(&job, 1);
    assert!(own.exists());
    job.cancel();
    assert_eq!(wait_done(&job).state, "cancelled");
    assert!(!own.exists());

    // a copy a killed launcher left goes, one this launcher still makes stays
    let ours = copy(4, &bus);
    let dead = picked.join("999999-1");
    std::fs::create_dir_all(&dead).unwrap();
    cleanup_stale(&dir.join("data"), Some(&content));
    assert!(ours.exists() && !dead.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The folder of a picked copy is deleted: no other path may pass for one.
#[test]
fn only_a_file_in_a_folder_of_its_own_is_a_picked_copy() {
    let content = Path::new("/c");
    let folder = |rel: &str| picked_folder(content, &content.join(rel)).map(Path::to_path_buf);
    let own = content.join("Mods/.picked/1-2");
    assert_eq!(folder("Mods/.picked/1-2/a.zip"), Some(own));
    for rel in [
        "Mods",
        "Mods/a.zip",
        "Mods/.picked",
        "Mods/.picked/1-2",
        "Mods/.picked/1-2/x/a.zip",
        "Mods/.picked/../a.zip",
        "Vehicles/1-2/a.zip",
    ] {
        assert_eq!(folder(rel), None, "{rel}");
    }
    assert!(is_inbox(content, &content.join("Mods/a.zip")));
    assert!(!is_inbox(content, Path::new("/d/a.zip")));
}

#[test]
fn safe_names() {
    assert_eq!(
        safe_rel("Vehicles/Foo/foo.bus").as_deref(),
        Some("Vehicles/Foo/foo.bus")
    );
    assert_eq!(
        safe_rel("Vehicles\\Foo\\./foo.bus").as_deref(),
        Some("Vehicles/Foo/foo.bus")
    );
    assert_eq!(safe_rel("Foo//bar/").as_deref(), Some("Foo/bar"));
    for bad in [
        "..\\..\\..\\evil",
        "a/..\\..\\b",
        "../x",
        "a/../b",
        "/etc/passwd",
        "\\\\server\\share\\x",
        "C:\\x",
        "C:x",
        "Foo/C:evil/x.bus",
        "a\0b",
        "",
        "./.",
    ] {
        assert_eq!(safe_rel(bad), None, "{bad:?}");
    }
    for bad in [
        "Plugins/NUL",
        "a/con.txt",
        "a/Com1.dll",
        "a/LPT9",
        "a/aux .x",
        "Vehicles/Foo./x.bus",
        "Vehicles/Foo /x.bus",
        "a/x.bus.",
        "a/...",
        "a/CONOUT$",
    ] {
        assert_eq!(safe_rel(bad), None, "{bad:?}");
    }
    for good in [
        "Vehicles/Console/x.bus",
        "a/COM10.txt",
        "a/null.cfg",
        "a/.hidden",
        "Sceneryobjects/Laterne/model/LPT.o3d",
    ] {
        assert_eq!(safe_rel(good).as_deref(), Some(good), "{good:?}");
    }
    assert!(check_rel("Vehicles/Foo").is_ok());
    assert!(check_rel("Vehicles/../Foo").is_err());
    assert!(check_rel("maps/..").is_err());
    assert_eq!(safe_rel("a/COM0"), None);
    assert_eq!(safe_rel("a/LPT0.txt"), None);
    for kept in ["Vehicles/Old Bus.", "Sceneryobjects/Aux", "Vehicles/Foo /x"] {
        assert!(check_installed_rel(kept).is_ok(), "{kept:?}");
    }
    for bad in ["../x", "a/../b", "/etc", "\\\\server\\x", "C:x", "a//b", ""] {
        assert!(check_installed_rel(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn backslash_traversal_in_a_zip_is_refused() {
    let dir = tmp("zipslip");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    // files are unpacked into dir/content/.install-staging/<pid>-<job>/0: four levels up
    // is `dir`, so this name would land in `dir/evil.txt`
    let zip = dir.join("Evil Map.zip");
    write_zip(
        &zip,
        &[
            ("global.cfg", 10),
            ("..\\..\\..\\..\\evil.txt", 10),
            ("tile_0_0.map", 10),
        ],
    );
    let p = run_blocking(
        content.clone(),
        None,
        zip,
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "failed", "{p:?}");
    assert!(p.message.contains("refused"), "{}", p.message);
    assert!(
        !dir.join("evil.txt").exists(),
        "nothing written outside the staging folder"
    );
    assert!(!content.join("maps/Evil Map").exists());
    assert!(!content.join(STAGING).exists());
    // the same inside a bus folder
    let zip = dir.join("Evil Bus.zip");
    write_zip(
        &zip,
        &[
            ("Vehicles/Foo/foo.bus", 10),
            ("Vehicles/Foo/..\\..\\..\\..\\evil.txt", 10),
        ],
    );
    let p = run_blocking(
        content.clone(),
        None,
        zip,
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "failed", "{p:?}");
    assert!(!dir.join("evil.txt").exists());
    // a zip made on Windows with `\` separators still installs
    let zip = dir.join("Win Bus.zip");
    write_zip(
        &zip,
        &[
            ("Vehicles\\Bar\\bar.bus", 10),
            ("Vehicles\\Bar\\Texture\\a.dds", 100),
        ],
    );
    let p = run_blocking(
        content.clone(),
        None,
        zip,
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    assert_eq!(
        std::fs::metadata(content.join("Vehicles/Bar/Texture/a.dds"))
            .unwrap()
            .len(),
        100
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn absurdly_deep_or_long_names_are_refused() {
    let deep = format!("Sceneryobjects/{}x.sco", "a/".repeat(32_000));
    assert_eq!(safe_rel(&deep), None);
    let at_limit = format!("{}x.sco", "a/".repeat(63));
    assert_eq!(safe_rel(&at_limit).as_deref(), Some(at_limit.as_str()));
    assert_eq!(safe_rel(&format!("{}x.sco", "a/".repeat(64))), None);
    assert_eq!(
        safe_rel(&format!("Vehicles/{}.bus", "b".repeat(1100))),
        None
    );
    let mut root = Node::default();
    root.insert(&at_limit, 7);
    root.insert("Vehicles/Foo/foo.bus", 3);
    root.insert("Vehicles/Bar/bar.bus", 5);
    let mut all = Vec::new();
    root.all(&mut all);
    assert_eq!(all, vec![5, 3, 7]);
    assert!(root.has_ext_deep(&["sco"]));
    assert!(!root.has_ext_deep(&["ovh"]));
}

#[test]
fn seven_zip_names_stay_inside_the_staging_folder() {
    let dest = tmp("7zslip").join("staging");
    assert_eq!(
        staged_target(&dest, "Vehicles/Foo/foo.bus"),
        Some(dest.join("Vehicles/Foo/foo.bus"))
    );
    assert_eq!(
        staged_target(&dest, "Vehicles\\Foo\\foo.bus"),
        Some(dest.join("Vehicles/Foo/foo.bus"))
    );
    for bad in [
        "a/C:Plugins/evil.dll",
        "a/C:openomsi.exe",
        "C:\\Plugins\\evil.dll",
        "\\\\host\\share\\x",
        "../x",
        "/etc/x",
        "Plugins/NUL",
    ] {
        assert_eq!(staged_target(&dest, bad), None, "{bad:?}");
    }
}

#[cfg(unix)]
#[test]
fn backslash_names_in_a_folder_stay_inside() {
    let dir = tmp("folderslip");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let src = dir.join("Odd Bus");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("odd.bus"), b"[friendlyname]").unwrap();
    // one file whose name is a whole Windows path, one that tries to climb out
    std::fs::write(src.join("Texture\\a.dds"), [1u8; 32]).unwrap();
    std::fs::write(src.join("..\\..\\..\\..\\evil.txt"), b"x").unwrap();
    let p = run_blocking(
        content.clone(),
        None,
        src.clone(),
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "done", "{p:?}");
    assert!(
        p.warnings.iter().any(|w| w.contains("1 file(s)")),
        "{:?}",
        p.warnings
    );
    assert_eq!(
        std::fs::metadata(content.join("Vehicles/Odd Bus/Texture/a.dds"))
            .unwrap()
            .len(),
        32
    );
    assert!(!dir.join("evil.txt").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_staging_is_removed() {
    let dir = tmp("stale");
    let content = dir.join("content");
    let data = dir.join("data");
    std::fs::create_dir_all(content.join(STAGING).join("999999-3/0")).unwrap();
    std::fs::write(content.join(STAGING).join("999999-3/0/x"), b"partial").unwrap();
    std::fs::create_dir_all(data.join("unzip/Old")).unwrap();
    let out = cleanup_stale(&data, Some(&content));
    assert_eq!(out.len(), 2, "{out:?}");
    assert!(!content.join(STAGING).exists());
    assert!(!data.join("unzip").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn free_space_is_known() {
    assert!(free_space(&std::env::temp_dir()).unwrap_or(0) > 0);
}

/// A mod that replaced another mod's fonts gives them back when it is switched off or
/// deleted, and either mod can be switched off and on in any order without losing a file
/// (#2247). Each version of a file is told by its size.
#[test]
fn a_mod_that_replaced_another_mods_files_gives_them_back() {
    use crate::mods;
    let dir = tmp("replaced");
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
    install(
        "Base",
        &[("Base/Fonts/a.oft", 10), ("Base/Fonts/b.oft", 10)],
    );
    install(
        "Over",
        &[("Over/Fonts/a.oft", 20), ("Over/Fonts/c.oft", 20)],
    );
    let id = |name: &str| {
        mods::list(&content)
            .into_iter()
            .find(|m| m.name == name)
            .unwrap()
            .id
    };
    let (base, over) = (id("Base"), id("Over"));
    let size = |f: &str| {
        std::fs::metadata(content.join("Fonts").join(f))
            .map(|m| m.len())
            .ok()
    };
    let fonts = || (size("a.oft"), size("b.oft"), size("c.oft"));
    let switch = |id: &str, on: bool| mods::set_enabled(&content, id, on).unwrap();
    assert_eq!(fonts(), (Some(20), Some(10), Some(20)));

    switch(&over, false);
    assert_eq!(fonts(), (Some(10), Some(10), None), "the original is back");
    switch(&over, true);
    assert_eq!(fonts(), (Some(20), Some(10), Some(20)));

    // the replaced mod off: the replacing mod's version stays, the original goes with it
    switch(&base, false);
    assert_eq!(fonts(), (Some(20), None, Some(20)));
    switch(&over, false);
    assert_eq!(fonts(), (None, None, None));
    switch(&over, true);
    assert_eq!(
        fonts(),
        (Some(20), None, Some(20)),
        "on again with the other mod off"
    );
    switch(&base, true);
    assert_eq!(fonts(), (Some(20), Some(10), Some(20)));
    switch(&over, false);
    assert_eq!(
        fonts(),
        (Some(10), Some(10), None),
        "the original survived it all"
    );
    switch(&over, true);

    // deleted while on: the original takes its place, and nothing waits for it any more
    mods::remove(&content, &over).unwrap();
    assert_eq!(fonts(), (Some(10), Some(10), None));
    assert!(
        !content
            .join("Mods")
            .join(mods::replaced::REPLACED)
            .join(&over)
            .exists()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The replaced mod deleted while the replacing one is on: its original goes, the replacing
/// mod's version stays, and switching that mod off then leaves nothing of either.
#[test]
fn deleting_the_replaced_mod_keeps_the_replacing_version() {
    use crate::mods;
    let dir = tmp("replaced-delete");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    for (name, n) in [("Base", 10), ("Over", 20)] {
        let zip = dir.join(format!("{name}.zip"));
        let (a, own) = (
            format!("{name}/Fonts/a.oft"),
            format!("{name}/Fonts/{name}.oft"),
        );
        write_zip(&zip, &[(&a, n), (&own, n)]);
        let p = run_blocking(
            content.clone(),
            None,
            zip,
            InstallMode::Extract,
            None,
            false,
        );
        assert_eq!(p.state, "done", "{p:?}");
    }
    let id = |name: &str| {
        mods::list(&content)
            .into_iter()
            .find(|m| m.name == name)
            .unwrap()
            .id
    };
    let a = content.join("Fonts/a.oft");
    mods::remove(&content, &id("Base")).unwrap();
    assert_eq!(std::fs::metadata(&a).unwrap().len(), 20);
    mods::set_enabled(&content, &id("Over"), false).unwrap();
    assert!(!a.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Install the zips `(name, files)` one after the other into a new content folder.
fn install_all(dir: &Path, content: &Path, mods: &[(&str, &[(&str, usize)])]) {
    for (name, files) in mods {
        let zip = dir.join(format!("{name}.zip"));
        write_zip(&zip, files);
        let p = run_blocking(
            content.to_path_buf(),
            None,
            zip,
            InstallMode::Extract,
            None,
            false,
        );
        assert_eq!(p.state, "done", "{p:?}");
    }
}

fn mod_id(content: &Path, name: &str) -> String {
    crate::mods::list(content)
        .into_iter()
        .find(|m| m.name == name)
        .unwrap_or_else(|| panic!("{name} is not listed"))
        .id
}

/// A mod made only of files that replace another mod's is still noted and listed: switched
/// off or deleted, it gives the originals back (#2247 review).
#[test]
fn a_mod_that_only_replaces_files_is_noted_and_gives_them_back() {
    use crate::mods;
    let dir = tmp("replaced-only");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    install_all(
        &dir,
        &content,
        &[
            ("Base", &[("Base/Fonts/a.oft", 10)]),
            ("Over", &[("Over/Fonts/a.oft", 20)]),
        ],
    );
    let a = content.join("Fonts/a.oft");
    let size = || std::fs::metadata(&a).map(|m| m.len()).ok();
    let over = mod_id(&content, "Over");
    assert_eq!(size(), Some(20));
    mods::set_enabled(&content, &over, false).unwrap();
    assert_eq!(size(), Some(10), "the original is back");
    mods::set_enabled(&content, &over, true).unwrap();
    assert_eq!(size(), Some(20));
    mods::remove(&content, &over).unwrap();
    assert_eq!(size(), Some(10), "deleted: the original is back");
    let installing = content.join("Mods").join(mods::replaced::REPLACED);
    let left: Vec<_> = std::fs::read_dir(&installing)
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "nothing left aside: {left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A replacing mod installed again while it is switched off keeps the original it put aside
/// again, and gives it back when it is deleted (#2247 review).
#[test]
fn a_replacing_mod_installed_again_while_off_keeps_the_original() {
    use crate::mods;
    let dir = tmp("replaced-reinstall");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let over: &[(&str, usize)] = &[("Over/Fonts/a.oft", 20), ("Over/Fonts/c.oft", 20)];
    install_all(
        &dir,
        &content,
        &[("Base", &[("Base/Fonts/a.oft", 10)]), ("Over", over)],
    );
    let a = content.join("Fonts/a.oft");
    let size = || std::fs::metadata(&a).map(|m| m.len()).ok();
    mods::set_enabled(&content, &mod_id(&content, "Over"), false).unwrap();
    assert_eq!(size(), Some(10));
    install_all(&dir, &content, &[("Over", over)]);
    assert_eq!(size(), Some(20));
    mods::set_enabled(&content, &mod_id(&content, "Over"), false).unwrap();
    assert_eq!(size(), Some(10), "switched off: the original is back");
    mods::set_enabled(&content, &mod_id(&content, "Over"), true).unwrap();
    assert_eq!(size(), Some(20));
    mods::remove(&content, &mod_id(&content, "Over")).unwrap();
    assert_eq!(size(), Some(10), "the original survived the second install");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A replacing mod installed again while it is switched on keeps the original, not its own
/// previous version: the second install puts that version aside in its own install folder,
/// which is dropped (#2247 review).
#[test]
fn a_replacing_mod_installed_again_while_on_keeps_the_original() {
    use crate::mods;
    let dir = tmp("replaced-reinstall-on");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    install_all(
        &dir,
        &content,
        &[
            ("Base", &[("Base/Fonts/a.oft", 10)]),
            ("Over", &[("Over/Fonts/a.oft", 20)]),
        ],
    );
    let a = content.join("Fonts/a.oft");
    let size = || std::fs::metadata(&a).map(|m| m.len()).ok();
    // (a new version of the mod: its file differs from the first one's)
    install_all(&dir, &content, &[("Over", &[("Over/Fonts/a.oft", 30)])]);
    assert_eq!(size(), Some(30));
    let over = mod_id(&content, "Over");
    mods::set_enabled(&content, &over, false).unwrap();
    assert_eq!(
        size(),
        Some(10),
        "switched off: the original, not the first version"
    );
    mods::set_enabled(&content, &over, true).unwrap();
    assert_eq!(size(), Some(30));
    mods::remove(&content, &over).unwrap();
    assert_eq!(
        size(),
        Some(10),
        "deleted: the original, not the first version"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The folders of `Mods/replaced` an install left: none once it ended.
fn installs_aside(content: &Path) -> Vec<std::ffi::OsString> {
    std::fs::read_dir(content.join("Mods").join(crate::mods::replaced::REPLACED))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name())
                .filter(|n| n.to_string_lossy().starts_with(".install-"))
                .collect()
        })
        .unwrap_or_default()
}

/// An install that fails after it replaced a file gives the original back, rather than
/// leaving it in a folder nothing reads (#2247 review).
#[test]
fn a_failed_install_gives_back_the_files_it_replaced() {
    let dir = tmp("replaced-failed");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    install_all(
        &dir,
        &content,
        &[(
            "Base",
            &[("Base/Fonts/a.oft", 10), ("Base/Texture/b/x.dds", 10)],
        )],
    );
    // (Fonts comes first; then a file where Base has the folder Texture/b stops it)
    let zip = dir.join("Over.zip");
    write_zip(&zip, &[("Over/Fonts/a.oft", 20), ("Over/Texture/b", 20)]);
    let p = run_blocking(
        content.clone(),
        None,
        zip,
        InstallMode::Extract,
        None,
        false,
    );
    assert_eq!(p.state, "failed", "{p:?}");
    let a = content.join("Fonts/a.oft");
    assert_eq!(
        std::fs::metadata(&a).unwrap().len(),
        10,
        "the original is back"
    );
    assert!(content.join("Texture/b/x.dds").exists());
    assert!(installs_aside(&content).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The originals an install of a launcher that is gone left aside go back when the next
/// launcher cleans up; one of a running install stays (#2247 review).
#[test]
fn originals_left_by_an_interrupted_install_go_back() {
    let dir = tmp("replaced-stale");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let fonts = content.join("Fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    std::fs::write(fonts.join("a.oft"), [0u8; 20]).unwrap();
    std::fs::write(fonts.join("b.oft"), [0u8; 20]).unwrap();
    let aside = content.join("Mods").join(crate::mods::replaced::REPLACED);
    let gone = aside.join(".install-0-1");
    std::fs::create_dir_all(gone.join("Fonts")).unwrap();
    std::fs::write(gone.join("Fonts/a.oft"), [0u8; 10]).unwrap();
    // (this launcher's, of an install that is not running: left as well)
    let ours = aside.join(format!(".install-{}-999999", std::process::id()));
    std::fs::create_dir_all(ours.join("fonts")).unwrap();
    std::fs::write(ours.join("fonts/B.OFT"), [0u8; 10]).unwrap();
    let out = cleanup_stale(&dir.join("data"), Some(&content));
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!(std::fs::metadata(fonts.join("a.oft")).unwrap().len(), 10);
    assert_eq!(std::fs::metadata(fonts.join("b.oft")).unwrap().len(), 10);
    assert!(installs_aside(&content).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A replaced file that cannot follow its mod being switched off leaves the mod on, as it
/// was, rather than half moved: the replaced files moved before it go back (#2247 review).
#[test]
fn a_switch_that_fails_on_a_replaced_file_leaves_the_mod_as_it_was() {
    use crate::mods;
    let dir = tmp("replaced-switch-fails");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    install_all(
        &dir,
        &content,
        &[
            (
                "Base",
                &[("Base/Fonts/a.oft", 10), ("Base/Fonts/b.oft", 10)],
            ),
            (
                "Over",
                &[
                    ("Over/Fonts/a.oft", 20),
                    ("Over/Fonts/b.oft", 20),
                    ("Over/Fonts/c.oft", 20),
                ],
            ),
        ],
    );
    let over = mod_id(&content, "Over");
    let size = |rel: &str| std::fs::metadata(content.join(rel)).map(|m| m.len()).ok();
    // (a folder where its version of the last replaced file would go: the first one has
    // moved by then)
    let m = mods::list(&content).into_iter().find(|m| m.id == over);
    let last = m.unwrap().replaced.last().cloned().unwrap();
    let block = mods::disabled_dir(&content, &over).join(&last);
    std::fs::create_dir_all(block.join("x")).unwrap();
    assert!(mods::set_enabled(&content, &over, false).is_err());
    let m = mods::list(&content).into_iter().find(|m| m.id == over);
    assert!(m.unwrap().enabled, "still on");
    for rel in ["Fonts/a.oft", "Fonts/b.oft", "Fonts/c.oft"] {
        assert_eq!(size(rel), Some(20), "{rel} is its version again");
    }
    std::fs::remove_dir_all(mods::disabled_dir(&content, &over)).unwrap();
    mods::set_enabled(&content, &over, false).unwrap();
    assert_eq!(size("Fonts/a.oft"), Some(10), "the originals were kept");
    assert_eq!(size("Fonts/b.oft"), Some(10));
    assert_eq!(size("Fonts/c.oft"), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A mod another one replaced files of, deleted while one of those files cannot move back
/// (a locked file): nothing is deleted, and both mods stay as they were (#2247 review).
#[test]
fn a_delete_that_fails_on_a_replaced_file_leaves_both_mods_as_they_were() {
    use crate::mods::{self, replaced};
    let dir = tmp("replaced-delete-fails");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    install_all(
        &dir,
        &content,
        &[
            (
                "Base",
                &[("Base/Fonts/a.oft", 10), ("Base/Fonts/b.oft", 10)],
            ),
            (
                "Over",
                &[("Over/Fonts/a.oft", 20), ("Over/Fonts/b.oft", 20)],
            ),
        ],
    );
    let (base, over) = (mod_id(&content, "Base"), mod_id(&content, "Over"));
    let size = |rel: &str| std::fs::metadata(content.join(rel)).map(|m| m.len()).ok();
    let sizes = || (size("Fonts/a.oft"), size("Fonts/b.oft"));
    // (the last of Over's versions to come back into place refuses: the first has moved)
    let m = mods::list(&content).into_iter().find(|m| m.id == over);
    let last = m.unwrap().replaced.last().cloned().unwrap();
    let kept = content
        .join("Mods")
        .join(replaced::REPLACED)
        .join(&over)
        .join(&last);
    replaced::REFUSE.with(|r| *r.borrow_mut() = vec![(kept, content.join(&last))]);
    assert!(mods::remove(&content, &base).is_err());
    replaced::REFUSE.with(|r| r.borrow_mut().clear());
    assert!(
        mods::list(&content)
            .iter()
            .any(|m| m.id == base && m.enabled)
    );
    assert_eq!(sizes(), (Some(20), Some(20)), "Over's versions in place");
    let aside: Vec<_> = std::fs::read_dir(content.join("Mods").join(replaced::REPLACED))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with('.'))
        .collect();
    assert!(aside.is_empty(), "{aside:?}");
    mods::set_enabled(&content, &over, false).unwrap();
    assert_eq!(sizes(), (Some(10), Some(10)), "Base's files are all there");
    mods::set_enabled(&content, &over, true).unwrap();
    mods::remove(&content, &base).unwrap();
    assert_eq!(sizes(), (Some(20), Some(20)));
    mods::set_enabled(&content, &over, false).unwrap();
    assert_eq!(sizes(), (None, None), "Base's files went with it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A delete that fails, then cannot put one of the mod's files back (locked as well): that
/// file is kept where it waited, not deleted with the folder it waited in (#4686 review).
#[test]
fn a_delete_that_cannot_be_undone_keeps_what_did_not_go_back() {
    use crate::mods::{self, replaced};
    let dir = tmp("replaced-delete-undo-fails");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    install_all(
        &dir,
        &content,
        &[
            (
                "Base",
                &[("Base/Fonts/a.oft", 10), ("Base/Fonts/b.oft", 10)],
            ),
            (
                "Over",
                &[("Over/Fonts/a.oft", 20), ("Over/Fonts/b.oft", 20)],
            ),
        ],
    );
    let (base, over) = (mod_id(&content, "Base"), mod_id(&content, "Over"));
    let list = mods::list(&content);
    let first = list.iter().find(|m| m.id == base).unwrap().paths[0].clone();
    let last = list
        .iter()
        .find(|m| m.id == over)
        .unwrap()
        .replaced
        .last()
        .cloned()
        .unwrap();
    let kept = content
        .join("Mods")
        .join(replaced::REPLACED)
        .join(&over)
        .join(&last);
    let trash = content
        .join("Mods")
        .join(replaced::REPLACED)
        .join(format!(".deleting-{}-{base}", std::process::id()));
    let aside = trash.join("on").join(&first);
    replaced::REFUSE.with(|r| {
        *r.borrow_mut() = vec![
            (kept, content.join(&last)),
            (aside.clone(), content.join(&first)),
        ]
    });
    let e = mods::remove(&content, &base).unwrap_err();
    replaced::REFUSE.with(|r| r.borrow_mut().clear());
    assert!(format!("{e:#}").contains(".deleting-"), "{e:#}");
    assert_eq!(
        std::fs::metadata(&aside).map(|m| m.len()).ok(),
        Some(10),
        "Base's {first} is kept aside, not deleted"
    );
    assert!(mods::list(&content).iter().any(|m| m.id == base));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Switching off a mod another one replaced files of, while one of those files cannot be
/// exchanged with its original (a locked file): the exchanges made before it go back, and so
/// does the half-made one - nothing is left under a `.swap` name (#4686 review).
#[test]
fn a_switch_refused_while_exchanging_the_originals_leaves_both_mods_as_they_were() {
    use crate::mods::{self, replaced};
    let dir = tmp("replaced-before-fails");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    install_all(
        &dir,
        &content,
        &[
            (
                "Base",
                &[("Base/Fonts/a.oft", 10), ("Base/Fonts/b.oft", 10)],
            ),
            (
                "Over",
                &[("Over/Fonts/a.oft", 20), ("Over/Fonts/b.oft", 20)],
            ),
        ],
    );
    let (base, over) = (mod_id(&content, "Base"), mod_id(&content, "Over"));
    let kept = content.join("Mods").join(replaced::REPLACED).join(&over);
    let size = |p: PathBuf| std::fs::metadata(p).map(|m| m.len()).ok();
    let sizes = |at: &Path| (size(at.join("Fonts/a.oft")), size(at.join("Fonts/b.oft")));
    // (the last of Over's versions to change places with its original refuses, half-way
    // through the exchange: the first has changed places by then)
    let m = mods::list(&content).into_iter().find(|m| m.id == over);
    let last = m.unwrap().replaced.last().cloned().unwrap();
    replaced::REFUSE.with(|r| *r.borrow_mut() = vec![(content.join(&last), kept.join(&last))]);
    assert!(mods::set_enabled(&content, &base, false).is_err());
    replaced::REFUSE.with(|r| r.borrow_mut().clear());
    assert_eq!(
        sizes(&content),
        (Some(20), Some(20)),
        "Over's versions in place"
    );
    assert_eq!(sizes(&kept), (Some(10), Some(10)), "the originals kept");
    assert_eq!(size(kept.join(format!("{last}.swap"))), None);
    let m = mods::list(&content).into_iter().find(|m| m.id == base);
    assert!(m.unwrap().enabled, "still on");
    mods::set_enabled(&content, &over, false).unwrap();
    assert_eq!(sizes(&content), (Some(10), Some(10)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An original an install put aside that cannot be moved to where its mod keeps it (a locked
/// file) stays aside, not deleted: the next clean-up puts it back. The mod's own earlier
/// version in the same folder is dropped, never given back (#4686 review).
#[test]
fn an_original_that_cannot_be_kept_stays_aside_for_the_clean_up() {
    use crate::mods::{self, replaced};
    let dir = tmp("replaced-keep-fails");
    let content = dir.join("content");
    omsi_cfg::ensure_content_layout(&content).unwrap();
    let fonts = content.join("Fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    std::fs::write(fonts.join("a.oft"), [0u8; 20]).unwrap();
    std::fs::write(fonts.join("c.oft"), [0u8; 30]).unwrap();
    mods::record(&content, "Over", &["Fonts/c.oft".to_string()]);
    let over = mod_id(&content, "Over");
    // (as a launcher that is gone left it: the clean-up takes it)
    let backup = content
        .join("Mods")
        .join(replaced::REPLACED)
        .join(".install-0-1");
    std::fs::create_dir_all(backup.join("Fonts")).unwrap();
    std::fs::write(backup.join("Fonts/a.oft"), [0u8; 10]).unwrap();
    std::fs::write(backup.join("Fonts/c.oft"), [0u8; 5]).unwrap();
    let kept = content.join("Mods").join(replaced::REPLACED).join(&over);
    replaced::REFUSE
        .with(|r| *r.borrow_mut() = vec![(backup.join("Fonts/a.oft"), kept.join("Fonts/a.oft"))]);
    let own = replaced::in_place(&content, "Over");
    replaced::keep(&content, "Over", &backup, &own);
    replaced::REFUSE.with(|r| r.borrow_mut().clear());
    let size = |p: PathBuf| std::fs::metadata(p).map(|m| m.len()).ok();
    assert_eq!(size(backup.join("Fonts/a.oft")), Some(10), "not deleted");
    assert_eq!(
        size(backup.join("Fonts/c.oft")),
        None,
        "its own version dropped"
    );
    let m = mods::list(&content).into_iter().find(|m| m.id == over);
    assert!(m.unwrap().replaced.is_empty(), "not noted as kept");
    let out = cleanup_stale(&dir.join("data"), Some(&content));
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(size(fonts.join("a.oft")), Some(10), "the original is back");
    assert_eq!(size(fonts.join("c.oft")), Some(30), "the mod's file stays");
    assert!(installs_aside(&content).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
