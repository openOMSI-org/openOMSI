//! Withdrawable licences: an entitlement that names a list only unlocks while a current list,
//! signed with the list's own key, leaves its ID out.

use omsi_pack::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const URL: &str = "https://publisher.example/list";
const DAY: u64 = 24 * 60 * 60;

/// A key store that can be shared with the background refresh, like the system's.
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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The key of a list server.
struct ListKey(Ed25519KeyPair);

impl ListKey {
    fn new() -> ListKey {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        ListKey(Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap())
    }

    /// The bytes the Worker serves.
    fn list(&self, revoked: &[&str], issued: u64, expires: u64) -> Vec<u8> {
        let list = format!(
            r#"{{"format_version":1,"issued_unix":{issued},"expires_unix":{expires},"revoked":{}}}"#,
            serde_json::to_string(revoked).unwrap()
        );
        let signature = self.0.sign(list.as_bytes());
        format!(
            r#"{{"list":{list},"signature":{}}}"#,
            serde_json::to_string(signature.as_ref()).unwrap()
        )
        .into_bytes()
    }
}

/// One shared pack and a list server.
struct Shop {
    root: PathBuf,
    pack: PathBuf,
    signer: SigningKey,
    trust: TrustedPublishers,
    list_key: ListKey,
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// One buyer: their own entitlement in their own key store.
struct Buyer<'a> {
    shop: &'a Shop,
    keys: MemoryKeys,
}

const CONTENT_KEY: [u8; 32] = [7; 32];

impl Shop {
    fn new() -> Shop {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "omsi-pack-revocation-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let pack = root.join("shared.oopp");
        let signer = SigningKey::generate(&SystemRandom::new()).unwrap();
        let mut trust = TrustedPublishers::default();
        trust.insert("publisher", signer.key_id(), signer.public_key());
        create_pack(
            &pack,
            PackMetadata {
                publisher_id: "publisher".into(),
                author: "Author".into(),
                pack_id: "pack".into(),
                version: "1.0.0".into(),
                license: "proprietary".into(),
                redistribution: false,
                key_id: Some(sha256_hex(&CONTENT_KEY)),
                dependencies: vec![],
            },
            &[AssetInput {
                id: "mesh".into(),
                path: "Sceneryobjects/Pack/model/mesh.x".into(),
                source_sha256: sha256_hex(b"source"),
                bytes: b"mesh bytes".to_vec(),
            }],
            &signer,
            Some(&CONTENT_KEY),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        Shop {
            root,
            pack,
            signer,
            trust,
            list_key: ListKey::new(),
        }
    }

    fn revocation(&self, id: &str) -> Revocation {
        Revocation {
            url: URL.into(),
            key: hex(self.list_key.0.public_key().as_ref()),
            id: id.into(),
        }
    }

    fn entitlement(&self, revocation: Option<&Revocation>, expires: u64) -> Vec<u8> {
        let manifest = load_manifest_signed_by(&self.pack, &self.signer).unwrap();
        match revocation {
            Some(r) => {
                issue_revocable_entitlement(&manifest, CONTENT_KEY, expires, &self.signer, r)
            }
            None => issue_entitlement(&manifest, CONTENT_KEY, expires, &self.signer),
        }
        .unwrap()
    }

    fn buyer(&self, id: &str) -> Buyer<'_> {
        let keys = MemoryKeys::default();
        let entitlement = self.entitlement(Some(&self.revocation(id)), now() + DAY);
        unlock(&self.pack, &entitlement, &self.trust, &keys).unwrap();
        Buyer { shop: self, keys }
    }

    fn list(&self, revoked: &[&str], issued: u64) -> Vec<u8> {
        self.list_key.list(revoked, issued, issued + 3 * DAY)
    }
}

/// A server that always answers with `answer`; `None` is one that cannot be had.
fn serving(answer: Option<Vec<u8>>) -> Fetch {
    Arc::new(move |url| {
        assert_eq!(url, URL);
        answer.clone()
    })
}

impl Buyer<'_> {
    fn open_with(&self, fetch: &Fetch) -> Result<()> {
        VerifiedPack::open_unlocked_with(&self.shop.pack, &self.shop.trust, &self.keys, fetch)
            .map(|_| ())
    }

    fn open(&self, answer: Option<&[u8]>) -> Result<()> {
        self.open_with(&serving(answer.map(<[u8]>::to_vec)))
    }

    /// Where the list is kept, so a test can put an old one there.
    fn scope(&self) -> String {
        let r = self.shop.revocation("any");
        sha256_hex(format!("revocations\0{}\0{}", r.url, r.key).as_bytes())
    }

    fn kept(&self) -> Option<Vec<u8>> {
        self.keys.load(&self.scope()).ok()
    }

    fn keep(&self, list: &[u8]) {
        self.keys.store(&self.scope(), list).unwrap();
    }

    /// Wait for the background refresh to have kept `list`.
    fn wait_for(&self, list: &[u8]) {
        let start = Instant::now();
        while self.kept().as_deref() != Some(list) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "the list was not kept"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_licence_the_list_leaves_out_opens_and_the_list_is_kept() {
    let shop = Shop::new();
    let buyer = shop.buyer("sale-1");
    let list = shop.list(&["someone-else"], now());
    buyer.open(Some(&list)).unwrap();
    assert_eq!(buyer.kept(), Some(list));
}

#[test]
fn a_withdrawn_licence_is_refused_until_it_is_restored() {
    let shop = Shop::new();
    let buyer = shop.buyer("sale-1");
    let withdrawn = shop.list(&["sale-1"], now() - 60);
    assert!(matches!(
        buyer.open(Some(&withdrawn)),
        Err(PackError::Revoked)
    ));
    assert!(matches!(buyer.open(None), Err(PackError::Revoked)));
    // the kept list names the licence, so the next open asks again rather than trusting it
    buyer.open(Some(&shop.list(&[], now()))).unwrap();
}

#[test]
fn one_shared_pack_has_a_licence_for_each_buyer() {
    let shop = Shop::new();
    let (first, second) = (shop.buyer("sale-1"), shop.buyer("sale-2"));
    let list = shop.list(&["sale-2"], now());
    first.open(Some(&list)).unwrap();
    assert!(matches!(second.open(Some(&list)), Err(PackError::Revoked)));
}

#[test]
fn offline_play_lasts_as_long_as_the_kept_list() {
    let shop = Shop::new();
    let buyer = shop.buyer("sale-1");
    assert!(matches!(
        buyer.open(None),
        Err(PackError::RevocationUnknown)
    ));
    buyer.keep(&shop.list_key.list(&[], now() - DAY, now() + 60));
    buyer.open(None).unwrap();
    buyer.keep(&shop.list_key.list(&[], now() - 4 * DAY, now() - DAY));
    assert!(matches!(
        buyer.open(None),
        Err(PackError::RevocationUnknown)
    ));
}

#[test]
fn a_bad_answer_neither_counts_nor_replaces_the_good_list() {
    let shop = Shop::new();
    let buyer = shop.buyer("sale-1");
    let bad = [
        Some(shop.list_key.list(&[], now() - 4 * DAY, now() - DAY)),
        Some(shop.list(&[], now() + DAY)),
        Some(ListKey::new().list(&[], now(), now() + DAY)),
        Some(b"<html>captive portal</html>".to_vec()),
        Some(vec![b' '; REVOCATION_LIMIT + 1]),
        None,
    ];
    for answer in &bad {
        assert!(matches!(
            buyer.open(answer.as_deref()),
            Err(PackError::RevocationUnknown)
        ));
        assert_eq!(buyer.kept(), None);
    }
    // with a withdrawal kept, every open asks the server, and no answer may undo it
    let good = shop.list(&["sale-1"], now() - 60);
    buyer.keep(&good);
    for answer in bad.iter().chain([&Some(shop.list(&[], now() - 3600))]) {
        assert!(matches!(
            buyer.open(answer.as_deref()),
            Err(PackError::Revoked)
        ));
        assert_eq!(buyer.kept().as_deref(), Some(&good[..]));
    }
}

#[test]
fn a_kept_list_opens_at_once_and_the_newer_one_counts_from_the_next_open() {
    let shop = Shop::new();
    let buyer = shop.buyer("sale-1");
    buyer.keep(&shop.list(&[], now() - 60));
    let newer = shop.list(&["sale-1"], now());
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let answer = newer.clone();
    // a server that does not answer until the pack is already open
    let slow: Fetch = Arc::new(move |_| {
        held.lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))
            .expect("the open waited for the server");
        Some(answer.clone())
    });
    buyer.open_with(&slow).unwrap();
    release.send(()).unwrap();
    buyer.wait_for(&newer);
    assert!(matches!(buyer.open(None), Err(PackError::Revoked)));
}

#[test]
fn a_licence_without_revocation_is_unchanged_and_asks_nobody() {
    let shop = Shop::new();
    let expires = now() + DAY;
    let entitlement = shop.entitlement(None, expires);
    let manifest = load_manifest_signed_by(&shop.pack, &shop.signer).unwrap();
    let text = String::from_utf8(entitlement.clone()).unwrap();
    // exactly the fields a build without revocation reads and signs
    let unchanged = format!(
        r#"{{"entitlement":{{"format_version":1,"publisher_id":"publisher","signing_key_id":"{}","pack_id":"pack","pack_version":"1.0.0","manifest_sha256":"{}","key_id":"{}","expires_unix":{expires},"content_key":{}}},"signature":["#,
        shop.signer.key_id(),
        sha256_hex(&serde_json::to_vec(&manifest).unwrap()),
        sha256_hex(&CONTENT_KEY),
        serde_json::to_string(&CONTENT_KEY).unwrap(),
    );
    assert!(text.starts_with(&unchanged), "{text}");
    let keys = MemoryKeys::default();
    unlock(&shop.pack, &entitlement, &shop.trust, &keys).unwrap();
    let nobody: Fetch = Arc::new(|_| panic!("a request was made"));
    VerifiedPack::open_unlocked_with(&shop.pack, &shop.trust, &keys, &nobody).unwrap();
}

#[test]
fn a_bad_address_key_or_id_is_not_issued() {
    let shop = Shop::new();
    let manifest = load_manifest_signed_by(&shop.pack, &shop.signer).unwrap();
    let good = shop.revocation("sale-1");
    for bad in [
        Revocation {
            url: "http://publisher.example/list".into(),
            ..good.clone()
        },
        Revocation {
            url: "file:///tmp/list".into(),
            ..good.clone()
        },
        Revocation {
            key: good.key.to_uppercase(),
            ..good.clone()
        },
        Revocation {
            id: "sale 1".into(),
            ..good.clone()
        },
    ] {
        assert!(
            issue_revocable_entitlement(&manifest, CONTENT_KEY, now() + DAY, &shop.signer, &bad)
                .is_err()
        );
    }
}
