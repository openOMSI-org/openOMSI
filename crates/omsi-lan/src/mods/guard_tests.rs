//! What is kept back from other players: protected meshes, authors' markers, restricted packs.

use super::*;
use crate::mods::Entry;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("openomsi-guard-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A protected OMSI 2 mesh's first bytes: version 7, both flag bits, a key.
pub(crate) const PROTECTED: &[u8] = b"\x84\x19\x07\x03\x12\x34\x56\x78 protected mesh";
/// A free mesh of the same version.
pub(crate) const FREE_MESH: &[u8] = b"\x84\x19\x07\x00\xff\xff\xff\xff free mesh";

/// Files written under `dir`: (relative path, where it is, SHA-256).
fn write(dir: &Path, files: &[(&str, &[u8])]) -> Vec<(String, PathBuf, String)> {
    files
        .iter()
        .map(|(rel, data)| {
            let p = rel.split('/').fold(dir.to_path_buf(), |p, c| p.join(c));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, data).unwrap();
            (rel.to_string(), p, crate::mods::sha256_of(data))
        })
        .collect()
}

fn judge(files: &[(String, PathBuf, String)], packs: &Packs) -> HashMap<String, Kept> {
    kept(
        files.iter().map(|(rel, source, sha)| File {
            rel,
            source,
            sha256: sha,
        }),
        packs,
    )
}

#[test]
fn a_file_belongs_to_its_vehicle_map_or_folder() {
    assert_eq!(
        group_of("Vehicles/MAN_SD200/model/body.o3d"),
        "vehicles/man_sd200"
    );
    assert_eq!(group_of("maps\\Grundorf\\tile_0_0.map"), "maps/grundorf");
    assert_eq!(group_of("maps/Grundorf/global.cfg"), "maps/grundorf");
    assert_eq!(
        group_of("Sceneryobjects/Houses/model/house.o3d"),
        "sceneryobjects/houses"
    );
    assert_eq!(
        group_of("Sceneryobjects/Houses/texture/house.dds"),
        "sceneryobjects/houses"
    );
    assert_eq!(group_of("Splines/Rails/texture/r.dds"), "splines/rails");
    assert_eq!(group_of("Sceneryobjects/loose.sco"), "sceneryobjects");
    assert_eq!(group_of("Fonts/a.oft"), "fonts");
}

/// One protected mesh keeps its whole vehicle back; a free vehicle beside it goes.
#[test]
fn one_protected_mesh_keeps_the_whole_vehicle_back() {
    let dir = temp("protected");
    let files = write(
        &dir,
        &[
            ("Vehicles/Pay/pay.bus", b"[friendlyname]\npay\n"),
            ("Vehicles/Pay/model/body.o3d", PROTECTED),
            ("Vehicles/Pay/texture/body.dds", b"texture"),
            ("Vehicles/Free/free.bus", b"[friendlyname]\nfree\n"),
            ("Vehicles/Free/model/body.o3d", FREE_MESH),
        ],
    );
    let kept = judge(&files, &Packs::default());
    assert_eq!(
        kept.get("vehicles/pay"),
        Some(&Kept::Protected("Vehicles/Pay/model/body.o3d".into()))
    );
    assert!(!kept.contains_key("vehicles/free"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An author's marker in the folder keeps it back, in any case of its name.
#[test]
fn an_authors_marker_keeps_the_folder_back() {
    let dir = temp("marker");
    let mut files = write(
        &dir,
        &[
            ("Vehicles/Mine/mine.bus", b"[friendlyname]\nmine\n"),
            ("Vehicles/Mine/model/body.o3d", FREE_MESH),
            ("Vehicles/Other/other.bus", b"[friendlyname]\nother\n"),
        ],
    );
    std::fs::write(dir.join("Vehicles/Mine/OpenOMSI-NoShare.txt"), b"").unwrap();
    let kept = judge(&files, &Packs::default());
    assert!(matches!(kept.get("vehicles/mine"), Some(Kept::NoShare(_))));
    assert!(!kept.contains_key("vehicles/other"));
    // a file of a pack that is protected or may not be passed on keeps its folder back too
    let mut packs = Packs::default();
    packs.restrict(&files[2].2);
    files.truncate(3);
    assert!(matches!(
        judge(&files, &packs).get("vehicles/other"),
        Some(Kept::Pack(_))
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The host's map list: a map that is kept back goes not at all; of the rest only the
/// folders that are kept back stay.
#[test]
fn a_protected_map_is_not_passed_on_and_protected_vehicles_stay_here() {
    let dir = temp("map");
    let files = write(
        &dir,
        &[
            ("maps/Free/global.cfg", b"[name]\nfree\n"),
            ("Sceneryobjects/Free/house.o3d", FREE_MESH),
            ("Vehicles/PayAI/model/body.o3d", PROTECTED),
            ("Vehicles/PayAI/pay.bus", b"[friendlyname]\npay ai\n"),
        ],
    );
    let entries: Vec<Entry> = files
        .iter()
        .map(|(rel, p, sha)| Entry {
            path: rel.clone(),
            size: std::fs::metadata(p).unwrap().len(),
            sha256: sha.clone(),
        })
        .collect();
    let sources: Vec<PathBuf> = files.iter().map(|f| f.1.clone()).collect();
    let (e, s) = crate::mods::not_kept_back(
        "maps\\Free\\global.cfg",
        entries.clone(),
        sources.clone(),
        &Packs::default(),
    );
    assert_eq!(
        e.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
        ["maps/Free/global.cfg", "Sceneryobjects/Free/house.o3d"]
    );
    assert_eq!(s, sources[..2].to_vec(), "the sources stay in step");
    // the map itself protected: nothing of it
    let more = write(&dir, &[("maps/Free/objects/gate.o3d", PROTECTED)]);
    let mut entries = entries;
    let mut sources = sources;
    entries.push(Entry {
        path: more[0].0.clone(),
        size: PROTECTED.len() as u64,
        sha256: more[0].2.clone(),
    });
    sources.push(more[0].1.clone());
    let (e, s) =
        crate::mods::not_kept_back("maps/Free/global.cfg", entries, sources, &Packs::default());
    assert!(e.is_empty() && s.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a server is sent is judged by its bytes: a protected mesh, or a marker among its paths.
#[test]
fn a_bus_that_came_is_judged_by_its_meshes() {
    let m = |files: &[(&str, &[u8])]| crate::mods::identity::VehicleManifest {
        bus: "Vehicles/X/x.bus".into(),
        entries: files
            .iter()
            .map(|(p, d)| Entry {
                path: p.to_string(),
                size: d.len() as u64,
                sha256: crate::mods::sha256_of(d),
            })
            .collect(),
    };
    let data: HashMap<String, Vec<u8>> = [PROTECTED, FREE_MESH]
        .iter()
        .map(|d| (crate::mods::sha256_of(d), d.to_vec()))
        .collect();
    let read = |e: &Entry| data.get(&e.sha256).cloned();
    assert!(
        came_kept(
            &m(&[("Vehicles/X/a.o3d", FREE_MESH)]),
            &Packs::default(),
            read
        )
        .is_none()
    );
    assert_eq!(
        came_kept(
            &m(&[
                ("Vehicles/X/a.o3d", FREE_MESH),
                ("Vehicles/X/b.o3d", PROTECTED)
            ]),
            &Packs::default(),
            read
        ),
        Some(Kept::Protected("Vehicles/X/b.o3d".into()))
    );
    assert!(matches!(
        came_kept(&m(&[("Vehicles/X/noshare", b"")]), &Packs::default(), read),
        Some(Kept::NoShare(_))
    ));
    // a plain file of a restricted pack: kept back by its SHA-256, whatever it is
    let mut packs = Packs::default();
    packs.restrict(&crate::mods::sha256_of(FREE_MESH));
    assert_eq!(
        came_kept(&m(&[("Vehicles/X/a.o3d", FREE_MESH)]), &packs, read),
        Some(Kept::Pack("Vehicles/X/a.o3d".into()))
    );
}

/// A protected mesh in an object pack's `model` folder keeps the pack's textures and `.sco`
/// back too, and an author's marker in its `model` folder keeps the whole pack back; a free
/// pack beside it goes.
#[test]
fn a_protected_object_keeps_its_textures_and_sco_back() {
    let dir = temp("object-pack");
    let files = write(
        &dir,
        &[
            ("Sceneryobjects/Pay/house.sco", b"[mesh]\nhouse.o3d\n"),
            ("Sceneryobjects/Pay/model/house.o3d", PROTECTED),
            ("Sceneryobjects/Pay/texture/house.dds", b"texture"),
            ("Sceneryobjects/Marked/shed.sco", b"[mesh]\nshed.o3d\n"),
            ("Sceneryobjects/Marked/model/shed.o3d", FREE_MESH),
            ("Sceneryobjects/Marked/texture/shed.dds", b"texture"),
            ("Sceneryobjects/Free/tree.sco", b"[mesh]\ntree.o3d\n"),
            ("Sceneryobjects/Free/model/tree.o3d", FREE_MESH),
        ],
    );
    std::fs::write(dir.join("Sceneryobjects/Marked/model/noshare"), b"").unwrap();
    let kept = judge(&files, &Packs::default());
    for f in [
        "Sceneryobjects/Pay/house.sco",
        "Sceneryobjects/Pay/texture/house.dds",
    ] {
        assert!(kept.contains_key(&group_of(f)), "{f} stays here");
    }
    for f in [
        "Sceneryobjects/Marked/shed.sco",
        "Sceneryobjects/Marked/texture/shed.dds",
    ] {
        assert!(
            matches!(kept.get(&group_of(f)), Some(Kept::NoShare(_))),
            "{f} stays here"
        );
    }
    assert!(!kept.contains_key("sceneryobjects/free"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bus_from_an_encrypted_pack_is_never_sent() {
    let content = temp("encrypted-pack");
    let pack = crate::test_packs::vehicle_pack(&content, "Vehicles/GuardPackBus/bus.bus", true);
    let mounts = omsi_cfg::publisher::mount_vehicle_packs_with(&content, &[], &pack.keys);
    // by the content roots, as the game finds a bus
    let rel = "Vehicles/GuardPackBus/bus.bus";
    let (_, source) = omsi_cfg::find_in_roots(rel).unwrap();
    let sha = omsi_pack::sha256_hex(b"not in any catalog");
    let held = kept(
        [File {
            rel,
            source: &source,
            sha256: &sha,
        }],
        &Packs::default(),
    );
    assert!(matches!(held.values().next(), Some(Kept::Pack(_))));
    for m in &mounts {
        omsi_cfg::remove_content_root(m);
        omsi_cfg::vfs::unmount_sealed(m);
    }
    std::fs::remove_dir_all(content).unwrap();
}
