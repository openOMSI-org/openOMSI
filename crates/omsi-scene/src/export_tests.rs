//! `--export-glb` writes nothing of an encrypted publisher pack.

use super::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, atomic::AtomicBool};

const KEY: [u8; 32] = [3; 32];

#[derive(Default)]
struct MemoryKeys(Mutex<BTreeMap<String, Vec<u8>>>);

impl omsi_pack::KeyStore for MemoryKeys {
    fn store(&self, scope: &str, bytes: &[u8]) -> omsi_pack::Result<()> {
        self.0.lock().unwrap().insert(scope.into(), bytes.to_vec());
        Ok(())
    }
    fn load(&self, scope: &str) -> omsi_pack::Result<Vec<u8>> {
        let stored = self.0.lock().unwrap().get(scope).cloned();
        stored.ok_or(omsi_pack::PackError::KeyNotFound)
    }
    fn delete(&self, scope: &str) -> omsi_pack::Result<()> {
        self.0.lock().unwrap().remove(scope);
        Ok(())
    }
}

/// Load the bus `rel` and write it to `out`, as `--export-glb` does.
fn export(root: &Path, rel: &str, out: &Path) -> Result<()> {
    let protected = omsi_cfg::vfs::protected_reads();
    let path = omsi_cfg::resolve_path(root, rel);
    let vt = Arc::new(VehicleType::load(root, &path)?);
    let host = omsi_sim::VehicleHost::new(omsi_sim::SimClock::default());
    let vehicle = VehicleInstance::new(vt.clone(), host);
    export_glb(root, &vt, &vehicle, None, protected, out)
}

#[test]
fn a_bus_of_an_encrypted_pack_is_not_exported() {
    let root = std::env::temp_dir().join(format!("omsi-scene-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (content, install) = (root.join("content"), root.join("install"));
    std::fs::create_dir_all(content.join("Packs")).unwrap();
    // a bus of one triangle
    let files = [
        (
            "bus.bus",
            "[friendlyname]\nMaker\nBus\n\n[model]\nmodel.cfg\n",
        ),
        ("model.cfg", "[mesh]\ntri.obj\n"),
        ("tri.obj", "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n"),
    ];
    let plain = install.join("Vehicles/Plain");
    std::fs::create_dir_all(&plain).unwrap();
    for (name, text) in files {
        std::fs::write(plain.join(name), text).unwrap();
    }

    let signer = omsi_pack::SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = omsi_pack::TrustedPublishers::default();
    trust.insert("maker", signer.key_id(), signer.public_key());
    trust.save_file(&content.join("Publishers.json")).unwrap();
    let pack = content.join("Packs/bus.oopp");
    let manifest = omsi_pack::create_pack(
        &pack,
        omsi_pack::PackMetadata {
            publisher_id: "maker".into(),
            author: "Maker".into(),
            pack_id: "bus".into(),
            version: "1.0.0".into(),
            license: "proprietary".into(),
            redistribution: false,
            key_id: Some(omsi_pack::sha256_hex(&KEY)),
            dependencies: vec![],
        },
        &files.map(|(name, text)| omsi_pack::AssetInput {
            id: name.into(),
            path: format!("Vehicles/ExportPacked/{name}"),
            source_sha256: omsi_pack::sha256_hex(text.as_bytes()),
            bytes: text.into(),
        }),
        &signer,
        Some(&KEY),
        &AtomicBool::new(false),
    )
    .unwrap();
    let expires = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    let licence = omsi_pack::issue_entitlement(&manifest, KEY, expires, &signer).unwrap();
    std::fs::write(pack.with_extension("licence.json"), licence).unwrap();
    omsi_cfg::add_content_root(install.clone());
    let mounts = omsi_cfg::publisher::mount_vehicle_packs_with(
        &content,
        std::slice::from_ref(&install),
        &MemoryKeys::default(),
    );

    let out = root.join("plain.glb");
    export(&install, "Vehicles/Plain/bus.bus", &out).unwrap();
    assert!(out.is_file());
    let out = root.join("packed.glb");
    let refused = export(&install, "Vehicles/ExportPacked/bus.bus", &out).unwrap_err();
    assert!(
        refused.to_string().contains("encrypted publisher pack"),
        "{refused}"
    );
    assert!(!out.exists());
    for r in mounts.iter().chain([&install]) {
        omsi_cfg::remove_content_root(r);
        omsi_cfg::vfs::unmount_sealed(r);
    }
    let _ = std::fs::remove_dir_all(root);
}
