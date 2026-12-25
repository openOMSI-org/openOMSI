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
#[path = "player_badge_tests.rs"]
mod tests;
