use omsi_pack::{AssetInput, PackMetadata, SigningKey, TrustedPublishers};
use std::sync::atomic::AtomicBool;
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn fixture_asset(id: &str, path: &str) -> AssetInput {
    AssetInput {
        id: id.into(),
        path: path.into(),
        source_sha256: "12".repeat(32),
        bytes: b"fixture".to_vec(),
    }
}

fn fixture_pack(
    root: &std::path::Path,
    signer: &SigningKey,
    pack: &str,
    dependencies: Vec<omsi_pack::Dependency>,
) {
    fixture_pack_with_assets(
        root,
        signer,
        pack,
        dependencies,
        &[fixture_asset(
            "fixture-asset",
            &format!("Sceneryobjects/Fixture/{pack}.sco"),
        )],
    );
}

fn fixture_pack_with_assets(
    root: &std::path::Path,
    signer: &SigningKey,
    pack: &str,
    dependencies: Vec<omsi_pack::Dependency>,
    assets: &[AssetInput],
) {
    let metadata = PackMetadata {
        publisher_id: "fixture".into(),
        author: "Fixture".into(),
        pack_id: pack.into(),
        version: "1.0.0".into(),
        license: "CC0-1.0".into(),
        redistribution: true,
        key_id: None,
        dependencies,
    };
    omsi_pack::create_pack(
        &root.join("Packs").join(format!("{pack}.oopp")),
        metadata,
        assets,
        signer,
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
}

#[test]
fn signed_dependency_reads_through_the_real_vfs_and_cached_provenance_survives_manifest_removal() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root =
        std::env::temp_dir().join(format!("omsi-publisher-integration-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    omsi_cfg::add_content_root(root.clone());
    let source = "12".repeat(32);
    let metadata = PackMetadata {
        publisher_id: "fixture".into(),
        author: "Fixture".into(),
        pack_id: "scenery".into(),
        version: "1.0.0".into(),
        license: "CC0-1.0".into(),
        redistribution: false,
        key_id: None,
        dependencies: vec![],
    };
    let pack = root.join("Packs/scenery.oopp");
    omsi_pack::create_pack(
        &pack,
        metadata,
        &[
            AssetInput {
                id: "object".into(),
                path: "Sceneryobjects/Fixture/sign.sco".into(),
                source_sha256: source.clone(),
                bytes: b"[mesh]\nmodel/sign.x\n".to_vec(),
            },
            AssetInput {
                id: "mesh".into(),
                path: "Sceneryobjects/Fixture/model/sign.x".into(),
                source_sha256: "34".repeat(32),
                bytes: b"synthetic mesh".to_vec(),
            },
        ],
        &signer,
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
    let catalog = omsi_cfg::publisher::Catalog::load(&root).unwrap();
    let found = catalog.recognize(&source).unwrap();
    assert_eq!(found.dependency.version, "1.0.0");
    assert!(!found.redistribution);
    let mounts = omsi_cfg::publisher::mount_packs(&root).unwrap();
    let object = omsi_cfg::resolve_path(&mounts[0], "Sceneryobjects/Fixture/sign.sco");
    let cfg = omsi_cfg::CfgFile::read(&object).unwrap();
    assert_eq!(cfg.lines[1], "model/sign.x");
    let map = root.join("maps/Fixture");
    std::fs::create_dir_all(&map).unwrap();
    std::fs::write(map.join("dependencies.json"), serde_json::json!({
        "format_version": 1,
        "dependencies": [{"publisher_id":"fixture","pack_id":"scenery","version":"1.0.0"}],
        "assets": [{"path":"Sceneryobjects/Fixture/renamed.sco","dependency":{"publisher_id":"fixture","pack_id":"scenery","version":"1.0.0"},"asset_id":"object"}]
    }).to_string()).unwrap();
    let before = omsi_cfg::content_roots();
    {
        let mounts = omsi_cfg::publisher::validate_map(&map).unwrap();
        let second = omsi_cfg::publisher::validate_map(&map).unwrap();
        assert_eq!(omsi_cfg::content_roots(), before);
        let renamed = mounts
            .resolve_map_alias(&map, "Sceneryobjects/Fixture/renamed.sco")
            .unwrap();
        assert_eq!(
            omsi_cfg::CfgFile::read(&renamed).unwrap().lines[1],
            "model/sign.x"
        );
        let mesh = omsi_cfg::resolve_path(renamed.parent().unwrap(), "model/sign.x");
        assert_eq!(omsi_cfg::vfs::read(&mesh).unwrap(), b"synthetic mesh");
        drop(mounts);
        assert_eq!(
            omsi_cfg::vfs::read(&renamed).unwrap(),
            b"[mesh]\nmodel/sign.x\n"
        );
        drop(second);
    }
    assert_eq!(omsi_cfg::content_roots(), before);
    assert!(
        omsi_cfg::vfs::read(&omsi_cfg::resolve_path(
            &map,
            "Sceneryobjects/Fixture/renamed.sco"
        ))
        .is_err()
    );
    std::fs::remove_file(pack.join("manifest.json")).unwrap();
    assert!(
        omsi_cfg::publisher::Catalog::load(&root)
            .unwrap()
            .recognize(&source)
            .is_some()
    );
    for mount in mounts {
        omsi_cfg::vfs::unmount_sealed(&mount);
        omsi_cfg::remove_content_root(&mount);
    }
    omsi_cfg::remove_content_root(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn transitive_missing_or_cyclic_dependencies_and_oversized_map_refs_fail_before_mounting() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::env::temp_dir().join(format!("omsi-dependency-closure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    fixture_pack(
        &root,
        &signer,
        "root",
        vec![omsi_pack::Dependency {
            publisher_id: "fixture".into(),
            pack_id: "branch".into(),
            version: "1.0.0".into(),
        }],
    );
    fixture_pack(
        &root,
        &signer,
        "branch",
        vec![omsi_pack::Dependency {
            publisher_id: "fixture".into(),
            pack_id: "missing-leaf".into(),
            version: "9.0.0".into(),
        }],
    );
    let map = root.join("maps/Fixture");
    std::fs::create_dir_all(&map).unwrap();
    std::fs::write(map.join("dependencies.json"), serde_json::json!({"format_version":1,"dependencies":[{"publisher_id":"fixture","pack_id":"root","version":"1.0.0"}],"assets":[]}).to_string()).unwrap();
    omsi_cfg::add_content_root(root.clone());
    let before = omsi_cfg::content_roots();
    assert!(
        omsi_cfg::publisher::validate_map(&map)
            .unwrap_err()
            .to_string()
            .contains("missing-leaf")
    );
    std::fs::remove_dir_all(root.join("Packs/branch.oopp")).unwrap();
    fixture_pack(
        &root,
        &signer,
        "branch",
        vec![omsi_pack::Dependency {
            publisher_id: "fixture".into(),
            pack_id: "root".into(),
            version: "1.0.0".into(),
        }],
    );
    assert!(
        omsi_cfg::publisher::validate_map(&map)
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
    std::fs::write(map.join("dependencies.json"), vec![b' '; 1024 * 1024 + 1]).unwrap();
    assert!(omsi_cfg::publisher::validate_map(&map).is_err());
    assert_eq!(omsi_cfg::content_roots(), before);
    omsi_cfg::remove_content_root(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn ordinary_map_has_no_compulsory_manifest_and_missing_dependency_is_an_error() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::env::temp_dir().join(format!(
        "omsi-dependency-integration-{}",
        std::process::id()
    ));
    let map = root.join("maps/Fixture");
    std::fs::create_dir_all(&map).unwrap();
    omsi_cfg::publisher::validate_map(&map).unwrap();
    std::fs::write(map.join("dependencies.json"), r#"{"format_version":1,"dependencies":[{"publisher_id":"missing","pack_id":"missing","version":"1.0.0"}],"assets":[]}"#).unwrap();
    omsi_cfg::add_content_root(root.clone());
    assert!(
        omsi_cfg::publisher::validate_map(&map)
            .unwrap_err()
            .to_string()
            .contains("missing")
    );
    omsi_cfg::remove_content_root(&root);
    std::fs::write(map.join("dependencies.json"), r#"{"format_version":1,"dependencies":[{"publisher_id":"missing","pack_id":"missing","version":"1.0.0"}],"assets":[{"path":"Plugins/evil.lua","dependency":{"publisher_id":"missing","pack_id":"missing","version":"1.0.0"},"asset_id":"missing"}]}"#).unwrap();
    omsi_cfg::add_content_root(root.clone());
    let before = omsi_cfg::content_roots();
    assert!(omsi_cfg::publisher::validate_map(&map).is_err());
    assert_eq!(omsi_cfg::content_roots(), before);
    omsi_cfg::remove_content_root(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn one_locked_optional_pack_does_not_hide_other_installed_maps() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root =
        std::env::temp_dir().join(format!("omsi-publisher-isolation-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let plain_signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let locked_signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", plain_signer.key_id(), plain_signer.public_key());
    trust.insert("locked", locked_signer.key_id(), locked_signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    omsi_pack::create_pack(
        &root.join("Packs/plain.oopp"),
        PackMetadata {
            publisher_id: "fixture".into(),
            author: "Fixture".into(),
            pack_id: "plain".into(),
            version: "1.0.0".into(),
            license: "CC0-1.0".into(),
            redistribution: true,
            key_id: None,
            dependencies: vec![],
        },
        &[fixture_asset("plain-map", "maps/Plain/global.cfg")],
        &plain_signer,
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
    let content_key = omsi_pack::random_content_key().unwrap();
    let key_id = omsi_pack::sha256_hex(&content_key);
    omsi_pack::create_pack(
        &root.join("Packs/locked.oopp"),
        PackMetadata {
            publisher_id: "locked".into(),
            author: "Fixture".into(),
            pack_id: "locked".into(),
            version: "1.0.0".into(),
            license: "CC0-1.0".into(),
            redistribution: false,
            key_id: Some(key_id),
            dependencies: vec![],
        },
        &[fixture_asset("locked-map", "maps/Locked/global.cfg")],
        &locked_signer,
        Some(&content_key),
        &AtomicBool::new(false),
    )
    .unwrap();
    let map = root.join("maps/RequiresLocked");
    std::fs::create_dir_all(&map).unwrap();
    std::fs::write(map.join("dependencies.json"), serde_json::json!({"format_version":1,"dependencies":[{"publisher_id":"locked","pack_id":"locked","version":"1.0.0"}],"assets":[]}).to_string()).unwrap();

    let mounts = omsi_cfg::publisher::mount_packs(&root).unwrap();
    assert_eq!(mounts.len(), 1, "the locked optional pack must be skipped");
    assert!(mounts[0].to_string_lossy().contains("plain.oopp"));
    let plain_mount = mounts
        .iter()
        .find(|m| m.to_string_lossy().contains("plain.oopp"))
        .unwrap();
    let plain = omsi_cfg::resolve_path(plain_mount, "maps/Plain/global.cfg");
    assert_eq!(omsi_cfg::vfs::read(&plain).unwrap(), b"fixture");
    omsi_cfg::add_content_root(root.clone());
    assert!(
        omsi_cfg::publisher::validate_map(&map).is_err(),
        "map dependency should require its own unlock"
    );
    omsi_cfg::remove_content_root(&root);
    for mount in mounts {
        omsi_cfg::vfs::unmount_sealed(&mount);
        omsi_cfg::remove_content_root(&mount);
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn reopened_map_keeps_the_complete_signed_pack_revision_for_each_live_lease() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::env::temp_dir().join(format!("omsi-scope-revision-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    for (version, bytes) in [
        ("1.0.0", b"first".as_slice()),
        ("2.0.0", b"second".as_slice()),
    ] {
        omsi_pack::create_pack(
            &root.join(format!("Packs/{version}.oopp")),
            PackMetadata {
                publisher_id: "fixture".into(),
                author: "Fixture".into(),
                pack_id: "revision".into(),
                version: version.into(),
                license: "CC0-1.0".into(),
                redistribution: true,
                key_id: None,
                dependencies: vec![],
            },
            &[AssetInput {
                id: "object".into(),
                path: "Sceneryobjects/Fixture/revision.sco".into(),
                source_sha256: omsi_pack::sha256_hex(bytes),
                bytes: bytes.to_vec(),
            }],
            &signer,
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
    }
    let map = root.join("maps/Fixture");
    std::fs::create_dir_all(&map).unwrap();
    let write_refs = |version: &str| {
        std::fs::write(map.join("dependencies.json"),
        serde_json::json!({"format_version":1,"dependencies":[{"publisher_id":"fixture","pack_id":"revision","version":version}],"assets":[]}).to_string()).unwrap()
    };
    omsi_cfg::add_content_root(root.clone());
    write_refs("1.0.0");
    let first = omsi_cfg::publisher::validate_map(&map).unwrap();
    write_refs("2.0.0");
    let second = omsi_cfg::publisher::validate_map(&map).unwrap();
    let alias = "Sceneryobjects/Fixture/revision.sco";
    assert_eq!(
        omsi_cfg::vfs::read(&second.resolve_map_alias(&map, alias).unwrap()).unwrap(),
        b"second"
    );
    assert_eq!(
        omsi_cfg::vfs::read(&first.resolve_map_alias(&map, alias).unwrap()).unwrap(),
        b"first"
    );
    assert!(
        omsi_cfg::vfs::read(&omsi_cfg::resolve_path(&map, alias)).is_err(),
        "unleased lookup chose a conflicting pack revision"
    );
    drop(first);
    assert_eq!(
        omsi_cfg::vfs::read(&second.resolve_map_alias(&map, alias).unwrap()).unwrap(),
        b"second"
    );
    drop(second);
    omsi_cfg::remove_content_root(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn unrelated_untrusted_catalog_entries_do_not_disable_trusted_provenance() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::env::temp_dir().join(format!("omsi-catalog-isolation-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let unknown = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    fixture_pack(&root, &signer, "trusted", vec![]);
    fixture_pack(&root, &unknown, "untrusted", vec![]);
    let catalog = omsi_cfg::publisher::Catalog::load(&root).unwrap();
    assert_eq!(catalog.entries.len(), 1);
    assert_eq!(catalog.entries[0].dependency.pack_id, "trusted");
    std::fs::remove_file(root.join("Publishers.json")).unwrap();
    TrustedPublishers::default()
        .save_file(&root.join("Publishers.json"))
        .unwrap();
    assert!(
        omsi_cfg::publisher::Catalog::load(&root)
            .unwrap()
            .entries
            .is_empty(),
        "revoked signer still supplied trusted claims"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn retained_index_history_and_unfinished_snapshots_keep_installed_provenance() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::env::temp_dir().join(format!("omsi-catalog-history-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    fixture_pack(&root, &signer, "installed", vec![]);
    let installed_only = |label: &str| {
        let catalog = omsi_cfg::publisher::Catalog::load(&root)
            .unwrap_or_else(|error| panic!("{label}: {error}"));
        assert_eq!(catalog.entries.len(), 1, "{label}");
        assert_eq!(
            catalog.entries[0].dependency.pack_id, "installed",
            "{label}"
        );
    };
    installed_only("fresh index");
    let index = root.join("PackIndex");
    // An interrupted snapshot write leaves its unfinished folder behind.
    std::fs::create_dir_all(index.join(format!(".new-{}", "a".repeat(64)))).unwrap();
    installed_only("unfinished snapshot");
    // Retained history that sorts first and outgrows the index budget is skipped, not fatal.
    // (17 x 4 MiB is past the 64 MiB index budget)
    for n in 0..17 {
        let folder = index.join(format!("{n:064x}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.json"), vec![b' '; 4 * 1024 * 1024]).unwrap();
    }
    installed_only("index byte budget");
    for n in 17..130 {
        std::fs::create_dir_all(index.join(format!("{n:064x}"))).unwrap();
    }
    installed_only("more than 128 retained snapshots");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_installed_pack_does_not_replace_an_original_file_for_an_ordinary_map() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let base =
        std::env::temp_dir().join(format!("omsi-publisher-collision-{}", std::process::id()));
    let (content, install) = (base.join("content"), base.join("install"));
    let original = install.join("Sceneryobjects/Fixture/scenery.sco");
    std::fs::create_dir_all(original.parent().unwrap()).unwrap();
    std::fs::write(&original, b"original").unwrap();
    std::fs::create_dir_all(content.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&content.join("Publishers.json")).unwrap();
    fixture_pack(&content, &signer, "scenery", vec![]);
    // the game's order: content folder, then the packs, then the installation
    omsi_cfg::add_content_root(content.clone());
    let mounts = omsi_cfg::publisher::mount_packs(&content).unwrap();
    omsi_cfg::add_content_root(install.clone());
    // (a map's objects are resolved against the installation, as `World` does)
    let file = omsi_cfg::resolve_path(&install, "Sceneryobjects/Fixture/scenery.sco");
    assert_eq!(omsi_cfg::vfs::read(&file).unwrap(), b"original");
    let declaring = install.join("maps/Declaring");
    std::fs::create_dir_all(&declaring).unwrap();
    std::fs::write(
        declaring.join("dependencies.json"),
        serde_json::json!({
            "format_version": 1,
            "dependencies": [{"publisher_id":"fixture","pack_id":"scenery","version":"1.0.0"}],
            "assets": []
        })
        .to_string(),
    )
    .unwrap();
    {
        let scoped = omsi_cfg::publisher::validate_map(&declaring).unwrap();
        let file = scoped
            .resolve_map_alias(&declaring, "Sceneryobjects/Fixture/scenery.sco")
            .unwrap();
        assert_eq!(omsi_cfg::vfs::read(&file).unwrap(), b"fixture");
    }
    for root in [&content, &install] {
        omsi_cfg::remove_content_root(root);
    }
    for mount in mounts {
        omsi_cfg::vfs::unmount_sealed(&mount);
        omsi_cfg::remove_content_root(&mount);
    }
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn an_installed_pack_does_not_supply_a_file_an_ordinary_map_is_missing() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let base = std::env::temp_dir().join(format!("omsi-publisher-missing-{}", std::process::id()));
    let (content, install) = (base.join("content"), base.join("install"));
    // the ordinary map's object is in no root but the pack
    std::fs::create_dir_all(install.join("Sceneryobjects")).unwrap();
    std::fs::create_dir_all(content.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&content.join("Publishers.json")).unwrap();
    fixture_pack(&content, &signer, "packonly", vec![]);
    // the game's order: content folder, then the packs, then the installation
    omsi_cfg::add_content_root(content.clone());
    let mounts = omsi_cfg::publisher::mount_packs(&content).unwrap();
    assert_eq!(mounts.len(), 1, "the fixture pack was not mounted");
    omsi_cfg::add_content_root(install.clone());
    let rel = "Sceneryobjects/Fixture/packonly.sco";
    let file = omsi_cfg::resolve_path(&install, rel);
    assert!(
        !omsi_cfg::vfs::exists(&file),
        "an ordinary map found {} in an undeclared pack",
        file.display()
    );
    assert!(omsi_cfg::find_in_roots(rel).is_none());
    let declaring = install.join("maps/Declaring");
    std::fs::create_dir_all(&declaring).unwrap();
    std::fs::write(
        declaring.join("dependencies.json"),
        serde_json::json!({
            "format_version": 1,
            "dependencies": [{"publisher_id":"fixture","pack_id":"packonly","version":"1.0.0"}],
            "assets": []
        })
        .to_string(),
    )
    .unwrap();
    {
        let scoped = omsi_cfg::publisher::validate_map(&declaring).unwrap();
        let file = scoped.resolve_map_alias(&declaring, rel).unwrap();
        assert_eq!(omsi_cfg::vfs::read(&file).unwrap(), b"fixture");
    }
    for root in [&content, &install] {
        omsi_cfg::remove_content_root(root);
    }
    for mount in mounts {
        omsi_cfg::vfs::unmount_sealed(&mount);
    }
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn an_alias_that_only_changes_the_case_of_its_signed_path_is_no_collision() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root =
        std::env::temp_dir().join(format!("omsi-publisher-case-alias-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    // (each fixture pack holds one asset, "fixture-asset" at Sceneryobjects/Fixture/<pack>.sco)
    fixture_pack(&root, &signer, "scenery", vec![]);
    fixture_pack(&root, &signer, "other", vec![]);
    let dep = |pack: &str| serde_json::json!({"publisher_id": "fixture", "pack_id": pack, "version": "1.0.0"});
    let map = root.join("maps/Fixture");
    std::fs::create_dir_all(&map).unwrap();
    std::fs::write(
        map.join("dependencies.json"),
        serde_json::json!({
            "format_version": 1,
            "dependencies": [dep("scenery")],
            "assets": [{"path": "sceneryobjects/fixture/scenery.sco", "dependency": dep("scenery"), "asset_id": "fixture-asset"}]
        })
        .to_string(),
    )
    .unwrap();
    omsi_cfg::add_content_root(root.clone());
    let case_only = omsi_cfg::publisher::validate_map(&map)
        .map(|mounts| {
            mounts
                .resolve_map_alias(&map, "sceneryobjects/fixture/scenery.sco")
                .and_then(|file| omsi_cfg::vfs::read(&file).ok())
        })
        .map_err(|error| error.to_string());
    // one pack's alias over another pack's signed path is a real collision
    std::fs::write(
        map.join("dependencies.json"),
        serde_json::json!({
            "format_version": 1,
            "dependencies": [dep("scenery"), dep("other")],
            "assets": [{"path": "Sceneryobjects/Fixture/other.sco", "dependency": dep("scenery"), "asset_id": "fixture-asset"}]
        })
        .to_string(),
    )
    .unwrap();
    let collision = omsi_cfg::publisher::validate_map(&map)
        .err()
        .map(|error| error.to_string());
    omsi_cfg::remove_content_root(&root);
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(case_only, Ok(Some(b"fixture".to_vec())));
    assert!(
        collision
            .as_deref()
            .is_some_and(|error| error.contains("collide")),
        "{collision:?}"
    );
}

#[test]
fn a_pack_whose_publisher_is_not_trusted_is_reported_with_publishers_json() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root =
        std::env::temp_dir().join(format!("omsi-publisher-untrusted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    // the pack is installed, but Publishers.json does not list its publisher
    TrustedPublishers::default()
        .save_file(&root.join("Publishers.json"))
        .unwrap();
    fixture_pack(&root, &signer, "scenery", vec![]);
    let map = root.join("maps/Fixture");
    std::fs::create_dir_all(&map).unwrap();
    std::fs::write(map.join("dependencies.json"), serde_json::json!({"format_version":1,"dependencies":[{"publisher_id":"fixture","pack_id":"scenery","version":"1.0.0"}],"assets":[]}).to_string()).unwrap();
    omsi_cfg::add_content_root(root.clone());
    let error = omsi_cfg::publisher::validate_map(&map)
        .err()
        .map(|error| error.to_string());
    omsi_cfg::remove_content_root(&root);
    std::fs::remove_dir_all(root).unwrap();
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("Publishers.json")),
        "{error:?}"
    );
}

#[test]
fn a_map_mounts_more_than_32768_files_and_bad_manifests_still_fail() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::env::temp_dir().join(format!("omsi-many-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    let dependency = |pack: String| serde_json::json!({"publisher_id":"fixture","pack_id":pack,"version":"1.0.0"});
    let file = |pack: usize, n: usize| format!("Sceneryobjects/Many/{pack}/{n}.sco");
    for pack in 0..9 {
        let assets: Vec<_> = (0..3700)
            .map(|n| fixture_asset(&n.to_string(), &file(pack, n)))
            .collect();
        let metadata = PackMetadata {
            publisher_id: "fixture".into(),
            author: "Fixture".into(),
            pack_id: format!("many-{pack}"),
            version: "1.0.0".into(),
            license: "CC0-1.0".into(),
            redistribution: true,
            key_id: None,
            dependencies: vec![],
        };
        let out = root.join(format!("Packs/many-{pack}.oopp"));
        let never = AtomicBool::new(false);
        omsi_pack::create_pack(&out, metadata, &assets, &signer, None, &never).unwrap();
    }
    let map = root.join("maps/Fixture");
    std::fs::create_dir_all(&map).unwrap();
    let declare = |packs: Vec<serde_json::Value>| {
        let refs = serde_json::json!({"format_version":1,"dependencies":packs,"assets":[]});
        std::fs::write(map.join("dependencies.json"), refs.to_string()).unwrap();
    };
    omsi_cfg::add_content_root(root.clone());
    declare((0..9).map(|p| dependency(format!("many-{p}"))).collect());
    {
        let mounts = omsi_cfg::publisher::validate_map(&map).unwrap();
        for pack in 0..9 {
            let path = mounts.resolve_map_alias(&map, &file(pack, 3699)).unwrap();
            assert_eq!(omsi_cfg::vfs::read(&path).unwrap(), b"fixture");
        }
    }
    // a manifest naming a file its pack does not hold
    let refs = serde_json::json!({"format_version":1,"dependencies":[dependency("many-0".into())],
        "assets":[{"path":file(0, 0),"dependency":dependency("many-0".into()),"asset_id":"none"}]});
    std::fs::write(map.join("dependencies.json"), refs.to_string()).unwrap();
    let error = omsi_cfg::publisher::validate_map(&map).unwrap_err();
    assert!(error.to_string().contains("was not found"), "{error}");
    // and what still bounds the memory: at most 128 packs in the folder
    for n in 0..120 {
        std::fs::create_dir(root.join(format!("Packs/extra-{n}"))).unwrap();
    }
    declare(vec![dependency("many-0".into())]);
    let error = omsi_cfg::publisher::validate_map(&map).unwrap_err();
    assert!(
        error.to_string().contains("too many publisher packs"),
        "{error}"
    );
    omsi_cfg::remove_content_root(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn map_files_follow_the_declaring_maps_lifetime_and_loose_overrides() {
    let _guard = TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = std::env::temp_dir().join(format!("omsi-map-data-{}", std::process::id()));
    let map = root.join("maps/Fixture");
    let other = root.join("maps/Other");
    let tt = map.join("TTData");
    std::fs::create_dir_all(root.join("Packs")).unwrap();
    std::fs::create_dir_all(&tt).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let signer = SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = TrustedPublishers::default();
    trust.insert("fixture", signer.key_id(), signer.public_key());
    trust.save_file(&root.join("Publishers.json")).unwrap();
    fixture_pack_with_assets(
        &root,
        &signer,
        "data",
        vec![],
        &[
            fixture_asset("tile", "maps/Fixture/Tile.map"),
            fixture_asset("ground", "maps/Fixture/Tile.map.terrain"),
            fixture_asset("image", "maps/Fixture/Texture/map/tile.dds"),
            fixture_asset("trip", "maps/Fixture/TTData/Trip.ttp"),
            fixture_asset("line", "maps/Fixture/TTData/Line.ttl"),
            fixture_asset("stops", "maps/Fixture/TTData/Busstops.cfg"),
            fixture_asset("other", "maps/Other/Tile.map"),
            fixture_asset("config", "maps/Fixture/global.cfg"),
        ],
    );
    std::fs::write(
        map.join("dependencies.json"),
        serde_json::json!({
            "format_version": 1,
            "dependencies": [{"publisher_id":"fixture","pack_id":"data","version":"1.0.0"}],
            "assets": []
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(tt.join("line.ttl"), b"local").unwrap();
    omsi_cfg::add_content_root(root.clone());
    let load =
        |base: &std::path::Path, name| omsi_cfg::vfs::read(&omsi_cfg::resolve_path(base, name));
    assert!(load(&map, "Tile.map").is_err());
    {
        let _lease = omsi_cfg::publisher::validate_map(&map).unwrap();
        for name in ["tile.MAP", "Tile.map.terrain", "Texture/map/tile.dds"] {
            assert_eq!(load(&map, name).unwrap(), b"fixture");
        }
        assert!(load(&other, "Tile.map").is_err());
        assert!(load(&map, "../Other/Tile.map").is_err());
        assert!(load(&map, "global.cfg").is_err());
        let names = omsi_cfg::publisher::timetable_files(&tt);
        assert_eq!(names.len(), 3);
        assert!(names.contains(&tt.join("line.ttl")));
        for file in names {
            assert!(omsi_cfg::vfs::read(&file).is_ok());
        }
    }
    assert!(load(&map, "Tile.map").is_err());
    assert_eq!(
        omsi_cfg::publisher::timetable_files(&tt),
        vec![tt.join("line.ttl")]
    );
    omsi_cfg::remove_content_root(&root);
    std::fs::remove_dir_all(root).unwrap();
}
