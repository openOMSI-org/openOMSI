use super::*;

/// A dedicated server has no game frame, so what it had sent stayed in its memory for good, up
/// to `SERVED_BYTES`: its own step lets it go too.
#[test]
fn a_dedicated_server_lets_go_of_what_it_sent() {
    let _turn = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let store = temp("server-served");
    open_for_test(&store);
    let data = vec![3u8; 4000];
    let e = entry("Vehicles/Sent/a.dat", &data);
    buses().put(&e, &data).unwrap();
    buses().serve_for_test(&e);
    let held = |sha: &str| {
        let c = buses().served_last.lock().unwrap();
        c.iter().any(|(s, _, _)| s.eq_ignore_ascii_case(sha))
    };
    assert!(buses().served(&e.sha256).is_some());
    let lan =
        omsi_net::LanSession::join_addr(Vec::new(), None, "server", Default::default()).unwrap();
    crate::game::buses::mind_kept_now(&lan, "");
    assert!(held(&e.sha256), "asked for a moment ago");
    for f in buses().served_last.lock().unwrap().iter_mut() {
        f.2 =
            f.2.checked_sub(crate::mods::vehicles::kept::SERVED_IDLE)
                .unwrap();
    }
    crate::game::buses::mind_kept_now(&lan, "");
    assert!(!held(&e.sha256), "nobody asked for it in two minutes");
    let _ = std::fs::remove_dir_all(&store);
}
