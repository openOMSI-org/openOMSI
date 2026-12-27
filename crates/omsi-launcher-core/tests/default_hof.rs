//! The depot a bus is given on a map that names none it has, with openOMSI's own content
//! searched as in the game. The content roots are the process's: a test of its own process.

use omsi_launcher_lib::{VehicleInfo, default_hof, depot_names_with_line};

fn bus(hofs: &[&str]) -> VehicleInfo {
    serde_json::from_value(serde_json::json!({
        "name": "", "manufacturer": "", "type_name": "", "folder": "", "description": "",
        "file": "Vehicles/Bus/bus.bus", "paints": [], "hofs": hofs,
    }))
    .unwrap()
}

#[test]
fn the_test_tracks_depot_is_no_buss_default() {
    let Some(own) = omsi_cfg::builtin::content_root() else {
        return;
    };
    omsi_cfg::add_content_root(own.clone());
    let track = "openOMSI Test Track";
    let default = |hofs: &[&str]| default_hof(None, Some(&bus(hofs)), "", None);
    assert_eq!(default(&[track]), "");
    assert_eq!(default(&[track, "Zone"]), "Zone");

    // nor for a line of the same number as one of the test track's
    let shared = omsi_vehicle::hof::depot_in(&own, track).unwrap();
    assert!(shared.has_line("121"));
    let with_line = depot_names_with_line(&std::env::temp_dir(), "Vehicles/Bus/bus.bus", "121");
    assert!(with_line.is_empty(), "{with_line:?}");
}
