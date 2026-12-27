//! In-session CPU world restart. This is deliberately NOT a process exit:
//! the authenticated LAN session owns its port, session code and gateway.

use anyhow::{Context, Result, anyhow, ensure};
use omsi_lan::admin::{ServerAdmin, ServerRules};
use omsi_lan::server_cfg::ServerCfg;
use omsi_map::global::GlobalCfg;
use omsi_sim::SimClock;
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::console;
use crate::runtime::{INITIAL_TILE_LIMIT, initial_tiles, make_cpu_sim};
use crate::simulation::CpuSimulation;
use crate::streaming::{MAX_POPULATED_TILES, StreamWorker};
use crate::timetable::{CpuTimetable, scheduled_budget};
use crate::transport::HostTransport;

/// Sim changes that can safely be applied after recreating the CPU world.
/// Network identity, map, time origin, publishing, authentication, content
/// sharing, admin settings and ports are deliberately immutable.
const REBUILDABLE: &[&str] = &["timetable", "passengers", "ai_max_humans"];

/// The settings the rebuilt world runs with: the file's hot and rebuildable ones, and the
/// running server's for all the others, whose keys come with it (they wait for a new start).
pub fn read_config(
    path: &Path,
    active: &ServerCfg,
    simulated: bool,
) -> Result<(ServerCfg, Vec<&'static str>)> {
    ensure!(path.is_file(), "configuration file is missing");
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    crate::reload::check_hot_values(&text)?;
    let (next, _) = crate::mod_policy::load(path, crate::population::MAX_EXPERIMENTAL_TRAFFIC)?;
    let waiting: Vec<_> = crate::reload::restart_required(active, &next)
        .into_iter()
        .filter(|field| !REBUILDABLE.contains(field))
        .collect();
    let mut merged = crate::reload::with_hot(active, &next);
    merged.timetable = next.timetable;
    merged.passengers = next.passengers;
    merged.ai_limits.max_humans = next.ai_limits.max_humans;
    if simulated {
        crate::runtime::allow_simulated_roam(&merged)?;
    } else {
        crate::runtime::allow_free_roam(&merged)?;
    }
    Ok((merged, waiting))
}

pub struct Prepared {
    pub simulation: CpuSimulation,
    pub timetable: Option<CpuTimetable>,
    pub streamer: StreamWorker,
    pub keys: Vec<(i32, i32)>,
    pub global: GlobalCfg,
}

/// The world of a `restart` in the making, on a thread of its own: a big map takes longer to
/// read than the players wait for a silent server (`omsi_net::TIMEOUT`).
#[derive(Default)]
pub struct Rebuild(Option<Receiver<Rebuilt>>);

/// The settings it runs with, the date it was made for, and the world (or why there is none).
pub type Rebuilt = (ServerCfg, i32, Result<Prepared>);

impl Rebuild {
    pub fn running(&self) -> bool {
        self.0.is_some()
    }

    /// Begin one, for the moment `clock` tells, with the `tiles` in use now.
    pub fn start(
        &mut self,
        root: &Path,
        cfg: ServerCfg,
        clock: SimClock,
        simulated: bool,
        tiles: Vec<(i32, i32)>,
    ) {
        let root = root.to_path_buf();
        self.start_with(cfg, clock.date_code(), move |cfg| {
            prepare_with_active(&root, cfg, &clock, simulated, &tiles)
        });
    }

    fn start_with(
        &mut self,
        cfg: ServerCfg,
        date: i32,
        make: impl FnOnce(&ServerCfg) -> Result<Prepared> + Send + 'static,
    ) {
        let (made, take) = channel();
        self.0 = Some(take);
        let spawned = std::thread::Builder::new()
            .name("omsi-world-rebuild".into())
            .spawn(move || {
                let world = make(&cfg);
                let _ = made.send((cfg, date, world));
            });
        if let Err(e) = spawned {
            log::warn!("server console: no thread to build the world on: {e}");
        }
    }

    /// What became of it, once (None: still at it, or none asked for).
    pub fn done(&mut self) -> Option<Result<Rebuilt>> {
        let answer = match self.0.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(done) => Ok(done),
            Err(TryRecvError::Disconnected) => Err(anyhow!("the building of the world broke off")),
        };
        self.0 = None;
        Some(answer)
    }
}

/// `reload` applied, and a `restart`'s world begun.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ask_console_changes(
    root: &Path,
    config_path: &Path,
    simulated: bool,
    clock: f64,
    calendar: &mut crate::clock::NativeCalendar,
    live_cfg: &mut ServerCfg,
    sim: &mut CpuSimulation,
    net: &mut HostTransport,
    schedule: &mut Option<CpuTimetable>,
    rules: &mut ServerRules<'_>,
    admin_state: &mut ServerAdmin,
    global: &GlobalCfg,
    initial: &[(i32, i32)],
    rebuild: &mut crate::reboot::Rebuild,
) {
    if console::take_reload_requested() {
        if let Err(error) = crate::reload::apply(
            config_path,
            live_cfg,
            simulated,
            sim,
            net,
            schedule,
            rules,
            admin_state,
        ) {
            log::warn!("server console: /reload refused; settings unchanged: {error}");
        }
    }
    if !console::take_restart_requested() {
        return;
    }
    match read_config(config_path, live_cfg, simulated) {
        Ok((next, waiting)) => {
            if !waiting.is_empty() {
                log::info!(
                    "server console: waiting for a new start (`restart server`): {}",
                    waiting.join(", ")
                );
            }
            log::info!("server console: building the world again; the players drive on meanwhile");
            let now = calendar.at(clock + admin_state.shift).clone();
            let tiles = crate::runtime::tiles_in_use(net.session(), global, initial);
            rebuild.start(root, next, now, simulated, tiles);
        }
        Err(error) => {
            log::warn!("server console: /restart refused; live world unchanged: {error:#}");
        }
    }
}

/// A Chrono transition or a restart must not forget the remote drivers' already streamed
/// neighborhoods. Keep their active tiles first, followed by the normal
/// entrypoint selection, with the same bounded CPU tile budget.
fn selected_tiles(
    global: &GlobalCfg,
    index: &omsi_world::map_index::MapIndex,
    previous: &[(i32, i32)],
) -> Vec<(i32, i32)> {
    let valid: HashSet<_> = global.tiles.iter().map(|t| (t.x, t.y)).collect();
    let mut selected = Vec::new();
    let mut seen = HashSet::new();
    for key in previous
        .iter()
        .copied()
        .chain(initial_tiles(global, index, INITIAL_TILE_LIMIT))
    {
        if valid.contains(&key) && seen.insert(key) {
            selected.push(key);
            if selected.len() == MAX_POPULATED_TILES {
                break;
            }
        }
    }
    selected
}

/// Build the candidate completely before modifying any live simulation state.
/// Failed loads leave the old map, gateway, ports and existing LAN identity intact.
pub(crate) fn prepare_with_active(
    root: &Path,
    cfg: &ServerCfg,
    clock: &SimClock,
    simulated: bool,
    previous: &[(i32, i32)],
) -> Result<Prepared> {
    let path = omsi_cfg::resolve_path(root, &cfg.map);
    // Chrono overrides use the actual current simulated date after midnight,
    // rather than reinstating the original day from server.cfg.
    let mut map = crate::world::HostWorld::open(root, &path, clock.date_code())
        .with_context(|| format!("reloading CPU map {}", path.display()))?;
    ensure!(
        map.index.tiles_read > 0,
        "restart map has no readable tiles"
    );
    let keys = selected_tiles(&map.global, &map.index, previous);
    ensure!(!keys.is_empty(), "restart map has no selected tiles");
    map.install_spline_ground_surfaces(&keys);
    map.install_stop_lists(&keys);
    let signals = map.network_with_traffic_lights(&keys);
    map.install_static_box_collisions(&keys, &signals.network.lanes);
    ensure!(
        !signals.network.lanes.is_empty(),
        "restart found no usable lanes"
    );
    let mut simulation = make_cpu_sim(root, cfg, &map, &keys, signals, simulated, clock.time);
    let timetable = if simulated && cfg.timetable {
        let next = CpuTimetable::new(
            root,
            &simulation.world,
            map.global.transport,
            clock,
            scheduled_budget(cfg.ai_limits.max_scheduled),
        );
        if cfg.passengers {
            simulation.people.stop_targets = Some(next.sim.stop_targets());
            simulation.people.stop_target_objects = Some(next.sim.stop_target_objects());
            simulation.people.stop_names = Some(next.sim.stop_names());
        }
        Some(next)
    } else {
        None
    };
    let global = map.global.clone();
    let streamer = if simulated {
        StreamWorker::start_populated(map, keys.clone())?
    } else {
        StreamWorker::start(map)?
    };
    Ok(Prepared {
        simulation,
        timetable,
        streamer,
        keys,
        global,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrono_rebuild_keeps_valid_loaded_player_tiles_without_duplicates() {
        use omsi_map::global::MapTileRef;
        let mut global = GlobalCfg::default();
        global.tiles = (0..220)
            .map(|x| MapTileRef {
                x,
                y: 0,
                ..Default::default()
            })
            .collect();
        let index = omsi_world::map_index::MapIndex::default();
        let retained = selected_tiles(&global, &index, &[(210, 0), (211, 0), (210, 0), (999, 0)]);
        assert_eq!(&retained[..2], &[(210, 0), (211, 0)]);
        assert!(!retained.contains(&(999, 0)));
        assert!(retained.contains(&(0, 0)));
        assert_eq!(
            retained.len(),
            retained.iter().copied().collect::<HashSet<_>>().len()
        );
        assert!(retained.len() <= MAX_POPULATED_TILES);
    }

    #[test]
    fn a_restart_keeps_the_tiles_the_players_are_on() {
        use omsi_map::global::MapTileRef;
        let mut global = GlobalCfg::default();
        global.tiles = (0..220)
            .map(|x| MapTileRef {
                x,
                y: 0,
                ..Default::default()
            })
            .collect();
        let (host, _player) = crate::dispatch_tests::joined(&omsi_net::Pose {
            bus: "Vehicles/Bus.bus".into(),
            flags: omsi_net::FLAG_VEHICLE,
            x: 200.5 * omsi_map::tile_size(),
            y: 10.0,
            ..Default::default()
        });
        let index = omsi_world::map_index::MapIndex::default();
        let initial = initial_tiles(&global, &index, INITIAL_TILE_LIMIT);
        let tiles = crate::runtime::tiles_in_use(&host, &global, &initial);
        let kept = selected_tiles(&global, &index, &tiles);
        for x in [199, 200, 201] {
            assert!(kept.contains(&(x, 0)), "{x}");
        }
        assert!(initial.iter().all(|k| kept.contains(k)));
    }

    /// The world is built beside the server's steps, and one that fails (or breaks off)
    /// leaves the way free for the next.
    #[test]
    fn a_rebuild_does_not_hold_the_server_up() {
        let path = std::env::temp_dir().join(format!("omsi-rebuild-{}.cfg", std::process::id()));
        let text = include_str!("../../../scripts/server-headless/server-simulation.cfg");
        std::fs::write(&path, text).unwrap();
        let cfg = ServerCfg::load(&path, 320).unwrap();
        std::fs::remove_file(path).unwrap();
        let mut rebuild = Rebuild::default();
        assert!(rebuild.done().is_none() && !rebuild.running());
        let (go, wait) = channel::<()>();
        rebuild.start_with(cfg.clone(), 19890530, move |_| {
            let _ = wait.recv();
            Err(anyhow!("no map"))
        });
        assert!(rebuild.done().is_none(), "still at it");
        assert!(rebuild.running());
        let done = |r: &mut Rebuild| loop {
            if let Some(d) = r.done() {
                return d;
            }
            std::thread::yield_now();
        };
        go.send(()).unwrap();
        let (_, date, world) = done(&mut rebuild).unwrap();
        assert!(date == 19890530 && world.is_err() && !rebuild.running());
        rebuild.start_with(cfg, 19890530, |_| panic!("a broken tile"));
        assert!(done(&mut rebuild).is_err() && !rebuild.running());
    }

    #[test]
    fn restart_takes_the_human_budget_and_timetable_and_keeps_the_socket_and_the_map() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("omsi-restart-{}-{n}.cfg", std::process::id()));
        let original = include_str!("../../../scripts/server-headless/server-simulation.cfg");
        std::fs::write(&path, original).unwrap();
        let current = ServerCfg::load(&path, 320).unwrap();
        let next = format!("{original}\npassengers = 0\ntimetable = 0\nai_max_humans = 2000\n");
        std::fs::write(&path, &next).unwrap();
        let (accepted, waiting) = read_config(&path, &current, true).unwrap();
        assert!(waiting.is_empty(), "{waiting:?}");
        assert!(!accepted.passengers);
        assert!(!accepted.timetable);
        assert_eq!(accepted.ai_limits.max_humans, Some(2000));
        let changed = format!("{next}\nport = 27016\n");
        std::fs::write(&path, &changed).unwrap();
        let (kept, waiting) = read_config(&path, &current, true).unwrap();
        assert_eq!((kept.port, waiting), (current.port, vec!["port"]));
        std::fs::write(&path, format!("{next}\nmap = Maps/Other/global.cfg\n")).unwrap();
        let (kept, waiting) = read_config(&path, &current, true).unwrap();
        assert_eq!((&kept.map, waiting), (&current.map, vec!["map"]));
        std::fs::remove_file(path).unwrap();
    }
}
