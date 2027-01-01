//! LAN play in the game: starting a session from the command line, taking the host's
//! world, what we send about our bus, the other players' buses (drawn and heard), putting
//! our bus where nobody stands, the chat line and the lines the HUD and the launcher show.
//!
//! The transport is `omsi-net`. The game adds what needs the world:
//! - a joining player takes the host's date, time of day, weather and season before its
//!   map is loaded (`adopt_host_world`), and the host's clock keeps it in step afterwards;
//! - the footprints of the host's vehicles, and placing a joining player's bus in front of
//!   or behind whatever stands at its entry point (along the road);
//! - the remote states as vehicles: the other player's vehicle type runs as an AI copy
//!   whose pose comes off the network, fed the pedals, lights, indicators and doors as its
//!   AI scripts expect them, with the model's own lamp, `[visible]`, sound and moving-part
//!   variables pinned to the sender's values (`SyncTable`); its outside sounds (`[sound_ai]`
//!   plus the horn and indicator relay of `[sound]`) play where it stands;
//! - the chat line (V to type, Enter to send) with join and leave notices.
//!
//! While a session runs the game keeps `~/.openomsi/lan/<instance>.json` up to date
//! (role, session code, address, players, warnings), which is where the launcher reads the
//! code to show it with a copy button. `<instance>` is the id the launcher gives the game in
//! `OMSI_INSTANCE`, else the process id.

pub use crate::clock::host_time_now;
use crate::clock::{clock_gap, host_clock_now};
use crate::script_texture::{script_texture_subscription_table, script_texture_table};
use crate::variable_schema;
pub mod another_bus;
mod buses;
pub use buses::mind_kept;
#[cfg(test)]
pub(crate) use buses::mind_kept_now;
mod car_sync;
mod chat_filter;
pub use chat_filter::filter_chat;
pub mod points;
mod sound_sync;
use crate::animation_sync;
use crate::config::LanConfig;
use crate::host::LanHost;
use crate::remote::lan_now;
use glam::DVec3;
use omsi_net::{Footprint, LanSession, PartPose, Pose, Role};
use omsi_script::VarId;
use omsi_sim::traffic::Network;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a joining player's game waits for the host's welcome (its world) before the
/// map is loaded, and for the host's list of what stands at the spawn.
pub const WELCOME_WAIT: Duration = Duration::from_secs(3);
/// How long a joining game waits for the host's welcome before it loads a map: a host busy
/// loading a heavy part of a big map answered after the 3 s it used to wait, and the player
/// was left on the map chosen before joining, where nobody ever met them.
pub const HOST_ANSWER_WAIT: Duration = Duration::from_secs(8);
/// The largest vehicle file loaded for another player (a `.bus` is a few hundred KB).
const MAX_VEHICLE_FILE: u64 = 16 << 20;
/// A clock further off the host's than this (s) is set; a smaller difference is caught up.
const CLOCK_JUMP: f64 = 2.0;
/// Chat lines shown, and for how long (s).
const CHAT_LINES: usize = 6;
/// Chat lines kept (the chat window scrolls back through them).
pub const CHAT_KEEP: usize = 200;

/// Another player of the session as the maps show them.
#[derive(Debug, Clone, PartialEq)]
pub struct NavPlayer {
    /// Where they are: their bus, or on foot where they walk (riding in someone's bus: that bus).
    pub position: DVec3,
    /// Compass heading (degrees, 0 = +y, clockwise).
    pub heading: f64,
    pub name: String,
    pub friend: bool,
}

/// Stable random seed shared by all processes in one LAN room.
pub fn population_seed(session: &LanSession) -> u64 {
    session.session ^ 0x4F4D_5349_4C41_4E31
}

/// What the timetable's vehicles are drawn from: it stays when the room changes hands, so that
/// each tour keeps its bus.
pub fn tour_seed(session: &LanSession) -> u64 {
    session
        .tour_seed
        .unwrap_or_else(|| population_seed(session))
}

// ---------------------------------------------------------------------------------------
// what of a vehicle goes over the network

use crate::sync::var_table;
pub use crate::sync::{SyncTable, VarTable};

pub use crate::spawn::footprint_of;
use crate::spawn::{BUS_BOX, CAR_BOX};

/// The sync table of a vehicle type (worked out once per type; one with fitted devices has
/// other variables than its file).
fn sync_table(game: &mut LanGame, v: &omsi_sim::VehicleInstance) -> Arc<SyncTable> {
    let ty = &v.ty;
    game.tables
        .entry(ty.made_of())
        .or_insert_with(|| {
            let parts: Vec<Arc<omsi_sim::VehicleType>> =
                v.trailers.iter().map(|t| t.ty.clone()).collect();
            let t = Arc::new(SyncTable::new(ty, &parts));
            log::info!(
                "LAN: sync table of {}: {}",
                ty.def.path.display(),
                t.describe()
            );
            t
        })
        .clone()
}

// ---------------------------------------------------------------------------------------
// the game's side of a session

/// Another player's bus as we draw and hear it: their vehicle type run as an AI vehicle
/// whose pose comes off the network instead of a lane.
/// Another player's vehicle as this game runs it: an AI copy of their vehicle type posed
/// from the network. How it is drawn and heard (its renders, sounds and driver figure) is
/// the view's (`view_sync::lan`), told by [`LanGame::drawn`].
pub struct RemoteVehicle {
    vehicle: omsi_sim::VehicleInstance,
    pub name: String,
    table: Arc<SyncTable>,
    /// Where the latest pose puts the bus and its rear sections, for smoothing between
    /// network updates.
    target: (DVec3, f64),
    rear: Vec<(DVec3, f64)>,
    /// The latest pose's place and when it came (for carrying it on between updates).
    pose_seen: (DVec3, Instant),
    /// Door openings, suspension travel and the sync table's values as drawn (they glide
    /// towards the latest state).
    doors: Vec<f32>,
    suspension: Vec<f32>,
    values: Vec<f32>,
    /// Metres driven, for the wheel rotation (backwards when reversing).
    odometer: f32,
    horn: bool,
    /// The depot file the destination display is set from.
    hof: Option<Arc<omsi_vehicle::Hof>>,
    /// The line / destination shown last.
    shown: (String, String),
    /// Their bus is not here as that bus: a neutral box of its size stands in for it.
    pub stand_in: bool,
    /// Their bus is not to be had as itself (`mods::vehicles::hopeless`, a game that says no
    /// fingerprint, or here but not readable): another bus stands in for it, as before there
    /// were boxes - this machine's bus of that path, else the one our player drives, else the
    /// first the server offers - and it says so under their name.
    pub fallback: bool,
    /// Their own bus is here but could not be read (`remote_load`): when, and its file. It
    /// is read again after `remote_load::RETRY`, and made again once it reads.
    read_failed: Option<(Instant, std::path::PathBuf)>,
    /// `omsi_cfg::content_generation` when it was made: a stand-in is made again once new
    /// content came (the player's bus, sent through the server: `mods::upload`).
    made_gen: u64,
    /// What was known of its bus when it was made: a box is made again once that changes.
    made_known: remote_type::Known,
    /// A box made while its bus was being read off the frame (`remote_load`): the count of
    /// buses read then, and that bus (file, paint). It is made again when a bus is done and
    /// its own is among them, or its turn to be read has come (`remote_load::due`).
    made_reading: Option<(u64, std::path::PathBuf, String)>,
    pub last: Pose,
    /// The bus file, paint scheme and fingerprint it was made in (`last` is the state drawn,
    /// which may be an interpolated older one).
    made_as: (String, String, String),
    /// Their states as they came, and the moment of theirs drawn (`crate::remote`).
    track: crate::remote::PoseTrack,
    /// Every variable of theirs as it came (`omsi_net::vars`), pinned each frame, and their
    /// strings, matched by canonical names for the same variable table.
    vars: Option<VarTable>,
    local_schema: Option<omsi_net::var_schema::Schema>,
    remote_schema: Option<omsi_net::var_schema::Schema>,
    synced: hashbrown::HashMap<u32, f32>,
    synced_strings: hashbrown::HashMap<u32, String>,
    /// Their coupled cars' own variables (`car_sync`): the tables of our copy's cars, and
    /// what came, by (car, variable id in its program).
    cars: car_sync::CarTables,
    car_synced: car_sync::Synced<f32>,
    car_synced_strings: car_sync::Synced<String>,
    animations: animation_sync::Animations,
    /// Owner's timestamp their model's animations are drawn at (`PoseTrack::animation_time`).
    animation_time: Option<f64>,
    /// Subscription cookie, table hash, and welcome generation for owner-only textures.
    texture_subscription: Option<(u64, u32, u32)>,
    /// The steps since this bus's scripts last ran, and their time (`script_every`).
    script_wait: (u32, f32),
    /// The string variables its displays and its `[matl_freetex]` read (`display_vars`,
    /// `freetex_names`): worked out once, the bus and its sections being the same for its
    /// whole life (another bus is another `RemoteVehicle`).
    string_names: Option<(Vec<String>, Vec<String>)>,
}

/// A dedicated server runs a player's bus's scripts once every this many steps (15 times a
/// second), with the time of those steps. Nobody sees or hears that copy there: its scripts
/// keep only the doors the people on foot read, and every bus ran them sixty times a second
/// - with six or seven players a Raspberry Pi's step outlasted its 1/60 s, its world ran
/// slower than the clock its frames are stamped with, and the players saw the AI traffic
/// and the lights jerk (#4423).
const SERVER_SCRIPT_EVERY: u32 = 4;

/// In a game, a player's bus within this many metres of the camera runs its scripts every
/// frame, as every bus did; out to [`REMOTE_SCRIPTS_MID`] every [`REMOTE_SCRIPTS_MID_EVERY`]
/// frames, farther every [`REMOTE_SCRIPTS_FAR_EVERY`]. Their scripts ran in full for every
/// bus every frame, far out of sight too: with four or five players the LAN stage took 16 to
/// 22 ms of the frame. What they drive from afar (lamps, displays, the engine's sound) comes
/// a few frames late; the pose, the doors and the suspension glide every frame.
const REMOTE_SCRIPTS_NEAR: f64 = 120.0;
const REMOTE_SCRIPTS_MID: f64 = 500.0;
const REMOTE_SCRIPTS_MID_EVERY: u32 = 4;
const REMOTE_SCRIPTS_FAR_EVERY: u32 = 12;

impl RemoteVehicle {
    /// Their horn sounds (as their game sends it, `FLAG_HORN`).
    pub fn horn_on(&self) -> bool {
        self.horn
    }

    /// Same bus/schema authorization as scripttex, including compatible name mappings.
    pub fn freetex_subscription_table(&self) -> Option<u32> {
        if self.stand_in || self.fallback || (self.remote_schema.is_some() && self.vars.is_none()) {
            return None;
        }
        // `sync_vars` has already checked the schema and authorized this owner's table.
        // Do not rehash the whole Program on every render frame.
        Some(crate::script_texture::script_texture_table_for_vars(
            &self.made_as.0,
            self.vars.as_ref()?.hash,
            &[],
        ))
    }
    /// The LAN player's vehicle as it is drawn here.
    pub fn vehicle(&self) -> &omsi_sim::VehicleInstance {
        &self.vehicle
    }

    /// The same, for the plugins (`omsi.set_other_var`: their next state writes it again).
    pub fn vehicle_mut(&mut self) -> &mut omsi_sim::VehicleInstance {
        &mut self.vehicle
    }

    /// What of their vehicle goes over the network, and the sounds it has.
    pub fn table(&self) -> &SyncTable {
        &self.table
    }
}

/// What changed of the other players' vehicles in a tick, for the view to follow
/// (`view_sync::lan`): in the order it happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteEvent {
    /// Player `id`'s vehicle was made (with its rear sections): draw it.
    Made(u32),
    /// Player `id`'s vehicle went (or is made again): its renders, sounds and driver go.
    Gone(u32),
}

/// The view's part of a tick: the vehicles made and gone, the ones posed this tick (in
/// order, with whether we ride in it: their sounds follow), and the players whose sounds
/// `OMSI_DEBUG_LAN` lists now.
#[derive(Default)]
pub struct RemoteChanges {
    pub events: Vec<RemoteEvent>,
    pub heard: Vec<(u32, bool)>,
    pub debug_sounds: Vec<u32>,
}

// The chat's keys are `chat_toggle` and `chat_open` of keyboard.cfg's [game]
// (`KeyboardCfg::with_game_defaults`: V, and '/' or - where the bus's gear down has '/', as in
// OMSI's own file - the key left of 1). Not Y for them: the stock file gives that
// scan code (21) to `scendes_set_z` unmodified and to `view_toggle_informationdisplay` with
// Ctrl, and a German keyboard's Y is `scendes_set_y`; V (47) is bound to nothing there.

/// The chat: its lines ("Name: text", "* notice"), oldest first, and the line being typed.
#[derive(Default)]
pub struct Chat {
    pub lines: Vec<String>,
    /// The line being typed: '/' or a click on the chat opens it, Enter sends it, Escape
    /// drops it.
    pub typing: Option<String>,
    /// `chat_toggle` (V) hides and shows the chat.
    pub hidden: bool,
    /// The chat is switched off in the settings: no box, no keys.
    pub disabled: bool,
    /// The rules of online chat are not accepted yet: the line stays shut.
    pub locked: bool,
    /// The line was to be opened while it was `locked`.
    pub asked: bool,
    /// What was typed when the line lost the focus (a click elsewhere): back when it opens.
    draft: String,
    /// Keys pressed while typing: their release is the chat's too.
    swallow: hashbrown::HashSet<u64>,
    /// Why the last line was not sent.
    error: Option<(String, Instant)>,
}

impl Chat {
    fn push(&mut self, line: String) {
        self.lines.push(line);
        let over = self.lines.len().saturating_sub(CHAT_KEEP);
        if over > 0 {
            self.lines.drain(..over);
        }
    }

    /// Why the last line was not sent, for a few seconds.
    pub fn error(&self) -> Option<&str> {
        self.error
            .as_ref()
            .filter(|(_, at)| at.elapsed().as_secs_f32() < 6.0)
            .map(|(e, _)| e.as_str())
    }

    /// Open the input box (a click on the chat, the '/' key).
    pub fn open(&mut self) {
        if self.locked {
            self.asked |= !self.disabled;
        } else if !self.disabled && self.typing.is_none() {
            self.hidden = false;
            self.typing = Some(std::mem::take(&mut self.draft));
        }
    }

    /// A click outside the chat takes the focus from the line (as a text box on a web
    /// page): the keys are the game's again, what was typed waits for the next time.
    pub fn blur(&mut self) {
        if let Some(t) = self.typing.take() {
            self.draft = t;
        }
    }
}

/// A change of the world the host asks for (clients): the game applies it to its clock
/// and weather.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldUpdate {
    /// Set the clock to this day and time.
    Clock {
        year: i32,
        day_of_year: i32,
        time: f64,
    },
    /// Move the clock on (or back) by this many seconds.
    Slew(f64),
    /// Go over to this weather file (None: the map's default) in so many seconds of the day.
    Weather(Option<String>, f32),
    /// Host: the timetable tours the other players drive (line, tour; lower case).
    Tours(hashbrown::HashSet<(String, String)>),
}

/// What the game keeps about a session besides the transport: the other players' buses,
/// the chat, the sync tables and the host's world as far as it was taken over.
#[derive(Default)]
pub struct LanGame {
    pub remotes: hashbrown::HashMap<u32, RemoteVehicle>,
    /// The players who are friends (`omsi_net::friend_seat`), looked up every two seconds.
    pub friends: hashbrown::HashSet<u32>,
    pending_sounds: Vec<(omsi_net::sounds::Incoming, f32)>,
    /// What the last tick did to them that the view has to follow (taken by it).
    pub drawn: RemoteChanges,
    pub chat: Chat,
    /// The players this player blocked, in lower case: their chat lines are dropped.
    pub blocked: hashbrown::HashSet<String>,
    /// The chat's lines (name, text) not yet handed to the plugins (`lan_chat`).
    pub plugin_chat: Vec<(String, String)>,
    /// The `/`-lines the player typed, for the plugins (`chat_command`, #2536).
    pub plugin_commands: Vec<String>,
    /// A plugin hears `chat_command`: a `/`-line is then the plugins' and is not said to the
    /// session (the app sets it each frame from what its plugins subscribed to).
    pub take_commands: bool,
    /// The password `/admin` was given, until the server's challenge comes (`admin`).
    pub admin_password: Option<String>,
    tables: hashbrown::HashMap<PathBuf, Arc<SyncTable>>,
    /// The welcome whose world was taken over (`LanSession::welcomes`).
    adopted: u32,
    /// Host: the tours the other players drive, as last told the timetable.
    tours: hashbrown::HashSet<(String, String)>,
    /// Clock difference still to catch up (s).
    slew: f64,
    status_t: f32,
    log_t: f32,
    /// Seconds the session has been ticked.
    clock: f32,
    /// How far our clock was off the host's at its last clock message (s).
    last_gap: Option<f64>,
    last_sent: u64,
    last_received: u64,
    /// The host's weather last taken over from its clock messages.
    weather_seen: Option<String>,
    /// Vehicles another player drives that could not be made here, and when that was
    /// tried: tried again only after a while (every frame, a server read a big add-on bus
    /// it could not load over and over and stood still for everybody).
    failed: hashbrown::HashMap<(u32, String), std::time::Instant>,
    /// Who drives a bus that is not installed here, as cards for the player.
    pub another_bus: another_bus::Told,
    /// Our vehicle's variable table (by its program), for `omsi_net::vars`.
    my_vars: Option<(usize, Arc<VarTable>)>,
    my_var_schema: Option<String>,
    /// Our train's cars' own variables (`car_sync`): their tables, and the values sent,
    /// kept from frame to frame.
    my_cars: car_sync::CarTables,
    car_floats: Vec<f32>,
    car_strings: Vec<String>,
    vars_log: f32,
    my_texture_table: Option<(usize, u32)>,
    pub collisions: collisions::Collisions,
}

/// What the frame knows that LAN play needs, filled by the game each frame.
pub struct LanInput<'a> {
    /// Where the listener (camera) is.
    pub listener: Option<DVec3>,
    /// The listener sits in our own bus's cabin: another player's bus is heard through our
    /// own bodywork and glass just as an AI one is (see `SoundSet::set_muffled`).
    pub muffled: bool,
    /// Passengers aboard our bus.
    pub riders: usize,
    /// The game's clock (None: an offscreen client, which keeps the one it started with).
    pub clock: Option<&'a omsi_sim::SimClock>,
    /// The timetable tour we drive, `<line>/<tour>` (the host's timetable leaves it to us).
    pub tour: Option<String>,
    /// We are out of the seat, walking about.
    pub walker: Option<omsi_net::Walker>,
    /// We stand or sit in this player's bus: it is drawn from inside.
    pub inside_of: Option<u32>,
    /// We are holding the radio key (session-wide voice).
    pub radio_keyed: bool,
    /// Our bus may collide with the other players' (`player_collisions`, not while paused).
    pub collisions: bool,
    /// Our driver waves to another.
    pub waving: bool,
    /// Our driver figure's human file (sent as the figure the others draw at our wheel).
    pub figure: Option<PathBuf>,
    /// There is a world to draw the others' vehicles in (a map loaded, with a view): they
    /// are kept only then.
    pub drawn: bool,
    /// The frame rate has the game struggling (`others::Budget`): the others' buses run
    /// their scripts half as often again (`script_every`).
    pub struggling: bool,
}

pub use crate::data_dir;

pub use crate::StatusFileGuard;
use crate::status_path;

pub use crate::LEFT_SERVER;
use crate::gateway::ws_came_back;
pub use crate::gateway::{
    close_public_gateway, offers, open_public_gateway, server_offers, take_local_admin, tunnel_url,
    update_server_direct, update_server_fleet, update_server_info, update_server_players,
    update_server_world,
};
mod friends;
mod session;
use session::{adopt_at_runtime, date_of, runtime_weather_changed};
pub use session::{
    adopt_host_world, answering_while, host_on, host_weather, player_name, share_mods, start,
    take_host_map, turned_away, world_info,
};

/// Days since 1 January of year 0 (for comparing two dates).
fn write_failure(msg: &str) {
    let Some(p) = status_path() else { return };
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let v = serde_json::json!({ "pid": std::process::id(), "role": "none", "error": msg, "updated": now_secs() });
    let _ = std::fs::write(p, serde_json::to_vec_pretty(&v).unwrap_or_default());
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The addresses other players may join this host at, best first: (what network it is,
/// `ip:port`, kind key) - a VPN's ("Hamachi 25.34.223.28:27015") before the LAN's.
pub fn host_addresses(port: u16) -> Vec<(&'static str, String, &'static str)> {
    omsi_net::addrs::joinable_addresses()
        .into_iter()
        .map(|a| (a.label(), format!("{}:{port}", a.ip), a.kind.key()))
        .collect()
}

/// Write the status file the launcher reads (written atomically: a new file renamed over
/// the old one).
fn write_status(lan: &LanSession, game: &LanGame, player: Option<&omsi_sim::VehicleInstance>) {
    let Some(p) = status_path() else { return };
    let players: Vec<serde_json::Value> = lan
        .peers().filter(|peer| !omsi_net::is_parked(peer.pose.id))
        .map(|peer| {
            let d = player.filter(|_| peer.pose.has_vehicle()).map(|pl| relative_position(pl, &peer.pose));
            serde_json::json!({ "id": peer.pose.id, "name": peer.pose.name, "bus": peer.pose.bus, "line": peer.pose.line, "destination": peer.pose.destination, "passengers": peer.pose.passengers, "where": d, "drawn": game.remotes.contains_key(&peer.pose.id) })
        })
        .collect();
    let code = lan.code();
    // (the launcher may be on the stream as well)
    let shown = code.as_ref().filter(|_| !lan.hidden);
    let v = serde_json::json!({
        "pid": std::process::id(),
        "role": if lan.role == Role::Host { "host" } else { "client" },
        "name": lan.my_name,
        "code": crate::short_code::join_code(lan),
        "long_code": crate::short_code::long_code(lan),
        "address": shown.map(|c| format!("{}:{}", c.ip(), c.port)).or_else(|| lan.host.map(|h| h.to_string())),
        "addresses": shown.map(|c| host_addresses(c.port).into_iter().map(|(label, addr, kind)| serde_json::json!({ "label": label, "address": addr, "kind": kind })).collect::<Vec<_>>()).unwrap_or_default(),
        "trying": (lan.role == Role::Client && lan.host.is_none()).then(|| lan.candidates.iter().map(|a| a.to_string()).collect::<Vec<_>>()),
        "port": lan.local_addr().map(|a| a.port()),
        "session": omsi_net::session_hex(lan.session),
        "seat": lan.connected.then(|| lan.friend_seat(lan.my_id)).flatten(),
        "tunnel": tunnel_url(),
        // (the way in from the internet as it is: starting, verifying, online, unverified,
        // recovering, unavailable; the code and LAN work all along)
        "tunnel_state": crate::gateway::tunnel_state().map(|(phase, _)| phase.as_str()),
        "tunnel_problem": crate::gateway::tunnel_state().and_then(|(_, problem)| problem),
        // (friends can join from anywhere: checked from outside and on the relay; not while
        // the tunnel is unverified, recovering or its post failed)
        "internet_ready": crate::gateway::internet_ready(),
        "connected": lan.connected,
        "rejected": lan.rejected,
        "warnings": lan.warnings,
        "host_name": lan.welcome.as_ref().map(|w| w.host_name.clone()),
        "map": lan.world.map,
        "players": players,
        "chat": game.chat.lines.iter().rev().take(CHAT_LINES).rev().cloned().collect::<Vec<_>>(),
        "updated": now_secs(),
    });
    // (the disk is written on a thread of its own: a slow disk or a virus scanner held the
    // frame every two seconds)
    static WRITER: std::sync::OnceLock<Option<std::sync::mpsc::Sender<(PathBuf, Vec<u8>)>>> =
        std::sync::OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(PathBuf, Vec<u8>)>();
        std::thread::Builder::new()
            .name("lan status".into())
            .spawn(move || {
                while let Ok(mut job) = rx.recv() {
                    // only the newest of a backlog is worth writing
                    while let Ok(newer) = rx.try_recv() {
                        job = newer;
                    }
                    let (p, bytes) = job;
                    if let Some(dir) = p.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let tmp = p.with_extension("json.tmp");
                    if std::fs::write(&tmp, bytes).is_ok() {
                        let _ = std::fs::rename(&tmp, &p);
                    }
                    friends::read();
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(tx) = writer {
        let _ = tx.send((p, serde_json::to_vec_pretty(&v).unwrap_or_default()));
    }
}

/// "35 m ahead", "1.2 km behind", "12 m to the left" - where `pose` is seen from our bus.
fn relative_position(me: &omsi_sim::VehicleInstance, pose: &Pose) -> serde_json::Value {
    let d = DVec3::new(pose.x, pose.y, pose.z) - me.position;
    let dist = d.truncate().length();
    let h = me.heading.to_radians();
    let (fwd, right) = (d.x * h.sin() + d.y * h.cos(), d.x * h.cos() - d.y * h.sin());
    let km = dist >= 1000.0;
    let key = match (fwd.abs() >= right.abs(), fwd >= 0.0, right >= 0.0, km) {
        (true, true, _, true) => "{d} km ahead",
        (true, true, _, false) => "{d} m ahead",
        (true, false, _, true) => "{d} km behind",
        (true, false, _, false) => "{d} m behind",
        (false, _, true, true) => "{d} km to the right",
        (false, _, true, false) => "{d} m to the right",
        (false, _, false, true) => "{d} km to the left",
        (false, _, false, false) => "{d} m to the left",
    };
    let d = if km {
        format!("{:.1}", dist / 1000.0)
    } else {
        format!("{dist:.0}")
    };
    serde_json::json!({ "key": key, "d": d })
}

/// Walkers with a live session pose but no RemoteVehicle to represent them.
pub fn walkers_without_remote<'a>(
    game: &'a LanGame,
    lan: &'a LanSession,
) -> impl Iterator<Item = &'a Pose> {
    lan.peers()
        .filter(|p| {
            p.has_pose
                && p.has_info
                && p.pose.walker.is_some()
                && !omsi_net::is_parked(p.pose.id)
                && !game.remotes.contains_key(&p.pose.id)
        })
        .map(|p| &p.pose)
}

/// The other players for the navigator and the city map (#1011, #1080).
pub fn nav_players(game: &LanGame, lan: &LanSession) -> Vec<NavPlayer> {
    let my_id = lan.my_id;
    let bus_of = |id: u32| {
        game.remotes
            .get(&id)
            .map(|r| (r.vehicle.position, r.vehicle.heading))
    };
    let mut out: Vec<_> = game
        .remotes
        .iter()
        .filter(|(id, _)| !omsi_net::is_parked(**id))
        .filter_map(|(_, r)| {
            nav_player(
                &r.last,
                &r.name,
                (r.vehicle.position, r.vehicle.heading),
                my_id,
                game.friends.contains(&r.last.id),
                bus_of,
            )
        })
        .collect();
    out.extend(walkers_without_remote(game, lan).filter_map(|pose| {
        let friend = game.friends.contains(&pose.id);
        nav_player(pose, &pose.name, (DVec3::ZERO, 0.0), my_id, friend, bus_of)
    }));
    // (always in the same order: the tags of two players close together do not swap)
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// A player as the maps show them: with the bus they drive (`bus`: as drawn here), else on
/// foot where they walk - riding in a third player's bus, with that bus (`bus_of`; the
/// walker's own point lags behind it), and not at all in ours, which is our own arrow.
fn nav_player(
    pose: &Pose,
    name: &str,
    bus: (DVec3, f64),
    my_id: u32,
    friend: bool,
    bus_of: impl Fn(u32) -> Option<(DVec3, f64)>,
) -> Option<NavPlayer> {
    let (position, heading) = match pose.walker {
        None => bus,
        Some(w) => match w.aboard {
            Some(a) if a.owner == my_id => return None,
            Some(a) => bus_of(a.owner).unwrap_or((DVec3::new(w.x, w.y, w.z), w.heading as f64)),
            None => (DVec3::new(w.x, w.y, w.z), w.heading as f64),
        },
    };
    let name = if name.trim().is_empty() {
        format!("player {}", pose.id)
    } else {
        name.trim().to_string()
    };
    Some(NavPlayer {
        position,
        heading,
        name,
        friend,
    })
}

/// A vehicle file as the other players' games find it: relative to whichever content root
/// holds it (the original installation or the mods folder).
pub fn content_relative(path: &Path, root: &Path) -> String {
    let mut roots = omsi_cfg::content_roots();
    roots.push(root.to_path_buf());
    crate::mirror::relative_to_roots(path, &roots)
        .or_else(|| crate::mods::vehicles::mounted(path).map(|m| m.1))
        .unwrap_or_default()
}

/// The figure the others draw our player as: a file of the content, or the name of a chosen
/// character (`driver::character`), which is no file's.
fn figure_name(figure: Option<&Path>, args: &LanConfig) -> String {
    match figure {
        Some(f) if f.is_relative() => f.to_string_lossy().replace('\\', "/"),
        Some(f) => content_relative(f, &args.root),
        None => String::new(),
    }
}

/// The drive starts, the map there and our player's bus `v` (None: no bus to drive) ready:
/// a joining player offers it to the session's host under the loading screen
/// (`mods::upload`), which `start_held` then shows.
pub fn drive_started(args: &LanConfig, root: &Path, v: Option<&omsi_sim::VehicleInstance>) {
    // (no bus: nothing of ours to work out, so the reads a joining player notes for it stop
    // being noted - they were, into a growing set, for the whole session)
    let Some(v) = v else {
        omsi_cfg::vfs::record_reads(false);
        return;
    };
    let bus = content_relative(&v.ty.def.path, root);
    let paint = current_paint(args, v);
    crate::mods::upload::begin(
        root,
        &bus,
        &paint,
        crate::mods::upload::own_files(root, Some(v)),
    );
}

/// What of the session still holds the start once the map is there - our bus on its way to
/// the server - as the loading screen shows it (its caption, and how far it got, 0..1), or
/// None. The app asks only this, not what it is: whatever else must come first is added here.
pub fn start_held() -> Option<(String, f32)> {
    crate::mods::upload::loading()
}

/// The paint scheme the bus wears now (one picked in the game's menu after the start too).
pub fn current_paint(args: &LanConfig, v: &omsi_sim::VehicleInstance) -> String {
    match v.host.paint_scheme {
        Some(Some(i)) => {
            v.ty.paint_schemes
                .get(i)
                .map(|s| s.name.clone())
                .unwrap_or_default()
        }
        Some(None) => String::new(),
        None => paint_name(args, &v.ty),
    }
}

/// What a box or another bus standing for a player's bus says under the player's name (in
/// English, for the game to translate): how far that bus has come, or why it is not here.
pub fn placeholder_state(rv: &RemoteVehicle) -> String {
    use crate::mods::vehicles::Wanted;
    if rv.fallback {
        return "their bus is not to be had: another stands in".to_string();
    }
    let pose = &rv.last;
    if !omsi_net::is_fingerprint(&pose.content) {
        return "their bus is not installed here".to_string();
    }
    if rv.read_failed.is_some() {
        return "their bus could not be read".to_string();
    }
    match crate::mods::vehicles::status(&pose.content) {
        Some(Wanted::Pending(done, total)) if total > 0 => {
            format!("loading their bus: {}%", done * 100 / total)
        }
        // (one still on its way, or a host not reached yet, is asked for again - but one that
        // has not come for long is said to be not to be had: never "loading" for ever)
        Some(Wanted::Failed(why))
            if !why.coming() || crate::mods::vehicles::hopeless(&pose.content) =>
        {
            "their bus is not to be had".to_string()
        }
        _ => "loading their bus...".to_string(),
    }
}

/// The paint scheme `--paint` picked, by name.
pub fn paint_name(args: &LanConfig, ty: &omsi_sim::VehicleType) -> String {
    // (none chosen: the model's own textures, sent as no name)
    let Some(p) = args.paint.as_deref() else {
        return String::new();
    };
    ty.paint_schemes
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(p))
        .or_else(|| {
            p.parse::<usize>()
                .ok()
                .and_then(|i| ty.paint_schemes.get(i))
        })
        .map(|s| s.name.clone())
        .unwrap_or_default()
}

/// Line and destination as our bus shows them: the duty's, or what the IBIS was set to.
fn line_and_destination(
    v: &omsi_sim::VehicleInstance,
    duty: Option<(&str, &str)>,
) -> (String, String) {
    if let Some((l, d)) = duty {
        return (l.to_string(), d.to_string());
    }
    let line = v
        .var("IBIS_Linie_Complex")
        .filter(|x| *x >= 100.0)
        .map(|x| ((x / 100.0) as i32).to_string())
        .unwrap_or_default();
    let dest = match (v.var("IBIS_TerminusIndex"), v.host.hof.as_ref()) {
        // terminus code 0 is the blank display ("Leerfeld")
        (Some(i), Some(h)) if i >= 0.0 => h
            .termini
            .get(i as usize)
            .filter(|t| t.code != 0)
            .map(|t| {
                // (its sign's first line; a blank one names nothing on the others' side)
                t.strings
                    .iter()
                    .find(|s| !s.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| t.texture_id.clone())
            })
            .unwrap_or_default(),
        _ => String::new(),
    };
    (line, dest.trim().to_string())
}

/// What a vehicle's indicators show: 0 off, 1 left, 2 right, 3 hazard - the indicator
/// switch where the script has one, else the lamps (as they are lit just now).
pub fn indicator(v: &omsi_sim::VehicleInstance) -> u8 {
    let on = |n: &str| v.var(n).unwrap_or(0.0) > 0.5;
    if on("lights_sw_warnblinker") {
        3
    } else {
        match v.var("lights_sw_blinker") {
            Some(s) if (0.5..2.5).contains(&s) => s.round() as u8,
            _ => match (on("lights_blinker_l"), on("lights_blinker_r")) {
                (true, true) => 3,
                (true, false) => 1,
                (false, true) => 2,
                _ => 0,
            },
        }
    }
}

/// What we send about our own bus.
pub fn my_pose(
    game: &mut LanGame,
    p: Option<&omsi_sim::VehicleInstance>,
    figure: Option<&Path>,
    args: &LanConfig,
    duty: Option<(&str, &str)>,
    riders: usize,
) -> Pose {
    let Some(v) = p else { return Pose::default() };
    let table = sync_table(game, v);
    let val = |n: &str| v.var(n).unwrap_or(0.0);
    let on = |n: &str| val(n) > 0.5;
    let get = |id: VarId| v.state.vars.get(id as usize).copied().unwrap_or(0.0);
    let rpm = table.engine_n.map(get).unwrap_or(0.0);
    let mut flags = omsi_net::FLAG_VEHICLE;
    for (bit, set) in [
        (omsi_net::FLAG_ENGINE, on("engine_on") || rpm > 100.0),
        (
            omsi_net::FLAG_ELECTRICS,
            on("elec_busbar_main") || on("elec_busbar_avail"),
        ),
        (
            omsi_net::FLAG_HORN,
            table.horn.iter().any(|id| get(*id) > 0.5),
        ),
        (omsi_net::FLAG_BRAKE, on("lights_brems")),
        (omsi_net::FLAG_REVERSE, on("lights_rueckfahr")),
        (omsi_net::FLAG_FOG, on("lights_nebelschluss")),
        (
            omsi_net::FLAG_KNEELING,
            ["bremse_kneeling", "vdv_kneel", "ecas_kneel", "kneeling"]
                .iter()
                .any(|n| on(n)),
        ),
        (
            omsi_net::FLAG_WIPERS,
            on("wiperrunning") || on("wiper_running"),
        ),
        (omsi_net::FLAG_STOP_BRAKE, on("bremse_halte")),
    ] {
        if set {
            flags |= bit;
        }
    }
    let head = if on("lights_fern") {
        3
    } else if on("lights_abbl")
        || on("lights_main")
        || v.var("Spot_Select").is_some_and(|s| s >= 0.0)
    {
        // (a mod bus names its lamps its own way; its selected spotlight is the dipped
        // beam every script sets for the renderer - without it the others saw such a bus
        // drive through the night with its headlights off)
        2
    } else if on("lights_stand") {
        1
    } else {
        0
    };
    let blinker = indicator(v);
    let fp = footprint_of(v, BUS_BOX);
    let bb = v.ty.def.bounding_box.unwrap_or(BUS_BOX);
    let h = v.heading.to_radians();
    let box_offset = ((fp.x - v.position.x) * h.sin() + (fp.y - v.position.y) * h.cos()) as f32;
    let (line, destination) = line_and_destination(v, duty);
    let texts = display_texts(v);
    let freetex = freetex_values(v);
    let bus = content_relative(&v.ty.def.path, &args.root);
    let paint = current_paint(args, v);
    // what the bus is, by its content (worked out in the background: empty until then)
    let (content, core) = crate::mods::upload::own_fingerprint(&bus, &paint);
    Pose {
        id: 0,
        name: String::new(),
        bus,
        paint,
        content,
        core,
        height: bb[2],
        bus_name: another_bus::spoken_name(
            &v.ty.def.manufacturer,
            &v.ty.def.type_name,
            &v.ty.def.path,
        ),
        line,
        destination,
        tour: String::new(),
        texts,
        freetex,
        figure: figure_name(figure, args),
        length: fp.length.max(bb[1]),
        width: bb[0],
        box_offset,
        table: table.hash,
        x: v.position.x,
        y: v.position.y,
        z: v.position.z,
        heading: v.heading as f32,
        pitch: v.pitch,
        bank: v.bank,
        speed_kmh: v.physics.velocity_kmh(),
        steer_deg: v.physics.steer_deg,
        flags,
        head,
        interior: (v.interior_light() * 3.0).round() as u8,
        blinker,
        rpm,
        throttle: v.physics.controls.throttle,
        brake: v.physics.controls.brake,
        passengers: riders as u32,
        doors: table.doors.iter().map(|id| get(*id)).collect(),
        suspension: v
            .physics
            .wheels
            .iter()
            .flat_map(|a| a.iter().map(|w| w.suspension))
            .collect(),
        rear: v
            .trailers
            .iter()
            .map(|t| PartPose {
                x: t.position.x,
                y: t.position.y,
                z: t.position.z,
                heading: t.heading as f32,
            })
            .collect(),
        lamps: table.lamps.iter().map(|(_, id)| get(*id)).collect(),
        switches: table.switches.iter().map(|(_, id)| get(*id)).collect(),
        values: table.values.iter().map(|(_, id)| get(*id)).collect(),
        walker: None,
        sent_ms: 0,
        radio_keyed: false,
        collisions: false,
        waving: false,
    }
}

/// The string variables the vehicle's `[texttexture]` displays show: the model's, in its
/// order, then those of its rear sections' displays that the model has not (a side
/// destination sign on an articulated bus's rear section stood blank for the others).
fn display_vars(v: &omsi_sim::VehicleInstance) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let models = std::iter::once(&v.ty.model).chain(v.trailers.iter().map(|t| &t.ty.model));
    for t in models.flat_map(|m| m.text_textures.iter()) {
        let n = t.variable.trim();
        if !names.iter().any(|x| x.eq_ignore_ascii_case(n)) {
            names.push(n.to_string());
        }
    }
    names.truncate(omsi_net::MAX_TEXTS);
    names
}

/// The strings the vehicle's `[texttexture]` displays show (see [`display_vars`]).
fn display_texts(v: &omsi_sim::VehicleInstance) -> Vec<String> {
    display_vars(v)
        .iter()
        .map(|n| {
            v.ty.program
                .str_var(n)
                .and_then(|i| v.state.str_vars.get(i as usize))
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

/// The `[matl_freetex]` string variables of a vehicle type, sorted by name (both games
/// agree on the order): the picture a slot shows is the file one of them names - a roller
/// blind's number, a sign. Worked out by the sender's scripts alone.
fn freetex_names(ty: &omsi_sim::VehicleType) -> Vec<String> {
    let mut names: Vec<String> = ty
        .model
        .meshes
        .iter()
        .flat_map(|m| {
            m.materials
                .iter()
                .filter_map(|mat| mat.freetex.as_ref().map(|f| f.1.trim().to_string()))
        })
        .filter(|n| ty.program.str_var(n).is_some())
        .collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names.dedup_by_key(|n| n.to_ascii_lowercase());
    names.truncate(omsi_net::MAX_FREETEX);
    names
}

/// A remote bus's display and freetex variables (`display_vars`, `freetex_names`), worked out
/// the first time and kept in `cache`.
fn string_names<'a>(
    cache: &'a mut Option<(Vec<String>, Vec<String>)>,
    v: &omsi_sim::VehicleInstance,
) -> (&'a [String], &'a [String]) {
    let names = cache.get_or_insert_with(|| (display_vars(v), freetex_names(&v.ty)));
    (&names.0, &names.1)
}

fn freetex_ids(ty: &omsi_sim::VehicleType) -> Vec<u32> {
    freetex_names(ty)
        .iter()
        .filter_map(|n| ty.program.str_var(n))
        .collect()
}

/// What the vehicle's `[matl_freetex]` variables hold now (see [`freetex_names`]).
fn freetex_values(v: &omsi_sim::VehicleInstance) -> Vec<String> {
    freetex_names(&v.ty)
        .iter()
        .map(|n| {
            v.ty.program
                .str_var(n)
                .and_then(|i| v.state.str_vars.get(i as usize))
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

/// The host's own vehicles for its lists: its bus and the AI traffic around.
fn host_footprints(
    p: Option<&omsi_sim::VehicleInstance>,
    cars: &dyn Fn() -> Vec<Footprint>,
) -> Vec<Footprint> {
    let mut out = Vec::new();
    if let Some(p) = p {
        out.push(footprint_of(p, BUS_BOX));
    }
    out.extend(cars());
    out
}

/// The footprint of one of the host's AI cars, for [`tick_send`]'s `cars`.
pub fn car_footprint(v: &omsi_sim::VehicleInstance) -> Footprint {
    footprint_of(v, CAR_BOX)
}

pub use crate::spawn::clear_spawn;

/// A joining player's game, right after its bus was put at the entry point: ask the host
/// what stands there, wait briefly for the answer and move the bus clear.
/// Ask the host what stands at our spawn and wait up to `wait` for the answer (the window
/// waits for none: the frame loop moves the bus when the list comes, see `frame`; an
/// offscreen run has no frames to spare and waits).
pub fn settle_spawn(
    lan: &mut LanSession,
    game: &mut LanGame,
    p: &mut omsi_sim::VehicleInstance,
    figure: Option<&Path>,
    args: &LanConfig,
    host: &dyn LanHost,
    net: Option<&Network>,
    wait: Duration,
) {
    if lan.role != Role::Client || lan.spawn_settled {
        return;
    }
    lan.request_near(footprint_of(p, BUS_BOX));
    if wait.is_zero() {
        return;
    }
    let mine = my_pose(game, Some(p), figure, args, None, 0);
    let t0 = Instant::now();
    while t0.elapsed() < wait && lan.near.is_none() && lan.rejected.is_none() {
        lan.tick(0.02, &mine);
        std::thread::sleep(Duration::from_millis(20));
    }
    match lan.near.clone() {
        Some(near) => {
            log::info!(
                "LAN: the host's list of what stands at our spawn after {:.2} s",
                t0.elapsed().as_secs_f32()
            );
            if let Some(world) = host.world() {
                clear_spawn(p, &near, &world, host, net);
            }
            lan.spawn_settled = true;
        }
        None => log::info!(
            "LAN: the host did not say within {:.0} s what stands at our spawn; the bus is moved when it does (if it has not been driven by then)",
            wait.as_secs_f32()
        ),
    }
}

/// The vehicle file a remote pose names, on this machine. The path comes off the network:
/// it must be a plain relative `.bus` / `.ovh` path (`omsi_net::vehicle_path`), found under
/// one of our content roots, and a regular file of a sane size - never a device such as
/// `/dev/zero`, never a file elsewhere on the disk.
fn remote_bus_file(args: &LanConfig, bus: &str) -> Result<PathBuf, String> {
    let rel = omsi_net::vehicle_path(bus)
        .ok_or_else(|| "not a vehicle file inside a content folder".to_string())?;
    let mut path = omsi_cfg::resolve_path(&args.root, &rel);
    if !omsi_cfg::vfs::is_file(&path) {
        // the other side's own place for it ("Archives/<pack>.zip/Vehicles/…", a content
        // folder of its own): the same vehicle under any content root of ours
        let lower = rel.to_ascii_lowercase().replace('\\', "/");
        if let Some(k) = lower.find("vehicles/") {
            if let Some((_, p)) = omsi_cfg::find_in_roots(&rel.replace('\\', "/")[k..]) {
                path = p;
            }
        }
    }
    let mut roots = omsi_cfg::content_roots();
    roots.push(args.root.clone());
    if !roots.iter().any(|r| path.starts_with(r)) {
        return Err("not inside a content folder".into());
    }
    // (a file in an archive or among the host's mods has no metadata of its own)
    let len = match omsi_cfg::vfs::file_size(&path) {
        Some(len) => len,
        None => {
            let md = std::fs::metadata(&path).map_err(|e| e.to_string())?;
            if !md.is_file() {
                return Err("not a file".into());
            }
            md.len()
        }
    };
    if len > MAX_VEHICLE_FILE {
        return Err(format!("{len} bytes is too much for a vehicle file"));
    }
    Ok(path)
}

#[allow(clippy::too_many_arguments)]
fn new_remote(
    game: &mut LanGame,
    args: &LanConfig,
    pose: &Pose,
    player: Option<&omsi_sim::VehicleInstance>,
    lan_host: &dyn LanHost,
    clock: Option<&omsi_sim::SimClock>,
) -> Option<RemoteVehicle> {
    let made_known = remote_type::Known::of(&pose.content);
    let t0 = Instant::now();
    let read_before = crate::remote_load::generation();
    let RemoteType {
        ty,
        stand_in,
        fallback,
        reading,
        read_failed,
        mut reads,
    } = remote_type(args, pose, player)?;
    let read_failed = read_failed.map(|path| (Instant::now(), path));
    // (another bus standing in: none of theirs - its fonts, its reads, its sync table)
    let theirs = !stand_in && !fallback;
    let t_type = t0.elapsed();
    let made_reading = reading.map(|path| (read_before, path, pose.paint.clone()));
    // (what making it reads besides: a fetched bus should read nothing but its own files)
    let audit = omsi_cfg::vfs::Audit::begin();
    let scheme = if pose.paint.is_empty() {
        None
    } else {
        ty.paint_schemes
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(&pose.paint))
    };
    // (a bus fetched by its content writes its displays with its own fonts, not with this
    // machine's fonts of the same names)
    let fonts = match crate::mods::vehicles::status(&pose.content) {
        Some(crate::mods::vehicles::Wanted::Mounted(_)) if theirs => {
            crate::mods::vehicles::fonts_of(&pose.content)
        }
        _ => None,
    };
    let t1 = Instant::now();
    let (mut vehicle, hof) = lan_host.remote_vehicle(
        args,
        ty,
        scheme,
        clock.cloned().unwrap_or_else(|| args.start_clock()),
        fonts,
    );
    let t_vehicle = t1.elapsed();
    reads.extend(audit.end());
    if theirs && omsi_net::is_fingerprint(&pose.content) {
        crate::mods::vehicles::audit(&pose.content, &args.root, &reads);
    }
    // (with its rear sections: theirs are in the table too)
    let table = sync_table(game, &vehicle);
    vehicle.position = DVec3::new(pose.x, pose.y, pose.z);
    vehicle.heading = pose.heading as f64;
    let rear: Vec<(DVec3, f64)> = pose
        .rear
        .iter()
        .map(|q| (DVec3::new(q.x, q.y, q.z), q.heading as f64))
        .collect();
    let matched = pose.table == table.hash && theirs;
    // (what making it cost the frame, when that was much: see `remote_load`)
    if t0.elapsed() > std::time::Duration::from_millis(30) {
        log::info!(
            "LAN: making player {}'s {} took the frame {:.0} ms (its type {:.0} ms, the vehicle {:.0} ms)",
            pose.id,
            if stand_in {
                "box"
            } else if fallback {
                "stand-in bus"
            } else {
                "bus"
            },
            t0.elapsed().as_secs_f64() * 1000.0,
            t_type.as_secs_f64() * 1000.0,
            t_vehicle.as_secs_f64() * 1000.0
        );
    }
    log::info!(
        "LAN: drawing player {} '{}' in {}{} at ({:.1}, {:.1}) heading {:.0}{}; {}",
        pose.id,
        pose.name,
        pose.bus,
        if pose.paint.is_empty() {
            String::new()
        } else {
            format!(" ({})", pose.paint)
        },
        pose.x,
        pose.y,
        pose.heading,
        if vehicle.trailers.is_empty() {
            String::new()
        } else {
            format!(", {} rear section(s)", vehicle.trailers.len())
        },
        if matched {
            "lamps, switches and sound values follow theirs".to_string()
        } else if theirs {
            // The table hash describes the runtime's variable/animation indices;
            // it is NOT the SHA-256 manifest of the vehicle's files.
            // Preserve safe name-based schema negotiation, but never blindly
            // interpret different variable tables as interchangeable indices.
            format!(
                "sync variable tables differ (remote {:08X}, local {:08X}): safe fallback, not a file-hash mismatch",
                pose.table, table.hash
            )
        } else {
            "the exact remote vehicle is not verified here: safe placeholder/stand-in state"
                .to_string()
        }
    );
    let animations = animation_sync::Animations::new(table.animations.clone());
    Some(RemoteVehicle {
        vehicle,
        name: pose.name.clone(),
        table,
        target: (DVec3::new(pose.x, pose.y, pose.z), pose.heading as f64),
        rear,
        pose_seen: (DVec3::new(pose.x, pose.y, pose.z), Instant::now()),
        doors: pose.doors.clone(),
        suspension: pose.suspension.clone(),
        values: pose.values.clone(),
        odometer: 0.0,
        horn: false,
        hof,
        shown: (String::new(), String::new()),
        stand_in,
        fallback,
        read_failed,
        made_gen: omsi_cfg::content_generation(),
        made_known,
        made_reading,
        last: pose.clone(),
        made_as: (pose.bus.clone(), pose.paint.clone(), pose.content.clone()),
        track: Default::default(),
        vars: None,
        local_schema: None,
        remote_schema: None,
        synced: Default::default(),
        synced_strings: Default::default(),
        cars: Default::default(),
        car_synced: Default::default(),
        car_synced_strings: Default::default(),
        animations,
        animation_time: None,
        texture_subscription: None,
        script_wait: (0, 0.0),
        string_names: None,
    })
}

impl RemoteVehicle {
    /// Take in the states that came (with when they arrived).
    fn take_samples(&mut self, history: &std::collections::VecDeque<(Instant, Pose)>) {
        let generation = self.track.generation;
        self.track.take(history);
        if self.track.generation != generation {
            self.animations.clear();
        }
    }

    /// Their state as it is drawn now (see `crate::remote::PoseTrack::interpolated`).
    fn interpolated(&mut self) -> Option<Pose> {
        let animation_gap = if self.table.animations.is_empty() {
            0.0
        } else {
            omsi_net::vars::AnimationSender::interval(self.table.animations.len()) as f64
        };
        self.track.min_delay = if animation_gap == 0.0 {
            0.0
        } else {
            animation_gap * 2.0 + 0.02
        };
        let pose = self.track.interpolated();
        self.animation_time = self.track.animation_time;
        pose
    }
}

/// The rear sections of another game's vehicle where that game has them (`rear`: position
/// and heading of each), each leaning so that it meets the part in front at their joint
/// (`Trailer::set_remote_pose`).
fn place_remote_rear(v: &mut omsi_sim::VehicleInstance, rear: &[(DVec3, f64)]) {
    let mut lead = (v.position, v.body_rotation());
    for (i, cur) in rear.iter().enumerate() {
        let Some(t) = v.trailers.get_mut(i) else {
            break;
        };
        let c = t.coupling_point(lead.0, lead.1);
        t.set_remote_pose(cur.0, cur.1, c);
        lead = (t.position, t.body_rotation());
    }
}

fn ease_heading(from: f64, to: f64, k: f64) -> f64 {
    let dh = (to - from + 540.0).rem_euclid(360.0) - 180.0;
    if dh.abs() > 90.0 { to } else { from + dh * k }
}

/// `cur` glides towards `want` (same length afterwards).
fn glide(cur: &mut Vec<f32>, want: &[f32], k: f32) {
    if cur.len() != want.len() {
        *cur = want.to_vec();
        return;
    }
    for (c, w) in cur.iter_mut().zip(want) {
        *c += (w - *c) * k;
    }
}

/// Every how many steps a player's bus runs its scripts: every `SERVER_SCRIPT_EVERY`-th on
/// a dedicated `server`; in a game by its `distance` from the camera (`REMOTE_SCRIPTS_NEAR`
/// and on), twice as far apart while the game is `struggling`, and every frame for the bus
/// we ride in (`inside`), with no camera, or with `OMSI_REMOTE_SCRIPTS_FULL` (`full`).
fn script_every(
    server: bool,
    distance: Option<f64>,
    inside: bool,
    struggling: bool,
    full: bool,
) -> u32 {
    if server {
        return SERVER_SCRIPT_EVERY;
    }
    let Some(d) = distance.filter(|_| !inside && !full) else {
        return 1;
    };
    if d <= REMOTE_SCRIPTS_NEAR {
        return 1;
    }
    let every = if d <= REMOTE_SCRIPTS_MID {
        REMOTE_SCRIPTS_MID_EVERY
    } else {
        REMOTE_SCRIPTS_FAR_EVERY
    };
    if struggling { every * 2 } else { every }
}

/// [`script_every`] for player `id`'s bus standing at `at`, with the camera where this
/// frame has it.
fn remote_script_every(server: bool, frame: &LanInput, id: u32, at: DVec3) -> u32 {
    script_every(
        server,
        frame.listener.map(|l| (at - l).length()),
        frame.inside_of == Some(id),
        frame.struggling,
        omsi_cfg::flags::OMSI_REMOTE_SCRIPTS_FULL.is_set(),
    )
}

/// Whether a player's bus's scripts run this step, and for how long a time: every
/// `every`-th step (`script_every`), with the time since they last ran.
fn scripts_due(wait: &mut (u32, f32), dt: f32, every: u32) -> Option<f32> {
    wait.0 += 1;
    wait.1 += dt;
    if wait.0 < every {
        return None;
    }
    let due = wait.1;
    *wait = (0, 0.0);
    Some(due)
}

/// One frame of another player's bus: the pose glides towards the latest state, the AI
/// scripts run with that state as their inputs (every `every`-th frame, `scripts_due`), the
/// table's variables are pinned to the sender's values, and the horn is pressed and let go
/// as theirs is.
fn drive_remote(rv: &mut RemoteVehicle, pose: &Pose, dt: f32, exact: bool, every: u32) {
    rv.name = pose.name.clone();
    rv.vehicle.pitch = pose.pitch;
    rv.vehicle.bank = pose.bank;
    rv.odometer += pose.speed_kmh / 3.6 * dt;
    if exact {
        // interpolated between their states (`RemoteVehicle::interpolated`): where it is
        // drawn is where it is, the doors and the moving parts as they were then
        rv.vehicle.position = DVec3::new(pose.x, pose.y, pose.z);
        rv.vehicle.heading = pose.heading as f64;
        rv.target = (rv.vehicle.position, rv.vehicle.heading);
        rv.pose_seen = (rv.vehicle.position, Instant::now());
        rv.rear = pose
            .rear
            .iter()
            .map(|q| (DVec3::new(q.x, q.y, q.z), q.heading as f64))
            .collect();
        place_remote_rear(&mut rv.vehicle, &rv.rear);
        rv.doors = pose.doors.clone();
        rv.suspension = pose.suspension.clone();
        rv.values = pose.values.clone();
    } else {
        // (an older game's states carry no clock:) where the bus is now, not where it was
        // when the pose left the other game: carried on along its heading at its speed for
        // the time since the pose came, plus the way over the network
        let at = DVec3::new(pose.x, pose.y, pose.z);
        if at != rv.pose_seen.0 {
            rv.pose_seen = (at, Instant::now());
        }
        let age = (rv.pose_seen.1.elapsed().as_secs_f64() + 0.04).min(0.4);
        let h = (pose.heading as f64).to_radians();
        let ahead = DVec3::new(h.sin(), h.cos(), 0.0) * (pose.speed_kmh as f64 / 3.6) * age;
        rv.target = (at + ahead, pose.heading as f64);
        // glide towards it: twenty updates a second, drawn at frame rate
        let k = (dt * 20.0).min(1.0);
        let kd = k as f64;
        let d = rv.target.0 - rv.vehicle.position;
        rv.vehicle.position += if d.length() > 25.0 { d } else { d * kd };
        rv.vehicle.heading = ease_heading(rv.vehicle.heading, rv.target.1, kd);
        // the rear sections where the other game has them
        rv.rear.resize(pose.rear.len(), (DVec3::ZERO, 0.0));
        for (cur, q) in rv.rear.iter_mut().zip(pose.rear.iter()) {
            // (carried on with the bus: a rear section follows the same way)
            let tgt = (DVec3::new(q.x, q.y, q.z) + ahead, q.heading as f64);
            let jump = cur.0 == DVec3::ZERO || (tgt.0 - cur.0).length() > 25.0;
            cur.0 = if jump {
                tgt.0
            } else {
                cur.0 + (tgt.0 - cur.0) * kd
            };
            cur.1 = if jump {
                tgt.1
            } else {
                ease_heading(cur.1, tgt.1, kd)
            };
        }
        place_remote_rear(&mut rv.vehicle, &rv.rear);
        glide(&mut rv.doors, &pose.doors, k);
        glide(&mut rv.suspension, &pose.suspension, k);
        glide(&mut rv.values, &pose.values, k);
    }
    // the wheels' travel (kneeling, bumps) as theirs
    let mut it = rv.suspension.iter();
    for axle in rv.vehicle.physics.wheels.iter_mut() {
        for w in axle.iter_mut() {
            w.suspension = it.next().copied().unwrap_or(0.0);
        }
    }
    if rv.track.stands_still(pose.id, dt) {
        return rv.last = pose.clone();
    }
    // the horn: pressed and let go as theirs (the scripts fire its sound events)
    let horn = pose.flags & omsi_net::FLAG_HORN != 0;
    if horn != rv.horn {
        rv.horn = horn;
        rv.vehicle.trigger(if horn { "horn" } else { "horn_off" });
    }
    let Some(dt) = scripts_due(&mut rv.script_wait, dt, every) else {
        return rv.last = pose.clone();
    };
    let t = rv.table.clone();
    let matched = pose.table == t.hash && !rv.stand_in && !rv.fallback;
    let engine = pose.flags & omsi_net::FLAG_ENGINE != 0;
    let electrics = pose.flags & omsi_net::FLAG_ELECTRICS != 0;
    // the AI scripts' inputs: an engine that is off is off, lights as a level (0.5
    // parking lights, 1 dipped, 2 main beam), the saloon lights, the pedals
    let mut inputs: Vec<(VarId, f32)> = Vec::with_capacity(8);
    let active = if engine || (electrics && t.engine_n.is_some()) {
        1.0
    } else {
        -1.0
    };
    inputs.extend(t.ai_engine.map(|id| (id, active)));
    inputs.extend(
        t.ai_light
            .map(|id| (id, [0.0, 0.5, 1.0, 2.0][pose.head.min(3) as usize])),
    );
    inputs.extend(
        t.ai_interior
            .map(|id| (id, (pose.interior > 0) as i32 as f32)),
    );
    inputs.extend(t.throttle.map(|id| (id, pose.throttle)));
    inputs.extend(t.brake.map(|id| (id, pose.brake)));
    // what is pinned to their values: the engine speed, the doors, and - for the same
    // vehicle files - the lamps, switches and sound and moving-part values
    let mut pinned: Vec<(VarId, f32)> =
        Vec::with_capacity(8 + t.lamps.len() + t.switches.len() + t.values.len());
    if !t.values.iter().any(|v| Some(v.1) == t.engine_n) {
        pinned.extend(t.engine_n.map(|id| (id, pose.rpm)));
    }
    pinned.extend(t.doors.iter().zip(&rv.doors).map(|(id, v)| (*id, *v)));
    if matched
        && pose.lamps.len() == t.lamps.len()
        && pose.switches.len() == t.switches.len()
        && rv.values.len() == t.values.len()
    {
        pinned.extend(
            t.lamps
                .iter()
                .zip(&pose.lamps)
                .map(|((_, id), v)| (*id, *v)),
        );
        pinned.extend(
            t.switches
                .iter()
                .zip(&pose.switches)
                .map(|((_, id), v)| (*id, *v)),
        );
        pinned.extend(
            t.values
                .iter()
                .zip(&rv.values)
                .map(|((_, id), v)| (*id, *v)),
        );
    }
    let doors_open = rv.doors.iter().any(|d| *d > 0.2);
    let frame = omsi_sim::vehicle::AiFrame {
        speed: pose.speed_kmh / 3.6,
        odometer: rv.odometer,
        steer_deg: pose.steer_deg,
        blinker: pose.blinker as i32,
        brake: pose.flags & omsi_net::FLAG_BRAKE != 0 || pose.brake > 0.1,
        lights: pose.head >= 2,
        high_beam: false,
        at_station: if doors_open { 1 } else { -1 },
        // Their stop's side is not on the wire: their doors are pinned to the openings
        // they send (see `doors` above), so which side the player's own script opened is
        // already in those values - the frame only runs the AI half of the script.
        at_station_side: 0.0,
        priority_warning: false,
        engine_off: false,
    };
    // Pin model animation inputs at their playback time. The raw variable
    // updates must not overwrite interpolated doors and moving parts again.
    pinned.extend(rv.synced.iter().map(|(id, v)| {
        (
            *id as VarId,
            rv.animations.value(*id, rv.animation_time).unwrap_or(*v),
        )
    }));
    // Pose strings remain a fallback until the full value arrives. Pin them too, so
    // local AI scripts cannot replace a stand-in's display before visual updates.
    let (display_names, free_names) = string_names(&mut rv.string_names, &rv.vehicle);
    let strings: Vec<_> = display_names
        .iter()
        .zip(&pose.texts)
        .filter(|(_, value)| omsi_net::remote_text::remote_string_ok(value, false))
        .chain(
            free_names
                .iter()
                .zip(&pose.freetex)
                .filter(|(_, value)| omsi_net::remote_text::freetex_ok(value)),
        )
        .filter_map(|(name, value)| {
            rv.vehicle
                .ty
                .program
                .str_var(name)
                .map(|id| (id, value.as_str()))
        })
        .filter(|(id, _)| !rv.synced_strings.contains_key(id))
        .chain(
            rv.synced_strings
                .iter()
                .map(|(id, value)| (*id, value.as_str())),
        )
        .collect();
    car_sync::apply(&mut rv.vehicle, &rv.car_synced, &rv.car_synced_strings);
    rv.vehicle
        .update_ai_with_strings(dt, &frame, &inputs, &pinned, &strings);
    car_sync::apply(&mut rv.vehicle, &rv.car_synced, &rv.car_synced_strings);
    rv.last = pose.clone();
}

/// Our vehicle's variables to the others, and theirs taken into the copies drawn here.
fn sync_vars(
    lan: &mut LanSession,
    game: &mut LanGame,
    player: Option<&omsi_sim::VehicleInstance>,
    dt: f32,
) {
    if omsi_cfg::flags::OMSI_NO_VAR_SYNC.is_set() {
        return;
    }
    if let Some(p) = player {
        let program = &p.ty.program;
        let key = Arc::as_ptr(program) as usize;
        if game.my_vars.as_ref().map(|m| m.0) != Some(key) {
            let t = var_table(program);
            log::info!(
                "LAN: {} variables and {} strings of our bus go to the others (table {:08x})",
                t.floats.len(),
                t.strings.len(),
                t.hash
            );
            game.my_var_schema = variable_schema::for_vehicle(p).encode();
            game.my_vars = Some((key, Arc::new(t)));
        }
        let t = game
            .my_vars
            .as_ref()
            .map(|m| m.1.clone())
            .expect("just made");
        let vars = &p.state.vars;
        let floats: Vec<f32> = t
            .floats
            .iter()
            .map(|id| vars.get(*id as usize).copied().unwrap_or(0.0))
            .collect();
        let strs = &p.state.str_vars;
        let strings: Vec<String> = t
            .strings
            .iter()
            .map(|id| strs.get(*id as usize).cloned().unwrap_or_default())
            .collect();
        let float_ids: Vec<u16> = (0..t.floats.len()).map(|i| i as u16).collect();
        let string_ids: Vec<u16> = (0..t.strings.len()).map(|i| i as u16).collect();
        lan.send_vars(t.hash, &float_ids, &floats, &string_ids, &strings, dt);
        let model = sync_table(game, p);
        let animated: Vec<_> = t
            .floats
            .iter()
            .enumerate()
            .filter(|(_, local)| model.animations.contains(*local))
            .map(|(index, _)| (index as u16, floats[index]))
            .collect();
        lan.send_animation_vars(t.hash, &animated, dt);
        if let Some(schema) = &game.my_var_schema {
            lan.send_var_schema(t.hash, schema, dt);
        }
        // `OMSI_DEBUG_VAR_SYNC=<variable>`: ours every two seconds, theirs as it came
        if let Some(name) = omsi_cfg::flags::OMSI_DEBUG_VAR_SYNC.var() {
            game.vars_log += dt;
            if game.vars_log > 2.0 {
                game.vars_log = 0.0;
                log::info!("LAN vars: ours {name} = {:?}", p.var(&name));
                for (id, rv) in &game.remotes {
                    let theirs = rv
                        .vehicle
                        .ty
                        .program
                        .var(&name)
                        .and_then(|k| rv.synced.get(&k).copied());
                    log::info!(
                        "LAN vars: player {id}'s {name} = {theirs:?} ({} variables, {} strings taken)",
                        rv.synced.len(),
                        rv.synced_strings.len()
                    );
                }
            }
        }
    }
    for manifest in lan.take_var_schemas() {
        let Some(rv) = game.remotes.get_mut(&manifest.id) else {
            continue;
        };
        if rv.stand_in || rv.fallback {
            continue;
        }
        for (index, text) in manifest.strings {
            if index != 0 {
                continue;
            }
            let Some(schema) = omsi_net::var_schema::Schema::decode(&text) else {
                continue;
            };
            if schema.table_hash() != manifest.table || rv.remote_schema.as_ref() == Some(&schema) {
                continue;
            }
            if rv.local_schema.is_none() {
                rv.local_schema = Some(variable_schema::for_vehicle(&rv.vehicle));
            }
            let local = rv.local_schema.as_ref().expect("just made");
            let previous_texture_vars = rv
                .vars
                .as_ref()
                .map(|t| t.hash)
                .unwrap_or_else(|| local.table_hash());
            if local.table_hash() != manifest.table {
                rv.vars = variable_schema::mapping(&rv.vehicle.ty.program, local, &schema);
                rv.synced.clear();
                rv.synced_strings.clear();
                rv.animations.clear();
                if rv.vars.is_some() {
                    log::info!(
                        "LAN: player {} variable tables differ; model and sound variables agree, synchronizing common names",
                        manifest.id
                    );
                } else {
                    log::warn!(
                        "LAN: player {} variable tables differ and model/sound variable references are incompatible; variable synchronization disabled",
                        manifest.id
                    );
                }
            } else {
                rv.vars = Some(var_table(&rv.vehicle.ty.program));
            }
            if rv.vars.as_ref().map(|t| t.hash) != Some(previous_texture_vars) {
                // The approved variable table changed (or became incompatible). A fresh
                // cookie prevents old pixels being applied while the owner initializes it.
                rv.texture_subscription = None;
                lan.unsubscribe_script_textures(manifest.id);
            }
            rv.remote_schema = Some(schema);
        }
    }
    for v in lan.take_vars() {
        let Some(rv) = game.remotes.get_mut(&v.id) else {
            continue;
        };
        if rv.stand_in || rv.fallback {
            continue;
        }
        if rv.vars.is_none() {
            // Equal full tables work immediately. Differing tables wait for the
            // complete recovered manifest; their indices must never be guessed.
            let t = var_table(&rv.vehicle.ty.program);
            if t.hash == v.table {
                rv.vars = Some(t);
            }
        }
        let Some(t) = rv.vars.as_ref() else { continue };
        if t.hash != v.table {
            continue;
        }
        let (nf, ns) = (rv.vehicle.state.vars.len(), rv.vehicle.state.str_vars.len());
        for (id, x) in v.floats {
            if let Some(&local) = t.floats.get(id as usize) {
                if (local as usize) < nf && x.is_finite() {
                    if v.sent_ms == 0 || rv.animations.push(local, v.sent_ms, x) {
                        rv.synced.insert(local, x);
                    }
                }
            }
        }
        let pictures = if v.strings.is_empty() {
            Vec::new()
        } else {
            freetex_ids(&rv.vehicle.ty)
        };
        rv.synced_strings
            .extend(mapped_remote_strings(t, v.strings, ns, &pictures));
    }
}

/// Check the local destination's role after translating the owner's wire index:
/// compatible buses can assign different indices to the same picture variable.
fn mapped_remote_strings<'a>(
    table: &'a crate::sync::VarTable,
    strings: Vec<(u16, String)>,
    count: usize,
    pictures: &'a [u32],
) -> impl Iterator<Item = (u32, String)> + 'a {
    strings.into_iter().filter_map(move |(id, value)| {
        let local = *table.strings.get(id as usize)?;
        ((local as usize) < count
            && omsi_net::remote_text::remote_string_ok(&value, pictures.contains(&local)))
        .then_some((local, value))
    })
}

fn publish_script_textures(
    lan: &mut LanSession,
    game: &mut LanGame,
    player: Option<&mut omsi_sim::VehicleInstance>,
    bus: &str,
) {
    let Some(player) = player else {
        lan.clear_script_textures();
        game.my_texture_table = None;
        return;
    };
    let key = Arc::as_ptr(&player.ty) as usize;
    if game.my_texture_table.map(|t| t.0) != Some(key) {
        game.my_texture_table = Some((
            key,
            script_texture_table(bus, &player.ty.program, &player.ty.model.script_textures),
        ));
    }
    let table = game.my_texture_table.unwrap().1;
    let images = player
        .host
        .script_textures
        .iter_mut()
        .map(|t| {
            t.released_image().map(
                |(width, height, mipmaps, rgba)| omsi_net::scripttex::Image {
                    width,
                    height,
                    mipmaps,
                    rgba,
                },
            )
        })
        .collect();
    lan.set_script_textures(table, images);
}

fn receive_script_textures(lan: &mut LanSession, game: &mut LanGame) {
    for (&id, rv) in &mut game.remotes {
        // A stand-in is another vehicle, never a target for the owner's pixels.
        if rv.stand_in || rv.fallback || rv.vehicle.host.script_textures.is_empty() {
            continue;
        }
        if rv.remote_schema.is_some() && rv.vars.is_none() {
            continue;
        }
        if rv.texture_subscription.is_none_or(|s| s.2 != lan.welcomes) {
            let Some(table) = script_texture_subscription_table(
                &rv.made_as.0,
                &rv.vehicle.ty.program,
                &rv.vehicle.ty.model.script_textures,
                rv.remote_schema.as_ref(),
                rv.vars.as_ref(),
            ) else {
                continue;
            };
            let cookie = lan.subscribe_script_textures(id, table);
            rv.texture_subscription = Some((cookie, table, lan.welcomes));
        }
    }
    for incoming in lan.take_script_textures() {
        let Some(rv) = game.remotes.get_mut(&incoming.owner) else {
            continue;
        };
        if rv.stand_in
            || rv.fallback
            || rv.texture_subscription.map(|s| (s.0, s.1))
                != Some((incoming.cookie, incoming.table))
        {
            continue;
        }
        if let Some(texture) = rv
            .vehicle
            .host
            .script_textures
            .get_mut(incoming.index as usize)
        {
            let image = incoming.image;
            texture.apply_network(image.width, image.height, image.mipmaps, &image.rgba);
        }
    }
}

/// What the first half of a frame's LAN play ([`tick_send`]) hands to the second
/// ([`tick_receive`]): the world changes so far and the players the session dropped.
pub struct Sent {
    updates: Vec<WorldUpdate>,
    gone: Vec<u32>,
}

/// LAN play, once a frame, first half: send our bus, answer joining players (with our
/// bus and `cars`, the host's AI cars' footprints) and take our vehicle's variables to the
/// others. The game then mirrors the shared world (omsi-app's `lan_world`) and calls
/// [`tick_receive`].
pub fn tick_send(
    lan: &mut LanSession,
    game: &mut LanGame,
    dt: f32,
    args: &LanConfig,
    mut player: Option<&mut omsi_sim::VehicleInstance>,
    cars: &dyn Fn() -> Vec<Footprint>,
    duty: Option<(&str, &str)>,
    frame: &LanInput,
) -> Sent {
    let mut updates = Vec::new();
    if lan.role == Role::Client && ws_came_back() {
        lan.rehello();
    }
    let mut mine = my_pose(
        game,
        player.as_deref(),
        frame.figure.as_deref(),
        args,
        duty,
        frame.riders,
    );
    mine.tour = frame.tour.clone().unwrap_or_default();
    mine.walker = frame.walker;
    if !mine.has_vehicle() {
        mine.figure = figure_name(frame.figure.as_deref(), args);
    }
    // (only while driving: on foot or as a passenger the radio key does nothing)
    mine.radio_keyed = frame.radio_keyed && frame.walker.is_none() && mine.has_vehicle();
    mine.waving = frame.waving && frame.walker.is_none();
    mine.collisions = game
        .collisions
        .guard(frame.collisions, player.as_deref(), lan.welcomes, dt)
        && mine.has_vehicle();
    collisions::tell_hits(lan, game, player.as_deref_mut(), dt);
    if lan.role == Role::Host {
        crate::bans::sync_host(lan);
        let tours = crate::duties::tours(lan);
        if tours != game.tours {
            game.tours = tours.clone();
            updates.push(WorldUpdate::Tours(tours));
        }
        if let Some(c) = frame.clock {
            lan.set_clock(&date_of(c), c.time);
        }
        if !lan.pending_joins().is_empty() {
            lan.set_local_footprints(host_footprints(player.as_deref(), cars));
            lan.answer_joins();
        }
    }
    if let Some(p) = player.as_deref_mut() {
        sound_sync::publish_vehicle(lan, game, p, 0, args);
    }
    let gone = lan.tick(dt, &mine);
    sound_sync::receive(lan, game, dt);
    publish_script_textures(lan, game, player.as_deref_mut(), &mine.bus);
    buses::tick(lan, args, &mine, player.as_deref());
    sync_vars(lan, game, player.as_deref(), dt);
    if let Some(p) = player
        .as_deref()
        .filter(|_| !omsi_cfg::flags::OMSI_NO_VAR_SYNC.is_set())
    {
        car_sync::send(lan, game, p, dt);
    }
    car_sync::receive(lan, game);
    Sent { updates, gone }
}

/// LAN play, once a frame, second half (after [`tick_send`] and the shared world): place
/// our bus when the host's list arrives late, keep a vehicle for each player (what the
/// view is to draw and hear of them goes into [`LanGame::drawn`]), follow the host's world
/// and clock, and collect the chat. Returns what the game has to change about its world.
#[allow(clippy::too_many_arguments)]
pub fn tick_receive(
    lan: &mut LanSession,
    game: &mut LanGame,
    sent: Sent,
    dt: f32,
    args: &LanConfig,
    host: &dyn LanHost,
    mut player: Option<&mut omsi_sim::VehicleInstance>,
    net: Option<&Network>,
    frame: &LanInput,
) -> Vec<WorldUpdate> {
    let Sent { mut updates, gone } = sent;
    if lan.role == Role::Client {
        crate::mods::line::follow(lan);
    }
    let world = host.world();
    // the host's world: taken over at a late welcome, the clock kept in step
    if let (Role::Client, Some(clock)) = (lan.role, frame.clock) {
        if lan.welcomes != game.adopted && lan.welcome.is_some() {
            updates.extend(adopt_at_runtime(args, host, lan, game, clock));
            game.slew = 0.0;
            lan.take_host_clock();
        } else if let Some(h) = lan.take_host_clock() {
            // the host changed its weather (its administration): ours follows
            if runtime_weather_changed(
                &h.world.weather,
                args.weather.as_deref(),
                game.weather_seen.as_deref(),
            ) {
                game.weather_seen = Some(h.world.weather.clone());
                if let Ok(wt) = host_weather(args, host, &h.world.weather) {
                    let shown = if h.world.weather.trim().is_empty() {
                        "the map's default"
                    } else {
                        h.world.weather.as_str()
                    };
                    log::info!("LAN: the host's weather is now {shown}");
                    updates.push(WorldUpdate::Weather(wt, h.weather_secs));
                }
            }
            if let Some(hc) = host_clock_now(&h) {
                let gap = clock_gap(&hc, clock);
                game.last_gap = Some(gap);
                if gap.abs() > CLOCK_JUMP {
                    log::info!(
                        "LAN: our clock is {gap:+.1} s off the host's; set to {} {:02}:{:02}:{:02}",
                        date_of(&hc),
                        (hc.time / 3600.0) as i32,
                        ((hc.time % 3600.0) / 60.0) as i32,
                        (hc.time % 60.0) as i32
                    );
                    updates.push(WorldUpdate::Clock {
                        year: hc.year,
                        day_of_year: hc.day_of_year,
                        time: hc.time,
                    });
                    game.slew = 0.0;
                } else {
                    game.slew = gap;
                }
            }
        }
        if game.slew.abs() > 1.0e-3 {
            // caught up within a few seconds
            let step = game.slew * (dt as f64 * 0.5).min(1.0);
            game.slew -= step;
            updates.push(WorldUpdate::Slew(step));
        }
    }
    // a list of what stands at our spawn that came after the bus was placed: move it only
    // if it has not been driven
    if lan.role == Role::Client && !lan.spawn_settled {
        if let (Some(near), Some(p), Some(world)) =
            (lan.near.clone(), player.as_deref_mut(), world.as_deref())
        {
            if p.physics.velocity_kmh().abs() < 1.0 {
                clear_spawn(p, &near, world, host, net);
            } else {
                log::info!(
                    "LAN: the host's list came after we drove off; our bus stays where it is"
                );
            }
            lan.spawn_settled = true;
        }
    }
    // OMSI_LAN_SAY="30=Hallo;45=Tschüss": chat lines said at these seconds of the session
    // (for tests of games that have no keyboard: offscreen runs)
    game.clock += dt;
    if let Some(script) = omsi_cfg::flags::OMSI_LAN_SAY.var() {
        for item in script.split(';') {
            if let Some((at, text)) = item.split_once('=') {
                if at
                    .trim()
                    .parse::<f32>()
                    .map(|t| t <= game.clock && t > game.clock - dt)
                    .unwrap_or(false)
                {
                    chat_send(lan, game, text);
                }
            }
        }
    }
    for e in lan.take_events() {
        chat::hear(game, e);
    }
    game.status_t -= dt;
    if game.status_t <= 0.0 {
        write_status(lan, game, player.as_deref());
        game.friends = friends::among_players(lan);
        game.status_t = 2.0;
    }
    // (the others' vehicles are kept only while there is a world to draw them in)
    if world.is_none() || !frame.drawn {
        return updates;
    }
    for id in gone {
        lan.unsubscribe_script_textures(id);
        if let Some(rv) = game.remotes.remove(&id) {
            log::info!("LAN: no longer drawing player {id} '{}'", rv.name);
            game.drawn.events.push(RemoteEvent::Gone(id));
        }
    }
    // a player the session forgot (timed out), or one that has no bus any more, is dropped
    // as well
    let known: Vec<u32> = lan
        .peers()
        .filter(|p| !(p.has_pose && !p.pose.has_vehicle()))
        .map(|p| p.pose.id)
        .collect();
    let stale: Vec<u32> = game
        .remotes
        .keys()
        .copied()
        .filter(|id| !known.contains(id))
        .collect();
    for id in stale {
        lan.unsubscribe_script_textures(id);
        if game.remotes.remove(&id).is_some() {
            game.drawn.events.push(RemoteEvent::Gone(id));
        }
    }
    let mut poses: Vec<Pose> = lan
        .peers()
        .filter(|p| p.has_pose && p.has_info && p.pose.has_vehicle())
        .map(|p| p.pose.clone())
        .collect();
    poses.sort_by_key(|p| omsi_net::is_parked(p.id));
    for pose in poses {
        // (a bus another stands in for is still asked for, in the background, when it is time
        // - the one standing in is not made again each time: only once theirs is here)
        if game
            .remotes
            .get(&pose.id)
            .is_some_and(|rv| rv.fallback && rv.read_failed.is_none())
            && omsi_net::is_fingerprint(&pose.content)
            && crate::mods::vehicles::retry_due(&pose.content)
        {
            crate::mods::vehicles::want(
                &args.root,
                pose.id,
                [&pose.content, &pose.core],
                &pose.bus,
                &pose.paint,
                args.allow_server_fleet,
            );
        }
        // another vehicle than before (the player changed buses), or another paint scheme on
        // it: made again
        if game
            .remotes
            .get(&pose.id).filter(|_| remote_type::its_turn(game, pose.id))
            .map(|rv| {
                rv.made_as.0 != pose.bus
                    || rv.made_as.1 != pose.paint
                    || rv.made_as.2 != pose.content
                    || rv.stand_in && rv.made_gen != omsi_cfg::content_generation()
                    // (a bus that could not be had, when it is time to ask again: else only
                    // another bus coming asked for it once more, and the box stayed)
                    || rv.stand_in && crate::mods::vehicles::retry_due(&pose.content)
                    // (a box made in the moment before its bus was here, or was known not to
                    // be had)
                    || rv.stand_in && rv.made_known.box_is_over(remote_type::Known::of(&pose.content))
                    // (a box while its bus was read off the frame, when a bus is done)
                    || rv.made_reading.as_ref().is_some_and(|(g, path, paint)| *g != crate::remote_load::generation() && crate::remote_load::due(path, paint))
                    // (another bus standing in for theirs, once theirs is here)
                    || rv.fallback && rv.read_failed.is_none() && omsi_net::is_fingerprint(&pose.content) && crate::mods::vehicles::ready(&pose.content)
                    // (their own bus that could not be read, once it reads: tried again after a
                    // while, in the background)
                    || rv.read_failed.as_ref().is_some_and(|(at, path)| at.elapsed() >= crate::remote_load::RETRY && matches!(crate::remote_load::get(&args.root, path, &pose.paint), crate::remote_load::Got::Ready(..)))
            })
            .unwrap_or(false)
        {
            lan.unsubscribe_script_textures(pose.id);
                if game.remotes.remove(&pose.id).is_some() {
                game.drawn.events.push(RemoteEvent::Gone(pose.id));
            }
        }
        if !game.remotes.contains_key(&pose.id) && remote_type::its_turn(game, pose.id) {
            let key = (pose.id, pose.bus.clone());
            if game
                .failed
                .get(&key)
                .is_some_and(|t| t.elapsed().as_secs_f32() < 30.0)
            {
                continue;
            }
            let Some(rv) = new_remote(game, args, &pose, player.as_deref(), host, frame.clock)
            else {
                game.failed.insert(key, std::time::Instant::now());
                continue;
            };
            game.failed.remove(&key);
            game.remotes.insert(pose.id, rv);
            game.drawn.events.push(RemoteEvent::Made(pose.id));
        }
        let Some(rv) = game.remotes.get_mut(&pose.id) else {
            continue;
        };
        game.another_bus.met(rv, &pose, player.as_deref());
        // line and destination on the displays
        let want = (pose.line.clone(), pose.destination.clone());
        if want != rv.shown && !want.1.is_empty() {
            if let Some(i) = rv.vehicle.ty.program.str_var("Linie") {
                rv.vehicle.state.str_vars[i as usize] = want.0.clone();
            }
            host.set_destination(&mut rv.vehicle, rv.hof.as_deref(), &want.0, &want.1);
            log::info!(
                "LAN: player {} '{}' shows {}{}",
                pose.id,
                pose.name,
                if want.0.is_empty() {
                    String::new()
                } else {
                    format!("line {} ", want.0)
                },
                want.1
            );
            rv.shown = want;
        }
        // between their states as they were sent (older games: gliding towards the newest)
        if let Some(peer) = lan.peers().find(|p| p.pose.id == pose.id) {
            rv.take_samples(&peer.history);
        }
        let every = remote_script_every(args.server, frame, pose.id, rv.vehicle.position);
        match rv.interpolated() {
            Some(mut ip) => {
                // (who they are, what their bus shows: the newest state's)
                ip.set_info(&pose);
                drive_remote(rv, &ip, dt, true, every);
            }
            None => drive_remote(rv, &pose, dt, false, every),
        }
        // (its sounds follow it: `view_sync::lan`)
        game.drawn
            .heard
            .push((pose.id, frame.inside_of == Some(pose.id)));
    }
    receive_script_textures(lan, game);
    collisions::step(lan, game, player, dt);
    // OMSI_TRACE_REMOTE=<file.csv>: where each other player's bus is drawn, every frame
    if let Some(path) = omsi_cfg::flags::OMSI_TRACE_REMOTE.var() {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            for (id, rv) in game.remotes.iter() {
                let _ = writeln!(
                    f,
                    "{:.4},{id},{:.3},{:.3},{:.3},{:.2},{}",
                    lan_now(),
                    rv.vehicle.position.x,
                    rv.vehicle.position.y,
                    rv.vehicle.position.z,
                    rv.vehicle.heading,
                    rv.track.has_offset()
                );
            }
        }
    }
    hud::debug_log(lan, game, dt);
    updates
}

mod chat;
pub mod collisions;
#[cfg(test)]
pub(crate) use chat::admin_chat_arg;
pub use chat::{
    ChatKey, ChatLine, ChatRole, chat_key, chat_line, chat_open, chat_send, chat_swallow, chat_type,
};

mod hud;
pub use hud::hud_lines;

mod local_fleet;
mod remote_type;
use remote_type::{RemoteType, remote_type};
mod tag;
pub use tag::tag_text;

#[cfg(test)]
mod tests;
