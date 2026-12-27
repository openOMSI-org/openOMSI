//! The depot file of a bus that has none in its folder, with openOMSI's own content searched
//! as in the game. The content roots are the process's: a test of its own process.

use omsi_sim::timetable_run::pool_depot;

#[test]
fn only_a_map_that_names_the_test_tracks_depot_gets_it() {
    let Some(own) = omsi_cfg::builtin::content_root() else {
        return;
    };
    let root = std::env::temp_dir().join(format!("openomsi-pool-depot-{}", std::process::id()));
    let bus = root.join("Vehicles/Bus");
    std::fs::create_dir_all(&bus).unwrap();
    omsi_cfg::add_content_root(root.clone());
    omsi_cfg::add_content_root(own);
    let depot = |names: &[&str]| pool_depot(&bus, names).map(|h| h.depot_name());

    let track = "openOMSI Test Track";
    assert_eq!(depot(&[track]).as_deref(), Some(track));
    assert_eq!(depot(&[]), None);
    assert_eq!(depot(&["Spandau 1986"]), None);

    // a depot the player shares between all buses still serves one without its own, also
    // where its name comes after openOMSI's
    std::fs::create_dir_all(root.join("HOFs")).unwrap();
    std::fs::write(root.join("HOFs/Shared.hof"), "[name]\nShared\n").unwrap();
    omsi_cfg::content_changed();
    let shared = depot(&[]);
    std::fs::remove_dir_all(&root).ok();
    assert_eq!(shared.as_deref(), Some("Shared"));
}
