//! The command line: `Args` and the small parsers of its values.

use super::*;

/// The window and picture size when `--size` is not given.
pub(crate) const DEFAULT_SIZE: &str = "1600x900";

#[derive(Parser, Debug, Clone)]
#[command(name = "openomsi", version = crate::startup::VERSION, about = "openOMSI")]
#[command(group(clap::ArgGroup::new("pbr_target").args(["pbr_map", "pbr_vehicle"])))]
pub(crate) struct Args {
    /// Write a support package (a ZIP for a GitHub issue: the system, the graphics device and
    /// settings, no paths, names or log text) to this file and end, without starting the game.
    #[arg(long)]
    pub(crate) export_diagnostics: Option<PathBuf>,
    /// Write what the mods in the content folder's `Mods/` override - the files a pack
    /// replaces and the ones two packs both ship, with which of them is used - as a text
    /// report, and end (#3606: what a mod changes before it is switched off again).
    #[arg(long = "export-mod-report")]
    pub(crate) export_mod_report: Option<PathBuf>,
    /// Write the stop labels of the map's timetable - each stop's name, the lines calling at
    /// it and where they go from here, from `TTData` - as a CSV, and end, without starting
    /// the game (#2462: what a `Haltestellenschild` says, for a map's signs).
    #[arg(long = "export-stop-labels")]
    pub(crate) export_stop_labels: Option<PathBuf>,
    /// OMSI 2 installation root (the folder that contains `maps`, `Vehicles`, …).
    /// Found by itself when left out: $OMSI_ROOT, the folder remembered from last time,
    /// a folder next to this program, or the usual Steam locations.
    #[arg(long, default_value = ".")]
    pub(crate) root: PathBuf,
    /// Map to load, relative to root (e.g. maps/Grundorf/global.cfg).
    #[arg(long, default_value = "maps/Grundorf/global.cfg")]
    pub(crate) map: String,
    /// Render one frame to this PNG instead of opening a window.
    #[arg(long)]
    pub(crate) offscreen: Option<PathBuf>,
    /// Offscreen image size.
    #[arg(long, default_value = DEFAULT_SIZE)]
    pub(crate) size: String,
    /// Camera: x,y,z,yaw,pitch (world metres / degrees). Default: the map's editor camera.
    #[arg(long)]
    pub(crate) cam: Option<String>,
    /// Only load tiles within this many tiles of the camera/spawn tile, all at once
    /// (default: 2 for offscreen renders; the window streams the tiles around the camera).
    #[arg(long)]
    pub(crate) radius: Option<i32>,
    /// How far around the camera the window keeps tiles loaded (m); `view_distance` in the
    /// settings file, 1200 m by default.
    #[arg(long = "view-distance")]
    pub(crate) view_distance: Option<f64>,
    /// Load every tile of the map.
    #[arg(long)]
    pub(crate) all: bool,
    /// Vehicle to spawn (relative to root, e.g. Vehicles/MAN_SD200/MAN_SD80.bus).
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) bus: Option<String>,
    /// Entry point index (from global.cfg) where the vehicle is placed.
    #[arg(long, default_value_t = 0)]
    pub(crate) entry: usize,
    /// View: driver, pax, outside, or free; mirror<n> shows what mirror n's camera sees (a check).
    #[arg(long, default_value = "driver")]
    pub(crate) view: String,
    /// Put the bus into service at the start of the run (the Shift+U auto-start). With
    /// `--situation` the bus is not started up again (it keeps its saved state and IBIS);
    /// the flag then only has the duty's next trips typed into the IBIS as they come.
    #[arg(long)]
    pub(crate) autostart: bool,
    /// Start a new drive at 22 °C inside when enabled, regardless of the selected trip.
    /// Saved situations retain their cabin temperature.
    #[arg(long)]
    pub(crate) comfortable_cabin_on_start: bool,
    /// Start a new drive with the cabin at this temperature (°C); before
    /// `--comfortable-cabin-on-start`'s 22 °C (#3452).
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) start_cabin_temp: Option<f32>,
    /// Start a new drive with the engine's coolant at this temperature (°C), on a bus whose
    /// scripts work one out.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) start_coolant_temp: Option<f32>,
    /// Start a new drive with the air system's reservoirs filled to this pressure (bar), on a
    /// bus with one.
    #[arg(long)]
    pub(crate) start_air_bar: Option<f32>,
    /// An on-foot start defers the adjustment until its first placed bus loads.
    #[arg(skip)]
    pub(crate) pending_cabin_temperature: Arc<std::sync::atomic::AtomicBool>,
    /// Start as a pedestrian where the bus would stand (the bus left out): one is placed
    /// from the game menu, or a placed one taken over at its driver's door (G).
    #[arg(long)]
    pub(crate) on_foot: bool,
    /// Control preset: `simple` (W/S/A/D and Up/Down drive, Left/Right switch the interior
    /// camera as in OMSI; the default), `wasd`,
    /// `arrows` (leaves W, S and D to the jobs `Inputs/keyboard.cfg` gives them - wipers,
    /// viewpoint and the D of the automatic gearbox) or `omsi` (only the original layout,
    /// Shift + numpad). With WASD driving, hold shift for the OMSI meaning of a key.
    #[arg(long, default_value = "simple")]
    pub(crate) drive_keys: String,
    /// LAN play: host a session on this UDP port (27015 when the value is 0).
    #[arg(long)]
    pub(crate) lan_host: Option<u16>,
    /// LAN play: join the host at ip[:port], or `auto` to find one on the local network.
    #[arg(long)]
    pub(crate) lan_join: Option<String>,
    /// Discovered gateway to try if a direct UDP join gets no answer.
    #[arg(long)]
    pub(crate) lan_ws_fallback: Option<String>,
    /// Explicitly allow selected server-owned bus/repaint downloads for this run.
    #[arg(long)]
    pub(crate) allow_server_fleet: bool,
    /// When you host a session: the buses it drives, separated by `;` (bus files such as
    /// Vehicles/MAN_SD200/MAN_SD77.bus, or their folders). Every other bus is refused and its
    /// player told the list. Empty: every bus, as a session always was. A dedicated server
    /// takes its list from server.cfg's `vehicles` instead.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) session_buses: Option<String>,
    /// Dedicated server: host a session from this server.cfg (written with the defaults when
    /// missing), with no window, no sound and no graphics card.
    #[arg(long)]
    pub(crate) server: Option<PathBuf>,
    /// Dedicated server: this map instead of server.cfg's `map` (maps/<folder>/global.cfg).
    #[arg(long)]
    pub(crate) server_map: Option<String>,
    /// Print the installed maps (as server.cfg names them), one a line, and end: for a
    /// server's start script. With --server, a missing server.cfg is written first.
    #[arg(long)]
    pub(crate) list_maps: bool,
    /// Your name as the other players see it.
    #[arg(long, default_value = "Driver", allow_hyphen_values = true)]
    pub(crate) lan_name: String,
    /// Season: spring, summer, autumn or winter, with its phase `-early`, `-mid` (the
    /// default) or `-late` (`autumn-late`), else the date decides, as in OMSI. The date
    /// moves into the phase's month (its typical day; a --date already in that month stays,
    /// the year and the time of day stay), half a year later south of the equator; the
    /// plants are mixed between the two texture seasons the phase lies between.
    #[arg(long)]
    pub(crate) season: Option<String>,
    /// Fire script triggers after spawning: name[@seconds],… (times apply during --drive).
    #[arg(long)]
    pub(crate) triggers: Option<String>,
    /// Set script variables: name=value[,name=value…]. They are there before the scripts'
    /// {init} (over the paint scheme's own [setvar]s, which they also win over every frame)
    /// and are set once more after the spawn, as --drive's tests ask for.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) setvar: Option<String>,
    /// Offscreen: simulate this many seconds with full throttle before rendering.
    #[arg(long)]
    pub(crate) drive: Option<f32>,
    /// Number of AI traffic vehicles to keep around the camera (0 = none).
    #[arg(long, default_value_t = 0)]
    pub(crate) traffic: usize,
    /// Paint scheme / advert of the player vehicle: item name or index from its .cti files.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) paint: Option<String>,
    /// Number plate (registration) of the player vehicle, e.g. `--plate "B-AB 1234"`: it goes
    /// into the bus's `ident` string variable instead of the plate its `[number]` list, its
    /// `[registration_*]` mode or the map's `registrations.txt` gives it.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) plate: Option<String>,
    /// Fleet number of the player vehicle from its `[number]` list, e.g. `--number 4711`
    /// (the first entry when absent or not in the list); it goes into the `number` string
    /// variable and, unless the plate is free, gives the plate that list pairs with it.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) number: Option<String>,
    /// Bus of the player's depot (`~/.openomsi/depot.json`): its wear is restored, and saved at the end.
    #[arg(long)]
    pub(crate) depot: Option<String>,
    /// Time of day at start, HH:MM (default 09:00).
    #[arg(long, default_value = "09:00")]
    pub(crate) time: String,
    /// Run the timetable: scheduled AI buses from the map's TTData (needs --traffic > 0 or this).
    #[arg(long)]
    pub(crate) schedule: bool,
    /// With --schedule: the timetable for the player's own duty only, no timetable AI
    /// buses (the launcher's "Disable timetable buses" with a line chosen).
    #[arg(long)]
    pub(crate) no_timetable_buses: bool,
    /// The AI drives on through a parked car standing in its lane, as Omsi.exe's traffic
    /// does, instead of stopping behind it and going round it when it can (on some maps one
    /// stands in the lane where there is no way round, and the traffic behind it froze).
    #[arg(long)]
    pub(crate) ai_drive_through_parked: bool,
    /// Date at start, YYYY-MM-DD (default 1989-05-30).
    #[arg(long)]
    pub(crate) date: Option<String>,
    /// Window mode: quit after this many seconds (automated runs).
    #[arg(long)]
    pub(crate) exit_after: Option<f32>,
    /// Depot (.hof) name for the player vehicle (default: the map's depot group).
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) hof: Option<String>,
    /// Set script string variables after spawning: name=value[,name=value…].
    #[arg(long)]
    pub(crate) setstr: Option<String>,
    /// Weather file (relative to root), e.g. Weather/Bodennebel.owt; `natural` (or none) is
    /// the physical weather model, `cycle` the weather cycle, `tomorrow` map-group live weather.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) weather: Option<String>,
    /// Passengers at bus stops (window and offscreen).
    #[arg(long)]
    pub(crate) passengers: bool,
    /// Start with this many passengers already seated in the player's bus.
    #[arg(long, default_value_t = 0)]
    pub(crate) riders: usize,
    /// Personnel file of the driver (e.g. Drivers/OMSI-Fan.odr): the run is added to it.
    #[arg(long)]
    pub(crate) driver: Option<String>,
    /// Offscreen: click the cockpit at this pixel (x,y of the rendered image) and report
    /// which switch was hit.
    #[arg(long)]
    pub(crate) click: Option<String>,
    /// Offscreen: turn the head (or swing the outside camera) by yaw,pitch degrees.
    #[arg(long)]
    pub(crate) look: Option<String>,
    /// How dirty the bus starts (0..1); it keeps collecting dirt as it drives.
    #[arg(long)]
    pub(crate) dirt: Option<f32>,
    /// Fill the tank before the run starts (the depot's fuel pump).
    #[arg(long)]
    pub(crate) refuel: bool,
    /// Run the bus through the wash before the run starts.
    #[arg(long)]
    pub(crate) wash: bool,
    /// Have the workshop repair the bus before the run starts.
    #[arg(long)]
    pub(crate) repair: bool,
    /// Spawn the player vehicle here instead of the entry point: x,y,heading[,z] (z: the
    /// road's height, when it lies above the ground).
    #[arg(long)]
    pub(crate) spawn: Option<String>,
    /// Start without the menu (the command line defines everything).
    #[arg(long)]
    pub(crate) no_menu: bool,
    /// Do not load Lua, vehicle or legacy OMSI plugins for this game session.
    #[arg(long)]
    pub(crate) no_plugins: bool,
    /// Situation file (.osn): map, date/time, weather, the player's vehicle and its tour.
    #[arg(long)]
    pub(crate) situation: Option<String>,
    /// Write the state after --drive to this .osn file (offscreen), or bind F5 in the window.
    #[arg(long)]
    pub(crate) save_situation: Option<PathBuf>,
    /// Offscreen: put the camera behind AI car with this id (from OMSI_DEBUG_TRAFFIC logs),
    /// or "auto" = the first car that overtakes (then --snapshots are seconds after that).
    #[arg(long)]
    pub(crate) follow: Option<String>,
    /// Offscreen: also save images at these seconds of the --drive run (out_<t>.png).
    #[arg(long)]
    pub(crate) snapshots: Option<String>,
    /// Vehicle physics: rigid (default) or simple (kinematic).
    #[arg(long, default_value = "rigid")]
    pub(crate) physics: String,
    /// Day of year override (set by --situation).
    #[arg(long, hide = true)]
    pub(crate) day_of_year: Option<i32>,
    /// Vehicle state snapshot applied after spawning (set by --situation): name=value pairs.
    #[arg(skip)]
    pub(crate) situation_vars: Vec<(String, f32)>,
    #[arg(skip)]
    pub(crate) situation_strvars: Vec<(String, String)>,
    /// The coupled cars' own variables in that snapshot (a tram's rear cab).
    #[arg(skip)]
    pub(crate) situation_cars: Vec<omsi_content::situation::SituationCar>,
    /// The saved bus odometer, applied after spawning so initialization cannot replace it.
    #[arg(skip)]
    pub(crate) situation_odometer_km: Option<f64>,
    /// Saved ordinal in the current timetable trip; absent in older situations.
    #[arg(skip)]
    pub(crate) situation_next_stop: Option<usize>,
    /// The situation's further vehicles (besides the one driven): each stands where it was
    /// saved with its variables.
    #[arg(skip)]
    pub(crate) situation_others: Vec<SituationOther>,
    /// The vehicle put down is not a new one (a part uncoupled from the bus): its tank stays
    /// as it was, whatever the "full tank" setting says.
    #[arg(skip)]
    pub(crate) keep_fuel: bool,
    /// The trip of the duty the bus was placed at (`duty_start::place_on_duty`).
    #[arg(skip)]
    pub(crate) duty_trip: Option<usize>,
    /// The stop of that trip the duty starts at (a first stop no road leads to is skipped).
    #[arg(skip)]
    pub(crate) duty_first_stop: usize,
    /// The duty's first trip was hours away at the start time: the clock was moved on to
    /// shortly before the bus has to set off (what the HUD says at the start).
    #[arg(skip)]
    pub(crate) clock_moved: Option<String>,
    /// The game starts at this device's date and time (`real_time::start_at_now`): a duty
    /// must not move the clock then. (A field, not a global: a second drive in the same
    /// process - Android's launcher - starts from its own arguments.)
    #[arg(skip)]
    pub(crate) start_synced: bool,
    /// The world the duty start opened, for the session to go on with (see
    /// `duty_start::Preopened`).
    #[arg(skip)]
    pub(crate) preopened: crate::duty_start::Preopened,
    /// The look the settings and arguments ask for (see `startup::SessionSettings`), worked out at the
    /// session's start.
    #[arg(skip)]
    pub(crate) session_settings: crate::startup::SessionSettings,
    /// With a duty: start at the entry point nearest to its first stop by road (the
    /// launcher's "Automatic") instead of `--entry`.
    #[arg(long)]
    pub(crate) auto_entry: bool,
    /// With a duty: the clock stays at `--time` however late its first trip leaves (the
    /// launcher's start at the real time).
    #[arg(long)]
    pub(crate) keep_time: bool,
    /// OMSI's tutorial 1..4 (its situation, and its pages beside the picture).
    #[arg(long)]
    pub(crate) tutorial: Option<usize>,
    /// Player's line and tour from the timetable (needs --schedule), e.g. --line 76 --tour 1.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) line: Option<String>,
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) tour: Option<String>,
    /// The trip of the tour to start with, as OMSI's timetable dialog picks it: its
    /// departure time (HH:MM) or its place in the tour (1 = the first). Without it the duty
    /// starts with the trip under way at --time, else the next to leave.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) trip: Option<String>,
    /// With --trip: drive on with the rest of the tour after that trip instead of ending the
    /// duty at its terminus.
    #[arg(long)]
    pub(crate) whole_tour: bool,
    /// Write the player's vehicle (with --bus and --paint) as a binary glTF file for the
    /// launcher's 3D preview, and quit.
    #[arg(long)]
    pub(crate) export_glb: Option<PathBuf>,
    /// Pack a map (name, folder or global.cfg) with everything it uses for a server, and quit.
    #[arg(long, requires = "pack_to")]
    pub(crate) pack_map: Option<String>,
    /// Where --pack-map writes: the server's content folder (hard links), or a .zip.
    #[arg(long, requires = "pack_map")]
    pub(crate) pack_to: Option<PathBuf>,
    /// Make PBR maps (normal, occlusion/roughness) for the textures of a map (name, folder
    /// or global.cfg) that have none, into a mod folder of their own, and quit.
    #[arg(long, conflicts_with = "pbr_vehicle")]
    pub(crate) pbr_map: Option<String>,
    /// --pbr-map for a vehicle (its folder under Vehicles, or a .bus in it).
    #[arg(long)]
    pub(crate) pbr_vehicle: Option<String>,
    /// Where --pbr-map writes (default: `<content>/Mods/PBR - <map>`).
    #[arg(long)]
    pub(crate) pbr_to: Option<PathBuf>,
    /// --pbr-map: how deep the relief is (1 moderate, 2 strong).
    #[arg(long, requires = "pbr_target", default_value_t = 1.0)]
    pub(crate) pbr_strength: f32,
    /// --pbr-map: the largest side of a map, in pixels (they are kept uncompressed on the
    /// graphics card: a whole map's at 1024 would take gigabytes).
    #[arg(long, requires = "pbr_target", default_value_t = 512)]
    pub(crate) pbr_size: u32,
    /// --pbr-map: make the maps again that an earlier run made.
    #[arg(long, requires = "pbr_target")]
    pub(crate) pbr_redo: bool,
    /// --pbr-map: the folder of the PBRify models and ONNX Runtime (default: `pbr-models`
    /// beside the game, else in its content folder).
    #[arg(long, requires = "pbr_target")]
    pub(crate) pbr_models: Option<PathBuf>,
    /// --pbr-map: make the maps the classic way (from the brightness), without the models.
    #[arg(long, requires = "pbr_target")]
    pub(crate) pbr_classic: bool,
    /// --pbr-map: with the models, make the textures this many times their size (up to
    /// --pbr-texture-size; 0: leave them as they are). Default: 4 for a map's roads and
    /// paths and for a vehicle (whose textures get no normal map), 2 for a map's objects.
    #[arg(long, requires = "pbr_target")]
    pub(crate) pbr_upscale: Option<u32>,
    /// --pbr-map: upscale with the release's own model (DAT2, `4x-PBRify-UpscalerV4.onnx`),
    /// not the quick SPAN one: cleaner stone and brick, some twenty times slower.
    #[arg(long, requires = "pbr_target")]
    pub(crate) pbr_fine: bool,
    /// --pbr-map: the largest side of an upscaled texture (4096 for 4K, with --pbr-upscale 4).
    /// Default: 4096 for a map's roads and paths and for a vehicle, 2048 for a map's objects.
    #[arg(long, requires = "pbr_target")]
    pub(crate) pbr_texture_size: Option<u32>,
    /// Enhanced graphics, as the settings' `enhanced=1`: the physically based renderer
    /// (high-range lighting with GGX reflections, a computed sky, soft sun shadows,
    /// automatic exposure, a glow around real highlights and the PBR Neutral tone curve).
    #[arg(long)]
    pub(crate) enhanced: bool,
    /// Enhanced with Real-Time Ray Tracing, as the settings' `ray_tracing=1`: ray-traced
    /// sun shadows, ambient occlusion and reflections (where the graphics card can trace
    /// rays).
    #[arg(long)]
    pub(crate) enhanced_plus: bool,
    /// Skip the launcher and show the in-game start menu instead.
    #[arg(long)]
    pub(crate) menu: bool,
    /// A mod or map archive (.zip) read in place as a content root, without unpacking it;
    /// may be given several times. `OMSI_CONTENT_ZIP` (separated like PATH) does the same.
    #[arg(long = "content-zip")]
    pub(crate) content_zip: Vec<PathBuf>,
}

pub(crate) fn parse_time(s: &str) -> f64 {
    omsi_sim::clock::parse_day_time(s)
}

pub(crate) fn parse_cam(s: &str) -> Result<Camera> {
    let v: Vec<f32> = s
        .split(',')
        .map(|x| x.trim().parse::<f32>())
        .collect::<Result<_, _>>()?;
    // (a sixth number is the field of view)
    if v.len() != 5 && v.len() != 6 {
        return Err(anyhow!("--cam needs x,y,z,yaw,pitch[,fov]"));
    }
    Ok(Camera {
        position: DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64),
        yaw: v[3],
        pitch: v[4],
        roll: 0.0,
        fov_deg: v.get(5).copied().unwrap_or(60.0),
        near: 0.1,
        far: 6000.0,
    })
}

/// `--triggers a,b@2.5,c@4`: trigger names with an optional time in seconds.
pub(crate) fn parse_triggers(args: &Args) -> Vec<(String, f32)> {
    args.triggers
        .as_deref()
        .unwrap_or("")
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| match s.split_once('@') {
            Some((n, t)) => (n.trim().to_string(), t.trim().parse().unwrap_or(0.0)),
            None => (s.trim().to_string(), 0.0),
        })
        .collect()
}

impl Args {
    /// The buses this session drives when we host it (`--session-buses`), parsed: empty, every
    /// bus.
    pub(crate) fn session_bus_list(&self) -> Vec<String> {
        omsi_lan::server_cfg::parse_vehicles(self.session_buses.as_deref().unwrap_or_default())
    }

    /// Connections are local until passenger ownership handback is synchronized.
    pub(crate) fn passenger_connections_allowed(&self, connected: bool) -> bool {
        !connected && self.server.is_none() && self.lan_host.is_none() && self.lan_join.is_none()
    }

    /// Serving, hosting or joining an online game.
    pub(crate) fn online(&self) -> bool {
        self.server.is_some() || self.lan_host.is_some() || self.lan_join.is_some()
    }

    pub(crate) fn is_resuming(&self) -> bool {
        self.situation.is_some()
            || self.situation_odometer_km.is_some()
            || !self.situation_vars.is_empty()
            || !self.situation_strvars.is_empty()
    }
}

/// A vehicle of a situation that is not the one driven.
#[derive(Debug, Clone, Default)]
pub(crate) struct SituationOther {
    pub bus: String,
    /// x,y,heading,z as `--spawn` takes it
    pub spawn: String,
    pub hof: Option<String>,
    pub paint: Option<String>,
    pub vars: Vec<(String, f32)>,
    pub strvars: Vec<(String, String)>,
    pub cars: Vec<omsi_content::situation::SituationCar>,
    pub odometer_km: Option<f64>,
}

#[cfg(test)]
mod passenger_connection_authority_tests {
    use super::*;
    #[test]
    fn a_plate_or_name_may_begin_with_a_dash() {
        let a = Args::parse_from([
            "openomsi",
            "--plate",
            "-BUS-",
            "--lan-name",
            "-Max-",
            "--line",
            "-1",
            "--traffic",
            "5",
        ]);
        assert_eq!(a.plate.as_deref(), Some("-BUS-"));
        assert_eq!(
            (a.lan_name.as_str(), a.line.as_deref()),
            ("-Max-", Some("-1"))
        );
        assert_eq!(a.traffic, 5);
    }

    #[test]
    fn connections_stay_off_for_every_network_entry_path() {
        let solo = Args::parse_from(["openomsi"]);
        assert!(solo.passenger_connections_allowed(false));
        assert!(!solo.passenger_connections_allowed(true));
        for flags in [
            vec!["--lan-host", "27015"],
            vec!["--lan-join", "127.0.0.1:27015"],
            vec!["--lan-join", "wss://localhost/ws"],
            vec!["--server", "server.cfg"],
        ] {
            let args = Args::parse_from(std::iter::once("openomsi").chain(flags));
            assert!(!args.passenger_connections_allowed(false));
            assert!(!args.passenger_connections_allowed(true));
        }
    }
}
