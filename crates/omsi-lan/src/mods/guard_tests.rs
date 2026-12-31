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

/// No author's word is asked for: what is kept back whatever they say.
fn free() -> Packs {
    Packs {
        no_word_needed: true,
        ..Default::default()
    }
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
    let kept = judge(&files, &free());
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
    let kept = judge(&files, &free());
    assert!(matches!(kept.get("vehicles/mine"), Some(Kept::NoShare(_))));
    assert!(!kept.contains_key("vehicles/other"));
    // a file of a pack that is protected or may not be passed on keeps its folder back too
    let mut packs = free();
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
        &free(),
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
    let (e, s) = crate::mods::not_kept_back("maps/Free/global.cfg", entries, sources, &free());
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
    assert!(came_kept(&m(&[("Vehicles/X/a.o3d", FREE_MESH)]), &free(), read).is_none());
    assert_eq!(
        came_kept(
            &m(&[
                ("Vehicles/X/a.o3d", FREE_MESH),
                ("Vehicles/X/b.o3d", PROTECTED)
            ]),
            &free(),
            read
        ),
        Some(Kept::Protected("Vehicles/X/b.o3d".into()))
    );
    assert!(matches!(
        came_kept(&m(&[("Vehicles/X/noshare", b"")]), &free(), read),
        Some(Kept::NoShare(_))
    ));
    // a plain file of a restricted pack: kept back by its SHA-256, whatever it is
    let mut packs = free();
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
    let kept = judge(&files, &free());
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
        &free(),
    );
    assert!(matches!(held.values().next(), Some(Kept::Pack(_))));
    for m in &mounts {
        omsi_cfg::remove_content_root(m);
        omsi_cfg::vfs::unmount_sealed(m);
    }
    std::fs::remove_dir_all(content).unwrap();
}

/// Free to download is not free to pass on: without its author's yes a mod stays here, and
/// with it the whole folder goes, its own files elsewhere too.
#[test]
fn only_what_its_author_allows_goes() {
    let dir = temp("word");
    let mut files = write(
        &dir,
        &[
            ("Vehicles/Yes/y.bus", b"[friendlyname]\nyes\n"),
            ("Vehicles/Yes/model/body.o3d", FREE_MESH),
            ("Fonts/Yes.oft", b"font"),
            ("Vehicles/Silent/s.bus", b"[friendlyname]\nsilent\n"),
            ("Vehicles/No/n.bus", b"[friendlyname]\nno\n"),
            ("Vehicles/Pay/p.bus", b"[friendlyname]\npay\n"),
            ("Vehicles/Pay/model/body.o3d", PROTECTED),
        ],
    );
    let say = |bus: &str, text: &str| {
        std::fs::write(dir.join(bus).join("OpenOMSI-Share.txt"), text).unwrap();
    };
    say("Vehicles/Yes", "share = yes\nalso = Fonts/Yes.oft\n");
    say("Vehicles/No", "share = no\nlink = https://example.org/no\n");
    say("Vehicles/Pay", "share = yes\n");
    let strict = Packs::default();
    let kept = judge(&files, &strict);
    assert!(!kept.contains_key("vehicles/yes") && !kept.contains_key("fonts"));
    for g in ["vehicles/silent", "vehicles/no"] {
        assert!(matches!(kept.get(g), Some(Kept::NotAllowed(_))), "{g}");
    }
    assert!(matches!(kept.get("vehicles/pay"), Some(Kept::Protected(_))));
    // a paid add-on from Steam, by its path or as a renamed copy of its model (the SHA-1 of
    // `FREE_MESH`), whatever the author's file says; what is not part of it still goes
    let sha1 = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, FREE_MESH);
    let sha1: String = sha1.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let size = FREE_MESH.len() as u64;
    for (paid, by) in [
        (("Vehicles\\Yes\\y.bus", 1, "00"), "Vehicles/Yes/y.bus"),
        (
            ("Vehicles/Dlc/d.o3d", size, sha1.as_str()),
            "Vehicles/Yes/model/body.o3d",
        ),
    ] {
        let mut dlc = omsi_cfg::steam_dlc::Paid::default();
        dlc.add((paid.0.into(), paid.1, paid.2.into()));
        let packs = Packs {
            dlc: dlc.into(),
            ..Default::default()
        };
        let why = Kept::Paid(by.into());
        assert_eq!(judge(&files, &packs).get("vehicles/yes"), Some(&why));
        let entries = files[..2].iter().map(|(p, at, sha)| Entry {
            path: p.clone(),
            size: std::fs::metadata(at).unwrap().len(),
            sha256: sha.clone(),
        });
        let came = crate::mods::identity::VehicleManifest {
            bus: files[0].0.clone(),
            entries: entries.collect(),
        };
        let read = |e: &Entry| std::fs::read(dir.join(&e.path)).ok();
        assert_eq!(came_kept(&came, &packs, read), Some(why));
    }
    // another file in the shared folder: nobody spoke for it
    files.extend(write(&dir, &[("Fonts/Other.oft", b"other")]));
    assert_eq!(
        judge(&files, &strict).get("fonts"),
        Some(&Kept::NotAllowed("Fonts/Other.oft".into()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// OMSI 2's own vehicles and maps are nobody's to allow, whoever puts an author's file in their
/// folder; a mod that has a base game file in its list by its own word, or a pack's, still goes.
#[test]
fn what_came_with_omsi_2_never_goes() {
    let _one = crate::mods::vehicles::TEST_LOCK.lock();
    let dir = temp("base");
    let files = write(
        &dir,
        &[
            ("Vehicles/MAN_SD200/MAN_SD77.bus", b"[friendlyname]\nsd\n"),
            ("Vehicles/MAN_SD200/OpenOMSI-Share.txt", b"share = yes\n"),
            ("Vehicles/Mod/m.bus", b"[friendlyname]\nmod\n"),
            (
                "Vehicles/Mod/OpenOMSI-Share.txt",
                b"share = yes\nalso = Fonts/Base.oft\n",
            ),
            ("Fonts/Base.oft", b"font"),
        ],
    );
    let packs = Packs::default();
    let kept = judge(&files, &packs);
    assert_eq!(kept.keys().collect::<Vec<_>>(), ["vehicles/man_sd200"]);
    let came = |files: &[(String, PathBuf, String)], packs: &Packs| {
        let entries = files.iter().map(|(p, at, sha)| Entry {
            path: p.clone(),
            size: std::fs::metadata(at).unwrap().len(),
            sha256: sha.clone(),
        });
        let list = crate::mods::identity::VehicleManifest {
            bus: files[0].0.clone(),
            entries: entries.collect(),
        };
        came_kept(&list, packs, |e| std::fs::read(dir.join(&e.path)).ok())
    };
    // (a server refuses it too, with no Steam there)
    assert!(came(&files[..2], &packs).is_some());
    assert_eq!(came(&files[2..], &packs), None);
    // (the player is told of the bus itself, not of the font that comes first in the list)
    let mut list: Vec<_> = files.iter().map(|f| (f.0.clone(), f.1.clone())).collect();
    list.retain(|f| !f.0.contains("Mod/"));
    list.sort();
    let m = crate::mods::identity::VehicleManifest {
        bus: files[0].0.clone(),
        entries: Vec::new(),
    };
    let word = needs_word_for_test();
    let why = bus_kept(&list, &m);
    drop(word);
    assert_eq!(why, Some(Kept::Base(files[0].0.clone())));
    // a publisher's pack for a base bus (a repaint) that may be passed on
    let mut packs = Packs::default();
    for f in &files[..2] {
        packs.restricted.insert(f.2.to_ascii_lowercase(), false);
    }
    assert!(judge(&files, &packs).is_empty());
    assert_eq!(came(&files[..2], &packs), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The author's file goes with the bus, and who is sent the bus reads the same word in it.
#[test]
fn the_word_travels_with_the_bus() {
    let dir = temp("word-travels");
    let files = write(
        &dir,
        &[
            ("Vehicles/Yes/y.bus", b"bus"),
            ("Vehicles/Yes/openomsi-share.txt", b"share = yes\n"),
        ],
    );
    let bus = [(files[0].0.clone(), files[0].1.clone())];
    let word = statements_of(&bus);
    assert_eq!(
        word,
        [(
            "Vehicles/Yes/openomsi-share.txt".to_string(),
            files[1].1.clone()
        )]
    );
    let list = |files: &[(&str, &[u8])]| crate::mods::identity::VehicleManifest {
        bus: "Vehicles/Yes/y.bus".into(),
        entries: files
            .iter()
            .map(|(p, d)| Entry {
                path: p.to_string(),
                size: d.len() as u64,
                sha256: crate::mods::sha256_of(d),
            })
            .collect(),
    };
    let texts: [&[u8]; 3] = [b"bus", b"share = yes\n", b"share = no\n"];
    let read = |e: &Entry| {
        texts
            .iter()
            .find(|d| crate::mods::sha256_of(d) == e.sha256)
            .map(|d| d.to_vec())
    };
    let strict = Packs::default();
    let bus = ("Vehicles/Yes/y.bus", texts[0]);
    let judge = |files: &[(&str, &[u8])]| came_kept(&list(files), &strict, read);
    assert_eq!(
        judge(&[bus, ("Vehicles/Yes/openomsi-share.txt", texts[1])]),
        None
    );
    for no in [
        vec![bus],
        vec![bus, ("Vehicles/Yes/openomsi-share.txt", texts[2])],
        vec![bus, ("Vehicles/Yes/texture/openomsi-share.txt", texts[1])],
        vec![bus, ("Vehicles/Other/openomsi-share.txt", texts[1])],
    ] {
        assert!(matches!(judge(&no), Some(Kept::NotAllowed(_))), "{no:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
