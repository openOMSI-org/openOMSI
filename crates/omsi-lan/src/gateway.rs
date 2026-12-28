//! The ways into a session besides UDP and what they show: the host's WebSocket gateway and
//! its Cloudflare tunnel (with the official server's announcements), a joining game's
//! WebSocket, the gateway's status page a dedicated server keeps up to date, and which buses
//! the server we joined offers. Kept for the whole session in process-wide state.

use crate::short_code::ShortCode;
use omsi_net::LanSession;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The ways into a session besides UDP (see `omsi_net::ws`): the host's WebSocket gateway
/// and its Cloudflare tunnel, or a joining game's WebSocket to a server or a tunnel. Kept
/// for the whole session.
pub(crate) struct WsPath {
    gateway: Option<omsi_net::ws::WsGateway>,
    tunnel: Option<omsi_net::tunnel::Tunnel>,
    /// Held for its connection's lifetime (dropping it closes the link).
    _client: Option<omsi_net::ws::WsClient>,
    /// The WebSocket address joined through (`wss://…/ws`).
    url: Option<String>,
    /// The client's reconnections last seen by `ws_came_back`.
    seen: usize,
    /// Set when this path ends (the session closed or another took its place): the tunnel
    /// worker that serves it stops, and never touches a later session's.
    ended: Arc<AtomicBool>,
    /// The tunnel as its worker last saw it (only the address published is shown).
    tunnel_status: tunnel_watch::TunnelStatus,
    pub(crate) short: ShortCode,
}

impl Drop for WsPath {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Relaxed);
        if let ShortCode::Held(held) = &self.short {
            crate::short_code::give_back(held.clone());
        }
    }
}

impl WsPath {
    fn new(
        gateway: Option<omsi_net::ws::WsGateway>,
        client: Option<omsi_net::ws::WsClient>,
        url: Option<String>,
    ) -> WsPath {
        WsPath {
            gateway,
            tunnel: None,
            _client: client,
            url,
            seen: 0,
            ended: Arc::new(AtomicBool::new(false)),
            tunnel_status: Default::default(),
            short: ShortCode::None,
        }
    }
}

/// The session's way in from the internet: the host's gateway and tunnel (a server socket
/// and a cloudflared process) or the joining game's WebSocket. Process-wide like the
/// sockets and the process it holds; closed with the session (`close_public_gateway`).
static WS_PATH: std::sync::Mutex<Option<WsPath>> = std::sync::Mutex::new(None);

mod tunnel_watch;
pub use tunnel_watch::TunnelPhase;

/// Put `next` in place of the session's path; the one it replaces is dropped after the lock
/// is let go (its cloudflared is stopped and waited for: not while others wait for the lock).
fn set_path(next: Option<WsPath>) {
    let previous = WS_PATH
        .lock()
        .ok()
        .and_then(|mut path| std::mem::replace(&mut *path, next));
    drop(previous);
}

/// Set when the session's path of now ends.
pub(crate) fn path_ended() -> Option<Arc<AtomicBool>> {
    Some(WS_PATH.lock().ok()?.as_ref()?.ended.clone())
}

/// `f` on the session's path, when it is still the one `ended` belongs to.
pub(crate) fn own_path<R>(ended: &Arc<AtomicBool>, f: impl FnOnce(&mut WsPath) -> R) -> Option<R> {
    let mut path = WS_PATH.lock().ok()?;
    path.as_mut()
        .filter(|path| Arc::ptr_eq(&path.ended, ended))
        .map(f)
}

pub(crate) fn short_code() -> ShortCode {
    let path = WS_PATH.lock().ok();
    path.and_then(|path| path.as_ref().map(|path| path.short.clone()))
        .unwrap_or_default()
}

/// Whether the joining game's WebSocket was made again since this was last asked.
/// (Counted with the connection: a later session's starts from none.)
pub fn ws_came_back() -> bool {
    let Ok(mut w) = WS_PATH.lock() else {
        return false;
    };
    let Some(w) = w.as_mut() else { return false };
    let n = w._client.as_ref().map(|c| c.reconnects()).unwrap_or(0);
    n != std::mem::replace(&mut w.seen, n)
}

/// Shut the gateway and the tunnel (its cloudflared process) down: at the end of the game.
pub fn close_public_gateway() {
    let path = WS_PATH.lock().ok().and_then(|mut w| w.take());
    drop(path);
}

/// Replace the active transport only after a candidate room has been accepted.
pub(crate) fn replace_join_transport(client: Option<(omsi_net::ws::WsClient, String)>) {
    set_path(client.map(|(client, url)| WsPath::new(None, Some(client), Some(url))));
}

/// How the line that says a session's address on the internet begins.
pub const REACHABLE_LINE: &str = "tunnel: the session is reachable at ";

/// The public address the session is reached at through the tunnel (host), once it is
/// meant to work: checked from outside, or published after the checks could not tell. None
/// while it starts or a failed one is being replaced (an old address is not shown).
pub fn tunnel_url() -> Option<String> {
    WS_PATH.lock().ok()?.as_ref()?.tunnel_status.public.clone()
}

/// Where the host's tunnel is (`TunnelPhase`) and its last problem: for the launcher. None
/// without one (joined, LAN only, or no tunnel wanted).
pub fn tunnel_state() -> Option<(TunnelPhase, Option<String>)> {
    let w = WS_PATH.lock().ok()?;
    let s = &w.as_ref()?.tunnel_status;
    Some((s.phase?, s.problem.clone()))
}

/// Whether friends can join from anywhere now (`TunnelStatus::internet_ready`): the tunnel
/// answered from outside as this session and the relay took its address.
pub fn internet_ready() -> bool {
    WS_PATH
        .lock()
        .ok()
        .and_then(|w| w.as_ref().map(|w| w.tunnel_status.internet_ready()))
        .unwrap_or(false)
}

/// Host: a WebSocket gateway to the session's port, and a free Cloudflare tunnel in front of
/// it when `cloudflared` is installed, whose address goes to the rendezvous under the
/// session's topic - the way in for a player whose router and ours cannot be punched
/// through (the code alone found a friend across the world once, and then never again).
/// `web_port` 0 picks the session port + 10.
pub fn open_public_gateway(
    session: &LanSession,
    info: omsi_net::ws::ServerInfo,
    web_port: u16,
    want_tunnel: bool,
) {
    let Some(udp) = session.local_addr() else {
        return;
    };
    let target = SocketAddr::from(([127, 0, 0, 1], udp.port()));
    let port = if web_port == 0 {
        udp.port().saturating_add(10)
    } else {
        web_port
    };
    // (a web port taken: another one, and the log says which - the status page, the tunnel
    // and the players' WebSockets are there instead)
    let gateway = match omsi_net::ws::WsGateway::start(SocketAddr::from(([0, 0, 0, 0], port)), target, info.clone()).or_else(|e| {
        let g = omsi_net::ws::WsGateway::start(SocketAddr::from(([0, 0, 0, 0], 0)), target, info);
        if let Ok(g) = &g {
            log::warn!("LAN: web port {port} cannot be used ({e}): the gateway (status page, WebSocket players, tunnel) is on port {} instead - change web_port or stop what uses {port}", g.addr.port());
        }
        g
    }) {
        Ok(g) => g,
        Err(e) => {
            log::warn!("LAN: no WebSocket gateway: {e}");
            return;
        }
    };
    let port = gateway.addr.port();
    let info = gateway.info.clone();
    let path = WsPath::new(Some(gateway), None, None);
    let ended = path.ended.clone();
    set_path(Some(path));
    if !want_tunnel
        || omsi_cfg::flags::OMSI_NO_TUNNEL.is_set()
        || omsi_cfg::flags::OMSI_NO_BRIDGE.is_set()
    {
        return;
    }
    let Some(key) = session.host_key() else {
        return;
    };
    // the official server (`OMSI_OFFICIAL_KEY`: its signing key's file) says where it is
    // reached every five minutes, for the players who type `openomsi`
    let official = omsi_cfg::flags::OMSI_OFFICIAL_KEY.os().and_then(|p| {
        std::fs::read(p)
            .map_err(|e| log::warn!("official key {}: {e}", std::path::Path::new(&p).display()))
            .ok()
    });
    // (in the background: cloudflared is fetched first when it is not installed; kept up
    // for the whole session, see `tunnel_watch`)
    let _ = std::thread::Builder::new()
        .name("tunnel".into())
        .spawn(move || {
            let mut env = LiveTunnel {
                ended,
                game: target.port(),
                port,
                key,
                official,
                info,
                handles: None,
                seed: std::process::id() as u64,
            };
            let mut watch = tunnel_watch::Supervisor::new(Instant::now());
            tunnel_watch::Env::show(&mut env, watch.status());
            while watch.step(&mut env, Instant::now()) {
                // (a second's sleep in small steps: a closed session stops it at once)
                for _ in 0..4 {
                    if env.ended.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        });
}

/// A tunnel's shared parts its worker reads without the session's lock.
struct TunnelHandles {
    url: Arc<std::sync::Mutex<Option<String>>>,
    connected: Arc<AtomicBool>,
    fault: Arc<std::sync::Mutex<Option<omsi_net::tunnel::TunnelFault>>>,
}

/// The tunnel worker's way to cloudflared, the relay and the session's path (`tunnel_watch`):
/// only while the path it was started for is still the session's (`ended` is its own).
struct LiveTunnel {
    ended: Arc<AtomicBool>,
    game: u16,
    port: u16,
    key: Arc<omsi_net::hostkey::HostKey>,
    official: Option<Vec<u8>>,
    info: Arc<std::sync::Mutex<omsi_net::ws::ServerInfo>>,
    handles: Option<TunnelHandles>,
    seed: u64,
}

impl LiveTunnel {
    fn own<R>(&self, f: impl FnOnce(&mut WsPath) -> R) -> Option<R> {
        own_path(&self.ended, f)
    }

    /// `t` is the session's tunnel now; the one before it is stopped.
    fn adopt(&mut self, t: omsi_net::tunnel::Tunnel) -> Result<(), String> {
        let handles = TunnelHandles {
            url: t.url.clone(),
            connected: t.connected.clone(),
            fault: t.fault.clone(),
        };
        let mut t = Some(t);
        // (the session ended while cloudflared started: the new one is stopped, not kept)
        let previous = self.own(|w| std::mem::replace(&mut w.tunnel, t.take()));
        drop(t);
        drop(previous.ok_or("the session ended")?);
        self.handles = Some(handles);
        Ok(())
    }
}

impl tunnel_watch::Env for LiveTunnel {
    fn cancelled(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    fn start(&mut self, transport: omsi_net::tunnel::Transport) -> Result<(), String> {
        if omsi_net::tunnel::relay().is_some() {
            match omsi_net::tunnel::Tunnel::start_relay(self.game, self.port) {
                Ok(t) => return self.adopt(t),
                Err(e) => log::warn!("relay: {e}; a Cloudflare tunnel instead"),
            }
        }
        self.adopt(omsi_net::tunnel::Tunnel::start_with(self.port, transport)?)
    }

    fn start_backup(&mut self, transport: omsi_net::tunnel::Transport) -> Result<(), String> {
        self.adopt(omsi_net::tunnel::Tunnel::start_backup(
            self.port, transport,
        )?)
    }

    fn stop(&mut self) {
        self.handles = None;
        let old = self.own(|w| w.tunnel.take());
        drop(old);
    }

    fn alive(&mut self) -> Option<bool> {
        self.own(|w| w.tunnel.as_mut().is_some_and(|t| t.alive()))
    }

    fn url(&self) -> Option<String> {
        let h = self.handles.as_ref()?;
        h.url.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn connected(&self) -> bool {
        self.handles
            .as_ref()
            .is_some_and(|h| h.connected.load(Ordering::Relaxed))
    }

    fn fault(&self) -> Option<omsi_net::tunnel::TunnelFault> {
        *self
            .handles
            .as_ref()?
            .fault
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn probe(&mut self, url: &str) -> Result<(), omsi_net::tunnel::ProbeError> {
        let ours = self.info.lock().unwrap_or_else(|e| e.into_inner()).clone();
        omsi_net::tunnel::check(url, &ours)
    }

    fn publish(&mut self, url: &str) -> bool {
        let ok = omsi_net::bridge::post_tunnel(&self.key, url);
        if ok {
            log::info!("{REACHABLE_LINE}{url}");
        }
        ok
    }

    fn announce_official(&mut self, url: &str) -> Option<bool> {
        let key = self.official.as_ref()?;
        Some(match omsi_net::official::announce(url, key) {
            Ok(()) => {
                log::info!("official server: announced at {url}");
                true
            }
            Err(e) => {
                log::warn!("official server: not announced: {e}");
                false
            }
        })
    }

    fn show(&mut self, status: &tunnel_watch::TunnelStatus) {
        self.own(|w| {
            w.tunnel_status = status.clone();
            if let Some(g) = &w.gateway
                && let Ok(mut info) = g.info.lock()
            {
                info.badge_tunnel_url = status.public.clone().unwrap_or_default();
            }
        });
    }

    fn now(&self) -> Instant {
        Instant::now()
    }

    fn jitter_seed(&mut self) -> u64 {
        // (a cheap spread, no randomness crate: the process, the time and a counter)
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos() as u64)
                | 1,
        );
        self.seed >> 16
    }
}

/// The buses a joining player may choose, on the gateway's status page (the launcher
/// offers only those): `only` when a server's list says, else every bus installed here -
/// read in the background (it takes a moment over all content folders).
/// `installed` lists every bus installed here (called on the thread, only when `only` is empty).
/// A host that takes its players' buses (`mods::upload`) and has no list offers any bus:
/// none is published, so the launcher limits nobody to the buses installed on the host. A
/// dedicated server (`SERVER_VEHICLES` is set) takes them as its server.cfg says, read
/// before this; a player's game hosting a session as `a_hosting_game_takes_uploads` says
/// (`game::share_mods` switches it on only after this).
pub fn publish_vehicles(
    only: Vec<String>,
    installed: impl FnOnce() -> Vec<String> + Send + 'static,
) {
    let takes = match crate::server_cfg::SERVER_VEHICLES.get() {
        Some(_) => crate::mods::upload::accepting(),
        None => crate::mods::upload::a_hosting_game_takes_uploads(),
    };
    if only.is_empty() && takes {
        log::info!("LAN: any bus is offered to joining players (the host takes the ones it lacks)");
        return;
    }
    let _ = std::thread::Builder::new()
        .name("vehicle list".into())
        .spawn(move || {
            let list: Vec<String> = if only.is_empty() { installed() } else { only };
            log::info!("LAN: {} buses offered to joining players", list.len());
            if let Ok(w) = WS_PATH.lock() {
                if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
                    if let Ok(mut i) = g.info.lock() {
                        i.vehicles = list;
                    }
                }
            }
        });
}

/// A new session (`lan::start`): every bus offered until its server says otherwise (see
/// `ServerOffers`). Its number, for `ask_server_offers`.
pub fn new_offers_session() -> u64 {
    server_offers_state().reset()
}

/// The WebSocket address a joining game came in through (`wss://…/ws`), if it did.
/// (Where the connection goes now: a host's replaced tunnel's new address once it was found.)
pub fn joined_url() -> Option<String> {
    let w = WS_PATH.lock().ok()?;
    let w = w.as_ref()?;
    w.url.as_ref()?;
    w._client
        .as_ref()
        .map(|c| c.url())
        .or_else(|| w.url.clone())
}

/// The buses the server we joined offers (its `vehicles`, else every bus it has), as its
/// status page says, tied to the session that asked: each session starts with every bus
/// offered, and a server's answer counts only while the session that asked it is the one
/// running (on a phone the launcher and the game share one process, one drive after the
/// other).
struct ServerOffers {
    /// The session now: counted up by every `lan::start`.
    session: u64,
    /// The offered buses as `bus_key`s. None: any - not on a server, or it has not said (yet).
    list: Option<std::sync::Arc<std::collections::HashSet<String>>>,
}

impl ServerOffers {
    /// A new session: every bus offered until its server says otherwise. Its number.
    fn reset(&mut self) -> u64 {
        self.session += 1;
        self.list = None;
        self.session
    }

    /// A server's answer to `session`: taken while that session runs, else dropped (an
    /// answer late for a session that ended).
    fn answer(&mut self, session: u64, vehicles: &[String]) -> bool {
        if session != self.session {
            return false;
        }
        self.list = Some(std::sync::Arc::new(offered_keys(vehicles)));
        true
    }
}

static SERVER_OFFERS: std::sync::Mutex<ServerOffers> = std::sync::Mutex::new(ServerOffers {
    session: 0,
    list: None,
});

fn server_offers_state() -> std::sync::MutexGuard<'static, ServerOffers> {
    SERVER_OFFERS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The address to ask for the buses a server offers, for what the player joins: a server's
/// web address, or a host's address (`host`, `host:port`, a port on this computer - its
/// status page is found at that port, ten above it or 27025, see `omsi_net::ws::web_bases`).
/// None for a search of the network or a session code: nobody to ask.
fn offers_query_target(target: &str) -> Option<String> {
    let t = target.trim();
    if t.is_empty()
        || ["auto", "discover", "search"]
            .iter()
            .any(|w| t.eq_ignore_ascii_case(w))
    {
        return None;
    }
    if omsi_net::ws::ws_url(t).is_some() {
        return Some(t.to_string());
    }
    if omsi_net::looks_like_code(t) || omsi_net::short_code::is_short_code(t) {
        return None;
    }
    if t.bytes().all(|b| b.is_ascii_digit()) {
        return Some(format!("127.0.0.1:{t}"));
    }
    Some(t.to_string())
}

/// A player joining a server asks it in the background which buses it offers, so that the
/// game menu's "Place a vehicle" and "Swap" offer only those, as the launcher's bus step
/// does: a whitelist in `server.cfg` was dodged by placing another bus in the game (#1183).
pub fn ask_server_offers(target: &str, session: u64) {
    let Some(target) = offers_query_target(target) else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("server buses".into())
        .spawn(move || match omsi_net::ws::query(&target, false) {
            Ok(i) if !i.vehicles.is_empty() => {
                if server_offers_state().answer(session, &i.vehicles) {
                    log::info!("LAN: the server offers {} buses", i.vehicles.len());
                }
            }
            Ok(_) => {}
            Err(e) => log::warn!(
                "LAN: the server did not say which buses it offers ({e}); every bus is offered"
            ),
        });
}

/// Inspect a candidate without changing the active room's server offers.
pub(crate) fn candidate_bus_allowed(target: &str, bus: &str) -> Option<bool> {
    let info = omsi_net::ws::query(&offers_query_target(target)?, false).ok()?;
    (!info.vehicles.is_empty()).then(|| offers(&offered_keys(&info.vehicles), bus))
}

/// The buses the server we joined offers, as `bus_key`s (None: any, see `ServerOffers`).
pub fn server_offers() -> Option<std::sync::Arc<std::collections::HashSet<String>>> {
    server_offers_state().list.clone()
}

/// A vehicle file from its `Vehicles` folder on, in lower case and with forward slashes: a
/// server names it as its `server.cfg` does, or under its own content folder.
fn bus_key(s: &str) -> String {
    let s = s.trim().replace('\\', "/").to_ascii_lowercase();
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    match parts.iter().rposition(|p| *p == "vehicles") {
        Some(i) => parts[i..].join("/"),
        None => parts.join("/"),
    }
}

/// A server's bus list as the keys `offers` looks a bus up in.
fn offered_keys(list: &[String]) -> std::collections::HashSet<String> {
    list.iter().map(|v| bus_key(v)).collect()
}

/// Whether `bus` (a vehicle file as the game's lists name it, `Vehicles/<folder>/<file>`) is
/// one of `offered` (see `server_offers`): the same file, in any case and with either slash.
pub fn offers(offered: &std::collections::HashSet<String>, bus: &str) -> bool {
    offered.contains(&bus_key(bus))
}

/// The port of the WebSocket gateway this game opened.
pub fn web_port() -> Option<u16> {
    port_of_gateway()
}

fn port_of_gateway() -> Option<u16> {
    WS_PATH
        .lock()
        .ok()?
        .as_ref()?
        .gateway
        .as_ref()
        .map(|g| g.addr.port())
}

/// The server's fleet once it has been checked (`omsi-app`'s `server::announce_fleet`): the
/// web port opens before, telling no fleet (version 0, as servers before it did).
pub fn update_server_fleet(fleet: Vec<omsi_net::ws::FleetPaints>, version: u32) {
    if let Ok(w) = WS_PATH.lock() {
        if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
            if let Ok(mut i) = g.info.lock() {
                i.fleet = fleet;
                i.fleet_version = version;
            }
        }
    }
}

/// A server run: what its status page says now.
/// The server's direct address as it found it (see `public_address`), for its status page.
pub fn update_server_direct(direct: &str) {
    if let Ok(w) = WS_PATH.lock() {
        if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
            if let Ok(mut i) = g.info.lock() {
                i.direct = direct.to_string();
            }
        }
    }
}

pub fn update_server_info(players: usize, date: &str, time: &str, weather: &str) {
    if let Ok(w) = WS_PATH.lock() {
        if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
            if let Ok(mut i) = g.info.lock() {
                i.players = players;
                i.date = date.to_string();
                i.time = time.to_string();
                if !weather.is_empty() {
                    i.weather = weather.to_string();
                }
            }
        }
    }
}

/// The public server list's challenge, on the status page (`ServerInfo::list_challenge`).
pub fn set_list_challenge(challenge: &str) {
    if let Ok(w) = WS_PATH.lock() {
        if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
            if let Ok(mut i) = g.info.lock() {
                i.list_challenge = challenge.to_string();
            }
        }
    }
}

/// What the status page says now (players, map, name ...): a copy.
pub fn server_info_now() -> Option<omsi_net::ws::ServerInfo> {
    let w = WS_PATH.lock().ok()?;
    let g = w.as_ref()?.gateway.as_ref()?;
    let i = g.info.lock().ok()?.clone();
    Some(i)
}

/// A server run: its shared world now, for `GET /status`.
pub fn update_server_world(world: omsi_net::ws::WorldCounts) {
    if let Ok(w) = WS_PATH.lock() {
        if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
            if let Ok(mut i) = g.info.lock() {
                i.world = Some(world);
            }
        }
    }
}

/// A server run: the players `GET /players` lists now.
pub fn update_server_players(list: Vec<omsi_net::ws::PlayerInfo>) {
    if let Ok(w) = WS_PATH.lock() {
        if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
            if let Ok(mut i) = g.info.lock() {
                i.player_list = list;
            }
        }
    }
}

/// A server run: the AI timetable buses `GET /buses` lists now. Nothing is kept when the
/// server does not share them (`share_ai = 0`).
pub fn update_server_ai_buses(rows: &[omsi_sim::timetable_run::AiBusRow]) {
    if let Ok(w) = WS_PATH.lock() {
        if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
            if let Ok(mut i) = g.info.lock() {
                if !i.ai_buses_public {
                    return;
                }
                i.ai_bus_list = rows
                    .iter()
                    .map(|b| omsi_net::ws::AiBusInfo {
                        id: b.id,
                        bus: b.bus.clone(),
                        line: b.line.clone(),
                        tour: b.tour.clone(),
                        destination: b.terminus.clone(),
                        trip: b.trip.clone(),
                        next_stop_id: b.next_stop_id,
                        next_stop_index: b.next_stop_index,
                        delay_s: b.delay_s,
                        x: b.x,
                        y: b.y,
                        heading: b.heading,
                        speed_kmh: b.speed_kmh,
                        number: b.number.clone(),
                    })
                    .collect();
            }
        }
    }
}

/// A dedicated server's administration on the web gateway: `/api/admin/…` and the panel
/// (`omsi_admin::http`), answered from the hub on the gateway's threads.
struct AdminApi {
    hub: Arc<omsi_admin::Hub>,
    cfg: omsi_admin::WebCfg,
}

impl omsi_net::ws_api::HttpApi for AdminApi {
    fn handle(&self, r: &omsi_net::ws_api::ApiRequest) -> Option<omsi_net::ws_api::ApiResponse> {
        let req = omsi_admin::http::Request {
            method: r.method,
            path: r.path,
            query: r.query,
            headers: r.headers,
            body: r.body,
            peer: r.peer,
        };
        omsi_admin::http::handle(&self.hub, &self.cfg, &req).map(|a| {
            omsi_net::ws_api::ApiResponse {
                status: a.status,
                content_type: a.content_type,
                body: a.body,
                headers: a.headers,
            }
        })
    }
}

/// The web administration opens on every gateway of this process (who may reach it: `cfg`).
pub fn open_admin_api(hub: Arc<omsi_admin::Hub>, cfg: omsi_admin::WebCfg) {
    omsi_net::ws_api::set_api(Some(Arc::new(AdminApi { hub, cfg })));
}

/// A server run: the admin commands that came to the web gateway's `POST /admin`.
pub fn take_local_admin() -> Vec<String> {
    if let Ok(w) = WS_PATH.lock() {
        if let Some(g) = w.as_ref().and_then(|w| w.gateway.as_ref()) {
            if let Ok(mut i) = g.info.lock() {
                return std::mem::take(&mut i.local_admin_queue);
            }
        }
    }
    Vec::new()
}

/// The server's own direct address for a tunnel's `url`, when its owner gives one
/// (`public_address`) and it answers from here within a few seconds: a quick tunnel breaks
/// its WebSockets now and then, the direct way does not. None: the tunnel it is.
fn direct_of(url: &str) -> Option<String> {
    let info = omsi_net::ws::query(url, false).ok()?;
    // (only a public IPv4 address and port, a name resolved to one: a status naming this
    // machine, its network or a carrier's NAT would send our requests there)
    let addr = followable(&info.direct)?;
    let base = omsi_net::ws::http_base(&format!("http://{addr}"))?;
    if omsi_net::ws::http_base(url).as_deref() == Some(base.as_str()) {
        return None;
    }
    if !omsi_net::ws::reachable(&base, std::time::Duration::from_secs(3)) {
        log::info!(
            "LAN: the server's direct address {} does not answer from here; through {url}",
            info.direct
        );
        return None;
    }
    log::info!(
        "LAN: joining by the server's direct address {} rather than {url}",
        info.direct
    );
    omsi_net::ws::ws_url(&base)
}

/// Joining game: reach `url` (a server's or a host's tunnel) over a WebSocket; the local
/// address to join instead. The official server's address, when it was found by its name,
/// is found again that way after its tunnel is replaced.
pub fn ws_join_target(url: &str) -> Result<String, String> {
    let refresh: Option<omsi_net::ws::Refresh> = omsi_net::official::was_resolved(url)
        .then(|| Arc::new(|| omsi_net::official::resolve().ok()) as omsi_net::ws::Refresh);
    ws_join_target_with(url, refresh)
}

/// `ws_join_target`, with where the host is found again when its address stops answering
/// (`omsi_net::ws::Refresh`: the host's signed relay post for a session code).
pub fn ws_join_target_with(
    url: &str,
    refresh: Option<omsi_net::ws::Refresh>,
) -> Result<String, String> {
    let direct = direct_of(url);
    let url = direct.as_deref().unwrap_or(url);
    let c = omsi_net::ws::WsClient::connect_with(url, refresh)?;
    let local = c.local;
    set_path(Some(WsPath::new(None, Some(c), Some(url.to_string()))));
    Ok(local.to_string())
}

/// Where the game's datagrams go when a host's tunnel `url` is on openOMSI's relay.
pub(crate) fn relay_target(url: &str) -> Option<String> {
    let udp = omsi_net::tunnel::relay_udp(url)?;
    followable(&udp).map(|a| a.to_string())
}

/// The mods of a session joined at `relay_target(url)` still come over its web address.
pub(crate) fn joined_over_udp(url: &str) {
    set_path(Some(WsPath::new(None, None, omsi_net::ws::ws_url(url))));
}

/// Where a session code's host is reached through its tunnel now: its newest signed post.
pub fn tunnel_refresh(session: u64) -> omsi_net::ws::Refresh {
    Arc::new(move || omsi_net::bridge::lookup_tunnel(session))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game joining through a tunnel takes the server's direct address when the server tells
    /// one and it answers; the tunnel when it tells none, or one that does not answer.
    #[test]
    fn a_tunnel_gives_way_to_the_servers_direct_address_that_answers() {
        use omsi_net::ws::{ServerInfo, WsGateway};
        let any = std::net::SocketAddr::from(([127, 0, 0, 1], 0));
        let target = std::net::SocketAddr::from(([127, 0, 0, 1], 9));
        let direct = WsGateway::start(
            any,
            target,
            ServerInfo {
                name: "direct".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let tunnel = WsGateway::start(
            any,
            target,
            ServerInfo {
                name: "tunnel".into(),
                direct: direct.addr.to_string(),
                ..Default::default()
            },
        )
        .unwrap();
        let via = format!("http://{}", tunnel.addr);
        assert_eq!(direct_of(&via), Some(format!("ws://{}/ws", direct.addr)));
        // (told none, or one nobody answers at: the tunnel)
        let plain = WsGateway::start(
            any,
            target,
            ServerInfo {
                name: "plain".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(direct_of(&format!("http://{}", plain.addr)), None);
        let closed = std::net::TcpListener::bind(any)
            .unwrap()
            .local_addr()
            .unwrap();
        let dead = WsGateway::start(
            any,
            target,
            ServerInfo {
                name: "dead".into(),
                direct: closed.to_string(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(direct_of(&format!("http://{}", dead.addr)), None);
    }

    /// The status is asked beside `/tcp`, not under it: a live tunnel was passed over, and the
    /// host's mods never came.
    #[test]
    fn a_live_tunnel_answers_at_its_tcp_address() {
        let any = std::net::SocketAddr::from(([127, 0, 0, 1], 0));
        let live = omsi_net::ws::WsGateway::start(any, any, Default::default()).unwrap();
        assert!(tunnel_answers(&tcp_of(format!("ws://{}/ws", live.addr))));
        let closed = std::net::TcpListener::bind(any)
            .unwrap()
            .local_addr()
            .unwrap();
        assert!(!tunnel_answers(&tcp_of(format!("ws://{closed}/ws"))));
    }

    /// The relay serves a session below `/s/<id>-<port>`: its status is asked there.
    #[test]
    fn a_relay_sessions_status_is_asked_below_its_prefix() {
        use std::io::{BufRead, BufReader, Write};
        let relay = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = relay.local_addr().unwrap();
        let asked = std::thread::spawn(move || {
            let (mut c, _) = relay.accept().unwrap();
            let mut lines = BufReader::new(c.try_clone().unwrap()).lines();
            let first = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
            let body = omsi_net::ws::ServerInfo::default().to_json();
            let n = body.len();
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n{body}"
            )
            .unwrap();
            first
        });
        assert!(tunnel_answers(&format!("ws://{addr}/s/abc-27100/tcp")));
        assert_eq!(asked.join().unwrap(), "GET /s/abc-27100/status HTTP/1.1");
    }

    /// Every session starts with every bus offered: a server joined before (on a phone the
    /// launcher and the game share one process) no longer limits a drive alone or the next
    /// server, and an answer late for an ended session is dropped (#1183).
    #[test]
    fn a_new_session_forgets_the_last_servers_buses() {
        let mut o = ServerOffers {
            session: 0,
            list: None,
        };
        let first = o.reset();
        assert!(o.answer(first, &["Vehicles/MAN_SD200/MAN_SD77.bus".to_string()]));
        assert!(
            o.list
                .as_ref()
                .is_some_and(|l| offers(l, "Vehicles/MAN_SD200/MAN_SD77.bus"))
        );
        let second = o.reset();
        assert!(o.list.is_none());
        // (the first server's answer, late)
        assert!(!o.answer(first, &["Vehicles/MAN_SD200/MAN_SD77.bus".to_string()]));
        assert!(o.list.is_none());
        assert!(o.answer(second, &["Vehicles/MAN_SD202/MAN_D92.bus".to_string()]));
        assert!(
            o.list
                .as_ref()
                .is_some_and(|l| !offers(l, "Vehicles/MAN_SD200/MAN_SD77.bus")
                    && offers(l, "Vehicles/MAN_SD202/MAN_D92.bus"))
        );
    }

    /// Whom a joining game asks for the buses offered: a server's web address, or a host's
    /// address over UDP (its status page is found from there); nobody for a code or a search
    /// (#1183).
    #[test]
    fn the_buses_offered_are_asked_at_an_address() {
        assert_eq!(
            offers_query_target("https://abc.trycloudflare.com").as_deref(),
            Some("https://abc.trycloudflare.com")
        );
        assert_eq!(
            offers_query_target(" 203.0.113.5:27015 ").as_deref(),
            Some("203.0.113.5:27015")
        );
        assert_eq!(
            offers_query_target("bus.example.org").as_deref(),
            Some("bus.example.org")
        );
        assert_eq!(
            offers_query_target("27015").as_deref(),
            Some("127.0.0.1:27015")
        );
        assert_eq!(offers_query_target("auto"), None);
        assert_eq!(offers_query_target(""), None);
        let code = omsi_net::SessionCode {
            session: 0x1234_5678_9abc,
            port: 27015,
            ips: vec!["192.168.1.20".parse().unwrap()],
            protocol: omsi_net::PROTOCOL as u8,
        }
        .encode();
        assert_eq!(offers_query_target(&code), None);
    }

    /// A server's `vehicles` list (as its `server.cfg` writes it, or every bus under its own
    /// content folder) against the game's lists' `Vehicles/<folder>/<file>`: the same file
    /// only (#1183).
    #[test]
    fn a_server_offers_the_buses_of_its_list_only() {
        let list = offered_keys(&[
            "Vehicles\\MAN_SD200\\MAN_SD77.bus".to_string(),
            "OMSI 2/Vehicles/MAN_SD202/MAN_D92.bus".to_string(),
        ]);
        assert!(offers(&list, "Vehicles/MAN_SD200/MAN_SD77.bus"));
        assert!(offers(&list, "vehicles/man_sd202/man_d92.bus"));
        assert!(offers(
            &list,
            "Archives/pack.zip/Vehicles/MAN_SD202/MAN_D92.bus"
        ));
        assert!(!offers(&list, "Vehicles/MAN_SD200/MAN_SD83.bus"));
        assert!(!offers(&list, "Vehicles/MAN_SD202/MAN_D86.bus"));
        // (the same file name in another folder is another bus)
        assert!(!offers(&list, "Vehicles/Mod_SD200/MAN_SD77.bus"));
        assert!(!offers(
            &offered_keys(&[]),
            "Vehicles/MAN_SD200/MAN_SD77.bus"
        ));
    }
}

/// The `…/tcp` address of a WebSocket address (`…/ws` or a tunnel's base).
fn tcp_of(base: String) -> String {
    format!("{}/tcp", base.strip_suffix("/ws").unwrap_or(&base))
}

/// The host's newest signed tunnel, as a `…/tcp` address.
fn tunnel_tcp(session: u64) -> Option<String> {
    omsi_net::bridge::lookup_tunnel(session)
        .and_then(|u| omsi_net::ws::ws_url(&u))
        .map(tcp_of)
}

/// Whether the host's status comes through its tunnel, given as a `…/tcp` address.
fn tunnel_answers(tcp: &str) -> bool {
    omsi_net::ws::http_base(tcp.strip_suffix("/tcp").unwrap_or(tcp))
        .is_some_and(|b| omsi_net::ws::reachable(&b, Duration::from_secs(5)))
}

/// The way the host's mods connection goes when its TCP port is out of reach: the WebSocket
/// this game came in through; else the host's tunnel, when its server answers there; else the
/// host's own web port (`host_web_gateway`). A quick tunnel whose host side is gone answers
/// Cloudflare's 502 to every request (#4229: the mods' connection was reset and the other
/// players' buses never came), so it is asked for the host's status first and passed over
/// when that does not come. (Can wait a few seconds.)
///
/// The address it goes to first, and the route each later connection asks (`TcpRoute`): a
/// host's tunnel replaced during the session is followed - the joined WebSocket's own new
/// address, or the host's newest signed post once the last one failed - without a new
/// session. The mods' own encrypted, host-proven channel is unchanged by the way it takes.
pub(crate) fn mods_tunnel(
    host: std::net::SocketAddr,
    session: u64,
) -> Option<(String, omsi_net::ws::TcpRoute)> {
    if let Some(url) = joined_url() {
        let route: omsi_net::ws::TcpRoute = Arc::new(move |failed| {
            let now = joined_url().map(tcp_of);
            if failed {
                // (the WebSocket has not found the new address yet: the code's post has it)
                return tunnel_tcp(session).or(now);
            }
            now
        });
        return Some((tcp_of(url), route));
    }
    if let Some(url) = tunnel_tcp(session) {
        if tunnel_answers(&url) {
            let current = Arc::new(std::sync::Mutex::new(url.clone()));
            let route: omsi_net::ws::TcpRoute = Arc::new(move |failed| {
                let mut c = current.lock().unwrap_or_else(|e| e.into_inner());
                if failed {
                    if let Some(next) = tunnel_tcp(session) {
                        *c = next;
                    }
                }
                Some(c.clone())
            });
            return Some((url, route));
        }
        log::warn!("LAN mods: the host's tunnel {url} does not answer; trying its web port");
    }
    let url = host_web_gateway(host).map(tcp_of)?;
    let fixed = url.clone();
    Some((url, Arc::new(move |_| Some(fixed.clone()))))
}

/// The WebSocket gateway of a host joined straight over UDP (by code or address), when its TCP
/// port is out of reach: a dedicated server's web port on the same address (`web_port`, 27025 by
/// default, or the UDP port + 10 as the defaults have them), if an openOMSI status answers there
/// within 3 s. `ws://<address>/ws`, as a tunnel's.
pub(crate) fn host_web_gateway(host: std::net::SocketAddr) -> Option<String> {
    let mut ports = vec![host.port().saturating_add(10), 27025];
    ports.dedup();
    ports
        .into_iter()
        .map(|p| std::net::SocketAddr::new(host.ip(), p))
        .find(|a| omsi_net::ws::reachable(&format!("http://{a}"), Duration::from_secs(3)))
        .map(|a| {
            log::info!("LAN mods: the host's web port answers at {a}");
            format!("ws://{a}/ws")
        })
}

/// The address a status's `direct` (`1.2.3.4:27025`, or `name:27025`) is followed to: its first
/// IPv4 address that is of the internet (`public_ip`; a test's servers on this machine too).
fn followable(direct: &str) -> Option<std::net::SocketAddrV4> {
    use std::net::ToSocketAddrs;
    let direct = direct.trim();
    if direct.is_empty() {
        return None;
    }
    direct.to_socket_addrs().ok()?.find_map(|a| match a {
        std::net::SocketAddr::V4(v4)
            if v4.port() != 0 && (public_ip(*v4.ip()) || (cfg!(test) && v4.ip().is_loopback())) =>
        {
            Some(v4)
        }
        _ => None,
    })
}

/// An address of the internet: not this machine's, a private network's, a link's, a carrier's NAT
/// (100.64.0.0/10), a test network's, multicast or unspecified.
fn public_ip(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (64..128).contains(&o[1]))
        || o[0] >= 240)
}

#[cfg(test)]
mod public_ip_tests {
    #[test]
    fn only_internet_addresses_are_followed() {
        use std::net::Ipv4Addr;
        assert!(super::public_ip(Ipv4Addr::new(8, 8, 8, 8)));
        // a name is followed to its address (here this machine's, as the tests allow)
        assert_eq!(
            super::followable("localhost:27025").map(|a| a.port()),
            Some(27025)
        );
        assert_eq!(super::followable("10.0.0.1:27025"), None);
        assert_eq!(super::followable("8.8.8.8:0"), None);
        assert_eq!(super::followable(""), None);
        for no in [
            [127, 0, 0, 1],
            [192, 168, 1, 2],
            [10, 0, 0, 1],
            [172, 16, 0, 1],
            [169, 254, 1, 1],
            [100, 72, 0, 1],
            [0, 0, 0, 0],
            [224, 0, 0, 1],
            [255, 255, 255, 255],
            [203, 0, 113, 7],
        ] {
            assert!(!super::public_ip(Ipv4Addr::from(no)), "{no:?}");
        }
    }
}
