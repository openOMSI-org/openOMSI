//! A player who does not share sends nothing; a protected (payware) bus is sent by nobody,
//! kept by no server, and one a server kept before goes at its start.

use super::super::Manifest;
use super::*;
use crate::mods::failure::{Failure, says};
use crate::mods::guard::tests::{FREE_MESH, PROTECTED};
use crate::mods::vehicles;
use std::net::TcpListener;
use std::sync::Arc;

pub(super) fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("openomsi-keptback-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A mods server of this game's own code on a free port: its address and session.
pub(in crate::mods) fn server() -> (SocketAddr, u64) {
    let key = Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
    let session = key.session();
    let ready = crate::mods::listing::Listing::fixed((Manifest::default(), Vec::new()));
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let host = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let (ready, key) = (ready.clone(), key.clone());
            std::thread::spawn(move || {
                super::super::handle(
                    s,
                    &key,
                    &ready,
                    &std::sync::atomic::AtomicBool::new(false),
                    &Mutex::new(Default::default()),
                    &std::env::temp_dir(),
                )
            });
        }
    });
    (host, session)
}

pub(super) fn write(dir: &Path, files: &[(&str, &[u8])]) -> Vec<(String, PathBuf)> {
    files
        .iter()
        .map(|(rel, data)| {
            let p = rel.split('/').fold(dir.to_path_buf(), |p, c| p.join(c));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, data).unwrap();
            (rel.to_string(), p)
        })
        .collect()
}

pub(super) fn manifest_of(bus: &str, files: &[(String, PathBuf)]) -> VehicleManifest {
    VehicleManifest {
        bus: bus.into(),
        entries: hashed(files),
    }
    .validated()
    .unwrap()
}

/// Sharing off: `begin` lists nothing and sends nothing.
#[test]
fn a_player_who_does_not_share_sends_nothing() {
    let _turn = super::super::vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = crate::mods::upload::let_buses_travel();
    let store_dir = temp("off-store");
    super::super::vehicles::open_for_test(&store_dir);
    accept(true);
    let (host, session) = server();
    set_sharing(false);
    let sender: &'static Sender = Box::leak(Box::default());
    sender.remember_host(host, session);
    let listed = Arc::new(AtomicBool::new(false));
    let l = listed.clone();
    sender.begin(&store_dir, "Vehicles/Off/o.bus", "", move || {
        l.store(true, Ordering::Relaxed);
        Default::default()
    });
    sender.tick(&store_dir, "Vehicles/Off/o.bus", "", Default::default);
    assert!(sender.waiting_since().is_none(), "the start does not wait");
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !listed.load(Ordering::Relaxed),
        "the bus is not even listed"
    );
    assert!(super::super::vehicles::kept_fingerprints().is_empty());
    set_sharing(true);
    accept(false);
    let _ = std::fs::remove_dir_all(&store_dir);
}

/// A protected bus: the player's game sends none of it; a game that sends it anyway is
/// refused at DONE and the server keeps none of its files. A free bus arrives.
#[test]
fn a_protected_bus_is_neither_sent_nor_kept() {
    let _turn = super::super::vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = crate::mods::upload::let_buses_travel();
    let store_dir = temp("prot-store");
    super::super::vehicles::open_for_test(&store_dir);
    accept(true);
    let (host, session) = server();
    let dir = temp("prot-files");
    let pay = write(
        &dir,
        &[
            ("Vehicles/Pay/p.bus", b"[model]\nmodel\\model.cfg\npay\n"),
            ("Vehicles/Pay/model/body.o3d", PROTECTED),
            ("Vehicles/Pay/texture/p.dat", &[7u8; 30_000]),
        ],
    );
    let m = manifest_of("Vehicles/Pay/p.bus", &pay);
    let r = send_ours("Vehicles/Pay/p.bus", &m, pay.clone(), host, session, true);
    assert!(matches!(r, Err(Failure::KeptBack(_))), "{r:?}");
    assert!(super::super::vehicles::kept_fingerprints().is_empty());
    assert!(
        super::super::vehicles::blob(&m.entries[2].sha256).is_none(),
        "not a byte"
    );
    // sent anyway, past the player's own check
    let r = send_files("Vehicles/Pay/p.bus", pay, host, session, true);
    assert!(
        matches!(&r, Err(e) if e.host_says(says::KEPT_BACK)),
        "{r:?}"
    );
    assert!(super::super::vehicles::manifest(&m.fingerprint()).is_none());
    for e in &m.entries {
        assert!(
            super::super::vehicles::blob(&e.sha256).is_none(),
            "{}",
            e.path
        );
    }
    // a free bus arrives
    let free = write(
        &dir,
        &[
            ("Vehicles/Free/f.bus", b"[model]\nmodel\\model.cfg\nfree\n"),
            ("Vehicles/Free/model/body.o3d", FREE_MESH),
        ],
    );
    let mf = manifest_of("Vehicles/Free/f.bus", &free);
    assert_eq!(
        send_ours("Vehicles/Free/f.bus", &mf, free, host, session, true),
        Ok(2)
    );
    assert_eq!(
        super::super::vehicles::manifest(&mf.fingerprint()),
        Some(mf)
    );
    accept(false);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store_dir);
}

/// A bus with a plain file of a pack that may not be passed on, sent by a game that skips its
/// own check: the server judges it by the packs installed there, refuses it at DONE and keeps
/// none of its files.
#[test]
fn a_bus_of_a_restricted_pack_sent_anyway_is_not_kept() {
    let _turn = super::super::vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = crate::mods::upload::let_buses_travel();
    let store_dir = temp("pack-store");
    super::super::vehicles::open_for_test(&store_dir);
    accept(true);
    let (host, session) = server();
    let dir = temp("pack-files");
    let paid: &[u8] = b"a texture of a paid pack, nothing protected about its bytes";
    let pay = write(
        &dir,
        &[
            ("Vehicles/Pack/p.bus", b"[model]\nmodel\\model.cfg\npack\n"),
            ("Vehicles/Pack/model/body.o3d", FREE_MESH),
            ("Vehicles/Pack/texture/paint.dds", paid),
        ],
    );
    crate::mods::guard::restrict_for_test(&crate::mods::sha256_of(paid));
    let m = manifest_of("Vehicles/Pack/p.bus", &pay);
    let r = send_files("Vehicles/Pack/p.bus", pay, host, session, true);
    assert!(
        matches!(&r, Err(e) if e.host_says(says::KEPT_BACK)),
        "{r:?}"
    );
    assert!(super::super::vehicles::manifest(&m.fingerprint()).is_none());
    for e in &m.entries {
        assert!(
            super::super::vehicles::blob(&e.sha256).is_none(),
            "{}",
            e.path
        );
    }
    accept(false);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store_dir);
}

/// Greptile on #4942: the files of a bus being sent are not served before the bus passed the
/// check at DONE - a game that sends a protected bus's files and asks for them back by their
/// SHA-256 (BLOB, PIECE, packed or not), without DONE or before it, gets none of them; refused
/// at DONE, still none.
#[test]
fn nothing_sent_is_served_before_the_bus_passed_its_check() {
    let _turn = super::super::vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let store_dir = temp("unchecked-store");
    super::super::vehicles::open_for_test(&store_dir);
    let dir = temp("unchecked-files");
    let pay = write(
        &dir,
        &[
            ("Vehicles/Sent/s.bus", b"[model]\nmodel\\model.cfg\nsent\n"),
            ("Vehicles/Sent/model/body.o3d", PROTECTED),
        ],
    );
    let m = manifest_of("Vehicles/Sent/s.bus", &pay);
    let none = format!("ERR {}", says::NO_SUCH_FILE);
    let unserved = |why: &str| {
        for e in &m.entries {
            let sha = Sha256::parse(&e.sha256).unwrap();
            assert!(
                super::super::vehicles::blob(&e.sha256).is_none(),
                "{why}: {}",
                e.path
            );
            assert_eq!(answer(|o| send_blob(o, &sha)), none, "{why}: {}", e.path);
            assert_eq!(
                answer(|o| send_piece(o, &sha, 0, false)),
                none,
                "{why}: {}",
                e.path
            );
            assert_eq!(
                answer(|o| send_piece(o, &sha, 0, true)),
                none,
                "{why}: {}",
                e.path
            );
        }
    };
    // PUT, file by file, as the server takes them
    for e in &m.entries {
        let (_, p) = pay.iter().find(|(rel, _)| *rel == e.path).unwrap();
        super::super::vehicles::put_sent(e, &std::fs::read(p).unwrap()).unwrap();
    }
    unserved("sent, no DONE");
    assert!(
        super::super::vehicles::commit(m.clone()).is_err(),
        "refused at DONE"
    );
    unserved("refused at DONE");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store_dir);
}

/// A protected bus a server kept before this rule is removed at its start, list and files;
/// the free buses it kept stay.
#[test]
fn a_protected_bus_kept_before_goes_at_the_start() {
    let _turn = super::super::vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let store_dir = temp("purge-store");
    super::super::vehicles::open_for_test(&store_dir);
    let dir = temp("purge-files");
    let pay = write(
        &dir,
        &[
            ("Vehicles/Old/o.bus", b"[model]\nmodel\\model.cfg\nold\n"),
            ("Vehicles/Old/model/body.o3d", PROTECTED),
        ],
    );
    let free = write(
        &dir,
        &[
            ("Vehicles/Kept/k.bus", b"[model]\nmodel\\model.cfg\nkept\n"),
            ("Vehicles/Kept/model/body.o3d", FREE_MESH),
        ],
    );
    let (mp, mf) = (
        manifest_of("Vehicles/Old/o.bus", &pay),
        manifest_of("Vehicles/Kept/k.bus", &free),
    );
    // as an older server kept them: straight into the store, no check
    for (files, m) in [(&pay, &mp), (&free, &mf)] {
        for e in &m.entries {
            let (_, p) = files.iter().find(|(rel, _)| *rel == e.path).unwrap();
            super::super::vehicles::put(e, &std::fs::read(p).unwrap()).unwrap();
        }
        let file = store_dir
            .join("vehicles")
            .join(format!("{}.json", m.fingerprint()));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, serde_json::to_vec(m).unwrap()).unwrap();
    }
    super::super::vehicles::open_for_test(&store_dir);
    assert_eq!(super::super::vehicles::kept_fingerprints().len(), 2);
    let gone = super::super::vehicles::purge_kept_back();
    assert_eq!((gone.buses, gone.files), (1, 2));
    assert!(super::super::vehicles::manifest(&mp.fingerprint()).is_none());
    assert!(super::super::vehicles::blob(&mp.entries[1].sha256).is_none());
    assert_eq!(
        super::super::vehicles::manifest(&mf.fingerprint()),
        Some(mf)
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store_dir);
}

/// A protected bus is not offered again, but a bus the player switches to afterwards is:
/// one refusal does not stop every later upload of the session.
#[test]
fn after_a_kept_back_bus_another_bus_is_still_offered() {
    let _turn = super::super::vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = crate::mods::upload::let_buses_travel();
    let store_dir = temp("after-kept-store");
    super::super::vehicles::open_for_test(&store_dir);
    accept(true);
    let (host, session) = server();
    let sender: &'static Sender = Box::leak(Box::default());
    sender.remember_host(host, session);
    sender.finish(
        "Vehicles/Pay/p.bus",
        Err(Failure::KeptBack("a protected model".into())),
        false,
    );
    assert!(sender.kept_back("Vehicles/Pay/p.bus"));
    assert!(!sender.kept_back("Vehicles/Free/f.bus"));
    let listed = |bus: &'static str| {
        let flag = Arc::new(AtomicBool::new(false));
        let l = flag.clone();
        sender.begin(&store_dir, bus, "", move || {
            l.store(true, Ordering::Relaxed);
            Default::default()
        });
        let t = Instant::now();
        while !flag.load(Ordering::Relaxed) && t.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        while sender.waiting_since().is_some() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        flag.load(Ordering::Relaxed)
    };
    assert!(
        !listed("Vehicles/Pay/p.bus"),
        "the protected bus is not offered again"
    );
    assert!(
        listed("Vehicles/Free/f.bus"),
        "a bus the player switches to is"
    );
    accept(false);
    let _ = std::fs::remove_dir_all(&store_dir);
}

/// A host that keeps its bus to itself (`upload::sharing` off) lists none of it for the joining
/// players (`collect`); sharing, it goes as before.
#[test]
fn a_host_that_does_not_share_its_bus_lists_none_of_it() {
    assert_eq!(hosted_bus(Some("Vehicles/A/a.bus"), false), None);
    assert_eq!(
        hosted_bus(Some("Vehicles/A/a.bus"), true),
        Some("Vehicles/A/a.bus")
    );
    assert_eq!(hosted_bus(None, true), None);
}

/// What a request of the kept buses was answered.
fn answer(ask: impl FnOnce(&mut Vec<u8>) -> std::io::Result<()>) -> String {
    let mut out = Vec::new();
    ask(&mut out).unwrap();
    String::from_utf8_lossy(&out)
        .lines()
        .next()
        .unwrap_or("")
        .to_string()
}

/// Greptile on #4942: an upgraded server's store holds a protected bus an older version kept.
/// While the check at the start reads every kept bus, nothing of the store goes out - neither
/// its list nor its files - and once the check is done the protected bus is gone and the free
/// one is served. No window in which a protected file can be fetched.
#[test]
fn nothing_kept_is_served_while_the_start_checks_it() {
    let _turn = super::super::vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let store_dir = temp("vetting-store");
    super::super::vehicles::open_for_test(&store_dir);
    let dir = temp("vetting-files");
    let pay = write(
        &dir,
        &[
            ("Vehicles/Old/o.bus", b"[model]\nmodel\\model.cfg\nold\n"),
            ("Vehicles/Old/model/body.o3d", PROTECTED),
        ],
    );
    let free = write(
        &dir,
        &[
            ("Vehicles/Kept/k.bus", b"[model]\nmodel\\model.cfg\nkept\n"),
            ("Vehicles/Kept/model/body.o3d", FREE_MESH),
        ],
    );
    let (mp, mf) = (
        manifest_of("Vehicles/Old/o.bus", &pay),
        manifest_of("Vehicles/Kept/k.bus", &free),
    );
    // as an older server kept them: straight into the store, no check
    for (files, m) in [(&pay, &mp), (&free, &mf)] {
        for e in &m.entries {
            let (_, p) = files.iter().find(|(rel, _)| *rel == e.path).unwrap();
            super::super::vehicles::put(e, &std::fs::read(p).unwrap()).unwrap();
        }
        let file = store_dir
            .join("vehicles")
            .join(format!("{}.json", m.fingerprint()));
        std::fs::write(&file, serde_json::to_vec(m).unwrap()).unwrap();
    }
    // (the check held half-way until every request below was answered: whatever the
    // threads' timing, these requests come while it runs)
    let gate = super::super::vehicles::vet_gate::hold();
    super::super::vehicles::open_unvetted_for_test(&store_dir);
    let (fp, mesh) = (
        Fingerprint::parse(&mp.fingerprint()).unwrap(),
        Sha256::parse(&mp.entries[1].sha256).unwrap(),
    );
    let busy = format!("ERR {}", says::BUSY);
    // the first request starts the check (in the background, once); none is answered
    assert_eq!(answer(|o| send_manifest(o, &fp)), busy);
    gate.arrived();
    assert_eq!(answer(|o| send_manifest(o, &fp)), busy);
    assert_eq!(answer(|o| send_blob(o, &mesh)), busy);
    assert_eq!(answer(|o| send_piece(o, &mesh, 0, false)), busy);
    assert_eq!(answer(|o| send_piece(o, &mesh, 0, true)), busy);
    gate.release_and_wait();
    assert!(super::super::vehicles::vetted(), "the check finished");
    // (this host takes none in, so it will not come either)
    let none = format!("ERR {}", says::TAKES_NO_UPLOADS);
    assert_eq!(answer(|o| send_manifest(o, &fp)), none);
    assert_eq!(
        answer(|o| send_blob(o, &mesh)),
        format!("ERR {}", says::NO_SUCH_FILE)
    );
    let kept = Fingerprint::parse(&mf.fingerprint()).unwrap();
    assert!(answer(|o| send_manifest(o, &kept)).starts_with("OK "));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store_dir);
}

/// An admin's word: a bus a player sent is kept, and neither its list nor a file only it has
/// goes out before an admin approved it. Refused, it is gone and is not taken again. Both
/// words hold after a restart.
#[test]
fn a_bus_waits_for_an_admins_word() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = let_buses_travel();
    let _asks = vehicles::ask_for_test();
    let (store, dir) = (temp("word-store"), temp("word-files"));
    vehicles::open_for_test(&store);
    accept(true);
    let (host, session) = server();
    let bus = |name: &str| {
        let (b, m) = (
            format!("Vehicles/{name}/w.bus"),
            format!("Vehicles/{name}/model/w.o3d"),
        );
        let text = format!("[model]\nmodel\\model.cfg\n{name}\n");
        let files = write(&dir, &[(&b, text.as_bytes()), (&m, FREE_MESH)]);
        let list = manifest_of(&b, &files);
        (
            b,
            files,
            Fingerprint::parse(&list.fingerprint()).unwrap(),
            list,
        )
    };
    let send = |b: &(String, Vec<(String, PathBuf)>, Fingerprint, VehicleManifest)| {
        send_files(&b.0, b.1.clone(), host, session, true)
    };
    let (one, two) = (bus("WordA"), bus("WordB"));
    let file = |m: &VehicleManifest, end: &str| {
        let e = m.entries.iter().find(|e| e.path.ends_with(end)).unwrap();
        Sha256::parse(&e.sha256).unwrap()
    };
    let own = |m: &VehicleManifest| file(m, ".bus");
    let shared = file(&one.3, ".o3d");
    let waits = format!("ERR {}", says::WAITS);
    let no_file = format!("ERR {}", says::NO_SUCH_FILE);
    let held = |b: &(String, Vec<(String, PathBuf)>, Fingerprint, VehicleManifest)| {
        assert_eq!(answer(|o| send_manifest(o, &b.2)), waits);
        assert_eq!(answer(|o| send_blob(o, &own(&b.3))), no_file);
        assert_eq!(answer(|o| send_piece(o, &own(&b.3), 0, false)), no_file);
        assert_eq!(answer(|o| send_piece(o, &own(&b.3), 0, true)), no_file);
    };
    for b in [&one, &two] {
        assert!(send(b).is_err_and(|e| e.host_says(says::WAITS)));
        // (sent again: still waiting, still there)
        assert!(send(b).is_err_and(|e| e.host_says(says::WAITS)));
        held(b);
    }
    assert_eq!(answer(|o| send_blob(o, &shared)), no_file);
    let listed = vehicles::mods();
    assert_eq!(
        listed
            .iter()
            .map(|m| (m.bus.as_str(), m.ok))
            .collect::<Vec<_>>(),
        [(one.0.as_str(), None), (two.0.as_str(), None)]
    );

    // one approved: it goes, the other still does not, but for what both have
    assert!(
        vehicles::decide("0000000000", true, "x").is_err(),
        "no such bus"
    );
    let short = &one.2.as_str()[3..15];
    vehicles::decide(short, true, "an admin").unwrap();
    assert!(answer(|o| send_manifest(o, &one.2)).starts_with("OK "));
    assert!(answer(|o| send_blob(o, &own(&one.3))).starts_with("OK "));
    assert!(answer(|o| send_piece(o, &shared, 0, true)).starts_with("OK "));
    held(&two);
    assert!(send(&one).is_ok());

    // the other refused: gone, and not taken again
    vehicles::decide(two.2.as_str(), false, "an admin").unwrap();
    assert!(vehicles::manifest(two.2.as_str()).is_none());
    assert!(send(&two).is_err_and(|e| e.host_says(says::REFUSED)));
    assert!(vehicles::manifest(two.2.as_str()).is_none());
    vehicles::open_for_test(&store);
    assert!(send(&two).is_err_and(|e| e.host_says(says::REFUSED)));
    assert!(answer(|o| send_manifest(o, &one.2)).starts_with("OK "));
    let words: Vec<_> = vehicles::mods().into_iter().map(|m| (m.ok, m.by)).collect();
    assert_eq!(
        words,
        [
            (Some(true), "an admin".into()),
            (Some(false), "an admin".into())
        ]
    );

    // approved after all: taken again. And an approved bus refused later goes no more.
    vehicles::decide(two.2.as_str(), true, "an admin").unwrap();
    assert!(send(&two).is_ok());
    vehicles::decide(one.2.as_str(), false, "an admin").unwrap();
    assert!(!answer(|o| send_manifest(o, &one.2)).starts_with("OK "));
    assert_eq!(answer(|o| send_blob(o, &own(&one.3))), no_file);
    accept(false);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store);
}

/// A bus the server has itself, file for file, needs no word.
#[test]
fn a_bus_the_server_has_needs_no_word() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _asks = vehicles::ask_for_test();
    let (store, dir) = (temp("word-own-store"), temp("word-own"));
    vehicles::open_for_test(&store);
    let bus = "Vehicles/WordOwn/w.bus";
    let files = write(&dir, &[(bus, b"[model]\nmodel\\model.cfg\nown\n")]);
    let list = manifest_of(bus, &files);
    keep_files(bus, files).unwrap();
    assert!(!vehicles::came(&list.fingerprint(), &list));
    omsi_cfg::add_content_root(dir.clone());
    assert!(vehicles::came(&list.fingerprint(), &list));
    omsi_cfg::remove_content_root(&dir);
    assert!(vehicles::may_go(&list.fingerprint()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store);
}

/// A player's game that hosts gives out nothing of its store and takes nothing in.
#[test]
fn a_hosting_game_neither_takes_nor_gives_a_bus() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = let_buses_travel();
    let (store, dir) = (temp("lan-store"), temp("lan-files"));
    vehicles::open_for_test(&store);
    let bus = "Vehicles/LanHost/l.bus";
    let files = write(&dir, &[(bus, b"[model]\nmodel\\model.cfg\nlan\n")]);
    let fp = keep_files(bus, files.clone()).unwrap();
    let (host, session) = server();
    accept(true);
    let ask = || super::tests::ask(host, session, &format!("MANIFEST {fp}"));
    assert!(ask().is_ok());
    passes_on(false);
    let (asked, sent) = (ask(), send_files(bus, files, host, session, true));
    passes_on(true);
    assert!(asked.is_err_and(|e| e.contains(says::STAYS)));
    assert!(sent.is_err_and(|e| e.host_says(says::TAKES_NO_UPLOADS)));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store);
}
