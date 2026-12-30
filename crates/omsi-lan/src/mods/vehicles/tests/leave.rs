//! Another player's bus is fetched only by who accepted the terms, and only from a server that
//! checks what its authors let be passed on - the server's own buses (`FLEETINFO`) included.

use super::*;
use crate::mods::failure::Failure;

/// One bus, on a server of `version`; what this player's game makes of it, with the server's
/// bus confirmed for their own (`allow_server_fleet`), and what it asked the server for.
fn seen_from(version: Version, name: &str) -> (Wanted, Vec<String>) {
    let bus = b"[model]\nmodel\\model.cfg\n".to_vec();
    let path = format!("Vehicles/{name}/b.bus");
    let m = VehicleManifest {
        bus: path.clone(),
        entries: vec![entry(&path, &bus)],
    }
    .validated()
    .unwrap();
    let fp = m.fingerprint();
    let files = HashMap::from([(super::super::super::sha256_of(&bus), bus)]);
    let key = std::sync::Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
    let session = key.session();
    let at = host_of(key, m, files, version, None);
    super::super::super::upload::remember_host(at, session);
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let root = temp(name);
    let v: &'static Viewer = Box::leak(Box::default());
    let t = std::time::Instant::now();
    let got = loop {
        let w = v.want(&root, 7, [&fp, ""], &path, "", true);
        if !matches!(w, Wanted::Pending(..)) || t.elapsed().as_secs() > 20 {
            break w;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let _ = std::fs::remove_dir_all(&root);
    let asked = std::mem::take(&mut *ASKED.lock().unwrap_or_else(|e| e.into_inner()));
    (got, asked)
}

#[test]
fn a_servers_bus_another_player_drives_needs_the_terms_and_the_authors_leave() {
    let _turn = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let store = temp("leave-store");
    open_for_test(&store);
    // the terms not accepted: the bus confirmed for one's own is no leave for the others'
    let (got, asked) = seen_from(Version::Fleet, "NoTerms");
    assert_eq!(got, Wanted::Failed(Failure::NotInstalled));
    assert_eq!(asked, Vec::<String>::new(), "the server is not even asked");
    let _travel = crate::mods::upload::let_buses_travel();
    // accepted, but downloads not wanted for this session
    crate::mods::upload::take_from_host(false);
    let (got, asked) = seen_from(Version::Fleet, "NotWanted");
    assert_eq!(got, Wanted::Failed(Failure::NotInstalled));
    assert_eq!(asked, Vec::<String>::new());
    crate::mods::upload::take_from_host(true);
    // wanted: the server's copy comes
    let (got, asked) = seen_from(Version::Fleet, "Wanted");
    assert!(matches!(got, Wanted::Mounted(_)), "{got:?}");
    assert_eq!(asked, ["FLEETINFO", "GET"]);
    // a server that does not say it asked the authors: its lists are read, no file is fetched
    let (got, asked) = seen_from(Version::Unchecked, "OldServer");
    assert!(
        matches!(&got, Wanted::Failed(why) if why.settled()),
        "{got:?}"
    );
    assert_eq!(asked, ["FLEETINFO", "MANIFEST"]);
    let _ = std::fs::remove_dir_all(&store);
}
