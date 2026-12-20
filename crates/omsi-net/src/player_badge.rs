//! Official-player badges are a local visual decision, not a server permission.
//! Existing peer-to-peer CMD routing carries a challenge and Ed25519 proof.

use super::*;
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};

const OFFER: &str = "official-player-offer-v2";
const CHALLENGE: &str = "official-player-challenge-v2 ";
const PROOF: &str = "official-player-proof-v2 ";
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

// The full host key is required, not merely the 48-bit session fingerprint.
type HostPublic = [u8; 32];
type BadgeContext = (u32, HostPublic, Option<[u8; 16]>);
const WELCOME_PURPOSE: &str = "player badge welcome v2";

fn welcome_message(
    session: u64,
    id: u32,
    nonce: u64,
    secret: &[u8; 16],
    endpoint: impl std::fmt::Display,
) -> Vec<u8> {
    let mut msg = session.to_le_bytes().to_vec();
    msg.extend(id.to_le_bytes());
    msg.extend(nonce.to_le_bytes());
    msg.extend(secret);
    msg.extend(endpoint.to_string().as_bytes());
    msg
}

pub(super) fn welcome_seal(
    key: &hostkey::HostKey,
    session: u64,
    id: u32,
    nonce: u64,
    secret: &[u8; 16],
    endpoint: impl std::fmt::Display,
) -> String {
    format!(
        "{}|{}",
        hex(key.public()),
        hex(&key.sign(
            WELCOME_PURPOSE,
            &welcome_message(session, id, nonce, secret, endpoint)
        ))
    )
}

fn welcome_key(
    session: u64,
    id: u32,
    nonce: u64,
    secret: &[u8; 16],
    endpoint: impl std::fmt::Display,
    public: &str,
    signature: &str,
) -> Option<HostPublic> {
    let key = decode::<32>(public)?;
    let sig = decode::<64>(signature)?;
    hostkey::verify(
        hostkey::session_of(&key),
        &key,
        WELCOME_PURPOSE,
        &welcome_message(session, id, nonce, secret, endpoint),
        &sig,
    )
    .then_some(key)
}

fn challenge_text(
    host: &HostPublic,
    session: u64,
    viewer: u32,
    owner: u32,
    name: &str,
    nonce: &[u8; 16],
) -> Vec<u8> {
    // Domain separation, both player IDs, session and a verifier-generated random nonce.
    let mut message = b"openOMSI official player proof v2\0".to_vec();
    message.extend(host);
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
    advertised: std::collections::HashMap<u32, (u64, Instant, bool)>,
    context: Option<BadgeContext>,
    verified_host: Option<HostPublic>,
    verified_ws_generation: Option<u64>,
    host_key: Option<hostkey::HostKey>,
    responses: std::collections::VecDeque<(u32, u64, [u8; 16])>,
    next_request: Instant,
    next_response: Instant,
}

impl Badges {
    pub(super) fn new(host: bool) -> Self {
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
            verified_host: None,
            verified_ws_generation: None,
            host_key: if host {
                hostkey::HostKey::generate()
            } else {
                None
            },
            responses: Default::default(),
            next_request: Instant::now(),
            next_response: Instant::now(),
        }
    }

    fn reset_context(&mut self, context: Option<BadgeContext>) {
        if self.context != context {
            self.context = context;
            self.requests.clear();
            self.offers.clear();
            self.advertised.clear();
            self.responses.clear();
            self.next_request = Instant::now();
            self.next_response = Instant::now();
        }
    }
}

impl LanSession {
    // A host never signs a client-supplied address unless it independently
    // knows the address as one of its own. In particular, a client cannot get
    // a signed WELCOME for an arbitrary remote server and replay it there.
    pub(super) fn badge_host_seal(
        &self,
        session: u64,
        id: u32,
        nonce: u64,
        secret: &[u8; 16],
        endpoint: impl std::fmt::Display,
        from: SocketAddr,
    ) -> Option<String> {
        let endpoint = endpoint.to_string();
        let local = self.local_addr()?;
        let owns = ws::badge::gateway_owns(from, local, &endpoint).unwrap_or_else(|| {
            endpoint.parse::<SocketAddr>().ok().is_some_and(|addr| {
                self.badge_owns_endpoint(addr)
                    && (!addr.ip().is_loopback() || from.ip().is_loopback())
            })
        });
        if !owns {
            return None;
        }
        Some(welcome_seal(
            self.badges.host_key.as_ref()?,
            session,
            id,
            nonce,
            secret,
            endpoint,
        ))
    }

    fn badge_owns_endpoint(&self, endpoint: SocketAddr) -> bool {
        let Some(local) = self.local_addr() else {
            return false;
        };
        if endpoint.ip().is_unspecified() {
            return false;
        }
        if self.bridge.as_ref().and_then(|b| b.public()) == Some(endpoint) {
            return true;
        }
        endpoint.port() == local.port()
            && (endpoint == local
                || endpoint.ip() == std::net::IpAddr::V4(Ipv4Addr::LOCALHOST)
                || addrs::joinable_addresses()
                    .iter()
                    .any(|a| std::net::IpAddr::V4(a.ip) == endpoint.ip()))
    }

    pub(super) fn badge_welcome(&mut self, parts: &[&str], from: SocketAddr) {
        let (endpoint, generation) = match ws::badge::client_snapshot(from) {
            Some((endpoint, generation)) => (endpoint, Some(generation)),
            None => (Some(from.to_string()), None),
        };
        self.badges.verified_host = self.rebind_secret.and_then(|secret| {
            // Verify against our actual transport endpoint, never one supplied by the host.
            welcome_key(
                self.session,
                self.my_id,
                self.nonce,
                &secret,
                endpoint.as_deref()?,
                field(parts, 13),
                field(parts, 14),
            )
        });
        self.badges.verified_ws_generation =
            generation.filter(|_| self.badges.verified_host.is_some());
        let context = self.badge_context();
        self.badges.reset_context(context);
    }

    fn badge_context(&self) -> Option<BadgeContext> {
        if !self.connected || self.my_id == 0 {
            return None;
        }
        let key = match self.role {
            Role::Host => self.badges.host_key.as_ref()?.public().try_into().ok()?,
            Role::Client => {
                // A rotated or disconnected bridge must get a fresh signed welcome.
                if let Some(generation) = self.badges.verified_ws_generation
                    && ws::badge::client_generation(self.host?) != Some(generation)
                {
                    return None;
                }
                self.badges.verified_host?
            }
        };
        Some((self.my_id, key, self.rebind_secret))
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
        // Keep one queued challenge per current peer, and service them at the
        // same bounded rate instead of silently dropping concurrent viewers.
        let peers = &self.peers;
        self.badges
            .responses
            .retain(|(id, conn, _)| peers.get(id).is_some_and(|p| p.conn == *conn));
        if now >= self.badges.next_response {
            if let Some((sender, _, nonce)) = self.badges.responses.pop_front() {
                if let (Some(pair), Some((id, host, _))) = (self.badges.signer.as_ref(), context) {
                    let message = challenge_text(
                        &host,
                        hostkey::session_of(&host),
                        sender,
                        id,
                        &self.my_name,
                        &nonce,
                    );
                    let signature = hex(pair.sign(&message).as_ref());
                    self.badges.next_response = now + PACE;
                    self.command(sender, &format!("{PROOF}{signature}"));
                }
            }
        }
        let peers = &self.peers;
        self.badges
            .requests
            .retain(|id, r| peers.get(id).is_some_and(|p| r.matches(p)));
        self.badges
            .offers
            .retain(|id, conn| peers.get(id).is_some_and(|p| p.conn == *conn));
        self.badges
            .advertised
            .retain(|id, (conn, _, _)| peers.get(id).is_some_and(|p| p.conn == *conn));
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
                            .is_none_or(|(_, at, challenged)| {
                                now.duration_since(*at) >= if *challenged { REFRESH } else { RETRY }
                            })
                    })
                    .min_by_key(|p| self.badges.advertised.get(&p.pose.id).map(|(_, at, _)| *at));
                if let Some(peer) = next {
                    let id = peer.pose.id;
                    let challenged = self
                        .badges
                        .advertised
                        .get(&id)
                        .is_some_and(|(_, _, challenged)| *challenged);
                    self.badges
                        .advertised
                        .insert(id, (peer.conn, now, challenged));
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

    /// Recognize only these reserved commands at their destination. They use
    /// the existing relay, but badges require an authenticated host welcome.
    pub(super) fn badge_command(&mut self, sender: u32, text: &str) -> bool {
        let nonce = text.strip_prefix(CHALLENGE);
        let proof = text.strip_prefix(PROOF);
        if text != OFFER && nonce.is_none() && proof.is_none() {
            return false;
        }
        let context = self.badge_context();
        self.badges.reset_context(context);
        let Some((_, host, _)) = context else {
            return true;
        };
        if sender == self.my_id || is_parked(sender) {
            return true;
        }
        let Some(peer) = self.peers.get(&sender) else {
            return true;
        };
        let now = Instant::now();
        if text == OFFER {
            self.badges.offers.insert(sender, peer.conn);
        } else if let Some(nonce) = nonce.and_then(decode::<16>) {
            if self.badges.signer.is_some()
                && !self.badges.responses.iter().any(|(id, _, _)| *id == sender)
            {
                self.badges.responses.push_back((sender, peer.conn, nonce));
                // This viewer has discovered us. Continue occasional offers so a reset
                // viewer can recover, but back off to the proof-refresh interval.
                self.badges
                    .advertised
                    .insert(sender, (peer.conn, now, true));
            }
        } else if let Some(sig) = proof.and_then(decode::<64>) {
            if let Some(r) = self
                .badges
                .requests
                .get_mut(&sender)
                .filter(|r| r.pending && r.matches(peer) && now.duration_since(r.sent) <= RETRY)
            {
                let msg = challenge_text(
                    &host,
                    hostkey::session_of(&host),
                    self.my_id,
                    sender,
                    &r.name,
                    &r.nonce,
                );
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
        let msg = challenge_text(&[1; 32], 7, 2, 3, "Isaac", &nonce);
        let sig: [u8; 64] = member.sign(&msg).as_ref().try_into().unwrap();
        assert!(verifies(&keys, &msg, &sig));
        assert!(!verifies(&[], &msg, &sig));
        let other_sig = unrelated.sign(&msg).as_ref().try_into().unwrap();
        assert!(!verifies(&keys, &msg, &other_sig));
        for changed in [
            challenge_text(&[2; 32], 7, 2, 3, "Isaac", &nonce),
            challenge_text(&[1; 32], 8, 2, 3, "Isaac", &nonce),
            challenge_text(&[1; 32], 7, 4, 3, "Isaac", &nonce),
            challenge_text(&[1; 32], 7, 2, 4, "Isaac", &nonce),
            challenge_text(&[1; 32], 7, 2, 3, "Impostor", &nonce),
            challenge_text(&[1; 32], 7, 2, 3, "Isaac", &[43; 16]),
        ] {
            assert!(!verifies(&keys, &changed, &sig));
        }
    }

    #[test]
    fn a_relayed_or_fabricated_welcome_cannot_authorize_another_endpoint() {
        let host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
        let key = host.badges.host_key.as_ref().unwrap();
        let endpoint = SocketAddr::from(([127, 0, 0, 1], host.local_addr().unwrap().port()));
        let attacker: SocketAddr = "203.0.113.99:9000".parse().unwrap();
        let secret = [3; 16];
        assert!(host.badge_owns_endpoint(endpoint));
        assert!(!host.badge_owns_endpoint(attacker));
        let session = host.session;
        assert_ne!(key.public(), host.host_key.as_ref().unwrap().public());
        let hidden = welcome_seal(key, 0, 3, 123, &secret, endpoint);
        let (public, sig) = hidden.split_once('|').unwrap();
        assert_eq!(
            welcome_key(0, 3, 123, &secret, endpoint, public, sig)
                .unwrap()
                .as_slice(),
            key.public()
        );
        let seal = welcome_seal(key, session, 3, 123, &secret, endpoint);
        let (public, sig) = seal.split_once('|').unwrap();
        assert!(welcome_key(session, 3, 123, &secret, endpoint, public, sig).is_some());
        assert!(welcome_key(session, 3, 123, &secret, attacker, public, sig).is_none());
        assert!(welcome_key(session, 4, 123, &secret, endpoint, public, sig).is_none());
        assert!(welcome_key(session, 3, 124, &secret, endpoint, public, sig).is_none());
        assert!(welcome_key(session, 3, 123, &[5; 16], endpoint, public, sig).is_none());
        assert!(welcome_key(session, 3, 123, &secret, endpoint, public, "").is_none());
        let other = hostkey::HostKey::generate().unwrap();
        let forged = welcome_seal(&other, session, 3, 123, &secret, attacker);
        let (public, sig) = forged.split_once('|').unwrap();
        let forged_key = welcome_key(session, 3, 123, &secret, attacker, public, sig).unwrap();
        assert_ne!(forged_key.as_slice(), key.public());
        assert!(
            host.badge_host_seal(session, 3, 123, &secret, attacker, endpoint)
                .is_none()
        );
        assert!(
            host.badge_host_seal(session, 3, 123, &secret, endpoint, attacker)
                .is_none()
        );
    }

    #[test]
    fn unsigned_welcome_does_not_turn_an_official_into_a_signing_oracle() {
        let addr: SocketAddr = "127.0.0.1:9999".parse().unwrap();
        let mut official =
            LanSession::join_addr(vec![addr], None, "official", WorldInfo::default()).unwrap();
        official.badges.signer = Some(pair());
        official
            .peers
            .insert(2, Peer::new(None, Pose::placeholder(2, "viewer", "")));
        official.my_id = 3;
        official.session = 7;
        official.connected = true;
        official.rebind_secret = Some([4; 16]);
        official.badge_welcome(&[], addr);
        assert!(official.badge_command(2, &format!("{CHALLENGE}{}", hex(&[8; 16]))));
        assert!(official.badges.responses.is_empty());
        assert!(official.badge_context().is_none());
    }

    #[test]
    fn simultaneous_challenges_are_queued_and_paced() {
        let mut host = LanSession::host(0, "official", WorldInfo::default(), true).unwrap();
        host.badges.signer = Some(pair());
        for id in [2, 3] {
            host.peers
                .insert(id, Peer::new(None, Pose::placeholder(id, "viewer", "")));
            assert!(host.badge_command(id, &format!("{CHALLENGE}{}", hex(&[id as u8; 16]))));
        }
        assert_eq!(host.badges.responses.len(), 2);
        assert!(
            host.badges
                .advertised
                .values()
                .all(|(_, _, challenged)| *challenged)
        );
        host.tick_badges();
        assert_eq!(host.badges.responses.len(), 1);
        host.tick_badges();
        assert_eq!(host.badges.responses.len(), 1);
        host.badges.next_response = Instant::now();
        host.tick_badges();
        assert!(host.badges.responses.is_empty());
    }

    #[test]
    fn verified_badge_works_between_clients_through_a_relay_host() {
        badge_between_clients(false);
    }

    #[test]
    fn verified_badge_works_through_websocket_gateway() {
        badge_between_clients(true);
    }

    fn badge_between_clients(websocket: bool) {
        let world = WorldInfo::default();
        let mut host = LanSession::host(0, "host", world.clone(), true).unwrap();
        let addr = SocketAddr::from(([127, 0, 0, 1], host.local_addr().unwrap().port()));
        let gateway = websocket.then(|| {
            ws::WsGateway::start(
                "127.0.0.1:0".parse().unwrap(),
                addr,
                ws::ServerInfo::default(),
            )
            .unwrap()
        });
        let bridge = || {
            gateway
                .as_ref()
                .map(|gateway| ws::WsClient::connect(&format!("ws://{}/ws", gateway.addr)).unwrap())
        };
        let official_bridge = bridge();
        let viewer_bridge = bridge();
        let mut official = LanSession::join_addr(
            vec![official_bridge.as_ref().map_or(addr, |b| b.local)],
            None,
            "official",
            world.clone(),
        )
        .unwrap();
        let mut viewer = LanSession::join_addr(
            vec![viewer_bridge.as_ref().map_or(addr, |b| b.local)],
            None,
            "viewer",
            world,
        )
        .unwrap();
        let key = pair();
        let public = key.public_key().as_ref().try_into().unwrap();
        host.badges.keys.clear(); // no local credential or badge requests on the host
        host.badges.signer = None;
        official.badges.keys = vec![public];
        official.badges.signer = None;
        viewer.badges.keys = vec![public];
        viewer.badges.signer = None;
        // Both ends have exchanged INFO before announcing a credential.
        for _ in 0..800 {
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
