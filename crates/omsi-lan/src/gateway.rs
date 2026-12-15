//! The ways into a session besides UDP and what they show: the host's WebSocket gateway and
//! its Cloudflare tunnel (with the official server's announcements), a joining game's
//! WebSocket, the gateway's status page a dedicated server keeps up to date, and which buses
//! the server we joined offers. Kept for the whole session in process-wide state.

use omsi_net::LanSession;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The ways into a session besides UDP (see `omsi_net::ws`): the host's WebSocket gateway
/// and its Cloudflare tunnel, or a joining game's WebSocket to a server or a tunnel. Kept
/// for the whole session.
struct WsPath {
    /// Which session this is: the tunnel's thread may outlive its own.
    id: Arc<()>,
    gateway: Option<omsi_net::ws::WsGateway>,
    tunnel: Option<omsi_net::tunnel::Tunnel>,
    /// Held for its connection's lifetime (dropping it closes the link).
    _client: Option<omsi_net::ws::WsClient>,
    /// The WebSocket address joined through (`wss://…/ws`).
    url: Option<String>,
    /// The client's reconnections last seen by `ws_came_back`.
    seen: usize,
}

/// The session's way in from the internet: the host's gateway and tunnel (a server socket
/// and a cloudflared process) or the joining game's WebSocket. Process-wide like the
/// sockets and the process it holds; closed with the session (`close_public_gateway`).
static WS_PATH: std::sync::Mutex<Option<WsPath>> = std::sync::Mutex::new(None);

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
    let next = client.map(|(client, url)| WsPath {
        id: Arc::default(),
        gateway: None,
        tunnel: None,
        _client: Some(client),
        url: Some(url),
        seen: 0,
    });
    let previous = WS_PATH
        .lock()
        .ok()
        .and_then(|mut path| std::mem::replace(&mut *path, next));
    drop(previous);
}
/// The public address the session is reached at through the tunnel (host), if it has one.
pub fn tunnel_url() -> Option<String> {
    WS_PATH
        .lock()
        .ok()?
        .as_ref()?
        .tunnel
        .as_ref()?
        .url
        .lock()
        .ok()?
        .clone()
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
    let id: Arc<()> = Arc::default();
    if let Ok(mut w) = WS_PATH.lock() {
        *w = Some(WsPath {
            id: id.clone(),
            gateway: Some(gateway),
            tunnel: None,
            _client: None,
            url: None,
            seen: 0,
        });
    }
    if !want_tunnel
        || omsi_cfg::flags::OMSI_NO_TUNNEL.is_set()
        || omsi_cfg::flags::OMSI_NO_BRIDGE.is_set()
    {
        return;
    }
    // (in the background: cloudflared is fetched first when it is not installed)
    let Some(key) = session.host_key() else {
        return;
    };
    let gw_port = port_of_gateway();
    let _ = std::thread::Builder::new()
        .name("tunnel".into())
        .spawn(move || {
            let Some(port) = gw_port else { return };
            let Some(t) = omsi_net::tunnel::Tunnel::start(port) else {
                log::info!(
                    "LAN: no tunnel: players whose routers cannot be reached join by the code alone"
                );
                return;
            };
            let mut url = t.url.clone();
            if !set_tunnel(&id, Some(t)) {
                return;
            }
            // (posted when cloudflared has said the address, and again every half hour: the
            // relay keeps it for hours, a joining game takes the latest - and counts the posts)
            let mut posted: Option<(String, Instant)> = None;
            let mut checked = Instant::now();
            // whether a quick tunnel runs that nobody has seen answer yet
            let mut unproven = true;
            let mut ask_at = Instant::now() + PROVE_WITHIN;
            let mut tried = Instant::now();
            // the official server (`OMSI_OFFICIAL_KEY`: its signing key's file) says where it is
            // reached every five minutes, for the players who type `openomsi`
            let official = omsi_cfg::flags::OMSI_OFFICIAL_KEY.os().and_then(|p| {
                std::fs::read(p)
                    .map_err(|e| {
                        log::warn!("official key {}: {e}", std::path::Path::new(&p).display())
                    })
                    .ok()
            });
            let mut announced: Option<(String, Instant)> = None;
            loop {
                let now = url.lock().ok().and_then(|u| u.clone());
                if let (Some(key), Some(u)) = (official.as_ref(), now.as_ref()) {
                    let due = announced
                        .as_ref()
                        .is_none_or(|(a, t)| a != u || t.elapsed() > Duration::from_secs(300));
                    if due {
                        match omsi_net::official::announce(u, key) {
                            Ok(()) => log::info!("official server: announced at {u}"),
                            Err(e) => log::warn!("official server: not announced: {e}"),
                        }
                        announced = Some((u.clone(), Instant::now()));
                    }
                }
                match (now, &posted) {
                    (Some(u), None) => {
                        omsi_net::bridge::post_tunnel(&key, &u);
                        posted = Some((u, Instant::now()));
                    }
                    (Some(u), Some((p, t)))
                        if *p != u || t.elapsed() > Duration::from_secs(1800) =>
                    {
                        omsi_net::bridge::post_tunnel(&key, &u);
                        posted = Some((u, Instant::now()));
                    }
                    _ => {}
                }
                if in_session(&id, |_| ()).is_none() {
                    return;
                }
                // (the first look after 10 s: a name asked for too early is remembered as
                // missing for a minute, which PROVE_WITHIN outlasts)
                if unproven && tried.elapsed() > Duration::from_secs(10) {
                    let now = url.lock().ok().and_then(|u| u.clone());
                    if now.is_some_and(|u| omsi_net::ws::reachable(&u, Duration::from_secs(5))) {
                        unproven = false;
                    } else if Instant::now() > ask_at {
                        log::warn!("LAN: the quick tunnel does not answer; asking for a backup");
                        if let Some(u) = replace_with_backup(port, &id) {
                            url = u;
                            posted = None;
                            unproven = false;
                        } else {
                            ask_at = Instant::now() + ASK_AGAIN;
                        }
                    }
                    tried = Instant::now();
                }
                // cloudflared ended (Cloudflare drops a quick tunnel now and then, the network
                // went away): a new one, with a new address, posted again - the session stayed
                // unreachable through the tunnel for the rest of the evening
                if checked.elapsed() > Duration::from_secs(15) {
                    checked = Instant::now();
                    // (none: a backup that could not be started once the quick one was stopped)
                    let dead = in_session(&id, |w| w.tunnel.as_mut().is_none_or(|t| !t.alive()))
                        .unwrap_or(false);
                    if dead {
                        log::warn!("LAN: the tunnel ended; starting a new one");
                        if let Some(t) = omsi_net::tunnel::Tunnel::start(port) {
                            url = t.url.clone();
                            posted = None;
                            if !unproven {
                                unproven = true;
                                ask_at = Instant::now() + PROVE_WITHIN;
                            }
                            set_tunnel(&id, Some(t));
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
}

/// How long a quick tunnel has to answer before a backup is asked for, and how long after a
/// refusal it is asked again (every request counts against the service's daily limit).
const PROVE_WITHIN: Duration = Duration::from_secs(80);
const ASK_AGAIN: Duration = Duration::from_secs(600);

/// `f` on the session's ways in, when `id` is still the session that runs.
fn in_session<R>(id: &Arc<()>, f: impl FnOnce(&mut WsPath) -> R) -> Option<R> {
    let mut w = WS_PATH.lock().ok()?;
    w.as_mut().filter(|w| Arc::ptr_eq(&w.id, id)).map(f)
}

/// Give the session `id` another tunnel; false when it has ended. The one that goes is
/// dropped outside the lock: closing a backup asks its service.
fn set_tunnel(id: &Arc<()>, mut t: Option<omsi_net::tunnel::Tunnel>) -> bool {
    in_session(id, |w| std::mem::swap(&mut w.tunnel, &mut t)).is_some()
}

/// The session's quick tunnel replaced by a named one of the backup service; its address.
/// None when the service opens none (the quick one stays), or it could not be started.
fn replace_with_backup(port: u16, id: &Arc<()>) -> Option<Arc<std::sync::Mutex<Option<String>>>> {
    let backup = omsi_net::tunnel::Backup::open()?;
    if !set_tunnel(id, None) {
        return None;
    }
    let t = omsi_net::tunnel::Tunnel::start_backup(port, backup)?;
    let url = t.url.clone();
    set_tunnel(id, Some(t)).then_some(url)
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
pub fn joined_url() -> Option<String> {
    WS_PATH
        .lock()
        .ok()
        .and_then(|w| w.as_ref().and_then(|w| w.url.clone()))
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
    if omsi_net::looks_like_code(t) {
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
/// address to join instead.
pub fn ws_join_target(url: &str) -> Result<String, String> {
    let direct = direct_of(url);
    let url = direct.as_deref().unwrap_or(url);
    let c = omsi_net::ws::WsClient::connect(url)?;
    let local = c.local;
    if let Ok(mut w) = WS_PATH.lock() {
        *w = Some(WsPath {
            id: Arc::default(),
            gateway: None,
            tunnel: None,
            _client: Some(c),
            url: Some(url.to_string()),
            seen: 0,
        });
    }
    Ok(local.to_string())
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

/// The `…/tcp` address the host's mods connection goes through when its TCP port is out of
/// reach: the WebSocket this game came in through; else the host's tunnel, when its server
/// answers there; else the host's own web port (`host_web_gateway`). A quick tunnel whose
/// host side is gone answers Cloudflare's 502 to every request (#4229: the mods' connection
/// was reset and the other players' buses never came), so it is asked for the host's status
/// first and passed over when that does not come. (Can wait a few seconds.)
pub(crate) fn mods_tunnel(host: std::net::SocketAddr, session: u64) -> Option<String> {
    let tcp = |base: String| format!("{}/tcp", base.strip_suffix("/ws").unwrap_or(&base));
    if let Some(url) = joined_url() {
        return Some(tcp(url));
    }
    let tunnel = omsi_net::bridge::lookup_tunnel(session).and_then(|u| omsi_net::ws::ws_url(&u));
    if let Some(url) = tunnel {
        let answers = omsi_net::ws::http_base(&url)
            .is_some_and(|b| omsi_net::ws::reachable(&b, Duration::from_secs(5)));
        if answers {
            return Some(tcp(url));
        }
        log::warn!("LAN mods: the host's tunnel {url} does not answer; trying its web port");
    }
    host_web_gateway(host).map(tcp)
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
