//! A publisher pack for tests, with its licence beside it.

use omsi_pack::{KeyStore, PackError};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Mutex, atomic::AtomicBool},
};

const KEY: [u8; 32] = [5; 32];

#[derive(Default)]
pub(crate) struct MemoryKeys(Mutex<BTreeMap<String, Vec<u8>>>);

impl KeyStore for MemoryKeys {
    fn store(&self, scope: &str, bytes: &[u8]) -> omsi_pack::Result<()> {
        self.0.lock().unwrap().insert(scope.into(), bytes.to_vec());
        Ok(())
    }
    fn load(&self, scope: &str) -> omsi_pack::Result<Vec<u8>> {
        let stored = self.0.lock().unwrap().get(scope).cloned();
        stored.ok_or(PackError::KeyNotFound)
    }
    fn delete(&self, scope: &str) -> omsi_pack::Result<()> {
        self.0.lock().unwrap().remove(scope);
        Ok(())
    }
}

pub(crate) struct TestPack {
    pub keys: MemoryKeys,
}

/// An encrypted pack in `content/Packs` holding `file`, its publisher trusted there.
pub(crate) fn vehicle_pack(content: &Path, file: &str, licensed: bool) -> TestPack {
    let signer = omsi_pack::SigningKey::generate(&ring::rand::SystemRandom::new()).unwrap();
    let mut trust = omsi_pack::TrustedPublishers::default();
    trust.insert("maker", signer.key_id(), signer.public_key());
    trust.save_file(&content.join("Publishers.json")).unwrap();
    std::fs::create_dir_all(content.join("Packs")).unwrap();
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
        &[omsi_pack::AssetInput {
            id: "bus".into(),
            path: file.into(),
            source_sha256: omsi_pack::sha256_hex(b"source"),
            bytes: b"[friendlyname]\nMaker\nBus\n".to_vec(),
        }],
        &signer,
        Some(&KEY),
        &AtomicBool::new(false),
    )
    .unwrap();
    if licensed {
        let expires = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600;
        let licence = omsi_pack::issue_entitlement(&manifest, KEY, expires, &signer).unwrap();
        std::fs::write(pack.with_extension("licence.json"), licence).unwrap();
    }
    TestPack {
        keys: MemoryKeys::default(),
    }
}
