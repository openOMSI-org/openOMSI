//! The rule the game ships with: a player's bus is not sent, taken in, passed on or fetched,
//! whatever `accept_uploads` says and however old the game that asks is.

use super::kept_back_tests::{manifest_of, server, temp, write};
use super::tests::{ask, offer};
use super::*;
use crate::mods::failure::{Failure, says};
use crate::mods::vehicles;
use std::sync::Arc;

const BUS: &str = "Vehicles/Stays/s.bus";

fn files(dir: &Path, mark: &[u8]) -> Vec<(String, PathBuf)> {
    write(
        dir,
        &[
            (BUS, b"[model]\nmodel\\model.cfg\nstays\n"),
            ("Vehicles/Stays/texture/side.dat", mark),
        ],
    )
}

#[test]
fn our_bus_is_sent_to_nobody() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let store = temp("stay-send");
    vehicles::open_for_test(&store);
    accept(true);
    let listed = Arc::new(AtomicBool::new(false));
    let own = || {
        let l = listed.clone();
        move || {
            l.store(true, Ordering::Relaxed);
            Vec::new().into()
        }
    };
    // joining: neither under the loading screen nor later
    let sender: &'static Sender = Box::leak(Box::default());
    let (host, session) = server();
    sender.remember_host(host, session);
    sender.begin(&store, BUS, "", own());
    assert!(sender.waiting_since().is_none(), "the start does not wait");
    sender.tick(&store, BUS, "", own());
    std::thread::sleep(SETTLE + Duration::from_millis(100));
    sender.tick(&store, BUS, "", own());
    // hosting: not kept for those who join
    let hosting: &'static Uploads = Box::leak(Box::default());
    hosting.accept(true);
    hosting.open();
    hosting.keep_own(&store, BUS, "", own());
    std::thread::sleep(Duration::from_millis(200));
    assert!(!listed.load(Ordering::Relaxed), "it is not even listed");
    assert!(vehicles::kept_fingerprints().is_empty());
    accept(false);
    let _ = std::fs::remove_dir_all(&store);
}

/// `accept_uploads = 1` lets players drive a bus the server lacks; it takes none in, by pieces,
/// or as whole files, the way of older games.
#[test]
fn a_server_takes_no_bus_in() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (store, dir) = (temp("stay-take"), temp("stay-take-files"));
    vehicles::open_for_test(&store);
    let files = files(&dir, b"theirs");
    let m = manifest_of(BUS, &files);
    let (host, session) = server();
    for on in [false, true] {
        accept(on);
        assert_eq!(any_bus(), on);
        assert!(!accepting());
        let sent = send_files(BUS, files.clone(), host, session, true);
        assert!(sent.is_err_and(|e| e.host_says(says::TAKES_NO_UPLOADS)));
        let ((_, mut out, mut input), refused) = offer(host, session, &m);
        assert!(refused.is_err_and(|e| e.contains(says::TAKES_NO_UPLOADS)));
        let body = serde_json::to_vec(&m).unwrap();
        let pieces = offer_pieces(&mut out, &mut input, &body);
        assert!(pieces.is_err_and(|e| e.host_says(says::TAKES_NO_UPLOADS)));
        // (a game that goes on after the refusal)
        writeln!(out, "DONE").unwrap();
        out.flush().unwrap();
        assert!(crate::mods::read_reply(&mut input).is_err());
        assert!(vehicles::kept_fingerprints().is_empty());
        for e in &m.entries {
            assert!(vehicles::blob(&e.sha256).is_none(), "{}", e.path);
        }
    }
    accept(false);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store);
}

/// A store of an earlier version may hold players' buses: they are not given out, by pieces or
/// as whole files (older games), nor drawn.
#[test]
fn a_bus_kept_before_is_passed_on_to_nobody() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (store, dir) = (temp("stay-kept"), temp("stay-kept-files"));
    vehicles::open_for_test(&store);
    accept(true);
    let files = files(&dir, b"kept before");
    let m = manifest_of(BUS, &files);
    let fp = keep_files(BUS, files).unwrap();
    let (host, session) = server();
    let sha = &m.entries[0].sha256;
    let requests = [
        format!("MANIFEST {fp}"),
        format!("BLOB {sha}"),
        format!("PIECE {sha} 0"),
    ];
    for r in &requests {
        let refused = ask(host, session, r);
        assert!(refused.is_err_and(|e| e.contains(says::STAYS)), "{r}");
    }
    let (_raw, mut out, mut input) = crate::mods::open(host, session).unwrap();
    writeln!(out, "ZSTD\nPIECE {sha} 0").unwrap();
    out.flush().unwrap();
    assert_eq!(crate::mods::read_reply(&mut input), Ok(None));
    assert!(crate::mods::read_reply(&mut input).is_err_and(|e| e.contains(says::STAYS)));

    let t0 = Instant::now();
    let drawn = loop {
        match vehicles::want(&dir, 9001, [&fp, ""], BUS, "", false) {
            vehicles::Wanted::Pending(..) => {}
            w => break w,
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "no answer");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(matches!(drawn, vehicles::Wanted::Failed(why) if why == Failure::NotInstalled));

    // (it is the rule that holds it back: it is there)
    let _travel = let_buses_travel();
    assert!(ask(host, session, &requests[0]).is_ok());
    accept(false);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store);
}
