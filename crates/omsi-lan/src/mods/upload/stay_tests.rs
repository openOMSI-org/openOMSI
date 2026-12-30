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

/// A bus its player's game does not send is said so: who asks for it is told at once, also one
/// who waits for it already, and draws another. One that comes after all goes as ever.
#[test]
fn a_bus_that_is_not_sent_is_not_waited_for() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = let_buses_travel();
    let (store, dir) = (temp("stays-home"), temp("stays-home-files"));
    vehicles::open_for_test(&store);
    accept(true);
    let files = files(&dir, b"not sent");
    let m = manifest_of(BUS, &files);
    let fp = m.fingerprint();
    vehicles::announce([fp.as_str()].into_iter());
    let (host, session) = server();
    let ask = || ask(host, session, &format!("MANIFEST {fp}"));
    let waiting = Instant::now();
    std::thread::scope(|s| {
        let asked = s.spawn(ask);
        std::thread::sleep(Duration::from_millis(300));
        super::stays::say(host, session, &fp).unwrap();
        let told = asked.join().unwrap();
        assert!(told.is_err_and(|e| e.contains(says::NOT_SENT)));
    });
    assert!(waiting.elapsed() < Duration::from_millis(1500), "told now");
    let now = Instant::now();
    assert!(ask().is_err_and(|e| e.contains(says::NOT_SENT)));
    assert!(now.elapsed() < Duration::from_secs(1));
    // (another player shares it: on its way in, it is waited for, and here it goes)
    let lease = vehicles::lease(&m);
    assert!(!vehicles::stays_away(&fp));
    drop(lease);
    assert_eq!(keep_files(BUS, files).unwrap(), fp);
    assert!(ask().is_ok());
    accept(false);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store);
}

/// The game tells it by itself: here its player has not agreed to share anything.
#[test]
fn a_game_that_shares_nothing_tells_the_server() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = temp("stays-told");
    let bus = "Vehicles/StaysTold/t.bus";
    let files = write(&dir, &[(bus, b"[model]\nmodel\\model.cfg\ntold\n")]);
    let paths: Vec<PathBuf> = files.iter().map(|f| f.1.clone()).collect();
    let (_, _, listed) = own_manifest(&dir, bus, "", move || paths.into()).unwrap();
    assert!(!listed.is_empty());
    let fp = own_fingerprint(bus, "").0;
    assert!(!vehicles::stays_away(&fp));
    let sender: &'static Sender = Box::leak(Box::default());
    let (host, session) = server();
    sender.remember_host(host, session);
    let t0 = Instant::now();
    while !vehicles::stays_away(&fp) {
        sender.tick(&dir, bus, "", || Vec::new().into());
        assert!(t0.elapsed() < Duration::from_secs(10), "never told");
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A player's game that hosts gets no bus from anybody: another stands in at once, with the
/// terms agreed to as well.
#[test]
fn a_hosting_game_waits_for_no_bus() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = let_buses_travel();
    let before = sender().host();
    sender().forget_host_for_test(None);
    take_from_host(false);
    passes_on(false);
    let dir = temp("stays-hosting");
    let fp = manifest_of(BUS, &files(&dir, b"hosted")).fingerprint();
    let t0 = Instant::now();
    let drawn = loop {
        match vehicles::want(&dir, 9002, [&fp, ""], BUS, "", false) {
            vehicles::Wanted::Pending(..) => {}
            w => break w,
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "no answer");
        std::thread::sleep(Duration::from_millis(5));
    };
    passes_on(true);
    sender().forget_host_for_test(before);
    assert!(matches!(drawn, vehicles::Wanted::Failed(why) if why == Failure::NotInstalled));
    let _ = std::fs::remove_dir_all(&dir);
}
