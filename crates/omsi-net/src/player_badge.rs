//! Official-player badges are a local visual decision, not a server permission.
//! Existing peer-to-peer CMD routing carries a challenge and Ed25519 proof.

use super::*;
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};

const OFFER: &str = "official-player-offer-v1";
const CHALLENGE: &str = "official-player-challenge-v1 ";
const PROOF: &str = "official-player-proof-v1 ";
const RETRY: Duration = Duration::from_secs(20);
const REFRESH: Duration = Duration::from_secs(60);
const VALID: Duration = Duration::from_secs(90);
const PACE: Duration = Duration::from_millis(250);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode<const N: usize>(value: &str) -> Option<[u8; N]> {
    if value.len() != N * 2 || !value.is_ascii() {
        return None;
    }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn public_keys() -> Vec<[u8; 32]> {
    include_str!("official_player_keys.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| decode(line.split_whitespace().nth(1)?))
        .collect()
}

fn challenge_text(session: u64, viewer: u32, owner: u32, name: &str, nonce: &[u8; 16]) -> Vec<u8> {
    // Domain separation, both player IDs, session and a verifier-generated random nonce.
    let mut message = b"openOMSI official player proof v1\0".to_vec();
    message.extend(session.to_le_bytes());
    message.extend(viewer.to_le_bytes());
    message.extend(owner.to_le_bytes());
    message.extend(nonce);
    message.extend(name.as_bytes());
    message
}

fn verifies(keys: &[[u8; 32]], message: &[u8], sig: &[u8; 64]) -> bool {
    keys.iter().any(|key| {
        UnparsedPublicKey::new(&ED25519, key)
            .verify(message, sig)
            .is_ok()
    })
}

struct Request {
    conn: u64,
    name: String,
    nonce: [u8; 16],
    sent: Instant,
    verified: Option<Instant>,
    pending: bool,
}

impl Request {
    fn matches(&self, peer: &Peer) -> bool {
        self.conn == peer.conn && self.name == peer.pose.name
    }

    fn fresh(&self, now: Instant) -> bool {
        self.verified
            .is_some_and(|at| now.duration_since(at) < VALID)
    }
}

pub(super) struct Badges {
    keys: Vec<[u8; 32]>,
    signer: Option<Ed25519KeyPair>,
    requests: std::collections::HashMap<u32, Request>,
    offers: std::collections::HashMap<u32, u64>,
    advertised: std::collections::HashMap<u32, (u64, Instant)>,
    context: Option<(u64, u32)>,
    next_request: Instant,
    next_response: Instant,
}

impl Badges {
    pub(super) fn new() -> Self {
        use std::io::Read;
        let keys = public_keys();
        let signer = omsi_cfg::folders::user_dir()
            .and_then(|dir| std::fs::File::open(dir.join("official-player.pk8")).ok())
            .and_then(|file| {
                let mut bytes = Vec::new();
                file.take(4097).read_to_end(&mut bytes).ok()?;
                if bytes.len() > 4096 {
                    return None;
                }
                Ed25519KeyPair::from_pkcs8_maybe_unchecked(&bytes).ok()
            })
            .filter(|pair| {
                keys.iter()
                    .any(|key| key.as_slice() == pair.public_key().as_ref())
            });
        Self {
            keys,
            signer,
            requests: Default::default(),
            offers: Default::default(),
            advertised: Default::default(),
            context: None,
            next_request: Instant::now(),
            next_response: Instant::now(),
        }
    }

    fn reset_context(&mut self, context: Option<(u64, u32)>) {
        if self.context != context {
            self.context = context;
            self.requests.clear();
            self.offers.clear();
            self.advertised.clear();
            self.next_request = Instant::now();
            self.next_response = Instant::now();
        }
    }
}

impl LanSession {
    fn badge_context(&self) -> Option<(u64, u32)> {
        (self.connected && self.my_id != 0 && self.session != 0)
            .then_some((self.session, self.my_id))
    }

    /// Only an independently verified, current peer can get the visual badge.
    pub fn official_player(&self, id: u32, name: &str) -> bool {
        self.badges.context.is_some()
            && self.badges.context == self.badge_context()
            && self.peers.get(&id).is_some_and(|peer| {
                peer.pose.name == name
                    && self
                        .badges
                        .requests
                        .get(&id)
                        .is_some_and(|r| r.matches(peer) && r.fresh(Instant::now()))
            })
    }

    pub(super) fn tick_badges(&mut self) {
        let context = self.badge_context();
        self.badges.reset_context(context);
        if self.badges.context.is_none()
            || self.badges.keys.is_empty()
            || (self.badges.signer.is_none()
                && self.badges.offers.is_empty()
                && self.badges.requests.is_empty())
        {
            return;
        }
        let now = Instant::now();
        let peers = &self.peers;
        self.badges
            .requests
            .retain(|id, r| peers.get(id).is_some_and(|p| r.matches(p)));
        self.badges
            .offers
            .retain(|id, conn| peers.get(id).is_some_and(|p| p.conn == *conn));
        self.badges
            .advertised
            .retain(|id, (conn, _)| peers.get(id).is_some_and(|p| p.conn == *conn));
        if now < self.badges.next_request {
            return;
        }
        // One request at a time, paced below the existing CMD budget. Prefer peers
        // which have never been asked over retries.
        let next = peers
            .values()
            .filter(|p| p.has_info && self.badges.offers.get(&p.pose.id) == Some(&p.conn))
            .filter(|p| {
                self.badges.requests.get(&p.pose.id).is_none_or(|r| {
                    now.duration_since(r.sent) >= if r.fresh(now) { REFRESH } else { RETRY }
                })
            })
            .min_by_key(|p| self.badges.requests.get(&p.pose.id).map(|r| r.sent));
        let Some(peer) = next else {
            // Ordinary players send nothing unless a peer offers a credential.
            if self.badges.signer.is_some() {
                let next = peers
                    .values()
                    .filter(|p| p.has_info && !is_parked(p.pose.id) && p.pose.id != self.my_id)
                    .filter(|p| {
                        self.badges
                            .advertised
                            .get(&p.pose.id)
                            .is_none_or(|(_, at)| now.duration_since(*at) >= RETRY)
                    })
                    .min_by_key(|p| self.badges.advertised.get(&p.pose.id).map(|(_, at)| *at));
                if let Some(peer) = next {
                    let id = peer.pose.id;
                    self.badges.advertised.insert(id, (peer.conn, now));
                    self.badges.next_request = now + PACE;
                    self.command(id, OFFER);
                }
            }
            return;
        };
        let id = peer.pose.id;
        let mut nonce = [0; 16];
        if SystemRandom::new().fill(&mut nonce).is_err() {
            return;
        }
        self.badges.next_request = now + PACE;
        let verified = self.badges.requests.get(&id).and_then(|r| r.verified);
        self.badges.requests.insert(
            id,
            Request {
                conn: peer.conn,
                name: peer.pose.name.clone(),
                nonce,
                sent: now,
                verified,
                pending: true,
            },
        );
        self.command(id, &format!("{CHALLENGE}{}", hex(&nonce)));
    }

    /// Recognize only these reserved commands at their destination; old hosts
    /// already relay them without needing a protocol version change.
    pub(super) fn badge_command(&mut self, sender: u32, text: &str) -> bool {
        let nonce = text.strip_prefix(CHALLENGE);
        let proof = text.strip_prefix(PROOF);
        if text != OFFER && nonce.is_none() && proof.is_none() {
            return false;
        }
        let context = self.badge_context();
        self.badges.reset_context(context);
        if self.badges.context.is_none() || sender == self.my_id || is_parked(sender) {
            return true;
        }
        let Some(peer) = self.peers.get(&sender) else {
            return true;
        };
        let now = Instant::now();
        if text == OFFER {
            self.badges.offers.insert(sender, peer.conn);
        } else if let Some(nonce) = nonce.and_then(decode::<16>) {
            if now >= self.badges.next_response {
                if let Some(pair) = self.badges.signer.as_ref() {
                    let message =
                        challenge_text(self.session, sender, self.my_id, &self.my_name, &nonce);
                    let signature = hex(pair.sign(&message).as_ref());
                    self.badges.next_response = now + PACE;
                    self.command(sender, &format!("{PROOF}{signature}"));
                }
            }
        } else if let Some(sig) = proof.and_then(decode::<64>) {
            if let Some(r) = self
                .badges
                .requests
                .get_mut(&sender)
                .filter(|r| r.pending && r.matches(peer) && now.duration_since(r.sent) <= RETRY)
            {
                let msg = challenge_text(self.session, self.my_id, sender, &r.name, &r.nonce);
                if verifies(&self.badges.keys, &msg, &sig) {
                    r.verified = Some(now);
                    // A proof is one-shot; duplicates cannot extend its validity.
                    r.pending = false;
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> Ed25519KeyPair {
        let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Ed25519KeyPair::from_pkcs8(der.as_ref()).unwrap()
    }

    #[test]
    fn official_player_proof_is_bound_to_the_observer_session_name_and_challenge() {
        let member = pair();
        let unrelated = pair();
        let keys = [member.public_key().as_ref().try_into().unwrap()];
        let nonce = [42; 16];
        let msg = challenge_text(7, 2, 3, "Isaac", &nonce);
        let sig: [u8; 64] = member.sign(&msg).as_ref().try_into().unwrap();
        assert!(verifies(&keys, &msg, &sig));
        assert!(!verifies(&[], &msg, &sig));
        let other_sig = unrelated.sign(&msg).as_ref().try_into().unwrap();
        assert!(!verifies(&keys, &msg, &other_sig));
        for changed in [
            challenge_text(8, 2, 3, "Isaac", &nonce),
            challenge_text(7, 4, 3, "Isaac", &nonce),
            challenge_text(7, 2, 4, "Isaac", &nonce),
            challenge_text(7, 2, 3, "Impostor", &nonce),
            challenge_text(7, 2, 3, "Isaac", &[43; 16]),
        ] {
            assert!(!verifies(&keys, &changed, &sig));
        }
    }

    #[test]
    fn verified_badge_works_between_clients_through_a_relay_host() {
        let world = WorldInfo::default();
        let mut host = LanSession::host(0, "host", world.clone(), true).unwrap();
        let addr = SocketAddr::from(([127, 0, 0, 1], host.local_addr().unwrap().port()));
        let mut official =
            LanSession::join_addr(vec![addr], None, "official", world.clone()).unwrap();
        let mut viewer = LanSession::join_addr(vec![addr], None, "viewer", world).unwrap();
        let key = pair();
        let public = key.public_key().as_ref().try_into().unwrap();
        host.badges.keys.clear(); // legacy host: relay only
        host.badges.signer = None;
        official.badges.keys = vec![public];
        official.badges.signer = None;
        viewer.badges.keys = vec![public];
        viewer.badges.signer = None;
        // Both ends have exchanged INFO before announcing a credential.
        for _ in 0..200 {
            host.tick(0.05, &Pose::default());
            official.tick(0.05, &Pose::default());
            viewer.tick(0.05, &Pose::default());
            if official
                .peers()
                .any(|p| p.has_info && p.pose.id == viewer.my_id)
                && viewer
                    .peers()
                    .any(|p| p.has_info && p.pose.id == official.my_id)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            official
                .peers()
                .any(|p| p.has_info && p.pose.id == viewer.my_id)
        );
        assert!(
            viewer
                .peers()
                .any(|p| p.has_info && p.pose.id == official.my_id)
        );
        official.badges.signer = Some(key);
        for _ in 0..1000 {
            host.tick(0.05, &Pose::default());
            official.tick(0.05, &Pose::default());
            viewer.tick(0.05, &Pose::default());
            if viewer.official_player(official.my_id, "official") {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(viewer.official_player(official.my_id, "official"));
        assert!(!viewer.official_player(official.my_id, "impostor"));
        assert!(!viewer.official_player(host.my_id, "host"));
        let id = official.my_id;
        drop(official);
        for _ in 0..200 {
            host.tick(0.05, &Pose::default());
            viewer.tick(0.05, &Pose::default());
            if !viewer.official_player(id, "official") {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!viewer.official_player(id, "official"));
    }

    #[test]
    fn public_roster_has_only_unique_valid_keys() {
        let keys = public_keys();
        assert_eq!(
            keys.len(),
            include_str!("official_player_keys.txt")
                .lines()
                .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
                .count()
        );
        assert_eq!(
            keys.iter().collect::<std::collections::HashSet<_>>().len(),
            keys.len()
        );
    }
}
