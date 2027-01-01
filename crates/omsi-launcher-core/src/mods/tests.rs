use super::*;

fn content() -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!(
        "openomsi_mods_{}_{n}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(d.join("Vehicles/Big Bus")).unwrap();
    std::fs::write(d.join("Vehicles/Big Bus/big.bus"), b"[name]").unwrap();
    std::fs::create_dir_all(d.join("maps/Hill Town")).unwrap();
    std::fs::write(d.join("maps/Hill Town/global.cfg"), b"x").unwrap();
    std::fs::create_dir_all(d.join("Vehicles/Hand Made")).unwrap();
    d
}

/// Fonts lying loose in Fonts (a mod's, put there by hand) are one entry, switched off
/// and on together; a noted mod's own font is not among them.
#[test]
fn loose_fonts_are_listed_and_switched_together() {
    let c = content();
    std::fs::create_dir_all(c.join("Fonts")).unwrap();
    std::fs::write(c.join("Fonts/a.oft"), b"x").unwrap();
    std::fs::write(c.join("Fonts/b.bmp"), b"x").unwrap();
    std::fs::write(c.join("Fonts/mine.oft"), b"x").unwrap();
    record(
        &c,
        "Bus with font",
        &["Vehicles/Big Bus".into(), "Fonts/mine.oft".into()],
    );
    let l = list(&c);
    let loose = l
        .iter()
        .find(|m| m.id == "found-loose:Fonts")
        .expect("the loose fonts");
    assert_eq!(loose.paths, ["Fonts/a.oft", "Fonts/b.bmp"]);
    set_enabled(&c, "found-loose:Fonts", false).unwrap();
    assert!(
        !c.join("Fonts/a.oft").exists()
            && !c.join("Fonts/b.bmp").exists()
            && c.join("Fonts/mine.oft").exists()
    );
    let off = list(&c)
        .into_iter()
        .find(|m| m.name == "Fonts (loose files)")
        .unwrap();
    set_enabled(&c, &off.id, true).unwrap();
    assert!(c.join("Fonts/a.oft").exists());
    std::fs::remove_dir_all(c).unwrap();
}

#[test]
fn an_install_is_noted_and_the_rest_is_found_one_by_one() {
    let c = content();
    record(&c, "BigBus_v2.zip", &["Vehicles/Big Bus".into()]);
    let l = list(&c);
    let noted: Vec<_> = l.iter().filter(|m| m.noted).collect();
    assert_eq!(noted.len(), 1);
    assert_eq!(noted[0].name, "BigBus_v2.zip");
    assert_eq!(noted[0].kind, Kind::Bus);
    assert!(noted[0].bytes > 0);
    let found: Vec<&str> = l
        .iter()
        .filter(|m| !m.noted)
        .map(|m| m.paths[0].as_str())
        .collect();
    assert!(found.contains(&"maps/Hill Town") && found.contains(&"Vehicles/Hand Made"));
    assert!(!found.contains(&"Vehicles/Big Bus"));
    std::fs::remove_dir_all(c).unwrap();
}

/// What an install leaves for `maps/Hill Town` when `file` came through the inbox.
fn from_inbox(c: &Path, file: &str) {
    record(c, noted_name(file), &["maps/Hill Town".into()]);
    for (dir, name, text) in [
        ("installed", file.to_string(), "zip"),
        (install::RECORDS, format!("{file}.txt"), "maps/Hill Town\n"),
    ] {
        let d = c.join("Mods").join(dir);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), text).unwrap();
    }
}

fn hill_towns(c: &Path) -> Vec<Mod> {
    let mut l = list(c);
    l.retain(|m| m.paths == ["maps/Hill Town"]);
    l
}

#[test]
fn an_archive_of_the_inbox_is_listed_once_and_goes_whole() {
    for file in ["hill_town.zip", "hill_town.7Z", "hill_town"] {
        let c = content();
        from_inbox(&c, file);
        let l = hill_towns(&c);
        assert_eq!(l.len(), 1, "{file}: {l:?}");
        assert_eq!(l[0].name, "hill_town");
        set_enabled(&c, &l[0].id, false).unwrap();
        assert!(!c.join("maps/Hill Town").exists());
        let off = hill_towns(&c);
        assert_eq!(off.len(), 1, "{file}: {off:?}");
        set_enabled(&c, &off[0].id, true).unwrap();
        assert_eq!(hill_towns(&c).len(), 1);
        remove(&c, &l[0].id).unwrap();
        assert!(!c.join("maps/Hill Town").exists());
        assert!(!c.join("Mods/installed").join(file).exists());
        assert!(hill_towns(&c).is_empty());
        std::fs::remove_dir_all(c).unwrap();
    }
}

/// The list an earlier version left: the archive noted a second time from its record.
fn noted_twice(c: &Path) {
    from_inbox(c, "hill_town.zip");
    let mut r = load(c);
    let mut again = r.mods[0].clone();
    again.id = "hill_town.zip".into();
    again.name = "hill_town.zip".into();
    again.installed = 0;
    r.mods.push(again);
    save(c, &r).unwrap();
}

#[test]
fn a_mod_noted_twice_is_one_again_whatever_was_switched_off() {
    let (first, second) = ("hill_town", "hill_town.zip");
    for off in [
        vec![],
        vec![first],
        vec![second],
        vec![first, second],
        vec![second, first],
    ] {
        let c = content();
        noted_twice(&c);
        for id in &off {
            set_enabled(&c, id, false).unwrap();
        }
        let on = off.is_empty();
        assert_eq!(c.join("maps/Hill Town").exists(), on, "{off:?}");
        let l = hill_towns(&c);
        assert_eq!(l.len(), 1, "{off:?}: {l:?}");
        assert_eq!((l[0].id.as_str(), l[0].enabled), (first, on), "{off:?}");
        for on in [!on, on, true] {
            set_enabled(&c, first, on).unwrap();
            assert_eq!(c.join("maps/Hill Town").exists(), on, "{off:?}");
            assert_eq!(hill_towns(&c).len(), 1, "{off:?}");
        }
        std::fs::remove_dir_all(c).unwrap();
    }
}

#[test]
fn a_record_from_before_the_list_is_still_taken_over() {
    let c = content();
    from_inbox(&c, "hill_town.zip");
    std::fs::remove_file(registry_file(&c)).unwrap();
    let l = hill_towns(&c);
    assert_eq!((l.len(), l[0].name.as_str()), (1, "hill_town.zip"));
    assert!(l[0].noted);
    std::fs::remove_dir_all(c).unwrap();
}

#[test]
fn a_mod_switched_off_leaves_the_content_folder_and_comes_back() {
    let c = content();
    record(&c, "Big Bus", &["Vehicles/Big Bus".into()]);
    let id = list(&c).into_iter().find(|m| m.noted).unwrap().id;
    set_enabled(&c, &id, false).unwrap();
    assert!(!c.join("Vehicles/Big Bus").exists());
    assert!(
        c.join("Mods/disabled")
            .join(&id)
            .join("Vehicles/Big Bus/big.bus")
            .exists()
    );
    let m = list(&c).into_iter().find(|m| m.id == id).unwrap();
    assert!(!m.enabled && m.bytes > 0);
    set_enabled(&c, &id, true).unwrap();
    assert!(c.join("Vehicles/Big Bus/big.bus").exists());
    assert!(!c.join("Mods/disabled").join(&id).exists());
    std::fs::remove_dir_all(c).unwrap();
}

/// A switched-off mod waits in `Mods/disabled`: the Mods inbox, which installs what is
/// put into `Mods`, must not take it for a new mod (it put it straight back).
#[test]
fn a_switched_off_mod_is_not_installed_again_from_the_inbox() {
    let c = content();
    let id = list(&c)
        .into_iter()
        .find(|m| m.paths == ["Vehicles/Big Bus"])
        .unwrap()
        .id;
    set_enabled(&c, &id, false).unwrap();
    assert!(c.join("Mods").join(DISABLED).is_dir());
    assert!(
        crate::inbox_entries(&c).is_empty(),
        "{:?}",
        crate::inbox_entries(&c)
    );
    std::fs::remove_dir_all(c).unwrap();
}

#[test]
fn a_structured_mod_folder_is_not_flattened_by_the_inbox() {
    let c = content();
    std::fs::create_dir_all(c.join("Mods/MyPack/Vehicles/PackBus")).unwrap();
    std::fs::write(c.join("Mods/MyPack/Vehicles/PackBus/bus.bus"), b"bus").unwrap();
    std::fs::create_dir_all(c.join("Mods/LoneBus")).unwrap();
    std::fs::write(c.join("Mods/LoneBus/lone.bus"), b"lone").unwrap();
    let entries = crate::inbox_entries(&c);
    assert_eq!(entries, vec![c.join("Mods/LoneBus")]);
    std::fs::remove_dir_all(c).unwrap();
}

#[test]
fn a_found_folder_is_switched_off_and_removed_by_itself() {
    let c = content();
    let found = list(&c)
        .into_iter()
        .find(|m| m.paths == ["maps/Hill Town"])
        .unwrap();
    set_enabled(&c, &found.id, false).unwrap();
    assert!(!c.join("maps/Hill Town").exists());
    let noted = list(&c)
        .into_iter()
        .find(|m| m.name == "Hill Town")
        .unwrap();
    assert!(noted.noted && !noted.enabled);
    remove(&c, &noted.id).unwrap();
    assert!(!c.join("Mods/disabled").join(&noted.id).exists());
    assert!(list(&c).iter().all(|m| m.name != "Hill Town"));
    // the others are untouched
    assert!(c.join("Vehicles/Big Bus/big.bus").exists());
    std::fs::remove_dir_all(c).unwrap();
}

#[test]
fn a_maps_shared_depot_goes_with_the_map() {
    let c = content();
    std::fs::create_dir_all(c.join("HOFs")).unwrap();
    std::fs::write(c.join("HOFs/Hill Town.hof"), b"[name]").unwrap();
    std::fs::write(c.join("HOFs/Other.hof"), b"[name]").unwrap();
    attach(&c, "maps/Hill Town", &["HOFs/Hill Town.hof".into()]);
    let map = list(&c)
        .into_iter()
        .find(|m| m.name == "Hill Town")
        .unwrap();
    assert!(map.noted && map.kind == Kind::Map);
    assert_eq!(map.paths, ["maps/Hill Town", "HOFs/Hill Town.hof"]);
    remove(&c, &map.id).unwrap();
    assert!(!c.join("HOFs/Hill Town.hof").exists() && c.join("HOFs/Other.hof").exists());

    record(&c, "Town pack.zip", &["Archives/Town pack.zip".into()]);
    std::fs::create_dir_all(c.join("Archives")).unwrap();
    std::fs::write(c.join("Archives/Town pack.zip"), b"x").unwrap();
    attach(
        &c,
        "Archives/Town pack.zip/maps/Town",
        &["HOFs/Other.hof".into()],
    );
    let pack = list(&c)
        .into_iter()
        .find(|m| m.name == "Town pack.zip")
        .unwrap();
    assert_eq!(pack.paths, ["Archives/Town pack.zip", "HOFs/Other.hof"]);
    assert!(list(&c).iter().all(|m| m.name != "Town"));
    std::fs::remove_dir_all(c).unwrap();
}

#[test]
fn a_depot_another_map_shares_meanwhile_does_not_block_switching_on() {
    let c = content();
    std::fs::create_dir_all(c.join("maps/Valley")).unwrap();
    std::fs::create_dir_all(c.join("HOFs")).unwrap();
    std::fs::write(c.join("HOFs/Depot.hof"), b"[name]").unwrap();
    attach(&c, "maps/Hill Town", &["HOFs/Depot.hof".into()]);
    let hill = list(&c)
        .into_iter()
        .find(|m| m.name == "Hill Town")
        .unwrap();
    set_enabled(&c, &hill.id, false).unwrap();
    std::fs::write(c.join("HOFs/Depot.hof"), b"[name]").unwrap();
    attach(&c, "maps/Valley", &["HOFs/Depot.hof".into()]);
    set_enabled(&c, &hill.id, true).unwrap();
    let l = list(&c);
    assert_eq!(
        l.iter().find(|m| m.name == "Hill Town").unwrap().paths,
        ["maps/Hill Town"]
    );
    assert_eq!(
        l.iter().find(|m| m.name == "Valley").unwrap().paths,
        ["maps/Valley", "HOFs/Depot.hof"]
    );
    assert!(c.join("maps/Hill Town/global.cfg").exists() && c.join("HOFs/Depot.hof").exists());
    std::fs::remove_dir_all(c).unwrap();
}

#[test]
fn a_depot_of_an_unnoted_archive_map_goes_with_the_archive() {
    let c = content();
    std::fs::create_dir_all(c.join("Archives")).unwrap();
    std::fs::write(c.join("Archives/Town.zip"), b"x").unwrap();
    std::fs::create_dir_all(c.join("HOFs")).unwrap();
    std::fs::write(c.join("HOFs/Town.hof"), b"[name]").unwrap();
    attach(&c, "Archives/Town.zip", &["HOFs/Town.hof".into()]);
    attach(&c, "Vehicles/Big Bus", &["HOFs/Town.hof".into()]);
    let l = list(&c);
    let town = l.iter().find(|m| m.name == "Town.zip").unwrap();
    assert!(town.noted && town.kind == Kind::Archive);
    assert_eq!(town.paths, ["Archives/Town.zip", "HOFs/Town.hof"]);
    assert!(l.iter().all(|m| m.name != "Big Bus" || !m.noted));
    remove(&c, &town.id).unwrap();
    assert!(!c.join("Archives/Town.zip").exists() && !c.join("HOFs/Town.hof").exists());
    std::fs::remove_dir_all(c).unwrap();
}

fn put(at: &Path, text: &str) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

fn two_maps() -> (PathBuf, PathBuf, String) {
    let c = content();
    let omsi = c.with_extension("omsi");
    put(
        &omsi.join("maps/Stock/tile_0_0.map"),
        "[object]\n0\nSceneryobjects\\Generic\\x.sco\n",
    );
    put(&omsi.join("Sceneryobjects/Generic/x.sco"), "");
    put(
        &c.join("maps/Hill Town/tile_0_0.map"),
        "[object]\n0\nSceneryobjects\\PackA\\a.sco\n1\n\n[object]\n0\nsceneryobjects\\SHARED\\s.sco\n\n[spline]\n0\nSplines\\RoadA\\r.sli\n\n[object]\n0\nSceneryobjects\\Generic\\x.sco\n\n[object]\n0\nSceneryobjects\\Linked\\l.sco\n",
    );
    put(
        &c.join("maps/Valley/Chrono/Summer/tile_0_0.map"),
        "[spline]\n0\nSplines\\ChronoB\\c.sli\n",
    );
    put(
        &c.join("maps/Valley/parklist_p.txt"),
        "Sceneryobjects\\Shared\\t.sco\n",
    );
    for d in [
        "Sceneryobjects/PackA/model",
        "Sceneryobjects/Shared",
        "Sceneryobjects/Generic",
        "Sceneryobjects/Linked",
        "Splines/RoadA",
        "Splines/ChronoB",
    ] {
        put(&c.join(d).join("f.txt"), "1234");
    }
    put(
        &c.join("Sceneryobjects/Other/o.sco"),
        "[mesh]\n..\\..\\Linked\\model\\m.o3d\n",
    );
    record(
        &c,
        "Hill Town",
        &["maps/Hill Town".into(), "Sceneryobjects/Shared".into()],
    );
    let id = list(&c)
        .into_iter()
        .find(|m| m.name == "Hill Town")
        .unwrap()
        .id;
    (c, omsi, id)
}

#[test]
fn a_deleted_map_takes_the_objects_and_splines_no_other_map_uses() {
    let (c, omsi, id) = two_maps();
    let roots = [c.clone(), omsi.clone()];
    let mut r = load(&c);
    let k = take(&c, &mut r, &id).unwrap();
    let plan = plan_in(&c, &r, k, &roots, true);
    assert_eq!(plan.kept, ["Sceneryobjects/Shared"]);
    assert_eq!(plan.freed, ["Sceneryobjects/PackA", "Splines/RoadA"]);
    assert_eq!(plan.bytes, 8);
    remove_in(&c, &id, &roots).unwrap();
    for gone in ["maps/Hill Town", "Sceneryobjects/PackA", "Splines/RoadA"] {
        assert!(!c.join(gone).exists(), "{gone}");
    }
    for kept in [
        "Sceneryobjects/Shared",
        "Sceneryobjects/Generic",
        "Sceneryobjects/Linked",
        "Sceneryobjects/Other",
        "Splines/ChronoB",
        "maps/Valley",
    ] {
        assert!(c.join(kept).exists(), "{kept}");
    }
    assert!(
        list(&c)
            .iter()
            .any(|m| m.paths == ["Sceneryobjects/Shared"] && !m.noted)
    );
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[test]
fn without_the_omsi_folder_only_the_shared_objects_are_kept() {
    let (c, omsi, id) = two_maps();
    remove_in(&c, &id, &[c.clone()]).unwrap();
    assert!(
        !c.join("maps/Hill Town").exists()
            && c.join("Sceneryobjects/Shared").exists()
            && c.join("Sceneryobjects/PackA").exists()
    );
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[test]
fn a_map_switched_off_leaves_the_objects_another_map_uses() {
    let (c, omsi, id) = two_maps();
    let roots = [c.clone(), omsi.clone()];
    set_enabled_in(&c, &id, false, &roots).unwrap();
    assert!(!c.join("maps/Hill Town").exists() && c.join("Sceneryobjects/Shared/f.txt").exists());
    std::fs::remove_dir_all(c.join("maps/Valley")).unwrap();
    set_enabled_in(&c, &id, true, &roots).unwrap();
    assert!(
        c.join("maps/Hill Town/tile_0_0.map").exists()
            && c.join("Sceneryobjects/Shared/f.txt").exists()
    );
    remove_in(&c, &id, &roots).unwrap();
    assert!(
        !c.join("Sceneryobjects/Shared").exists()
            && !c.join("Splines/RoadA").exists()
            && c.join("Splines/ChronoB").exists()
    );
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[test]
fn an_object_pack_a_map_uses_is_still_removed_when_asked() {
    let (c, omsi, _) = two_maps();
    let roots = [c.clone(), omsi.clone()];
    set_enabled_in(&c, "found:Sceneryobjects/Linked", false, &roots).unwrap();
    assert!(!c.join("Sceneryobjects/Linked").exists());
    let pack = list(&c)
        .into_iter()
        .find(|m| m.paths == ["Sceneryobjects/Linked"] && !m.enabled)
        .unwrap();
    remove_in(&c, &pack.id, &roots).unwrap();
    assert!(
        !c.join("Mods/disabled").join(&pack.id).exists()
            && !c.join("Sceneryobjects/Linked").exists()
    );
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[test]
fn objects_reached_through_another_pack_or_an_unread_archive_stay() {
    let (c, omsi, id) = two_maps();
    let roots = [c.clone(), omsi.clone()];
    put(
        &c.join("maps/Valley/tile_1_0.map"),
        "[object]\r0\r.\\Sceneryobjects\\ValPack\\v.sco\r",
    );
    put(
        &c.join("Sceneryobjects/ValPack/v.sco"),
        "[mesh]\r\n..\\..\\PackA\\model\\a.o3d\r\n",
    );
    record(&c, "Hill Town", &["Splines/RoadA".into()]);
    let mut r = load(&c);
    let k = take(&c, &mut r, &id).unwrap();
    let plan = plan_in(&c, &r, k, &roots, true);
    assert_eq!(plan.kept, ["Sceneryobjects/Shared"]);
    assert!(plan.freed.is_empty(), "{:?}", plan.freed);
    record(&c, "Town.zip", &["Archives/Town.zip".into()]);
    put(&c.join("Archives/Town.zip"), "x");
    let town = list(&c).into_iter().find(|m| m.name == "Town.zip").unwrap();
    set_enabled_in(&c, &town.id, false, &roots).unwrap();
    std::fs::remove_dir_all(c.join("Sceneryobjects/ValPack")).unwrap();
    let mut r = load(&c);
    let k = take(&c, &mut r, &id).unwrap();
    let plan = plan_in(&c, &r, k, &roots, true);
    assert!(
        plan.freed.is_empty() && plan.kept == ["Sceneryobjects/Shared", "Splines/RoadA"],
        "{plan:?}"
    );
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[test]
fn what_a_kept_pack_reaches_stays_and_nothing_owned_goes_when_a_map_cannot_be_read() {
    let (c, omsi, id) = two_maps();
    let roots = [c.clone(), omsi.clone()];
    record(&c, "Hill Town", &["Sceneryobjects/Base".into()]);
    put(
        &c.join("Sceneryobjects/Base/b.sco"),
        "[mesh]\n..\\..\\PackA\\x.o3d\n",
    );
    put(
        &c.join("Sceneryobjects/Other/o2.sco"),
        "[mesh]\n..\\..\\Base\\y.o3d\n",
    );
    let mut r = load(&c);
    let k = take(&c, &mut r, &id).unwrap();
    let plan = plan_in(&c, &r, k, &roots, true);
    assert_eq!(plan.kept, ["Sceneryobjects/Shared", "Sceneryobjects/Base"]);
    assert_eq!(plan.freed, ["Splines/RoadA"]);
    put(&c.join("Archives/Off.zip"), "x");
    let plan = plan_in(&c, &r, k, &roots, true);
    assert!(
        plan.freed.is_empty() && plan.kept == ["Sceneryobjects/Shared", "Sceneryobjects/Base"],
        "{plan:?}"
    );
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[test]
fn a_map_or_pack_not_read_to_the_end_keeps_everything() {
    let (c, omsi, id) = two_maps();
    let roots = [c.clone(), omsi.clone()];
    put(
        &c.join("Mods/disabled/Old/Sceneryobjects/Old/o.sco"),
        "[mesh]\n..\\..\\PackA\\a.o3d\n",
    );
    let mut r = load(&c);
    let k = take(&c, &mut r, &id).unwrap();
    assert_eq!(plan_in(&c, &r, k, &roots, true).freed, ["Splines/RoadA"]);
    std::fs::remove_dir_all(c.join("Mods/disabled/Old")).unwrap();
    let deep: PathBuf = (0..20).fold(c.join("maps/Valley"), |p, i| p.join(i.to_string()));
    put(&deep.join("x.map"), "");
    let plan = plan_in(&c, &r, k, &roots, true);
    assert!(
        plan.freed.is_empty() && plan.kept == ["Sceneryobjects/Shared"],
        "{plan:?}"
    );
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[cfg(unix)]
#[test]
fn a_switched_off_map_deleted_while_a_map_cannot_be_listed_puts_its_kept_objects_back() {
    let (c, omsi, id) = two_maps();
    std::fs::remove_file(c.join("maps/Valley/parklist_p.txt")).unwrap();
    let roots = [c.clone(), omsi.clone()];
    set_enabled_in(&c, &id, false, &roots).unwrap();
    let id = list(&c)
        .into_iter()
        .find(|m| m.name == "Hill Town")
        .unwrap()
        .id;
    assert!(
        !c.join("Sceneryobjects/Shared").exists()
            && disabled_dir(&c, &id).join("Sceneryobjects/Shared").exists()
    );
    std::os::unix::fs::symlink(c.join("Archives"), c.join("Archives")).unwrap();
    remove_in(&c, &id, &roots).unwrap();
    assert!(
        c.join("Sceneryobjects/Shared/f.txt").exists()
            && !disabled_dir(&c, &id).exists()
            && !c.join("maps/Hill Town").exists()
    );
    assert!(c.join("Sceneryobjects/PackA").exists());
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[cfg(unix)]
#[test]
fn a_kept_folder_whose_place_is_taken_stops_the_delete_and_both_copies_stay() {
    let (c, omsi, id) = two_maps();
    std::fs::remove_file(c.join("maps/Valley/parklist_p.txt")).unwrap();
    let roots = [c.clone(), omsi.clone()];
    set_enabled_in(&c, &id, false, &roots).unwrap();
    let id = list(&c)
        .into_iter()
        .find(|m| m.name == "Hill Town")
        .unwrap()
        .id;
    let off = disabled_dir(&c, &id);
    assert!(
        off.join("Sceneryobjects/Shared/f.txt").exists()
            && !c.join("Sceneryobjects/Shared").exists()
    );
    // (another mod's folder of the same name, with other files, installed while the map is off)
    put(&c.join("Sceneryobjects/Shared/new.txt"), "other");
    std::os::unix::fs::symlink(c.join("Archives"), c.join("Archives")).unwrap();
    assert!(remove_in(&c, &id, &roots).is_err());
    assert_eq!(
        std::fs::read_to_string(off.join("Sceneryobjects/Shared/f.txt")).unwrap(),
        "1234"
    );
    assert_eq!(
        std::fs::read_to_string(c.join("Sceneryobjects/Shared/new.txt")).unwrap(),
        "other"
    );
    assert!(
        !c.join("Sceneryobjects/Shared/f.txt").exists()
            && off.join("maps/Hill Town/tile_0_0.map").exists()
    );
    assert!(load(&c).mods.iter().any(|m| m.id == id && !m.enabled));
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[test]
fn deleting_a_switched_off_map_leaves_a_folder_of_the_same_name_installed_meanwhile() {
    let (c, omsi, id) = two_maps();
    std::fs::remove_file(c.join("maps/Valley/parklist_p.txt")).unwrap();
    let roots = [c.clone(), omsi.clone()];
    set_enabled_in(&c, &id, false, &roots).unwrap();
    let id = list(&c)
        .into_iter()
        .find(|m| m.name == "Hill Town")
        .unwrap()
        .id;
    put(&c.join("Sceneryobjects/Shared/new.txt"), "other");
    put(
        &c.join("maps/Hill Town/global.cfg"),
        "another map of the same name",
    );
    remove_in(&c, &id, &roots).unwrap();
    assert!(!disabled_dir(&c, &id).exists());
    assert_eq!(
        std::fs::read_to_string(c.join("Sceneryobjects/Shared/new.txt")).unwrap(),
        "other"
    );
    assert_eq!(
        std::fs::read_to_string(c.join("maps/Hill Town/global.cfg")).unwrap(),
        "another map of the same name"
    );
    std::fs::remove_dir_all(c).unwrap();
    std::fs::remove_dir_all(omsi).unwrap();
}

#[cfg(unix)]
#[test]
fn a_map_collection_that_cannot_be_listed_keeps_every_object_folder() {
    let (c, omsi, id) = two_maps();
    let more = c.with_extension("more");
    std::fs::create_dir_all(&more).unwrap();
    std::os::unix::fs::symlink(more.join("maps"), more.join("maps")).unwrap();
    let mut r = load(&c);
    let k = take(&c, &mut r, &id).unwrap();
    let roots = [c.clone(), omsi.clone(), more.clone()];
    let plan = plan_in(&c, &r, k, &roots, true);
    assert!(
        plan.freed.is_empty() && plan.kept == ["Sceneryobjects/Shared"],
        "{plan:?}"
    );
    std::fs::remove_file(more.join("maps")).unwrap();
    let gone = c.join("Mods/disabled/Gone/maps");
    std::fs::create_dir_all(gone.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&gone, &gone).unwrap();
    assert!(plan_in(&c, &r, k, &roots, true).freed.is_empty());
    std::fs::remove_dir_all(gone.parent().unwrap()).unwrap();
    assert_eq!(
        plan_in(&c, &r, k, &roots, true).freed,
        ["Sceneryobjects/PackA", "Splines/RoadA"]
    );
    let packs = c.join("Mods/disabled/Old/Sceneryobjects");
    std::fs::create_dir_all(packs.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&packs, &packs).unwrap();
    assert!(plan_in(&c, &r, k, &roots, true).freed.is_empty());
    std::fs::remove_dir_all(packs.parent().unwrap()).unwrap();
    let tile = c.join("maps/Hill Town/tile_0_0.map");
    put(
        &tile,
        &(std::fs::read_to_string(&tile).unwrap() + "\n[object]\n0\nSceneryobjects\\Twin\\t.sco\n"),
    );
    put(&c.join("Sceneryobjects/Twin/f.txt"), "1234");
    assert_eq!(
        plan_in(&c, &r, k, &roots, true).freed,
        [
            "Sceneryobjects/PackA",
            "Sceneryobjects/Twin",
            "Splines/RoadA"
        ]
    );
    std::fs::rename(omsi.join("Sceneryobjects"), omsi.join("Objects")).unwrap();
    std::os::unix::fs::symlink(omsi.join("Sceneryobjects"), omsi.join("Sceneryobjects")).unwrap();
    assert_eq!(plan_in(&c, &r, k, &roots, true).freed, ["Splines/RoadA"]);
    std::fs::remove_file(omsi.join("Sceneryobjects")).unwrap();
    std::os::unix::fs::symlink(c.join("Archives"), c.join("Archives")).unwrap();
    assert!(plan_in(&c, &r, k, &roots, true).freed.is_empty());
    std::fs::remove_file(c.join("Archives")).unwrap();
    for d in [c, omsi, more] {
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[test]
fn mods_switched_at_the_same_time_all_keep_their_state() {
    let c = content();
    let names: Vec<String> = (0..12).map(|n| format!("Bus {n}")).collect();
    for n in &names {
        std::fs::create_dir_all(c.join("Vehicles").join(n)).unwrap();
        record(&c, n, &[format!("Vehicles/{n}")]);
    }
    let (content, start) = (&c, &std::sync::Barrier::new(names.len()));
    for on in [false, true] {
        std::thread::scope(|s| {
            for n in &names {
                s.spawn(move || {
                    start.wait();
                    set_enabled_in(content, n, on, std::slice::from_ref(content)).unwrap();
                });
            }
        });
        for m in load(&c).mods {
            assert_eq!(m.enabled, on, "{}", m.name);
            assert_eq!(c.join(&m.paths[0]).exists(), on, "{}", m.name);
        }
    }
    std::fs::remove_dir_all(c).unwrap();
}
