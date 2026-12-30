//! The same bus on two computers is known for the same, whatever else each of them has.

use super::*;

/// The free bus of the test content as a player has it, its body's picture with a winter
/// copy: (its root, its folder).
fn free_bus(name: &str) -> (PathBuf, PathBuf) {
    let root = temp(name);
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/test-support/free-content/Vehicles/Box");
    let dir = root.join("Vehicles").join(name);
    for d in ["model", "script", "texture/Winter"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    for f in ["model/model.cfg", "model/body.x", "script/drive.osc"] {
        std::fs::copy(from.join(f), dir.join(f)).unwrap();
    }
    let bus = std::fs::read_to_string(from.join("box.bus")).unwrap();
    std::fs::write(dir.join("b.bus"), format!("{bus}\n[number]\nnumbers.txt\n")).unwrap();
    std::fs::write(dir.join("numbers.txt"), "1\n").unwrap();
    std::fs::write(dir.join("texture/body.bmp"), format!("BM {name}")).unwrap();
    std::fs::write(dir.join("texture/Winter/body.bmp"), "BM snow").unwrap();
    omsi_cfg::add_content_root(root.clone());
    (root, dir)
}

/// What the driver's game says of the bus in `dir`: its list, and what makes it that bus.
fn announced(root: &Path, dir: &Path) -> (VehicleManifest, String) {
    let ty = omsi_sim::VehicleType::load(root, &dir.join("b.bus")).unwrap();
    let listed = super::super::super::bus_files::of_parts(root, &ty, &[], None);
    let m = VehicleManifest {
        bus: name_of(dir),
        entries: super::super::super::upload::hashed(&super::super::super::upload::listed(
            root,
            listed.files,
        )),
    }
    .validated()
    .unwrap();
    let core = super::super::super::upload::core_of(root, &m, listed.own).fingerprint();
    (m, core)
}

fn name_of(dir: &Path) -> String {
    format!(
        "Vehicles/{}/b.bus",
        dir.file_name().unwrap().to_string_lossy()
    )
}

/// The other player has things of their own beside the same bus: another paint's picture
/// named like the body's, their own numbers, another winter picture, another sound.
fn add_things_beside(dir: &Path) {
    std::fs::write(dir.join("texture/body_mine.bmp"), "BM mine").unwrap();
    std::fs::write(dir.join("numbers.txt"), "7\n8\n").unwrap();
    std::fs::write(dir.join("texture/Winter/body.bmp"), "BM more snow").unwrap();
    omsi_cfg::content_changed();
}

/// How a new game with `core` said (None: its exact files are asked for) finds the bus.
fn found(root: &Path, dir: &Path, fp: &str, core: Option<&str>) -> Wanted {
    Viewer::default().make_sure(root, fp, core, &name_of(dir), "", false)
}

/// The host has the list `m`, and none of its files: whatever is asked for fails.
fn host_with_the_list_alone(m: &VehicleManifest) {
    let key = std::sync::Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
    let session = key.session();
    super::super::super::upload::remember_host(host(key, m.clone(), HashMap::new()), session);
}

struct Winter;
impl Winter {
    fn begins() -> Winter {
        omsi_texture::set_season_folder(Some("Winter".into()));
        Winter
    }
}
impl Drop for Winter {
    fn drop(&mut self) {
        omsi_texture::set_season_folder(None);
    }
}

#[test]
fn the_same_bus_is_known_whatever_lies_beside_it() {
    let _turn = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let store = temp("same-store");
    open_for_test(&store);
    let (root, dir) = free_bus("SameBus");
    let (m, core) = announced(&root, &dir);
    let fp = m.fingerprint();
    let here = Wanted::Local(omsi_cfg::resolve_path(&dir, "b.bus"));
    assert_eq!(found(&root, &dir, &fp, Some(&core)), here);
    // (winter here, summer there: one list the year round)
    {
        let _winter = Winter::begins();
        assert_eq!(announced(&root, &dir), (m.clone(), core.clone()));
    }
    add_things_beside(&dir);
    let (mine, my_core) = announced(&root, &dir);
    assert_ne!(mine.fingerprint(), fp, "not file for file");
    assert_eq!(my_core, core);
    // the host has nothing to send, and nothing is asked of it
    host_with_the_list_alone(&VehicleManifest::default());
    assert_eq!(found(&root, &dir, &fp, Some(&core)), here);
    // a driver's older game says no `core`: the host's list tells
    host_with_the_list_alone(&m);
    assert_eq!(found(&root, &dir, &fp, Some("")), here);
    assert!(manifest(&fp).is_none(), "nothing of it is kept twice");
    // a parked bus is known by its exact files to the server: those are asked for
    assert!(matches!(found(&root, &dir, &fp, None), Wanted::Failed(_)));
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn another_version_of_a_bus_is_not_taken_for_it() {
    let _turn = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let store = temp("other-store");
    open_for_test(&store);
    let (root, dir) = free_bus("OtherBus");
    std::fs::create_dir_all(dir.join("texture/SummerDry")).unwrap();
    std::fs::write(dir.join("texture/SummerDry/body.bmp"), "BM dry").unwrap();
    let (m, core) = announced(&root, &dir);
    let listed = |f: &str| m.entries.iter().any(|e| e.path.ends_with(f));
    assert!(listed("SummerDry/body.bmp") && listed("Winter/body.bmp"));
    let fp = m.fingerprint();
    host_with_the_list_alone(&m);
    let ours = |f: &str| dir.join(f);
    for file in [
        "texture/body.bmp",
        "script/drive.osc",
        "model/model.cfg",
        "b.bus",
    ] {
        let was = std::fs::read(ours(file)).unwrap();
        let mut other = was.clone();
        other.extend(b"\n ");
        std::fs::write(ours(file), other).unwrap();
        omsi_cfg::content_changed();
        for core in [core.as_str(), ""] {
            let w = found(&root, &dir, &fp, Some(core));
            assert!(matches!(w, Wanted::Failed(_)), "{file} differs: {w:?}");
        }
        std::fs::write(ours(file), was).unwrap();
    }
    // a picture it names is not here, and is in the driver's: here are only a season's
    for gone in ["texture/body.bmp", "texture/Winter/body.bmp"] {
        std::fs::remove_file(ours(gone)).unwrap();
        omsi_cfg::content_changed();
        for core in [core.as_str(), ""] {
            let w = found(&root, &dir, &fp, Some(core));
            assert!(matches!(w, Wanted::Failed(_)), "without {gone}: {w:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&root);
}

/// The copy here that is the bus but not file for file does for the driver's bus, and is not
/// taken for the exact one a parked bus is - then the driver's stays drawn as it is.
#[test]
fn a_copy_alike_is_for_a_driven_bus_only() {
    let _turn = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _travel = crate::mods::upload::let_buses_travel();
    let store = temp("alike-store");
    open_for_test(&store);
    let (root, dir) = free_bus("AlikeBus");
    let (m, core) = announced(&root, &dir);
    let fp = m.fingerprint();
    add_things_beside(&dir);
    host_with_the_list_alone(&m);
    let v: &'static Viewer = Box::leak(Box::default());
    let ask = |player: u32| {
        let t = std::time::Instant::now();
        loop {
            let w = v.want(&root, player, [&fp, &core], &name_of(&dir), "", false);
            if !matches!(w, Wanted::Pending(..)) || t.elapsed().as_secs() > 20 {
                return w;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let here = Wanted::Local(omsi_cfg::resolve_path(&dir, "b.bus"));
    assert_eq!(ask(7), here);
    assert!(v.ready(&fp));
    assert!(matches!(ask(omsi_net::FIRST_PARKED_ID), Wanted::Failed(_)));
    assert_eq!(ask(7), here, "the driver's is still here");
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&root);
}
