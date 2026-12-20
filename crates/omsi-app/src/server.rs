//! What is left of the game's dedicated-server mode: the pieces the offscreen run still
//! reads while `args.server` is set. `openomsi --server` itself is gone (the game says so and
//! ends, see `lib.rs`): the dedicated server is `openomsi-server` (crate `omsi-server`).

use super::*;

pub(crate) use omsi_lan::server_cfg::{enforce_vehicles, player_info};

/// The floor nearest the height a parked bus stands at (a bus on the lower of two floors
/// stays on it); only where there is none, the one further up, then the terrain.
pub(crate) fn parked_floor(world: &World, x: f64, y: f64, near: f64) -> Option<f64> {
    world
        .stand_height(x, y, near)
        .or_else(|| world.stand_height(x, y, near + 4.0))
        .or_else(|| world.ground_height(x, y))
}

pub(crate) fn park_buses(server: bool, args: &Args, world: &World) {
    if server {
        let spots: Vec<omsi_lan::parked::Spot> = world
            .global
            .entry_points
            .iter()
            .filter_map(|e| world.entry_point_place(e))
            .map(|(at, h)| (at.to_array(), h[0] as f32))
            .collect();
        omsi_lan::parked::start(&args.root, &args.map, &spots, &|x, y, near| {
            parked_floor(world, x, y, near)
        });
    }
}

/// A dedicated server's people: whether it has any (`passengers`) and its
/// `passenger_density` (None: the machine's own passengers setting).
pub(crate) static SERVER_PASSENGERS: std::sync::OnceLock<(bool, Option<f32>)> =
    std::sync::OnceLock::new();

pub(crate) use omsi_lan::server_cfg::installed_maps;

/// The airport whose METAR report a dedicated server's weather follows (None: no METAR sync).
pub(crate) static SERVER_METAR: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

/// A dedicated server's admin and moderator passwords and clock speed (for the host loop).
pub(crate) static SERVER_ADMIN: std::sync::OnceLock<(String, String, f64)> =
    std::sync::OnceLock::new();

/// What of a dedicated server's state stays as `server.cfg` says (the rest is the loop's).
static SERVER_STATE: std::sync::OnceLock<omsi_admin::ServerState> = std::sync::OnceLock::new();

/// The server's state for the admins' panels now (`time`: the clock, s; `world`: as for
/// `GET /status`).
pub(crate) fn admin_state(
    time: f64,
    speed: f64,
    weather: &str,
    metar: Option<&str>,
    world: omsi_net::ws::WorldCounts,
) -> omsi_admin::ServerState {
    let clock = time.rem_euclid(86_400.0);
    omsi_admin::ServerState {
        time: crate::schedule::hhmm(clock),
        clock,
        clock_speed: speed,
        weather: weather.to_string(),
        metar: metar.map(str::to_string),
        traffic: world.traffic,
        passengers: world.passengers,
        passenger_density: world.passenger_density,
        waiting: world.waiting,
        walking: world.walking,
        aboard: world.aboard,
        cars: world.cars,
        buses: world.buses,
        ..SERVER_STATE.get().cloned().unwrap_or_default()
    }
}

/// A dedicated server run: graphics without a device, the whole world by interest.
pub(crate) static SERVER_MODE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Every second of a server run: what the status page says (players, time, weather) and
/// who is where (`GET /players`, when `share_positions` is on; `GET /buses` tells the AI
/// timetable buses when `share_ai` is on).
pub(crate) fn tick_status(lan: &omsi_net::LanSession, time: f64, weather: &str) {
    let players = lan.peers().filter(|p| p.has_info).count();
    // (the admin's clock shift may take the time below 0 or past midnight: 23:08 had come
    // out as "00:-52")
    omsi_net::addrs::find_direct(lan, |a| crate::lan::update_server_direct(a));
    crate::lan::update_server_info(
        players,
        &lan.world.date,
        &crate::schedule::hhmm(time.rem_euclid(86400.0)),
        weather,
    );
    let parked = omsi_lan::parked::server_free();
    let poses: Vec<&omsi_net::Pose> = lan
        .peers()
        .filter(|p| p.has_info && p.has_pose)
        .map(|p| &p.pose)
        .chain(&parked)
        .collect();
    let list = poses
        .iter()
        .filter_map(|q| player_info(q, |id| poses.iter().copied().find(|o| o.id == id)))
        .collect();
    crate::lan::update_server_players(list);
}

