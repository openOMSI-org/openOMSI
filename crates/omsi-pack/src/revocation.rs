//! Withdrawable licences. An entitlement may name an https address of a signed list of
//! withdrawn licence IDs. The list has its own key, not the publisher's signing key: a server
//! must hold the list key to keep the list fresh, and a stolen list key can then only sign
//! lists, never packs. The newest list seen is kept in the key store, so a player who cannot
//! reach the server plays on until that list expires and no longer.

use crate::{FORMAT_VERSION, KeyStore, PackError, Result, is_sha256, now_unix, sha256_hex};
use ring::signature::{self, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// The largest list, small enough for the native key stores that keep the last one.
pub const REVOCATION_LIMIT: usize = 48 * 1024;
/// How far ahead of this computer's clock a list may be dated.
const CLOCK_SKEW: u64 = 10 * 60;
/// How long one fetch (or its failure) serves the next opens: a map opens its packs
/// several times while it loads.
const REUSE: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(4);

/// Where a withdrawable licence is checked. Part of the signed entitlement.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Revocation {
    /// The https address of the signed list.
    pub url: String,
    /// The list's Ed25519 public key, 64 lowercase hex characters.
    pub key: String,
    /// This licence's ID in the list. Independent of the manifest's `licence_id`, so one
    /// shared pack can be sold with a withdrawable licence for every buyer.
    pub id: String,
}

/// Fetches the bytes at an address; `None` when they cannot be had.
pub type Fetch = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    format_version: u32,
    issued_unix: u64,
    expires_unix: u64,
    revoked: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedList {
    list: List,
    signature: Vec<u8>,
}

impl Revocation {
    /// The list's public key, once the address, key and ID are all well formed.
    pub(crate) fn validate(&self) -> Result<[u8; 32]> {
        let https = self.url.len() <= 512
            && self
                .url
                .strip_prefix("https://")
                .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
            && self.url.bytes().all(|b| b.is_ascii_graphic());
        if !https {
            return Err(PackError::Invalid(
                "a revocation address must be an https URL",
            ));
        }
        crate::validate_licence_id(&self.id)?;
        if !is_sha256(&self.key) {
            return Err(PackError::Invalid(
                "a revocation key must be 64 lowercase hexadecimal characters",
            ));
        }
        let mut key = [0; 32];
        for (byte, pair) in key.iter_mut().zip(self.key.as_bytes().chunks(2)) {
            let digit = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
            *byte = digit(pair[0]) << 4 | digit(pair[1]);
        }
        Ok(key)
    }
}

/// The list in `bytes`, if the holder of `key` signed it. It may be out of date.
fn signed(bytes: &[u8], key: &[u8; 32]) -> Option<List> {
    if bytes.len() > REVOCATION_LIMIT {
        return None;
    }
    let SignedList { list, signature } = serde_json::from_slice(bytes).ok()?;
    UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(&serde_json::to_vec(&list).ok()?, &signature)
        .ok()?;
    (list.format_version == FORMAT_VERSION).then_some(list)
}

fn in_date(list: &List, now: u64) -> bool {
    list.issued_unix <= now.saturating_add(CLOCK_SKEW) && list.expires_unix > now
}

/// What one list address and key are kept under.
struct Kept {
    url: String,
    key: [u8; 32],
    scope: String,
}

impl Kept {
    fn load(&self, keys: &dyn KeyStore) -> Option<List> {
        signed(&keys.load(&self.scope).ok()?, &self.key)
    }

    /// Fetch the list and keep it if it is newer than the kept one. A list that cannot be
    /// had, is not signed, is out of date or is older changes nothing.
    fn refresh(&self, keys: &dyn KeyStore, fetch: &Fetch) -> Option<List> {
        let bytes = fetch(&self.url)?;
        let new = signed(&bytes, &self.key).filter(|l| now_unix().is_ok_and(|n| in_date(l, n)))?;
        // (compare and store as one step, or a slow background refresh could put an older
        // list over a newer one; the download is over by now)
        static STORE: Mutex<()> = Mutex::new(());
        let _one_at_a_time = STORE.lock().unwrap_or_else(PoisonError::into_inner);
        match self.load(keys) {
            Some(old) if new.issued_unix < old.issued_unix => return None,
            Some(old) if new.issued_unix == old.issued_unix => {}
            _ => {
                if let Err(error) = keys.store(&self.scope, &bytes) {
                    // (without it the next offline start has no list and stays locked)
                    eprintln!("publisher revocation list was not kept: {error}");
                }
            }
        }
        Some(new)
    }
}

/// Refuse a withdrawn licence, or one that cannot be checked. A kept list that is in date and
/// leaves the licence out answers at once, and the next list is fetched in the background:
/// opening a pack never waits for the server unless there is no other way to decide.
pub(crate) fn check(revocation: &Revocation, keys: &dyn KeyStore, fetch: &Fetch) -> Result<()> {
    let key = revocation.validate()?;
    let list = Kept {
        url: revocation.url.clone(),
        key,
        scope: sha256_hex(
            format!("revocations\0{}\0{}", revocation.url, revocation.key).as_bytes(),
        ),
    };
    let listed = |l: &List| l.revoked.contains(&revocation.id);
    let now = now_unix()?;
    let kept = list.load(keys);
    let named = kept.as_ref().is_some_and(listed);
    let usable = kept.filter(|l| in_date(l, now));
    if !named
        && usable.is_some()
        && let Some(store) = keys.detached()
    {
        let fetch = fetch.clone();
        let spawned = std::thread::Builder::new()
            .name("licence-list".into())
            .spawn(move || {
                list.refresh(store.as_ref(), &fetch);
            });
        if let Err(error) = spawned {
            eprintln!("publisher revocation list was not refreshed: {error}");
        }
        return Ok(());
    }
    match list.refresh(keys, fetch).or(usable) {
        Some(l) if !listed(&l) => Ok(()),
        Some(_) => Err(PackError::Revoked),
        None if named => Err(PackError::Revoked),
        None => Err(PackError::RevocationUnknown),
    }
}

/// The fetch the game uses: https only, at most once a minute for each address.
pub(crate) fn fetch_https() -> Fetch {
    Arc::new(|url| once_per(url, REUSE, download))
}

/// One `download` of `url` in each `reuse`, a failed one included. Callers for the same
/// address wait for the one download; other addresses are not held up.
fn once_per(
    url: &str,
    reuse: Duration,
    download: impl FnOnce(&str) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    type Slot = Arc<Mutex<Option<(Instant, Option<Vec<u8>>)>>>;
    static SLOTS: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Mutex::default);
    let slot = SLOTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(url.into())
        .or_default()
        .clone();
    let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, bytes)) = slot.as_ref()
        && at.elapsed() < reuse
    {
        return bytes.clone();
    }
    let bytes = download(url);
    *slot = Some((Instant::now(), bytes.clone()));
    bytes
}

/// ureq's time limit does not cover looking the host name up, so the request runs on its own
/// thread and is given up after [`TIMEOUT`].
fn download(url: &str) -> Option<Vec<u8>> {
    let (done, result) = mpsc::channel();
    let url = url.to_string();
    std::thread::Builder::new()
        .name("licence-list-fetch".into())
        .spawn(move || {
            let _ = done.send(request(&url));
        })
        .ok()?;
    result.recv_timeout(TIMEOUT).ok()?
}

fn request(url: &str) -> Option<Vec<u8>> {
    let response = ureq::AgentBuilder::new()
        .https_only(true)
        .timeout(TIMEOUT)
        .build()
        .get(url)
        .call()
        .ok()?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(REVOCATION_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn an_address_is_fetched_once_a_minute_failures_included() {
        let calls = AtomicUsize::new(0);
        let fail = |_: &str| {
            calls.fetch_add(1, Ordering::Relaxed);
            None
        };
        let url = "https://once.example/list";
        assert_eq!(once_per(url, REUSE, fail), None);
        assert_eq!(once_per(url, REUSE, |_| Some(vec![1])), None);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        // another address is not held back, and nor is this one once the time has passed
        assert_eq!(
            once_per("https://other.example/list", REUSE, |_| Some(vec![2])),
            Some(vec![2])
        );
        assert_eq!(
            once_per(url, Duration::ZERO, |_| Some(vec![3])),
            Some(vec![3])
        );
    }

    /// `tests/fixtures/worker-list.json` was signed by `tools/revocation-worker`, whose own
    /// test fails when the Worker stops producing exactly these bytes.
    #[test]
    fn a_list_signed_by_the_worker_verifies() {
        // (the Worker's test signs with the key of this seed)
        let pair = signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let public = signature::KeyPair::public_key(&pair).as_ref();
        let revocation = Revocation {
            url: "https://list.example/".into(),
            key: public.iter().map(|b| format!("{b:02x}")).collect(),
            id: "sale-1".into(),
        };
        let key = revocation.validate().unwrap();
        let bytes = include_bytes!("../tests/fixtures/worker-list.json");
        let list = signed(bytes, &key).expect("the Worker's signature verifies");
        assert_eq!(list.revoked, ["sale-1", "sale.2_b"]);
        assert!(in_date(&list, 1_800_000_000));
        assert!(!in_date(&list, 1_800_000_000 + 3 * 86_400));
    }
}
