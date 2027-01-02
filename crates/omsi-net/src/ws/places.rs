//! Who holds a place on the gateway: how many connections at once, of which kind and from whom.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Connections the gateway serves at once (each is a thread): the places of both kinds
/// below. One whose request has not shown its kind yet holds a thread only, for at most
/// `HEAD_WAIT` (and one source has its own ceiling, `PER_SOURCE`).
pub(super) const MAX_CONNECTIONS: usize = MAX_ORDINARY + LOCAL_PLACES + MAX_TUNNELS;

/// At most 64 player WebSockets plus 16 shared slots for HTTP/admin requests.
/// Admission is scaled to the configured player count. Mod streams stay separate.
pub(super) const MAX_ORDINARY: usize = if cfg!(test) { 3 } else { 80 };
const GATEWAY_HEADROOM: usize = 16;
/// Places that only connections straight from this machine take, through no proxy or tunnel.
const LOCAL_PLACES: usize = if cfg!(test) { 1 } else { 4 };

/// Shared slots are not a hard HTTP reservation: a short request can still be
/// refused if too many ordinary connections are open at the same time.
pub(super) fn ordinary_slots(players: usize) -> usize {
    players.clamp(1, 64) + GATEWAY_HEADROOM
}

/// How many ordinary places may be taken for one more connection to get one (`local`: it comes
/// straight from this machine).
pub(super) fn ordinary_places(players: usize, local: bool) -> usize {
    let all = if cfg!(test) {
        MAX_ORDINARY
    } else {
        ordinary_slots(players) + LOCAL_PLACES
    };
    if local { all } else { all - LOCAL_PLACES }
}

/// Mod streams (`/tcp`) carried at once, apart from the players' places; one more is told
/// the mods server's `ERR busy` and its game asks again in a moment. With 64 for
/// everything, fifteen players fetching a new player's bus (a list and four pieces each)
/// took every place, and one more player could not join at all.
pub(super) const MAX_TUNNELS: usize = if cfg!(test) { 3 } else { 160 };
pub(super) const PER_SOURCE: usize = 16;

/// How long a WebSocket may take to become a player's before it counts as waiting.
const JOIN_TIME: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 120 });
/// WebSockets of one source that may wait longer than `JOIN_TIME`.
const WAITING_PER_SOURCE: usize = if cfg!(test) { 1 } else { 8 };

struct Client {
    ip: IpAddr,
    joined: bool,
}

fn gateway_clients() -> &'static Mutex<HashMap<SocketAddr, Client>> {
    static CLIENTS: std::sync::OnceLock<Mutex<HashMap<SocketAddr, Client>>> =
        std::sync::OnceLock::new();
    CLIENTS.get_or_init(Default::default)
}

pub(crate) fn gateway_client(local: SocketAddr) -> Option<IpAddr> {
    gateway_clients()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&local)
        .map(|c| c.ip)
}

/// The session has a player at `at`.
pub(crate) fn player_joined(at: SocketAddr) {
    if let Some(c) = gateway_clients()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_mut(&at)
    {
        c.joined = true;
    }
}

/// Whose address it is that comes from `at`: a player's own behind the gateway or the relay,
/// who come from 127.0.0.1 all of them. 127.0.0.1 itself where that is not known (a stream of
/// the relay's, which does not say whose it is).
pub fn source_of(at: SocketAddr) -> IpAddr {
    gateway_client(at).unwrap_or(at.ip()).to_canonical()
}

pub(crate) struct GatewayClient(SocketAddr);

impl GatewayClient {
    pub(crate) fn register(local: SocketAddr, ip: IpAddr) -> GatewayClient {
        gateway_clients()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(local, Client { ip, joined: false });
        GatewayClient(local)
    }

    pub(crate) fn has_joined(&self) -> bool {
        gateway_clients()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&self.0)
            .is_some_and(|c| c.joined)
    }
}

impl Drop for GatewayClient {
    fn drop(&mut self) {
        gateway_clients()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

pub(crate) fn source_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) if v6.to_ipv4_mapped().is_none() => {
            let s = v6.segments();
            IpAddr::V6(std::net::Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
        IpAddr::V6(v6) => IpAddr::V4(v6.to_ipv4_mapped().expect("mapped")),
        v4 => v4,
    }
}

#[derive(Default)]
pub(super) struct Sources(Mutex<HashMap<IpAddr, usize>>);

pub(super) struct SourceSlot(Arc<Sources>, IpAddr);

impl Sources {
    pub(super) fn take(self: &Arc<Self>, source: IpAddr) -> Option<SourceSlot> {
        self.take_of(source, PER_SOURCE)
    }

    /// A slot, when `source` holds fewer than `max`.
    fn take_of(self: &Arc<Self>, source: IpAddr, max: usize) -> Option<SourceSlot> {
        let key = source_key(source);
        let mut open = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let n = open.entry(key).or_insert(0);
        if *n >= max {
            return None;
        }
        *n += 1;
        Some(SourceSlot(self.clone(), key))
    }
}

impl Drop for SourceSlot {
    fn drop(&mut self) {
        let mut open = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = open.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                open.remove(&self.1);
            }
        }
    }
}

/// The places of one kind of connection (`MAX_ORDINARY`, `MAX_TUNNELS`): one is taken when
/// a request shows its kind and given back when its connection ends.
#[derive(Default)]
pub(super) struct Places(AtomicUsize);

pub(super) struct Place<'a>(&'a AtomicUsize);

impl Places {
    /// A place, when fewer than `max` are taken.
    pub(super) fn take(&self, max: usize) -> Option<Place<'_>> {
        self.0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < max).then_some(n + 1)
            })
            .ok()
            .map(|_| Place(&self.0))
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The gateway's places: the players' and status requests', and the mod streams'.
#[derive(Default)]
pub(super) struct Admission {
    pub(super) ordinary: Places,
    pub(super) tunnels: Places,
    waiting: Arc<Sources>,
}

/// A WebSocket from `ip` until the session has its player.
pub(super) struct Newcomer {
    client: GatewayClient,
    ip: IpAddr,
    waiting: Arc<Sources>,
    slot: Option<SourceSlot>,
    /// When to look again; none once it is a player.
    look: Option<Instant>,
}

impl Newcomer {
    pub(super) fn new(local: SocketAddr, ip: IpAddr, admission: &Admission) -> Newcomer {
        Newcomer {
            client: GatewayClient::register(local, ip),
            ip,
            waiting: admission.waiting.clone(),
            slot: None,
            look: Some(Instant::now() + JOIN_TIME),
        }
    }

    /// False once it has waited for `JOIN_TIME` beside `WAITING_PER_SOURCE` others of its source.
    pub(super) fn may_stay(&mut self) -> bool {
        if self.look.is_none_or(|t| Instant::now() < t) {
            return true;
        }
        if self.client.has_joined() {
            (self.look, self.slot) = (None, None);
            return true;
        }
        self.look = Some(Instant::now() + Duration::from_secs(1));
        if self.slot.is_none() {
            self.slot = self.waiting.take_of(self.ip, WAITING_PER_SOURCE);
        }
        self.slot.is_some()
    }
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
