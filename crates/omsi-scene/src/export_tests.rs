//! `--export-glb` writes nothing of an encrypted publisher pack or a protected mesh.

use super::*;
use omsi_sim::VehicleHost;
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
    let _guard = crate::object_path_tests::PUBLISHER_WORLD_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        refused
            .to_string()
            .contains("is a protected (payware) model"),
        "{refused}"
    );
    assert!(!out.exists());
    for r in mounts.iter().chain([&install]) {
        omsi_cfg::remove_content_root(r);
        omsi_cfg::vfs::unmount_sealed(r);
    }
    let _ = std::fs::remove_dir_all(root);
}

/// A version 7 mesh of one triangle, unscrambled; flags 3 is the protected form.
fn o3d(flags: u8) -> Vec<u8> {
    let mut b = vec![0x84, 0x19, 7, flags, 0xFF, 0xFF, 0xFF, 0xFF];
    b.push(0x17);
    b.extend(3u32.to_le_bytes());
    for v in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
        for f in [v[0], v[1], 0.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
            b.extend(f.to_le_bytes());
        }
    }
    b.push(0x49);
    b.extend(1u32.to_le_bytes());
    for i in [0u32, 1, 2] {
        if flags & 1 != 0 {
            b.extend(i.to_le_bytes());
        } else {
            b.extend((i as u16).to_le_bytes());
        }
    }
    b.extend(0u16.to_le_bytes());
    b
}

/// A vehicle with a free body and a second mesh with these flags.
fn vehicle(dir: &Path, flags: u8) -> Arc<VehicleType> {
    std::fs::create_dir_all(dir).unwrap();
    for (name, data) in [
        ("test.bus", &b"[model]\nmodel.cfg\n"[..]),
        ("model.cfg", b"[mesh]\nbody.o3d\n[mesh]\nsecond.o3d\n"),
        ("body.o3d", &o3d(0)),
        ("second.o3d", &o3d(flags)),
    ] {
        std::fs::write(dir.join(name), data).unwrap();
    }
    let vt = VehicleType::load(dir, &dir.join("test.bus")).unwrap();
    assert_eq!(vt.meshes.len(), 2);
    Arc::new(vt)
}

#[test]
fn a_protected_mesh_is_not_written_out() {
    let _guard = crate::object_path_tests::PUBLISHER_WORLD_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = std::env::temp_dir().join(format!("omsi-export-{}", std::process::id()));
    let free = vehicle(&dir.join("free"), 0);
    let protected = vehicle(&dir.join("protected"), 3);
    let out = dir.join("out").join("bus.glb");
    let export = |vt: &Arc<VehicleType>, rear: Option<&Arc<VehicleType>>| {
        let mut v = VehicleInstance::new(vt.clone(), VehicleHost::new(Default::default()));
        if let Some(rear) = rear {
            v.attach_trailer(rear.clone());
        }
        let protected = omsi_cfg::vfs::protected_reads();
        export_glb(&dir, vt, &v, None, protected, &out)
    };
    for refused in [export(&protected, None), export(&free, Some(&protected))] {
        let e = refused.unwrap_err().to_string();
        assert!(e.contains("second.o3d is a protected"), "{e}");
        assert!(!dir.join("out").exists());
    }
    export(&free, None).unwrap();
    assert!(std::fs::read(&out).unwrap().starts_with(b"glTF"));
    std::fs::remove_dir_all(&dir).ok();
}
