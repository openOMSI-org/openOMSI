//! Vehicles from publisher packs: what a pack mounted as a content root shows, when it is
//! left out, and how a buyer's licence file unlocks it.

use omsi_cfg::publisher::mount_vehicle_packs_with;
use omsi_pack::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The content roots and the mounts are the process's: one test at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
const KEY: [u8; 32] = [9; 32];

#[derive(Default, Clone)]
struct MemoryKeys(Arc<Mutex<BTreeMap<String, Vec<u8>>>>);

impl KeyStore for MemoryKeys {
    fn store(&self, scope: &str, bytes: &[u8]) -> Result<()> {
        self.0.lock().unwrap().insert(scope.into(), bytes.to_vec());
        Ok(())
    }
    fn load(&self, scope: &str) -> Result<Vec<u8>> {
        let stored = self.0.lock().unwrap().get(scope).cloned();
        stored.ok_or(PackError::KeyNotFound)
    }
    fn delete(&self, scope: &str) -> Result<()> {
        self.0.lock().unwrap().remove(scope);
        Ok(())
    }
    fn detached(&self) -> Option<Box<dyn KeyStore + Send>> {
        Some(Box::new(self.clone()))
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// A content folder and an OMSI folder with one publisher trusted.
struct Game {
    _lock: std::sync::MutexGuard<'static, ()>,
    root: PathBuf,
    content: PathBuf,
    install: PathBuf,
    signer: SigningKey,
    keys: MemoryKeys,
}

impl Game {
    fn new(name: &str) -> Game {
        let lock = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let root =
            std::env::temp_dir().join(format!("omsi-vehicle-packs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (content, install) = (root.join("content"), root.join("install"));
        std::fs::create_dir_all(content.join("Packs")).unwrap();
        std::fs::create_dir_all(&install).unwrap();
        let signer = SigningKey::generate(&SystemRandom::new()).unwrap();
        let mut trust = TrustedPublishers::default();
        trust.insert("maker", signer.key_id(), signer.public_key());
        trust.save_file(&content.join("Publishers.json")).unwrap();
        for r in omsi_cfg::content_roots() {
            omsi_cfg::remove_content_root(&r);
        }
        omsi_cfg::add_content_root(content.clone());
        omsi_cfg::add_content_root(install.clone());
        Game {
            _lock: lock,
            root,
            content,
            install,
            signer,
            keys: MemoryKeys::default(),
        }
    }

    /// A pack of these files, encrypted or not.
    fn pack(&self, name: &str, files: &[&str], encrypted: bool) -> PathBuf {
        let path = self.content.join(format!("Packs/{name}.oopp"));
        let inputs: Vec<AssetInput> = files
            .iter()
            .map(|f| AssetInput {
                id: (*f).into(),
                path: (*f).into(),
                source_sha256: sha256_hex(f.as_bytes()),
                bytes: format!("pack {f}").into_bytes(),
            })
            .collect();
        create_pack(
            &path,
            PackMetadata {
                publisher_id: "maker".into(),
                author: "Maker".into(),
                pack_id: name.into(),
                version: "1.0.0".into(),
                license: "proprietary".into(),
                redistribution: false,
                key_id: encrypted.then(|| sha256_hex(&KEY)),
                dependencies: vec![],
            },
            &inputs,
            &self.signer,
            encrypted.then_some(&KEY),
            &AtomicBool::new(false),
        )
        .unwrap();
        path
    }

    fn licence(&self, pack: &Path, revocation: Option<&Revocation>) -> Vec<u8> {
        let manifest = load_manifest_signed_by(pack, &self.signer).unwrap();
        match revocation {
            Some(r) => issue_revocable_entitlement(&manifest, KEY, now() + 3600, &self.signer, r),
            None => issue_entitlement(&manifest, KEY, now() + 3600, &self.signer),
        }
        .unwrap()
    }

    fn put_licence(&self, pack: &Path, licence: &[u8]) {
        std::fs::write(pack.with_extension("licence.json"), licence).unwrap();
    }

    fn mount(&self) -> Vec<PathBuf> {
        mount_vehicle_packs_with(
            &self.content,
            &[self.content.clone(), self.install.clone()],
            &self.keys,
        )
    }

    fn write(&self, root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        for r in omsi_cfg::content_roots() {
            omsi_cfg::remove_content_root(&r);
            omsi_cfg::vfs::unmount_sealed(&r);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn read(rel: &str) -> Option<String> {
    let (_, path) = omsi_cfg::find_in_roots(rel)?;
    String::from_utf8(omsi_cfg::vfs::read(&path).ok()?).ok()
}

#[test]
fn a_pack_shows_its_vehicle_folders_and_nothing_else() {
    let game = Game::new("shown");
    let pack = game.pack(
        "bus",
        &[
            "Vehicles/Test Bus/test.bus",
            "Vehicles/Test Bus/Model/body.o3d",
            "Vehicles/Other/readme.txt",
            "Sceneryobjects/Test/sign.sco",
        ],
        true,
    );
    game.put_licence(&pack, &game.licence(&pack, None));
    // a player's own depot file in the same folder
    game.write(&game.content, "Vehicles/Test Bus/town.hof", "my depot");
    let trust = std::fs::read(game.content.join("Publishers.json")).unwrap();
    let mounts = game.mount();
    assert_eq!(mounts, [pack.join(".vehicles")]);
    // searched last
    assert_eq!(omsi_cfg::content_roots().last(), mounts.last());
    assert_eq!(
        read("Vehicles/Test Bus/test.bus").unwrap(),
        "pack Vehicles/Test Bus/test.bus"
    );
    let found = omsi_cfg::find_in_roots("Vehicles/test bus/model/BODY.o3d").unwrap();
    assert!(omsi_cfg::vfs::is_sealed(&found.1));
    // what an unrelated map lacks is never taken from the pack
    assert!(read("Sceneryobjects/Test/sign.sco").is_none());
    assert!(read("Vehicles/Other/readme.txt").is_none());
    // the plain file is listed with the pack's, from the pack's own folder
    let folder = omsi_cfg::resolve_path(&mounts[0], "Vehicles/Test Bus");
    let names: Vec<String> = omsi_cfg::mirrored_dirs(&folder)
        .iter()
        .flat_map(|d| omsi_cfg::vfs::read_dir_paths(d))
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    for name in ["test.bus", "town.hof", "Model"] {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }
    assert_eq!(
        String::from_utf8(
            omsi_cfg::vfs::read(&omsi_cfg::resolve_path(&folder, "town.hof")).unwrap()
        )
        .unwrap(),
        "my depot"
    );
    // nothing is made on the disk, and no publisher is added
    assert!(!mounts[0].exists());
    assert_eq!(
        std::fs::read(game.content.join("Publishers.json")).unwrap(),
        trust
    );
}

#[test]
fn a_folder_another_root_has_a_vehicle_in_is_left_to_it() {
    let game = Game::new("originals");
    game.pack(
        "bus",
        &[
            "Vehicles/MAN_SD200/sd200.bus",
            "Vehicles/MAN_SD200/extra.cfg",
            "Vehicles/Mine/mine.ovh",
        ],
        false,
    );
    game.write(&game.install, "Vehicles/MAN_SD200/SD200.bus", "original");
    game.mount();
    assert_eq!(read("Vehicles/MAN_SD200/sd200.bus").unwrap(), "original");
    assert!(
        read("Vehicles/MAN_SD200/extra.cfg").is_none(),
        "not completed either"
    );
    assert!(read("Vehicles/Mine/mine.ovh").is_some());
}

#[test]
fn without_a_usable_licence_the_bus_is_left_out_and_a_good_one_brings_it() {
    let game = Game::new("licence");
    let pack = game.pack("bus", &["Vehicles/Test/test.bus"], true);
    let other = game.pack("other", &["Vehicles/Second/second.bus"], true);
    // none; one for another pack; rubbish
    let wrong = game.licence(&other, None);
    for licence in [None, Some(&wrong[..]), Some(b"not a licence")] {
        if let Some(licence) = licence {
            game.put_licence(&pack, licence);
        }
        assert!(game.mount().is_empty());
        assert!(read("Vehicles/Test/test.bus").is_none());
    }
    game.put_licence(&pack, &game.licence(&pack, None));
    assert_eq!(game.mount().len(), 1);
    assert!(read("Vehicles/Test/test.bus").is_some());
}

#[test]
fn a_pack_for_maps_is_not_mounted_and_no_packs_cost_nothing() {
    let game = Game::new("maps");
    game.pack("scenery", &["Sceneryobjects/Test/sign.sco"], false);
    assert!(game.mount().is_empty());
    std::fs::remove_dir_all(game.content.join("Packs")).unwrap();
    assert!(game.mount().is_empty());
}

#[test]
fn a_changed_or_missing_file_is_never_used() {
    let game = Game::new("changed");
    for encrypted in [false, true] {
        let name = format!("bus-{encrypted}");
        let folder = format!("Vehicles/{name}");
        let bus = format!("{folder}/test.bus");
        let mesh = format!("{folder}/body.o3d");
        let pack = game.pack(&name, &[&bus, &mesh], encrypted);
        if encrypted {
            game.put_licence(&pack, &game.licence(&pack, None));
        }
        assert!(game.mount().iter().any(|m| m.starts_with(&pack)));
        let asset = pack.join("assets").join(sha256_hex(mesh.as_bytes()));
        for file in std::fs::read_dir(&asset).unwrap() {
            let file = file.unwrap().path();
            let mut bytes = std::fs::read(&file).unwrap();
            *bytes.last_mut().unwrap() ^= 1;
            std::fs::write(&file, bytes).unwrap();
        }
        assert!(read(&mesh).is_none(), "changed, encrypted: {encrypted}");
        std::fs::remove_dir_all(&asset).unwrap();
        assert!(read(&mesh).is_none(), "missing, encrypted: {encrypted}");
        assert!(read(&bus).is_some());
    }
}

#[test]
fn listings_still_answer_for_plain_folders_with_a_pack_mounted() {
    let game = Game::new("listings");
    game.write(&game.install, "Texture/road.png", "png");
    let pack = game.pack("bus", &["Vehicles/Test/test.bus"], true);
    game.put_licence(&pack, &game.licence(&pack, None));
    assert_eq!(game.mount().len(), 1);
    // (a folder listed within the file system's time resolution of a change is not trusted)
    std::thread::sleep(Duration::from_millis(2100));
    let mut seen = omsi_cfg::ListingsSeen::default();
    assert!(omsi_cfg::surely_missing(
        &game.install.join("Texture"),
        "winter/road.png",
        &mut seen
    ));
    assert!(!omsi_cfg::surely_missing(
        &game.install.join("Texture"),
        "road.png",
        &mut seen
    ));
}

/// The list a server with `key` signs, naming `revoked`.
fn list(key: &Ed25519KeyPair, revoked: &str) -> Vec<u8> {
    let list = format!(
        r#"{{"format_version":1,"issued_unix":{},"expires_unix":{},"revoked":{revoked}}}"#,
        now() - 60,
        now() + 3600
    );
    let signature = serde_json::to_string(key.sign(list.as_bytes()).as_ref()).unwrap();
    format!(r#"{{"list":{list},"signature":{signature}}}"#).into_bytes()
}

#[test]
fn a_withdrawn_bus_is_left_out_and_a_list_in_date_never_delays_the_start() {
    let game = Game::new("withdrawn");
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let list_key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let pack = game.pack("bus", &["Vehicles/Test/test.bus"], true);
    let mount = |url: &str, revoked: &str| {
        let revocation = Revocation {
            url: url.into(),
            key: list_key
                .public_key()
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            id: "sale-1".into(),
        };
        let scope = sha256_hex(format!("revocations\0{url}\0{}", revocation.key).as_bytes());
        game.keys.store(&scope, &list(&list_key, revoked)).unwrap();
        let licence = game.licence(&pack, Some(&revocation));
        unlock(
            &pack,
            &licence,
            &TrustedPublishers::load_file(&game.content.join("Publishers.json")).unwrap(),
            &game.keys,
        )
        .unwrap();
        let start = Instant::now();
        (game.mount(), start.elapsed())
    };
    // nothing listens here: the kept list that names the licence stands
    let (mounts, _) = mount("https://127.0.0.1:1/list", r#"["sale-1"]"#);
    assert!(mounts.is_empty());
    assert!(read("Vehicles/Test/test.bus").is_none());
    // a server that never answers: not waited for, with a list in date
    let (mounts, taken) = mount("https://10.255.255.1/list", "[]");
    assert_eq!(mounts.len(), 1);
    assert!(taken < Duration::from_secs(2), "{taken:?}");
}
