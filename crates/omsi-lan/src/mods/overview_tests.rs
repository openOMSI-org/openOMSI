//! `GET /mods`: what of a session is told, and what of it is said to be passed on.

use super::*;

#[test]
fn a_session_tells_its_mods_and_only_what_it_passes_on_as_such() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let content = std::env::temp_dir().join(format!("openomsi-overview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&content);
    let write = |rel: &str, text: &str| {
        let p = content.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    let map = "maps/OverviewMap/global.cfg";
    write(map, "[name]\nx\n");
    write("maps/OverviewMap/openomsi-share.txt", "share = yes\n");
    write(
        "maps/OverviewMap/tile_0_0.map",
        "[object]\n0\nSceneryobjects\\OvFree\\a.sco\n[object]\n0\nSceneryobjects\\OvSilent\\b.sco\n",
    );
    write(
        "maps/OverviewMap/ailists.cfg",
        "[aigroup_2]\r\nCars\r\nVehicles\\OvCar\\c.bus\t100\r\n[end]\r\n",
    );
    write("Sceneryobjects/OvFree/a.sco", "[friendlyname]\na\n");
    write(
        "Sceneryobjects/OvFree/openomsi-share.txt",
        "share = yes\nauthor = Ann\n",
    );
    write("Sceneryobjects/OvSilent/b.sco", "[friendlyname]\nb\n");
    write(
        "Sceneryobjects/OvSilent/openomsi-share.txt",
        "link = https://example.org/b\n",
    );
    write("Vehicles/OvCar/c.bus", "[friendlyname]\nc\nd\n");
    omsi_cfg::add_content_root(content.clone());

    let source = ModSource {
        root: content.join("not-omsi"),
        map: map.into(),
        passed_on: true,
        ..Default::default()
    };
    open(&source);
    driven([("Vehicles\\OvBus\\x.bus", "v1-none"), ("", "")].into_iter());
    let told = || {
        let t0 = Instant::now();
        loop {
            let m = answer();
            if m.ready || t0.elapsed() > Duration::from_secs(20) {
                return m;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let find = |list: &[SessionMod], p: &str| list.iter().find(|m| m.path == p).cloned().unwrap();

    // nobody agreed to anything: all is told, nothing is passed on
    let _word = guard::needs_word_for_test();
    passes_on(&collect(&source, false).0);
    let m = told();
    assert!(m.ready && !m.sharing && !m.map.share);
    assert_eq!(m.map.path, map);
    assert!(m.parts.iter().chain(&m.traffic).all(|x| !x.share));
    let bus = SessionMod {
        path: "Vehicles/OvBus/x.bus".into(),
        ..Default::default()
    };
    assert_eq!(m.buses, [bus]);

    // agreed: what its author allows, and only that
    let _travel = upload::let_buses_travel();
    let (list, _) = collect(&source, false);
    assert!(list.allowed_only);
    assert!(
        !list
            .entries
            .iter()
            .any(|e| e.path.contains("OvSilent") || e.path.contains("OvCar"))
    );
    passes_on(&list);
    let m = told();
    assert!(m.sharing && m.map.share && m.map.bytes > 0);
    let free = find(&m.parts, "Sceneryobjects/OvFree");
    assert!(free.share && free.bytes > 0 && free.author == "Ann");
    let silent = find(&m.parts, "Sceneryobjects/OvSilent");
    assert!(!silent.share && silent.link == "https://example.org/b");
    assert!(!find(&m.traffic, "Vehicles/OvCar").share);

    omsi_cfg::remove_content_root(&content);
    let _ = std::fs::remove_dir_all(&content);
}

#[test]
fn a_folder_under_an_odd_spelling_is_listed_once() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let content = std::env::temp_dir().join(format!("openomsi-odd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&content);
    let write = |rel: &str, text: &str| {
        let p = content.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    let map = "maps/OddMap/global.cfg";
    write(map, "[name]\nx\n");
    write(
        "maps/OddMap/tile_0_0.map",
        "[object]\n0\nSceneryobjects\\OvOdd\\a.sco\n",
    );
    // (a picture saved as an object: some of its bytes read as paths)
    write(
        "Sceneryobjects/OvOdd/a.sco",
        "q:/x.dds\n.../x.dds\n..\\OvOdd\\w:\\x.dds\nr:\\v:\\x.dds\n..\\OvOdd..\\x.dds\n",
    );
    write("Sceneryobjects/OvOdd/x.dds", "x");
    omsi_cfg::add_content_root(content.clone());
    let (files, _) = session_files(map, None, None, None);
    omsi_cfg::remove_content_root(&content);
    let _ = std::fs::remove_dir_all(&content);

    let mut odd: Vec<&str> = files
        .iter()
        .map(|(rel, _)| rel.as_str())
        .filter(|rel| rel.contains("OvOdd"))
        .collect();
    odd.sort_unstable();
    assert_eq!(
        odd,
        ["Sceneryobjects/OvOdd/a.sco", "Sceneryobjects/OvOdd/x.dds"]
    );
}
