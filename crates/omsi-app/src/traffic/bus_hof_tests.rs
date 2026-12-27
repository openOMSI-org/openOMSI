//! A random traffic bus's service trip (#3631): the depot it comes from, the host's sign and
//! the sign on a LAN player's copy.

use super::{service_trip_depot, set_service_trip};
use crate::lan_world::{car_meta, names_a_destination, show_car_destination};
use std::sync::Arc;

/// A depot file whose service trip is its third terminus.
const DEPOT: &str = "[name]\nTest depot\n\n[servicetrip]\nNot in service\n\nstringcount_terminus\n1\n\n\
[addterminus]\n0\nEmpty\n\n\n[addterminus]\n5\nHarbour\nHARBOUR\n\n\
[addterminus]\n99\nNot in service\nNOT IN SERVICE\n";

fn bus() -> omsi_sim::VehicleInstance {
    crate::schedule::tests::script_test_vehicle(
        "{trigger:ai_scheduled_settarget}\n(L.L.AI_target_index) (S.L.shown_row)\n{end}\n",
        "AI_target_index\nshown_row\nAI_Scheduled_AtStation\n",
        "SetLineTo\n",
    )
}

/// The host's bus and a player's copy both turn their sign to the service trip, without a
/// line and without a stop served (which is what opens an AI bus's doors).
#[test]
fn the_host_and_a_lan_copy_show_the_service_trip() {
    let dir = std::env::temp_dir().join(format!("openomsi-service-trip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Test.hof"), DEPOT).unwrap();
    let hof = service_trip_depot(&dir, &[]);
    std::fs::remove_dir_all(&dir).unwrap();
    let hof = Arc::new(hof.expect("the folder's depot names a service trip"));

    let mut host = bus();
    host.host.hof = Some(hof.clone());
    set_service_trip(&mut host, &hof);
    assert_eq!(host.var("shown_row"), Some(2.0));
    assert_eq!(host.var("AI_Scheduled_AtStation"), Some(0.0));

    let meta = car_meta(&host);
    assert_eq!(
        (
            meta.line.as_str(),
            meta.destination.as_str(),
            meta.hof.as_str()
        ),
        ("", "#2", "Test")
    );
    assert!(names_a_destination(&meta));
    let mut copy = bus();
    show_car_destination(&mut copy, Some(&hof), &meta.line, &meta.destination);
    assert_eq!(copy.var("shown_row"), Some(2.0));
    assert_eq!(copy.var("AI_Scheduled_AtStation"), Some(0.0));
}

/// A depot that names no service trip: the bus stays blank, and a host's car without a depot
/// and line leaves the copy's sign alone. (A folder without a depot: `pool_depot` of omsi-sim,
/// tested there in a process of its own, as the shared depots are the whole process's.)
#[test]
fn without_a_service_trip_nothing_is_shown() {
    let dir = std::env::temp_dir().join(format!("openomsi-no-service-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let depot = DEPOT.replace("[servicetrip]\nNot in service\n", "");
    std::fs::write(dir.join("Test.hof"), depot).unwrap();
    let hof = service_trip_depot(&dir, &[]);
    assert!(omsi_sim::timetable_run::pool_depot(&dir, &[]).is_some());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(hof.is_none());

    let meta = |hof: &str, destination: &str| omsi_net::traffic_table::Meta {
        hof: hof.into(),
        destination: destination.into(),
        ..Default::default()
    };
    assert!(!names_a_destination(&meta("", "#0")));
    assert!(!names_a_destination(&meta("Test", "#-1")));
}
