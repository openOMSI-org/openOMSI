//! A player who does not share sends nothing; a protected (payware) bus is sent by nobody,
//! kept by no server, and one a server kept before goes at its start.

use super::super::Manifest;
use super::*;
use crate::mods::failure::{Failure, says};
use crate::mods::guard::tests::{FREE_MESH, PROTECTED};
use std::net::TcpListener;
use std::sync::Arc;

type Ready = Mutex<Option<Arc<(Manifest, Vec<PathBuf>)>>>;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("openomsi-keptback-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A mods server of this game's own code on a free port: its address and session.
fn server() -> (SocketAddr, u64) {
    let key = Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
    let session = key.session();
    let ready: Arc<Ready> = Arc::new(Mutex::new(Some(Arc::new((
        Manifest::default(),
        Vec::new(),
    )))));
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

fn write(dir: &Path, files: &[(&str, &[u8])]) -> Vec<(String, PathBuf)> {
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

fn manifest_of(bus: &str, files: &[(String, PathBuf)]) -> VehicleManifest {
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
        Vec::new()
    });
    sender.tick(&store_dir, "Vehicles/Off/o.bus", "", Vec::new);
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
            Vec::new()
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

/// A host that keeps its bus to itself (`share_my_bus` off) lists none of it for the joining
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
