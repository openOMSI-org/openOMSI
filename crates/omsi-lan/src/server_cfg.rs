//! A dedicated server's configuration (`server.cfg`, written with the defaults and a comment
//! for every key when it is missing), its list of allowed buses, and its players as the web
//! gateway's `GET /players` lists them. The server run itself is the app's (`server.rs`).

use anyhow::{Context, Result};
use std::path::Path;

/// What `server.cfg` says (see `DEFAULT_CFG`).
#[derive(Debug, Clone)]
pub struct ServerCfg {
    pub name: String,
    pub motd: String,
    pub map: String,
    pub date: Option<String>,
    pub time: String,
    pub weather: Option<String>,
    pub traffic: usize,
    pub timetable: bool,
    pub passengers: bool,
    /// `passenger_density`: the factor on the map's own passenger demand (its hourly
    /// `[trafficdensity_passenger]` and each stop's own numbers). None: the key is not in the
    /// file (or not a valid number), and the server goes on using its machine's
    /// `settings.cfg` `pax_density`, as it always did.
    pub passenger_density: Option<f32>,
    /// The AI limits of `settings.cfg`, set for this server (`ai_unsched_factor`,
    /// `ai_max_scheduled`, `ai_max_parked`, `ai_max_humans`); a key left out or empty keeps
    /// the machine's own.
    pub ai_limits: AiLimits,
    /// Optional RP road speed limit (0 = off; 60, 75 or 80 km/h).
    pub speed_limit_kmh: u32,
    pub port: u16,
    pub web_port: u16,
    pub max_players: usize,
    /// Who takes longer than this to answer (ms; 0: nobody) for `max_ping_secs` seconds on end
    /// is sent away.
    pub max_ping: u32,
    pub max_ping_secs: u32,
    pub tunnel: bool,
    /// The relay the public address is on instead of a Cloudflare quick tunnel, which is still
    /// taken when the relay has no place or does not answer (`relay`: 1 is openOMSI's own,
    /// else `host:port`). None: Cloudflare only.
    pub relay: Option<String>,
    /// The address players may reach the web port at without the tunnel (`host:port`), which
    /// a game joining through the tunnel tries first. Empty: found by itself (`server::direct`);
    /// `off`: none told.
    pub public_address: String,
    pub radius: i32,
    pub icon: Vec<u8>,
    /// Players who say `/admin <password>` in the chat administer the server (empty: nobody).
    pub admin_password: String,
    /// The same with this password gives the moderator's role: the players and the chat,
    /// not the world (empty: none; one equal to `admin_password` is the admin's).
    pub moderator_password: String,
    /// The web panel with this password gives the dispatcher's role: duties and messages only
    /// (empty: none).
    pub dispatcher_password: String,
    /// Whether ordinary players may teleport their own bus via F4, minimap and entrypoints.
    /// Admins and moderators may always request self-teleports on a dedicated server.
    pub allow_player_teleport: bool,
    /// Who may reach the web panel and its API (`admin_web`: `local`, `remote`, `off`).
    pub admin_web: omsi_admin::WebMode,
    /// Pages of these origins may act besides the server's own (`admin_web_origins`).
    pub admin_web_origins: Vec<String>,
    /// The proxies whose word about a request's source and scheme is believed
    /// (`admin_trusted_proxies`; this machine by default).
    pub admin_forwarding_proxies: Vec<std::net::IpAddr>,
    /// The header in which they name the client (`admin_proxy_header`; the last
    /// `X-Forwarded-For` by default).
    pub admin_proxy_header: omsi_admin::ProxyHeader,
    /// Players through Cloudflare's proxy and a proxy of this machine are told by
    /// `CF-Connecting-IP` (`gateway_proxy_header = cf-connecting-ip`), not the last
    /// `X-Forwarded-For`.
    pub gateway_cf_connecting_ip: bool,
    /// How fast the server's clock runs (1 real time).
    pub time_speed: f64,
    /// The clock follows the server machine's real date and time (the speed and the
    /// administration's clock are ignored then).
    pub real_time: bool,
    /// The weather follows an airport's METAR report, downloaded here; the players are told its
    /// values and need no sync of their own.
    pub metar_sync: bool,
    /// The airport of that report (ICAO; empty: the one nearest the map).
    pub metar_station: String,
    /// Only these buses may be driven on the server (vehicle files, empty: every bus the
    /// server has installed).
    pub vehicles: Vec<String>,
    /// Plugins of the openOMSI plugin catalog the server suggests to its players (catalog
    /// ids). Only named: the players' launchers install them from the catalog if the player
    /// chooses to, and the server never sends any code.
    pub plugins: Vec<String>,
    /// `GET /players` on the web port tells who drives what and where (for a web map).
    pub share_positions: bool,
    /// `GET /buses` on the web port tells where the AI timetable buses are (for a web map).
    pub share_ai: bool,
    /// A player whose bus the server lacks sends it, and the server passes it on to the
    /// others (`mods::upload`).
    pub accept_uploads: bool,
    /// Days a bus players sent is kept when nobody uses it (`mods::vehicles::collect`).
    pub uploads_keep_days: u64,
    /// How many of the buses players sent stand parked in the world, for any player to take
    /// (`parked`; 0: none).
    pub parked_buses: usize,
    /// The map (and what it uses) goes to players who join without it (`mods`); off,
    /// they install it themselves - the server's line is kept for the players' buses. A
    /// `server.cfg` without the key shares it, as servers did before the key came; the new
    /// file (`DEFAULT_CFG`) says 0.
    pub share_maps: bool,
    /// The AI traffic's vehicles go to players who do not have them, one after the other
    /// while they drive (`mods::ai_cars`), also when the map does not. Off unless the server
    /// says so: a player then sees green boxes for the cars they lack.
    pub share_ai_cars: bool,
    /// Voice chat of the players: on or off, the session-wide radio, how far a player is
    /// heard (`voice`, `voice_radio`, `voice_range`).
    pub voice: omsi_net::VoicePolicy,
    /// The server is listed in the public server list (`public_list`): name, icon, map, players.
    pub public_server: bool,
    /// The public list's address (`public_list_url`; empty: openOMSI's own).
    pub public_list_url: String,
    /// The owner's ban list (`owner_bans`; None: `~/.openomsi/bans-owner.json`).
    pub owner_bans: Option<std::path::PathBuf>,
    /// A player whose game sends no hardware identifier is turned away.
    pub require_hardware_id: bool,
    /// The AI drives on through a parked car standing in its lane (`ai_drive_through_parked
    /// = 1`), as Omsi.exe's traffic does; by default it stops behind it and goes round it when
    /// it can (on maps whose parked cars stand in the lane with no way round, that froze the
    /// traffic).
    pub ai_drive_through_parked: bool,
    /// The players' internet addresses go into the log whole (`log_addresses`); off, a
    /// public one keeps only its network (`203.0.113.x`).
    pub log_addresses: bool,
    /// Where `server.cfg` is (its folder keeps the session's ban list).
    pub dir: std::path::PathBuf,
}

pub const DEFAULT_CFG: &str = "\
# openOMSI dedicated server
# (key = value; lines starting with # are comments)

# shown in the players' server list and when they join
name = openOMSI server
motd = Welcome! Drive safely.

# the map (relative to the OMSI 2 folder), the start date (YYYY-MM-DD, empty: today),
# the time of day and the weather (a .owt of the OMSI 2 folder, empty: the map's default,
# cycle: one after another through the day, as the month allows)
map = maps/Berlin-Spandau/global.cfg
date =
time = 08:00
weather =

# the shared world: random traffic (cars), timetable buses, waiting passengers
traffic = 30
timetable = 1
passengers = 1
# the AI stops behind a parked car standing in its lane and goes round it when it can (0);
# 1 = it drives on through it, as OMSI 2's does - for maps where a parked car stands in the
# lane with no way round and holds the traffic for good
ai_drive_through_parked = 0

# how many people the map's stops and pavements get: a factor on the map's own demand for
# the time of day (1 = as the map says, 0.5 = half, 2 = twice; 0 to 3). 0 brings no new
# people but keeps the passengers on (passengers = 0 switches them off). Not the AI traffic.
# The admins can change it while the server runs; the people already there stay
passenger_density = 1

# the AI limits, as the game's options have them; left empty, the machine's settings.cfg
# says. They are for the whole server, not for each player: with players all over the map,
# raise them with the players (and the machine's CPU).
# ai_unsched_factor: the random traffic, percent of the map's density (100 = as the map
#   says, 25 = a quarter, 300 at most)
# ai_max_scheduled: timetable vehicles on the road at once (0 = no limit)
# ai_max_parked: parked cars in the loaded tiles (0 = every space, -1 = none at all)
# ai_max_humans: people at once, waiting, walking and riding (1 to 4096; 200 by default)
ai_unsched_factor =
ai_max_scheduled =
ai_max_parked =
ai_max_humans =

# Optional multiplayer RP road-speed governor, 0 = off (default), or 60/75/80.
speed_limit_kmh = 0

# UDP port of the session, TCP port of the web gateway (status, icon, WebSocket players)
port = 27015
web_port = 27025
max_players = 16

# A player whose ping stays above max_ping (in ms, 100 to 5000; 0 = nobody is sent away) for
# max_ping_secs seconds (5 to 600) is warned halfway and then sent away; they may come back.
max_ping = 0
max_ping_secs = 20

# start a free Cloudflare quick tunnel (needs cloudflared) and print its https address
tunnel = 1
# 1 = the public address is on openOMSI's own relay instead (docs/RELAY.md): it carries the
# game's UDP datagrams, so a lost one does not hold up the others as in the quick tunnel. It
# stands in Spain: far from there the quick tunnel may be the shorter way. Its places and its
# monthly traffic are limited; when it takes no session the quick tunnel is used. Needs
# tunnel = 1. 0 = off, or host:port of a relay of your own that you trust
relay = 0
# the address players reach this server's web port at without the tunnel: a game joining
# through the tunnel tries it first, as a quick tunnel breaks its connections now and then.
# Empty: found by itself - this machine's internet address when it has one, else the one the
# internet sees if the server reaches itself there (not behind a carrier's NAT, CGNAT).
# Or an address of your own (1.2.3.4:27025, a name), or off: told to nobody. It is told to
# whoever asks the server's status, as the join code tells it already
public_address =

# how many tiles round the map's first entry point are kept loaded (0: all of them)
radius = 0

# players who say \"/admin <password>\" in the chat get the Administration menu (Esc):
# send players away, bring them, the clock, its speed, the weather, the traffic and the
# passengers. The password needs at least 12 characters; empty: nobody
admin_password =
# the same with this password: a moderator, who sees the players and sends them away, talks
# to them, but leaves the clock, the weather, the traffic, the passengers and bringing
# players to their bus alone
# (at least 12 characters; empty: no moderators)
moderator_password =
# the web panel (admin_web) with this password: a dispatcher, who sees the players, gives them
# duties and talks to them, and nothing else. Not for the game's chat
# (at least 12 characters; empty: no dispatchers)
dispatcher_password =

# Allow ordinary players to teleport their OWN bus (F4, minimap, entrypoints).
# 0 = only authenticated moderators/admins; 1 = everyone. Never moves another player.
allow_player_teleport = 0

# the web panel (http://127.0.0.1:<web_port>/admin/) and its API: local = from this machine
# only (not through the tunnel or a proxy); remote = also over HTTPS through the proxies in
# admin_trusted_proxies (this machine by default: with tunnel = 1 that is the public tunnel -
# then the passwords alone guard it); off = none. admin_web_origins: other https:// sites
# whose pages may use it, separated by ;
admin_web = local
admin_web_origins =
admin_trusted_proxies =
# the header in which those proxies name the client: x-forwarded-for (its last address: Caddy,
# nginx, Cloudflare), x-real-ip or cf-connecting-ip - only that one is believed
admin_proxy_header = x-forwarded-for
# the same for the players who come by WebSocket through a proxy of this machine:
# x-forwarded-for, or cf-connecting-ip with Cloudflare's proxy (the orange cloud) in front
gateway_proxy_header = x-forwarded-for

# how fast the clock runs (1 = real time, 2 = twice as fast, up to 30)
time_speed = 1

# the clock follows this machine's real date and time (1 = on; the time and date above are
# then only for the very first moment, and time_speed and the admin's clock are ignored)
real_time = 0

# the weather follows the real METAR report of an airport (1 = on; the weather above is then
# only for the first moment, and the admins cannot change it). The server downloads the report
# every ten minutes and tells the players its values, so they need no METAR sync of their own.
# metar_station is the airport's ICAO code, e.g. EDDB (empty: the one nearest the map)
metar_sync = 0
metar_station =

# the buses players may drive, separated by ; (vehicle files such as
# Vehicles/MAN_SD200/MAN_SD77.bus; empty: every bus installed on the server). The players'
# vehicle menu offers only these, and a player who drives another bus is sent away
vehicles =

# plugins of the openOMSI plugin catalog this server suggests, by their catalog ids,
# separated by ; (e.g. speed-warning). Players see them before they join and may install
# them from the catalog; nobody has to, and the server never sends any plugin code itself
plugins =

# tell anyone who asks the web port (GET /players) the players' names, buses, lines and
# positions - for a live map of the server on a website; tell your players when it is on
share_positions = 0
# also tell the web port (GET /buses) where the AI timetable buses are, with their line,
# tour, trip and destination; no player data is added by this
share_ai = 0

# a player whose bus this server does not have sends it the files that bus uses (the variant
# and paint driven, its sounds and fonts, not the whole pack), unless they turned Share my
# bus off; the server keeps them (in ~/.openomsi/lan-store, also after a restart) and passes
# them on to every other player, so nobody sees a stand-in. The files travel encrypted and
# are kept sealed, but the key is on this machine: the operator can read them. A bus with
# protected (payware) models, or whose author put a noshare file in its folder, is never sent
# nor kept; one kept before is removed at the start. With it on and vehicles empty, the
# players may choose any bus. 1 = on, 0 = off
accept_uploads = 1
# days a bus players sent is kept when nobody drives it; when the disk runs short, the buses
# nobody drives now go first, the least lately used first (no bus is refused for its size)
uploads_keep_days = 30
# the buses players sent stand in the world when nobody drives them, where their last driver
# left them (also after a restart), and any player who walks up to one takes it with the key
# that takes a seat: up to this many of them, one of each bus (0 = none, 536 at most; a
# game is told the ones near its player, so they cost nothing where nobody is). Needs
# accept_uploads = 1. Players on a release before this one see them as other players' parked
# buses (a driver at the wheel, counted among the players) and cannot take them
parked_buses = 0
# a player who joins without the server's map gets it from the server (the map and the
# objects, splines and vehicles it uses - gigabytes for a big map). Off: players install the
# map themselves and are told which one is missing; the server's bandwidth goes to the
# players' buses. 1 = on, 0 = off
share_maps = 0
# a player who lacks a car, bus or truck of the AI traffic gets that vehicle from the server
# while they drive, also with share_maps = 0 (never a protected one, nor one whose author
# keeps it back). Off: they see a green box in its place. 1 = on, 0 = off
share_ai_cars = 0

# voice chat: players who switched it on in their settings talk with a key held, nearby (heard
# within voice_range metres, quieter with the distance) or on the radio (the whole session).
# The server only passes the audio on; it records and decodes nothing. voice (1/0) switches it
# all off, voice_radio (1/0) the session-wide channel, voice_range is how far the nearby
# channel carries (5 to 1000 m). The keys of the earlier voice chat
# (voice_server_uid, voice_channel, voice_channel_password) do nothing any more
voice = 1
voice_radio = 1
voice_range = 75

# list this server in the public server list that the launcher and the game show (name, icon,
# map, players, the message of the day). Your name, message and icon are checked first by the
# same filters the players' games use: what they flag is refused (the log says why) or, for
# the icon, replaced by the default one. 0 = private (the default), 1 = public
public_server = 0

# bans by the player's machine (not by name): the session's own list is bans.json beside this
# file. owner_bans is the list of ALL your sessions - the admin's \"ban in all my sessions\"
# goes there: empty = ~/.openomsi/bans-owner.json (every game and server you run from this
# account reads it); give a file to share one list between servers (a synced folder).
# require_hardware_id = 1 turns away players whose game does not send the machine identifier
# (older games, or players who switched it off)
owner_bans =
require_hardware_id = 0

# What this server keeps and passes on about its players - tell them, e.g. in the motd:
# - server.log (beside this file, written by run-server and start.sh): who joined and left
#   and their names, the chat (every message), the admins' actions and errors. Their
#   internet addresses keep only their network (203.0.113.x) unless log_addresses = 1
#   (whole: for an abuse report); the local network's addresses are written whole.
# - log_keep: how many earlier server.log files are kept (server.1.log the newest); a new
#   one is begun at every start and when it passes log_max_mb (0: no size limit). log_keep
#   = 0 keeps none.
# - admin-audit.log: logins, refused passwords and the admins' and moderators' actions.
#   Web logins and refused passwords include their whole source addresses, regardless of
#   log_addresses. Rotated at 1 MB, keeping .1 and .2 (about 3 MB total).
# - bans.json and the owner_bans list: the banned players' machine identifiers.
# - with public_server = 1 the public list gets the name, icon, map, players and motd;
#   with share_positions = 1 anyone who asks the web port sees names, buses and positions;
#   voice is passed on, never recorded; the players' buses are kept uploads_keep_days.
log_addresses = 0
log_keep = 5
log_max_mb = 20
";

impl ServerCfg {
    /// The players' buses and the map as this config says (`mods`): whether the server takes
    /// its players' buses, how long it keeps the ones nobody drives, and whether it passes
    /// the map on to players who join without it.
    pub fn apply_to_mods(&self) {
        crate::mods::upload::accept(self.accept_uploads);
        crate::mods::vehicles::keep_for_days(self.uploads_keep_days);
        crate::parked::allow(if self.accept_uploads {
            self.parked_buses
        } else {
            0
        });
        crate::mods::share_maps(self.share_maps);
        crate::mods::ai_cars::share_ai_cars(self.share_ai_cars);
    }

    /// The ping above which a player is sent away, if any is.
    pub fn ping_limit(&self) -> Option<omsi_net::ping::PingLimit> {
        (self.max_ping > 0).then_some(omsi_net::ping::PingLimit {
            ms: self.max_ping,
            after: self.max_ping_secs,
        })
    }

    /// `traffic_max`: the most AI vehicles the game allows (`traffic` is capped there).
    pub fn load(path: &Path, traffic_max: usize) -> Result<ServerCfg> {
        if std::fs::metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            std::fs::write(path, DEFAULT_CFG)
                .with_context(|| format!("writing {}", path.display()))?;
            log::info!(
                "server: {} did not exist; written with the defaults",
                path.display()
            );
        }
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut kv: std::collections::HashMap<String, String> = Default::default();
        for line in text.lines() {
            let l = line.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = l.split_once('=') {
                kv.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let get = |k: &str, d: &str| {
            kv.get(k)
                .cloned()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| d.to_string())
        };
        let flag = |k: &str, d: bool| {
            kv.get(k)
                .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
                .unwrap_or(d)
        };
        let num = |k: &str, d: i64| kv.get(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(d);
        let dir = path.parent().unwrap_or(Path::new("."));
        let icon = std::fs::read(dir.join("server-icon.png"))
            .ok()
            .filter(|b| b.starts_with(b"\x89PNG") && b.len() < 256 * 1024)
            .unwrap_or_default();
        let mut cfg = ServerCfg {
            name: get("name", "openOMSI server"),
            motd: get("motd", ""),
            map: get("map", "maps/Berlin-Spandau/global.cfg"),
            date: kv.get("date").cloned().filter(|v| !v.is_empty()),
            time: get("time", "08:00"),
            weather: kv.get("weather").cloned().filter(|v| !v.is_empty()),
            traffic: (num("traffic", 30).max(0) as usize).min(traffic_max),
            timetable: flag("timetable", true),
            passengers: flag("passengers", true),
            passenger_density: kv.get("passenger_density").filter(|v| !v.is_empty()).and_then(|v| {
                passenger_density(v).map_err(|e| log::warn!("server.cfg: passenger_density = {v}: {e}; the machine's own passengers setting is used")).ok()
            }),
            ai_limits: AiLimits::parse(&kv),
            speed_limit_kmh: parse_speed_limit(kv.get("speed_limit_kmh").map(String::as_str)),
            port: num("port", 27015).clamp(1, 65535) as u16,
            web_port: num("web_port", 27025).clamp(1, 65535) as u16,
            max_players: num("max_players", 16).clamp(1, 64) as usize,
            max_ping: match num("max_ping", 0) {
                0 => 0,
                ms => ms.clamp(100, 5000) as u32,
            },
            max_ping_secs: num("max_ping_secs", 20).clamp(5, 600) as u32,
            tunnel: flag("tunnel", true),
            relay: relay(kv.get("relay").map(String::as_str).unwrap_or_default()),
            public_address: kv.get("public_address").map(|v| v.trim().trim_start_matches("http://").trim_end_matches('/').to_string()).map(|v| {
                let ok = v.is_empty() || v.eq_ignore_ascii_case("off") || (v.len() <= 200 && omsi_net::ws::http_base(&format!("http://{v}")).is_some());
                if ok { if v.eq_ignore_ascii_case("off") { "off".into() } else { v } } else {
                    log::warn!("server.cfg: public_address = {v} is not an address (host:port); it is found by itself");
                    String::new()
                }
            }).unwrap_or_default(),
            radius: num("radius", 0) as i32,
            icon,
            admin_password: admin_password(kv.get("admin_password").cloned().unwrap_or_default()),
            moderator_password: checked_password(kv.get("moderator_password").cloned().unwrap_or_default(), "moderator_password"),
            dispatcher_password: checked_password(kv.get("dispatcher_password").cloned().unwrap_or_default(), "dispatcher_password"),
            allow_player_teleport: flag("allow_player_teleport", false),
            admin_web: web_mode(kv.get("admin_web").map(String::as_str)),
            admin_web_origins: kv.get("admin_web_origins").map(|v| v.split(';').map(|o| o.trim().trim_end_matches('/').to_string()).filter(|o| o.starts_with("https://") || o.starts_with("http://")).collect()).unwrap_or_default(),
            admin_forwarding_proxies: forwarding_proxies(kv.get("admin_trusted_proxies").map(String::as_str).unwrap_or("")),
            admin_proxy_header: proxy_header(kv.get("admin_proxy_header").map(String::as_str).unwrap_or("")),
            gateway_cf_connecting_ip: kv.get("gateway_proxy_header").is_some_and(|v| v.trim().eq_ignore_ascii_case("cf-connecting-ip")),
            time_speed: kv.get("time_speed").and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(1.0).clamp(1.0, 30.0),
            real_time: flag("real_time", false),
            metar_sync: flag("metar_sync", false),
            metar_station: kv.get("metar_station").map(|v| v.chars().filter(|c| c.is_ascii_alphabetic()).take(4).collect::<String>().to_ascii_uppercase()).unwrap_or_default(),
            vehicles: parse_vehicles(kv.get("vehicles").map(String::as_str).unwrap_or_default()),
            plugins: parse_plugins(kv.get("plugins").map(String::as_str).unwrap_or_default()),
            share_positions: flag("share_positions", false),
            share_ai: flag("share_ai", false),
            accept_uploads: flag("accept_uploads", true),
            uploads_keep_days: num("uploads_keep_days", 30).clamp(1, 3650) as u64,
            parked_buses: num("parked_buses", 0).clamp(0, 536) as usize,
            share_maps: flag("share_maps", true),
            share_ai_cars: flag("share_ai_cars", false),
            voice: voice_policy(&kv),
            public_server: flag("public_server", false),
            public_list_url: kv.get("public_list_url").cloned().unwrap_or_default(),
            owner_bans: kv.get("owner_bans").filter(|v| !v.is_empty()).map(std::path::PathBuf::from),
            require_hardware_id: flag("require_hardware_id", false),
            ai_drive_through_parked: flag("ai_drive_through_parked", false),
            log_addresses: flag("log_addresses", false),
            dir: dir.to_path_buf(),
        };
        cfg.admin_web = web_admin_reach(&cfg);
        Ok(cfg)
    }
}

/// `relay`: openOMSI's own for 1, `host:port` as it is; anything else is none.
fn relay(value: &str) -> Option<String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "0" | "false" | "no" | "off" => None,
        "1" | "true" | "yes" | "on" => Some(omsi_net::tunnel::RELAY.into()),
        v if v.rsplit_once(':').is_some_and(|(host, port)| {
            !host.is_empty()
                && !host.contains([':', '/', '@', ' '])
                && port.parse::<u16>().is_ok_and(|p| p != 0)
        }) =>
        {
            Some(v.into())
        }
        v => {
            log::warn!("server.cfg: relay = {v} is not 0, 1 or host:port; no relay is used");
            None
        }
    }
}

/// The only supported RP presets; invalid configuration is safely disabled.
pub fn parse_speed_limit(value: Option<&str>) -> u32 {
    match value.unwrap_or("0").trim().parse::<u32>() {
        Ok(v @ (0 | 60 | 75 | 80)) => v,
        _ => {
            log::warn!("server.cfg: speed_limit_kmh must be 0, 60, 75 or 80; limiter is disabled");
            0
        }
    }
}

/// Published by the dedicated host to clients; not a preference clients may set.
static SERVER_SPEED_LIMIT_KMH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_server_speed_limit_kmh(value: u32) {
    SERVER_SPEED_LIMIT_KMH.store(value, std::sync::atomic::Ordering::Relaxed);
}

pub fn server_speed_limit_kmh() -> u32 {
    SERVER_SPEED_LIMIT_KMH.load(std::sync::atomic::Ordering::Relaxed)
}

/// `admin_web = remote` puts the login on the internet: its passwords need
/// `REMOTE_MIN_PASSWORD` characters, or the panel stays on this machine (and the log says so).
/// Only the mode comes back: the configuration itself never passes through here, so the
/// log lines about the server do not count as holding its passwords (CodeQL's
/// `rust/cleartext-logging` took every one of them for a password written to the log).
fn web_admin_reach(cfg: &ServerCfg) -> omsi_admin::WebMode {
    let short = |p: &str| !p.is_empty() && p.chars().count() < crate::admin::REMOTE_MIN_PASSWORD;
    if cfg.admin_web == omsi_admin::WebMode::Remote
        && (short(&cfg.admin_password)
            || short(&cfg.moderator_password)
            || short(&cfg.dispatcher_password))
    {
        log::warn!(
            "server.cfg: admin_web = remote needs passwords of {} characters at least: the web administration stays on this machine (local)",
            crate::admin::REMOTE_MIN_PASSWORD
        );
        return omsi_admin::WebMode::Local;
    }
    cfg.admin_web
}

/// (one check for `server.cfg` and the admins: `omsi_admin::passenger_density`)
pub use omsi_admin::{PASSENGER_DENSITY_MAX, passenger_density};

/// The installed maps as server.cfg names them (`maps/<folder>/global.cfg`), sorted.
pub fn installed_maps() -> Vec<String> {
    let mut maps: Vec<String> = omsi_cfg::read_dir_merged("maps")
        .into_iter()
        .filter(|d| omsi_cfg::vfs::exists(&d.join("global.cfg")))
        .filter_map(|d| {
            d.file_name()
                .map(|n| format!("maps/{}/global.cfg", n.to_string_lossy()))
        })
        .collect();
    maps.sort_by_key(|m| m.to_lowercase());
    maps
}

/// The voice chat keys. A file from before the built-in voice chat names an outside voice
/// server (`voice_channel` and the like): that is gone, and the log says so.
fn voice_policy(kv: &std::collections::HashMap<String, String>) -> omsi_net::VoicePolicy {
    let flag = |k: &str, d: bool| {
        kv.get(k)
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(d)
    };
    if [
        "voice_server_uid",
        "voice_channel",
        "voice_channel_password",
    ]
    .iter()
    .any(|k| kv.get(*k).is_some_and(|v| !v.is_empty()))
    {
        log::info!(
            "server.cfg: voice_server_uid, voice_channel and voice_channel_password are ignored: voice chat is built in now (voice, voice_radio, voice_range)"
        );
    }
    let range = kv
        .get("voice_range")
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(omsi_net::voice_net::DEFAULT_RANGE);
    omsi_net::VoicePolicy {
        enabled: flag("voice", false),
        radio: flag("voice_radio", false),
        range: 0.0,
    }
    .with_range(range)
}

/// `admin_web`: none (a `server.cfg` from before the web panel) or a wrong word is off - an
/// update opens no door the operator did not ask for; a new server's file says `local`.
fn web_mode(v: Option<&str>) -> omsi_admin::WebMode {
    let Some(v) = v else {
        return omsi_admin::WebMode::Off;
    };
    omsi_admin::WebMode::parse(v).unwrap_or_else(|| {
        log::warn!("server.cfg: admin_web = {v} is not local, remote or off: off");
        omsi_admin::WebMode::Off
    })
}

/// `admin_proxy_header`: a wrong word is the default (the last `X-Forwarded-For`).
fn proxy_header(v: &str) -> omsi_admin::ProxyHeader {
    omsi_admin::ProxyHeader::parse(v).unwrap_or_else(|| {
        log::warn!("server.cfg: admin_proxy_header = {v} is not x-forwarded-for, x-real-ip or cf-connecting-ip: x-forwarded-for");
        omsi_admin::ProxyHeader::ForwardedFor
    })
}

/// `admin_trusted_proxies`: addresses separated by `;` (empty: this machine).
fn forwarding_proxies(v: &str) -> Vec<std::net::IpAddr> {
    let list: Vec<std::net::IpAddr> = v
        .split(';')
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .filter_map(|a| {
            a.parse()
                .map_err(|_| {
                    log::warn!(
                        "server.cfg: admin_trusted_proxies: '{a}' is not an address: left out"
                    )
                })
                .ok()
        })
        .collect();
    if list.is_empty() {
        omsi_admin::WebCfg::default().forwarding_proxies
    } else {
        list
    }
}

fn admin_password(password: String) -> String {
    checked_password(password, "admin_password")
}

/// A password of `server.cfg` (`key`), or none when it is too short (and the log says so).
fn checked_password(password: String, key: &str) -> String {
    if !password.is_empty() && password.chars().count() < crate::admin::MIN_PASSWORD {
        log::warn!(
            "server.cfg: {key} has fewer than {} characters: it lets nobody in until it is longer",
            crate::admin::MIN_PASSWORD
        );
        return String::new();
    }
    password
}

/// The buses a dedicated server allows (`vehicles`; empty: every bus it has).
pub static SERVER_VEHICLES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// The AI limits a server sets for itself (`server.cfg`), over its machine's `settings.cfg`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AiLimits {
    /// The random traffic, percent of the map's density (0 to 300).
    pub unsched_factor: Option<f32>,
    /// Timetable vehicles on the road at once (0 = no limit).
    pub max_scheduled: Option<u32>,
    /// Parked cars in the loaded tiles (0 = every space, -1 = none).
    pub max_parked: Option<i32>,
    /// People at once (1 to 4096).
    pub max_humans: Option<u32>,
}

impl AiLimits {
    fn parse(kv: &std::collections::HashMap<String, String>) -> AiLimits {
        fn read<T: std::str::FromStr + PartialOrd + std::fmt::Display + Copy>(
            kv: &std::collections::HashMap<String, String>,
            key: &str,
            lo: T,
            hi: T,
        ) -> Option<T> {
            let v = kv
                .get(key)
                .map(|v| v.trim().trim_end_matches('%'))
                .filter(|v| !v.is_empty())?;
            match v.parse::<T>() {
                Ok(x) if x >= lo && x <= hi => Some(x),
                _ => {
                    log::warn!(
                        "server.cfg: {key} = {v} is not a number from {lo} to {hi}; the machine's settings.cfg says"
                    );
                    None
                }
            }
        }
        AiLimits {
            unsched_factor: read(kv, "ai_unsched_factor", 0.0f32, 300.0),
            max_scheduled: read(kv, "ai_max_scheduled", 0u32, 4096),
            max_parked: read(kv, "ai_max_parked", -1i32, 100_000),
            max_humans: read(kv, "ai_max_humans", 1u32, 4096),
        }
    }

    /// The lines of `settings.cfg` they stand for (empty: none set).
    pub fn settings_lines(&self) -> String {
        let mut s = String::new();
        if let Some(v) = self.unsched_factor {
            s.push_str(&format!("ai_unsched_factor={v}\n"));
        }
        if let Some(v) = self.max_scheduled {
            s.push_str(&format!("ai_max_scheduled={v}\n"));
        }
        if let Some(v) = self.max_parked {
            s.push_str(&format!("ai_max_parked={v}\n"));
        }
        if let Some(v) = self.max_humans {
            s.push_str(&format!("ai_max_humans={v}\n"));
        }
        s
    }
}

/// The buses of a list as it is written in `server.cfg` (`;`), on the command line (`,`) or in a
/// duty file (a new line a bus, #1464): bus files such as `Vehicles/MAN_SD200/MAN_SD77.bus`,
/// written with backslashes or slashes, each one once and in the order given. A bus is named
/// either as its file or as its folder (`Vehicles/MAN_SD200`, `MAN_SD200`): `allows` takes both.
/// The catalog ids of `plugins =`: lower-case letters, digits, `.`, `_` and `-`, at most 64
/// characters each and 16 in all (anything else is left out).
pub fn parse_plugins(text: &str) -> Vec<String> {
    omsi_net::ws::clean_plugin_ids(text.split([';', ',', '\n']))
}

pub fn parse_vehicles(text: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for part in text.split([';', ',', '\n']) {
        let bus = part.trim().replace('\\', "/");
        let bus = bus.trim_end_matches('/');
        if bus.is_empty() {
            continue;
        }
        // (one spelling of a bus is enough: the second one adds nothing)
        if !list.iter().any(|b| b.eq_ignore_ascii_case(bus)) {
            list.push(bus.to_string());
        }
    }
    list
}

/// Whether a `vehicles` list allows the bus `file` (an empty list: every bus). A player's
/// game may name it with a folder before it (`D:/OMSI 2/Vehicles/…/….bus`), and a list may
/// name the bus's folder instead of its file (`Vehicles/MAN_SD200`, `MAN_SD200`: every bus in
/// it, #1464).
pub fn allows(list: &[String], file: &str) -> bool {
    if list.is_empty() {
        return true;
    }
    let norm = |s: &str| s.trim().replace('\\', "/").to_ascii_lowercase();
    let f = norm(file);
    let folder = f.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    list.iter().any(|v| {
        let v = norm(v);
        f == v
            || f.ends_with(&format!("/{v}"))
            // (a folder: the bus in it, not one further down)
            || (!v.ends_with(".bus") && (folder == v || folder.ends_with(&format!("/{v}"))))
    })
}

/// A session's `vehicles` list holds: a player who drives another bus (put down in the game's
/// own vehicle menu, which a game before this one did not limit to the list, #1183) is sent
/// away and told which buses the session has. It may join again with one of them.
///
/// The list of a dedicated server is its `server.cfg`'s; the list of a session a player hosts
/// is its `--session-buses` (#1464), and the host calls [`enforce_vehicles_with`] with it.
pub fn enforce_vehicles(lan: &mut omsi_net::LanSession) {
    if let Some(list) = SERVER_VEHICLES.get() {
        enforce_vehicles_with(lan, list);
    }
}

/// [`enforce_vehicles`] with the list to hold to: a session that sets its buses itself (#1464).
pub fn enforce_vehicles_with(lan: &mut omsi_net::LanSession, list: &[String]) {
    if list.is_empty() {
        return;
    }
    let out: Vec<(u32, String)> = lan
        .peers()
        .filter(|p| p.has_info && !p.pose.bus.is_empty() && !allows(list, &p.pose.bus))
        .map(|p| (p.pose.id, p.pose.bus.clone()))
        .collect();
    for (id, bus) in out {
        log::warn!(
            "session: player {id} drives {bus}, which the vehicles list does not allow: sent away"
        );
        let names: Vec<&str> = list
            .iter()
            .map(|v| v.rsplit('/').next().unwrap_or(v))
            .collect();
        lan.kick(
            id,
            &format!("only these buses can be driven here ({})", names.join(", ")),
            false,
        );
    }
}

/// A player for `GET /players`: on foot - a walker in its state - where it walks, or with the
/// bus it sits in (`Walker::aboard`; the walker's own point lags behind that bus); otherwise
/// with the bus it drives. The walker comes first: a player who got out keeps its vehicle, so
/// such a state carries `FLAG_VEHICLE` (the parked bus) and the walker. `None`: no place known.
pub fn player_info<'a>(
    q: &omsi_net::Pose,
    pose_of: impl Fn(u32) -> Option<&'a omsi_net::Pose>,
) -> Option<omsi_net::ws::PlayerInfo> {
    let driving = q.walker.is_none() && q.has_vehicle();
    let (x, y, heading, speed_kmh, aboard) = match q.walker {
        Some(w) => match w
            .aboard
            .and_then(|a| pose_of(a.owner))
            .filter(|b| b.has_vehicle())
        {
            Some(b) => (b.x, b.y, b.heading, b.speed_kmh, Some(b.id)),
            // (a walker's speed is in m/s)
            None => (w.x, w.y, w.heading, w.speed * 3.6, None),
        },
        None if driving => (q.x, q.y, q.heading, q.speed_kmh, None),
        None => return None,
    };
    Some(omsi_net::ws::PlayerInfo {
        id: q.id,
        name: q.name.clone(),
        // (what a player on foot last drove is not what it drives)
        bus: if driving {
            q.bus.clone()
        } else {
            String::new()
        },
        line: if driving {
            q.line.clone()
        } else {
            String::new()
        },
        destination: if driving {
            q.destination.clone()
        } else {
            String::new()
        },
        tour: q.tour.clone(),
        paint: if driving {
            q.paint.clone()
        } else {
            String::new()
        },
        parked: omsi_net::is_parked(q.id),
        x,
        y,
        heading,
        speed_kmh,
        on_foot: !driving,
        aboard,
        lat_lon: omsi_map::world_to_lat_lon(x, y),
    })
}

#[cfg(test)]
mod passenger_density_tests {
    use super::ServerCfg;

    fn load(text: &str) -> ServerCfg {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("omsi-pax-cfg-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.cfg");
        std::fs::write(&path, text).unwrap();
        let cfg = ServerCfg::load(&path, 120).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        cfg
    }

    /// An old server.cfg (no key) keeps what it had: the machine's own setting; `passengers`
    /// stays the switch it was (`passengers = 50` is not fifty passengers).
    #[test]
    fn old_and_new_files_are_read() {
        let old = load("passengers = 1\n");
        assert!(old.passengers);
        assert_eq!(old.passenger_density, None);
        let new = load("passengers = 1\npassenger_density = 2.5\n");
        assert_eq!(new.passenger_density, Some(2.5));
        let off = load("passengers = 0\npassenger_density = 0\n");
        assert!(!off.passengers);
        assert_eq!(off.passenger_density, Some(0.0));
        // a wrong value: as if it were not there (and said in the log)
        for bad in ["-1", "10", "lots", "NaN"] {
            assert_eq!(
                load(&format!("passenger_density = {bad}\n")).passenger_density,
                None,
                "{bad}"
            );
        }
        // the old trap: a number for the switch is not a density, and not on
        assert!(!load("passengers = 50\n").passengers);
    }

    /// Sharing the AI buses is a separate opt-in: off in an old file and in a new one.
    #[test]
    fn sharing_ai_positions_is_off_by_default() {
        assert!(!load("").share_ai);
        assert!(!load(super::DEFAULT_CFG).share_ai);
        assert!(load("share_ai = 1\n").share_ai);
        assert!(!load("share_ai = 50\n").share_ai);
    }

    /// The AI limits of the game's options, set for the server: left empty, the machine's
    /// settings.cfg says; out of range, the same (with a warning); set, they go over it as
    /// settings.cfg lines.
    #[test]
    fn the_ai_limits_are_the_servers_own_when_set() {
        assert_eq!(
            load(super::DEFAULT_CFG).ai_limits,
            super::AiLimits::default(),
            "the default file leaves them to settings.cfg"
        );
        assert_eq!(load(super::DEFAULT_CFG).ai_limits.settings_lines(), "");
        let set = load("ai_unsched_factor = 25%\nai_max_scheduled = 256\nai_max_parked = -1\nai_max_humans = 720\n").ai_limits;
        assert_eq!(
            set,
            super::AiLimits {
                unsched_factor: Some(25.0),
                max_scheduled: Some(256),
                max_parked: Some(-1),
                max_humans: Some(720)
            }
        );
        assert_eq!(
            set.settings_lines(),
            "ai_unsched_factor=25\nai_max_scheduled=256\nai_max_parked=-1\nai_max_humans=720\n"
        );
        let bad = load("ai_unsched_factor = 400\nai_max_humans = 0\nai_max_parked = -2\nai_max_scheduled = many\n").ai_limits;
        assert_eq!(bad, super::AiLimits::default());
    }

    /// `public_address`: as it is written (`http://` and a last `/` aside), `off`, or empty
    /// (found by itself: the default, and what an address that is none falls back to).
    #[test]
    fn the_public_address_is_an_address_or_none() {
        assert_eq!(load(super::DEFAULT_CFG).public_address, "");
        assert_eq!(
            load("public_address = 203.0.113.7:27025\n").public_address,
            "203.0.113.7:27025"
        );
        assert_eq!(
            load("public_address = http://bus.example.org:27025/\n").public_address,
            "bus.example.org:27025"
        );
        assert_eq!(
            load("public_address = not an address\n").public_address,
            "",
            "found by itself"
        );
        assert_eq!(load("public_address = OFF\n").public_address, "off");
    }

    /// The relay is the operator's choice: off in an old file and in a new one.
    #[test]
    fn the_relay_is_off_until_the_server_asks_for_it() {
        assert_eq!(load("").relay, None);
        assert_eq!(load(super::DEFAULT_CFG).relay, None);
        assert_eq!(
            load("relay = 1\n").relay.as_deref(),
            Some(omsi_net::tunnel::RELAY)
        );
        assert_eq!(
            load("relay = Relay.example.org:27000\n").relay.as_deref(),
            Some("relay.example.org:27000")
        );
        for bad in [
            "off",
            "2",
            "example.org",
            "example.org:0",
            ":27000",
            "https://a:1",
        ] {
            assert_eq!(load(&format!("relay = {bad}\n")).relay, None, "{bad}");
        }
    }

    /// The file written for a new server says what it means, and is read back as 1.
    #[test]
    fn the_default_file_has_the_density() {
        let d = load(super::DEFAULT_CFG);
        assert_eq!(d.passenger_density, Some(1.0));
        assert!(d.passengers);
        // and keeps the web administration on this machine
        assert_eq!(d.admin_web, omsi_admin::WebMode::Local);
        assert_eq!(
            d.admin_forwarding_proxies,
            omsi_admin::WebCfg::default().forwarding_proxies
        );
        assert_eq!(d.admin_proxy_header, omsi_admin::ProxyHeader::ForwardedFor);
        // the players' addresses are cut in the log unless the owner asks for them whole
        assert!(!d.log_addresses);
        assert!(load("log_addresses = 1\n").log_addresses);
        // (the file says what the log keeps; the scripts read log_keep and log_max_mb)
        for key in [
            "log_addresses = 0",
            "log_keep = 5",
            "log_max_mb = 20",
            "the chat (every message)",
        ] {
            assert!(super::DEFAULT_CFG.contains(key), "{key}");
        }
    }

    /// The web administration's keys: a wrong word is never the open door.
    #[test]
    fn the_web_administration_keys() {
        // (a file from before the web panel: no panel after the update, until it says so)
        let old = load("admin_password = a long password\n");
        assert_eq!(old.admin_web, omsi_admin::WebMode::Off);
        assert_eq!(
            load("admin_web = lcoal\n").admin_web,
            omsi_admin::WebMode::Off
        );
        assert_eq!(
            load("admin_web = local\n").admin_web,
            omsi_admin::WebMode::Local
        );
        let r = load(
            "admin_web = remote\nadmin_web_origins = https://admin.example.org/; javascript:x; http://lan.example\nadmin_trusted_proxies = 10.0.0.1; nonsense; ::1\n",
        );
        assert_eq!(r.admin_web, omsi_admin::WebMode::Remote);
        assert_eq!(
            r.admin_web_origins,
            vec![
                "https://admin.example.org".to_string(),
                "http://lan.example".to_string()
            ]
        );
        assert_eq!(
            r.admin_forwarding_proxies,
            vec![
                "10.0.0.1".parse::<std::net::IpAddr>().unwrap(),
                "::1".parse().unwrap()
            ]
        );
        assert_eq!(
            load("admin_web = public\n").admin_web,
            omsi_admin::WebMode::Off
        );
        assert_eq!(
            load("admin_web = off\n").admin_web,
            omsi_admin::WebMode::Off
        );
        assert_eq!(
            load("admin_proxy_header = X-Real-IP\n").admin_proxy_header,
            omsi_admin::ProxyHeader::RealIp
        );
        assert_eq!(
            load("admin_proxy_header = cf-connecting-ip\n").admin_proxy_header,
            omsi_admin::ProxyHeader::CfConnectingIp
        );
        assert_eq!(
            load("admin_proxy_header = forwarded\n").admin_proxy_header,
            omsi_admin::ProxyHeader::ForwardedFor
        );
        assert!(!load("").gateway_cf_connecting_ip);
        assert!(load("gateway_proxy_header = CF-Connecting-IP\n").gateway_cf_connecting_ip);
        assert!(!load("gateway_proxy_header = x-forwarded-for\n").gateway_cf_connecting_ip);
        // remote with a password too short for the internet: the panel stays on this machine
        let short = load("admin_web = remote\nadmin_password = twelve chars\n");
        assert_eq!(
            (short.admin_password.as_str(), short.admin_web),
            ("twelve chars", omsi_admin::WebMode::Local)
        );
        let long = load(
            "admin_web = remote\nadmin_password = sixteen chars ok\nmoderator_password = and this one too\n",
        );
        assert_eq!(long.admin_web, omsi_admin::WebMode::Remote);
        let short_mod = load(
            "admin_web = remote\nadmin_password = sixteen chars ok\nmoderator_password = twelve chars\n",
        );
        assert_eq!(short_mod.admin_web, omsi_admin::WebMode::Local);
        let short_desk = load(
            "admin_web = remote\nadmin_password = sixteen chars ok\ndispatcher_password = twelve chars\n",
        );
        assert_eq!(
            (
                short_desk.dispatcher_password.as_str(),
                short_desk.admin_web
            ),
            ("twelve chars", omsi_admin::WebMode::Local)
        );
    }
}

#[cfg(test)]
mod vehicles_tests {
    use super::{admin_password, allows, parse_vehicles};

    #[test]
    fn a_short_admin_password_leaves_the_administration_off() {
        assert_eq!(admin_password("1234".into()), "");
        assert_eq!(admin_password(String::new()), "");
        // (12 at least: the game's login can be overheard and guessed offline)
        assert_eq!(admin_password("eight888".into()), "");
        assert_eq!(admin_password("twelve chars".into()), "twelve chars");
    }

    #[test]
    fn the_list_allows_its_buses_only() {
        let list = vec![
            "Vehicles/MAN_SD200/MAN_SD77.bus".to_string(),
            "Vehicles/MAN_SD202/MAN_D92.bus".to_string(),
        ];
        assert!(allows(&list, "Vehicles/MAN_SD200/MAN_SD77.bus"));
        // another case, backslashes, a folder before it
        assert!(allows(&list, "vehicles\\man_sd200\\MAN_SD77.bus"));
        assert!(allows(&list, "D:/OMSI 2/Vehicles/MAN_SD202/MAN_D92.bus"));
        // the issue's: another bus of the same folder, a mod bus
        assert!(!allows(&list, "Vehicles/MAN_SD200/MAN_SD83.bus"));
        assert!(!allows(&list, "Vehicles/Some_Mod/Bus.bus"));
        // (a file whose name only ends like a listed one)
        assert!(!allows(&list, "Vehicles/MAN_SD200/XMAN_SD77.bus"));
        // no list: every bus
        assert!(allows(&[], "Vehicles/Some_Mod/Bus.bus"));
        // a list may name the folders instead (#1464): every bus in each of them
        let folders = vec!["Vehicles/MAN_SD200".to_string(), "MAN_NL202".to_string()];
        assert!(allows(&folders, "Vehicles/MAN_SD200/MAN_SD77.bus"));
        assert!(allows(&folders, "Vehicles/MAN_SD200/MAN_SD83.bus"));
        assert!(allows(
            &folders,
            "D:/OMSI 2/Vehicles/MAN_NL202/MAN_NL202.bus"
        ));
        assert!(!allows(&folders, "Vehicles/MAN_SD202/MAN_D92.bus"));
        assert!(
            !allows(&folders, "Vehicles/MAN_SD200/Bus/MAN_X.bus"),
            "a bus further down is another bus"
        );
    }

    /// A list is written by hand in `server.cfg` or typed on a command line, by a folder, by a
    /// file, a separator here and one there: one list, each bus once (#1464).
    #[test]
    fn a_list_reads_the_same_however_it_is_written() {
        let list = parse_vehicles(
            "Vehicles/MAN_SD200/MAN_SD77.bus; MAN_SD202,  \nVehicles\\MAN_NL202\\MAN_NL202.bus\n",
        );
        assert_eq!(
            list,
            [
                "Vehicles/MAN_SD200/MAN_SD77.bus",
                "MAN_SD202",
                "Vehicles/MAN_NL202/MAN_NL202.bus"
            ]
        );
        assert_eq!(
            parse_vehicles(" vehICles/man_sd200/maN_SD77.bus ;Vehicles/MAN_SD200/MAN_SD77.bus"),
            ["vehICles/man_sd200/maN_SD77.bus"],
            "a second spelling of one bus adds nothing"
        );
        assert_eq!(
            parse_vehicles("Vehicles/MAN_SD200/"),
            ["Vehicles/MAN_SD200"],
            "a folder is a bus, trailing slash or not"
        );
        assert!(
            parse_vehicles("  ;; ,\n ").is_empty(),
            "no bus named: every bus"
        );
        // and the list holds to what it names, as `allows` checks it
        let list = parse_vehicles("MAN_SD200; MAN_NL202");
        assert!(allows(&list, "Vehicles/MAN_SD200/MAN_SD77.bus"));
        assert!(!allows(&list, "Vehicles/MAN_SD202/MAN_D92.bus"));
    }
}

#[cfg(test)]
mod cfg_tests {
    use super::{DEFAULT_CFG, ServerCfg};

    fn load(text: &str) -> ServerCfg {
        // Both tests load DEFAULT_CFG concurrently; length is not a unique fixture ID.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("omsi-server-cfg-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.cfg");
        std::fs::write(&path, text).unwrap();
        let cfg = ServerCfg::load(&path, 100).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        cfg
    }

    /// A server that upgrades with its old `server.cfg` (no `share_maps`) goes on passing its
    /// map to players who join without it; only the file written new leaves it to them.
    #[test]
    fn an_old_server_cfg_still_shares_the_map() {
        assert!(load("name = old server\nmap = maps/Grundorf/global.cfg\n").share_maps);
        assert!(!load(DEFAULT_CFG).share_maps);
        assert!(!load("share_maps = 0\n").share_maps);
    }

    /// The traffic's vehicles go to the players who lack them only if the server says so, by a
    /// key of their own: `share_ai` tells where the AI buses are, `share_maps` gives the map.
    #[test]
    fn the_traffics_vehicles_are_shared_only_if_switched_on() {
        assert!(!load("").share_ai_cars && !load(DEFAULT_CFG).share_ai_cars);
        assert!(!load("share_maps = 1\nshare_ai = 1\n").share_ai_cars);
        assert!(load("share_maps = 0\nshare_ai_cars = 1\n").share_ai_cars);
        assert!(!load("share_ai_cars = 1\n").share_ai);
    }
    /// Voice chat is on in a new file and stays off in an old one that does not name it (an
    /// update opens nothing); the keys of the earlier outside voice server do nothing; a wrong
    /// range is cut to what the relay takes.
    #[test]
    fn voice_keys() {
        let old =
            load("voice_server_uid = AbC=\nvoice_channel = 5\nvoice_range = 20\nvoice_radio = 0\n")
                .voice;
        assert_eq!((old.enabled, old.radio, old.range), (false, false, 20.0));
        let kept = load("name = old server\n").voice;
        assert!(!kept.enabled && !kept.radio);
        let on = load("voice = 1\nvoice_radio = 0\n").voice;
        assert!(on.enabled && !on.radio);
        assert_eq!(load(DEFAULT_CFG).voice, omsi_net::VoicePolicy::default());
        let v = load("voice = 0\nvoice_range = 99999\n").voice;
        assert!(!v.enabled && v.range == omsi_net::voice_net::MAX_RANGE);
        assert_eq!(
            load("voice_range = 1\n").voice.range,
            omsi_net::voice_net::MIN_RANGE
        );
    }
}

#[cfg(test)]
mod players_tests {
    use super::player_info;
    use omsi_net::{Aboard, FLAG_VEHICLE, Pose, Walker};

    fn bus(id: u32, x: f64, y: f64) -> Pose {
        Pose {
            id,
            name: format!("p{id}"),
            bus: "Vehicles/MAN_SD200/MAN_SD77.bus".into(),
            line: "37".into(),
            x,
            y,
            heading: 90.0,
            speed_kmh: 40.0,
            flags: FLAG_VEHICLE,
            ..Default::default()
        }
    }

    #[test]
    fn a_player_is_where_it_is() {
        let none = |_| None;
        // driving: the bus
        let d = player_info(&bus(2, 100.0, 200.0), none).unwrap();
        assert_eq!(
            (d.x, d.y, d.speed_kmh, d.on_foot, d.aboard, d.line.as_str()),
            (100.0, 200.0, 40.0, false, None, "37")
        );
        // on foot: the walker, not the zeroed vehicle fields
        let mut w = Pose {
            id: 3,
            name: "p3".into(),
            bus: "Vehicles/MAN_SD200/MAN_SD77.bus".into(),
            ..Default::default()
        };
        w.walker = Some(Walker {
            x: 10.0,
            y: 20.0,
            heading: 45.0,
            speed: 1.5,
            ..Default::default()
        });
        let f = player_info(&w, none).unwrap();
        assert_eq!(
            (f.x, f.y, f.heading, f.on_foot, f.bus.as_str()),
            (10.0, 20.0, 45.0, true, "")
        );
        assert!((f.speed_kmh - 5.4).abs() < 1e-4);
        // aboard player 2's bus: placed with it
        let driver = bus(2, 100.0, 200.0);
        w.walker = Some(Walker {
            x: 90.0,
            y: 190.0,
            aboard: Some(Aboard {
                owner: 2,
                ..Default::default()
            }),
            ..Default::default()
        });
        let a = player_info(&w, |id| (id == 2).then_some(&driver)).unwrap();
        assert_eq!(
            (a.x, a.y, a.speed_kmh, a.on_foot, a.aboard),
            (100.0, 200.0, 40.0, true, Some(2))
        );
        // aboard a bus that is gone: its own point
        let g = player_info(&w, none).unwrap();
        assert_eq!((g.x, g.y, g.aboard), (90.0, 190.0, None));
        // got out of its own bus: the state keeps FLAG_VEHICLE and the parked bus's place, and
        // has the walker - the walker wins
        let mut out = bus(5, 100.0, 200.0);
        out.walker = Some(Walker {
            x: 104.0,
            y: 197.0,
            heading: 180.0,
            speed: 1.0,
            ..Default::default()
        });
        assert!(out.has_vehicle());
        let o = player_info(&out, none).unwrap();
        assert_eq!(
            (
                o.x,
                o.y,
                o.heading,
                o.on_foot,
                o.aboard,
                o.bus.as_str(),
                o.line.as_str()
            ),
            (104.0, 197.0, 180.0, true, None, "", "")
        );
        assert!((o.speed_kmh - 3.6).abs() < 1e-4);
        // and sitting in another player's bus after getting out of its own: with that bus
        out.walker = Some(Walker {
            x: 1.0,
            y: 1.0,
            aboard: Some(Aboard {
                owner: 2,
                ..Default::default()
            }),
            ..Default::default()
        });
        let oa = player_info(&out, |id| (id == 2).then_some(&driver)).unwrap();
        assert_eq!(
            (oa.x, oa.y, oa.on_foot, oa.aboard),
            (100.0, 200.0, true, Some(2))
        );
        // neither a bus nor a walker: not listed
        assert!(
            player_info(
                &Pose {
                    id: 4,
                    ..Default::default()
                },
                none
            )
            .is_none()
        );
    }
}

#[cfg(test)]
mod rp_speed_limit_tests {
    use super::parse_speed_limit;
    #[test]
    fn only_declared_speed_presets_are_accepted() {
        for speed in [0, 60, 75, 80] {
            assert_eq!(parse_speed_limit(Some(&speed.to_string())), speed);
        }
        for bad in ["-1", "59", "65", "81", "unlimited", "NaN", ""] {
            assert_eq!(parse_speed_limit(Some(bad)), 0, "{bad}");
        }
        assert_eq!(parse_speed_limit(None), 0);
    }
}
