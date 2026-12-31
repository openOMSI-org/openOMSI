//! Every `OMSI_*` environment variable the code reads, in one typed list.
//!
//! The switches grew one call site at a time (`omsi_cfg::env::var_os("OMSI_X").is_some()`),
//! hundreds of them, documented only where they are read. Here each one has a name, a type,
//! a default, a kind (debug log, test hook, A/B switch, tuning, set-up) and a line of
//! documentation; the tests below fail when a name in the source is missing here or from
//! `docs/DEBUG_FLAGS.md`.
//!
//! Reading a flag costs an atomic load after the first time: the value is taken once from
//! [`crate::env`] (which caches the environment for the whole process, so a flag and a
//! plain `env::var_os` of the same name always agree, and a `set_var` after the first read
//! of a name is not seen - as before) and kept in the flag. [`Flag::live_os`] and
//! [`Flag::live_var`] read the environment itself every time, for the call sites that
//! did so (a path read once at start, or a variable set at runtime: `OMSI_CONTENT` on
//! Android, `OMSI_BACKEND` by the launcher).
//!
//! Call sites name a flag with its module, `omsi_cfg::flags::OMSI_X.is_set()` (or
//! `flags::OMSI_X` after `use omsi_cfg::flags`), so that the test finds it.
//!
//! A `Bool` flag is on when the variable is set at all - to anything, `0` and the empty
//! string included.

use std::ffi::{OsStr, OsString};
use std::sync::OnceLock;

/// How the call sites take the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    /// On when set, whatever the value.
    Bool,
    /// A number (`str::parse` of the whole value; unparsable is as unset).
    Num,
    /// A string: a path, a list, a name, a mode.
    Text,
}

/// What a flag is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// More logging, dumps and traces; changes nothing else.
    Debug,
    /// Drives a test, a check pass or an offscreen run, or injects a fault.
    Test,
    /// A/B or kill switch: an older or plainer path, or a feature off.
    Switch,
    /// A real setting for one run (overrides the settings file, or a tuning value).
    Tuning,
    /// Where things are: folders, programs, URLs, the instance and back-end handed down.
    Setup,
    /// Read when compiling (`env!`), not at runtime.
    Build,
}

/// How often it is read (by the call sites as they stand).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// Once per process (the call site keeps it in a static).
    Once,
    /// Each time the code passing it runs: start-up, loading, or per step / per vehicle.
    Use,
    /// Every frame, in `Renderer::render_inner`.
    Frame,
    /// Only by tests and examples.
    Test,
    /// Only when compiling.
    Build,
}

/// One `OMSI_*` variable.
pub struct Flag {
    pub name: &'static str,
    pub ty: Ty,
    pub kind: Kind,
    pub read: Read,
    /// What unset means, as the docs say it (`off`, a number, `settings`, `-` for nothing).
    pub default: &'static str,
    pub doc: &'static str,
    value: OnceLock<Option<OsString>>,
}

impl Flag {
    const fn new(
        name: &'static str,
        ty: Ty,
        kind: Kind,
        read: Read,
        default: &'static str,
        doc: &'static str,
    ) -> Flag {
        Flag {
            name,
            ty,
            kind,
            read,
            default,
            doc,
            value: OnceLock::new(),
        }
    }

    /// The value, as `omsi_cfg::env::var_os` gives it, without a copy.
    pub fn os(&self) -> Option<&OsStr> {
        self.value
            .get_or_init(|| crate::env::var_os(self.name))
            .as_deref()
    }

    /// Set at all (`env::var_os(..).is_some()`).
    pub fn is_set(&self) -> bool {
        self.os().is_some()
    }

    /// The value as text: `None` when unset or not Unicode (`env::var(..).ok()`).
    pub fn var(&self) -> Option<&str> {
        self.os().and_then(|v| v.to_str())
    }

    /// The whole value parsed (`env::var(..).ok().and_then(|v| v.parse().ok())`).
    pub fn parse<T: std::str::FromStr>(&self) -> Option<T> {
        self.var().and_then(|v| v.parse().ok())
    }

    /// The environment as it is now (`std::env::var_os`), not cached.
    pub fn live_os(&self) -> Option<OsString> {
        std::env::var_os(self.name)
    }

    /// The environment as it is now (`std::env::var`), not cached.
    pub fn live_var(&self) -> Result<String, std::env::VarError> {
        std::env::var(self.name)
    }
}

impl std::fmt::Debug for Flag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Flag")
            .field("name", &self.name)
            .field("ty", &self.ty)
            .field("kind", &self.kind)
            .finish()
    }
}

/// The registered flag of this name.
pub fn find(name: &str) -> Option<&'static Flag> {
    ALL.binary_search_by(|f| f.name.cmp(name))
        .ok()
        .map(|i| ALL[i])
}

macro_rules! flags {
    ($($name:ident: $ty:ident, $kind:ident, $read:ident, $default:literal, $doc:literal;)*) => {
        $(
            #[doc = $doc]
            pub static $name: Flag = Flag::new(stringify!($name), Ty::$ty, Kind::$kind, Read::$read, $default, $doc);
        )*
        /// Every flag, sorted by name.
        pub static ALL: &[&Flag] = &[$(&$name),*];
    };
}

// name: type, kind, read, default, doc - sorted by name
flags! {
    OMSI_ADAPTER: Text, Setup, Use, "-", "Part of a graphics card's name (any case): the cards whose name holds it are tried first, e.g. the processor's own graphics beside a graphics card.";
    OMSI_AI_MODEL_LOCK: Bool, Switch, Use, "off", "AI cars steer no further than their model's own steering lock (no 60 degree allowance for tight turns).";
    OMSI_AI_WAY_ONLY: Bool, Switch, Use, "off", "AI vehicles stand on their way with the plain ground sampler, as before (A/B).";
    OMSI_AI_YIELD_OUT_CHANGE: Bool, Switch, Use, "off", "AI cars change to a free neighbouring lane at once when the player's bus indicates out of a stop; off: they stop and let it out (A/B).";
    OMSI_AMBIENCE_DENSITY: Text, Debug, Once, "1", "The ambience's one-shots (birds, the far life, thunder, the objects' calls) this many times as often (a number), or only some of them (slot=factor,…: bird.geese=40) - what fits the place, season and hour stays the same (for demos and checks).";
    OMSI_AMBIENCE_DIR: Text, Setup, Use, "-", "The folder of the ambience's recordings (its pack.json), instead of `ambience` beside the program or in ~/.openomsi.";
    OMSI_API_BLESS: Bool, Test, Use, "off", "cargo test -p omsi-plugin api_manifest: write docs/plugin-api.json and the reference tables of docs/PLUGINS.md again from the plugin API registry.";
    OMSI_APPLE_EXIT_AFTER: Num, Test, Use, "-", "iPhone/iPad: the session ends by itself after this many seconds (checks the way back to the Swift launcher without a person).";
    OMSI_AUDIO_TRACE: Text, Debug, Once, "-", "Write what the game asks of the mixer (every sound started, changed, stopped, the listener each frame) into this file, rounded and deterministic for offscreen recordings (see scripts/audio-trace.sh).";
    OMSI_AUDIT_LINE: Num, Test, Test, "-", "bus_audit example: the line (number and letter code) the IBIS typist enters instead of the bus's own.";
    OMSI_AUTOPILOT: Num, Test, Use, "-", "Offscreen: the player's bus follows the lanes at this speed in km/h (finds where it falls through or leaves the road).";
    OMSI_AUTOSTART: Text, Test, Use, "-", "Phone/tablet: start this duty once at launch without the launcher page, as JSON ({\"map\":…,\"bus\":…,\"time\":\"08:00\",\"args\":[\"--exit-after\",\"135\"]}); see scripts/bench-mobile.sh.";
    OMSI_AVATARS_DIR: Text, Setup, Use, "-", "The folder of the passenger avatars (its pack.json), instead of `avatars` beside the program or in ~/.openomsi.";
    OMSI_BACKEND: Text, Setup, Use, "settings", "vulkan, dx12, metal, gl or angle (dx11, d3d11; Windows): the graphics API tried first (overrides the settings); noop: no graphics at all, the pictures stay empty (tests). Set at runtime by the launcher and on Android.";
    OMSI_BACKGROUND: Bool, Test, Use, "off", "A test window that does not take the keyboard focus (OMSI_INPUT drives the handlers directly); with OMSI_INPUT it ignores the real mouse too.";
    OMSI_BASIC_PIPELINES: Bool, Switch, Once, "off", "Use the reduced (basic) render pipelines, as after a driver failed to build the full ones.";
    OMSI_BATCH: Num, Test, Use, "-", "Offscreen: prepare the map tiles this many at a time, as the window's streaming does.";
    OMSI_BENCH: Num, Test, Use, "-", "Offscreen: draw the final picture this many more times and log the median CPU and GPU-wait time.";
    OMSI_BENCH_FRAMES: Bool, Debug, Use, "off", "With OMSI_BENCH: log every bench frame's times, not only the medians.";
    OMSI_BENCH_STEREO: Bool, Test, Use, "off", "With OMSI_BENCH: benchmark a stationary stereo pair without a headset; --size is per eye, symmetric 100 degree vertical FOV and 64 mm eye separation. GPU completion waits are confined to this offline benchmark.";
    OMSI_BLEND_AB: Bool, Test, Use, "off", "Offscreen: a second picture with the blended draws in the old order, for a before/after of the draw order.";
    OMSI_BRIDGE_ONLY: Bool, Test, Use, "off", "LAN: forget our own addresses so that only what the rendezvous bridge reports is tried.";
    OMSI_BUDGET_FROM: Text, Test, Use, "-", "Offscreen with OMSI_TEXTURE_MEMORY: x,y[,MB] - the texture budget is met as seen from that point.";
    OMSI_BUILD: Text, Build, Build, "-", "Compile-time (env!): the commit the binary was built from, set by build.rs. Not read at runtime.";
    OMSI_CABIN_LOG: Bool, Test, Use, "off", "Offscreen --drive: print the cabin air and the film on the windscreen, sides and rear every 20 s.";
    OMSI_CACHE_DIR: Text, Setup, Use, "<settings>/cache", "The cache folder (textures, map pictures, the shader cache), instead of the settings folder's or the one openomsi-folders.cfg names.";
    OMSI_CAM_SWEEP: Text, Test, Use, "-", "yaw[,jump]: the offscreen warm frames come from a camera turning yaw degrees a frame and ending in the picture's pose; with a jump (m), from a place that far to the side (a cut). For checking what reads the last frame.";
    OMSI_CAM_VEHICLE: Text, Test, Use, "-", "Offscreen: x,y,z,yaw,pitch[,fov] - a camera in the bus's own frame.";
    OMSI_CHARACTER_MODELS: Text, Tuning, Use, "settings", "Override the character models for a game session: original (OMSI's people) or improved (the Microsoft Rocketbox avatars, drawn on this computer only).";
    OMSI_CHECK_ENTRIES: Bool, Test, Use, "off", "Map check: is there ground to stand on where a player is put down.";
    OMSI_CHECK_GROUND: Bool, Test, Use, "off", "Check: people on foot with a walkable surface above their heads, every two seconds.";
    OMSI_CHECK_OBJECTS: Bool, Test, Use, "off", "Map check: report placed objects that float or are out of place while loading tiles.";
    OMSI_CHECK_OBSTACLES: Bool, Test, Use, "off", "Map check: sweep a bus-sized box along every lane and list the obstacle boxes it hits.";
    OMSI_CHECK_OVERLAP: Bool, Test, Use, "off", "Check: every AI vehicle whose body has got into another's or into an obstacle.";
    OMSI_CHECK_ROADS: Bool, Test, Use, "off", "Map check: lanes with no road surface drawn under them, and road points under the ground.";
    OMSI_CHECK_SPIKES: Bool, Test, Use, "off", "Map check: road faces standing taller than profile, gradient and cant allow.";
    OMSI_CHECK_SPLINES: Bool, Test, Use, "off", "Map check: chained splines whose ends do not meet in height.";
    OMSI_CHECK_TPOSE: Bool, Test, Use, "off", "Check: people drawn in the rest (T) pose, wider than 1.3 m hand to hand.";
    OMSI_CHECK_TRIPS: Text, Test, Use, "-", "1: build every trip's route on the loaded lanes and report breaks; a trip name: log every step of that trip.";
    OMSI_CHECK_TYPES: Bool, Test, Use, "off", "Map check: list the object types per folder that loading leaves out.";
    OMSI_CHECK_WALLS: Bool, Test, Use, "off", "Check: everybody inside a bus who stands away from its walkways.";
    OMSI_CHECK_WHEELS: Bool, Test, Use, "off", "Map check: probe the ground along every lane's wheel tracks (invisible walls, humps, holes).";
    OMSI_CHURN: Text, Test, Use, "-", "Offscreen: x,y - load the tiles round that point and unload/reload the start area (streaming test).";
    OMSI_CLASSIC_UNPACKED_VARYINGS: Bool, Test, Use, "off", "AMD Vulkan: use the unpacked classic vertex/fragment interface for A/B profiling.";
    OMSI_CLICK_ALL: Bool, Test, Use, "off", "Check: aim at every clickable item of the cab and report which one would actually be operated.";
    OMSI_CLOUDFLARED: Text, Setup, Use, "-", "Path of the cloudflared binary for the LAN tunnel (searched after the game's folder, before the PATH).";
    OMSI_CLOUDFLARED_OWN: Bool, Test, Use, "off", "LAN tunnel: only the game's own downloaded cloudflared, to test the download.";
    OMSI_CONDENSATION: Text, Test, Use, "-", "Offscreen: minutes,people[,engine] - the cabin air and condensation on the glass after that long.";
    OMSI_CONTENT: Text, Setup, Use, "beside the game", "The content folder (mods, archives, screenshots). Set at runtime on Android and iOS.";
    OMSI_CONTENT_ZIP: Text, Setup, Use, "-", "Extra content archives, separated like PATH (as --content-zip).";
    OMSI_CRASH_REPORTS_URL: Text, Setup, Use, "built-in", "Base URL of the crash report service.";
    OMSI_CROSSING_DEFORM: Bool, Switch, Use, "off", "Apply the crossings' ground deformation again (A/B; Omsi.exe does not).";
    OMSI_CUT_PLAIN: Bool, Switch, Use, "off", "Road-cut textures uploaded without GPU-made mipmaps.";
    OMSI_DAY_AIR: Text, Test, Once, "-", "haze,angstrom[,height,strat]: fix the day's air (twilight colours) instead of the varying one.";
    OMSI_DEBUG_AI_WIDE: Bool, Debug, Use, "off", "Log every tenth of a second an AI car standing over 1.5 m beside its way.";
    OMSI_DEBUG_ANIM: Text, Debug, Once, "-", "Log the animations of the meshes whose file name contains this text.";
    OMSI_DEBUG_BOARDS: Bool, Debug, Use, "off", "Log boarding at bus stops.";
    OMSI_DEBUG_CABLES: Bool, Debug, Use, "off", "Log every control cable value a train car reads when it changes.";
    OMSI_DEBUG_CAMERA: Num, Debug, Once, "1", "Camera arm log: 1 the types and what stops the arm, 2 also every frame.";
    OMSI_DEBUG_CAR: Num, Debug, Use, "-", "Log the state of the AI car with this id every step.";
    OMSI_DEBUG_CAREER: Bool, Debug, Use, "off", "Log the jolts the career scoring counts.";
    OMSI_DEBUG_CAR_VARS: Text, Debug, Use, "-", "Log each change, per car of a train, of the script variables and strings whose name contains one of these comma-separated texts.";
    OMSI_DEBUG_COLLISION: Bool, Debug, Use, "off", "Log the player's collision state.";
    OMSI_DEBUG_CONES: Bool, Debug, Use, "off", "Log the light coronas and beams prepared per frame.";
    OMSI_DEBUG_CULL: Num, Debug, Frame, "off", "Log what near and in the picture is left out of the draw list, and why.";
    OMSI_DEBUG_DOORS: Bool, Debug, Use, "off", "Log the door variables of AI buses twice a second.";
    OMSI_DEBUG_DRAWS: Bool, Debug, Frame, "off", "Log how many instances changed per prepare.";
    OMSI_DEBUG_DRIVER: Bool, Debug, Use, "off", "Log the driver figure's settling (grips, wrists, elbows).";
    OMSI_DEBUG_ENHANCED: Num, Debug, Once, "0", "Enhanced main pass shows one of its terms alone (n selects it: 1 sun shadow, 2 occlusion, ...).";
    OMSI_DEBUG_EXPOSURE: Bool, Debug, Use, "off", "Read back and log the adapted exposure metering now and then.";
    OMSI_DEBUG_FACE: Text, Debug, Use, "-", "Log the avatars' faces as they are posed (the strongest expressions of the near faces, once a second); `smile`, `open` or `blink` also puts that expression on every face.";
    OMSI_DEBUG_FLICKER: Bool, Debug, Frame, "off", "Log near instances drawn in one frame and not the next (objects blinking).";
    OMSI_DEBUG_FLOAT: Bool, Debug, Use, "off", "Log objects floating over the ground while placing them.";
    OMSI_DEBUG_FOG_LAMPS: Bool, Debug, Frame, "off", "Log the fog lamp passes per frame.";
    OMSI_DEBUG_FOOT: Bool, Debug, Use, "off", "Log where the walking avatar is drawn.";
    OMSI_DEBUG_HUMANS: Bool, Debug, Use, "off", "Log the people (passengers, pedestrians) and their placement.";
    OMSI_DEBUG_IBIS: Bool, Debug, Use, "off", "Log the IBIS typist's reasoning.";
    OMSI_DEBUG_INTERIOR: Bool, Debug, Use, "off", "Log the interior lamps of each vehicle type.";
    OMSI_DEBUG_JUNCTION: Bool, Debug, Use, "off", "Log why AI cars wait at a junction.";
    OMSI_DEBUG_LAMPS: Bool, Debug, Use, "off", "Log traffic lights without a crossing, and the moving lamps (barriers).";
    OMSI_DEBUG_LAN: Bool, Debug, Use, "off", "LAN: every few seconds what we know of every player, counts and bytes a second.";
    OMSI_DEBUG_LANES: Text, Debug, Use, "-", "Log the lanes with these ids (comma-separated).";
    OMSI_DEBUG_LIGHT: Bool, Debug, Use, "off", "Add a test point light above the camera.";
    OMSI_DEBUG_LIGHTS: Text, Debug, Use, "-", "all, near or controller names: log every light change of those traffic light programs.";
    OMSI_DEBUG_LIGHT_GRID: Bool, Debug, Use, "off", "Log lights left out of a full light-grid cell.";
    OMSI_DEBUG_MESHES: Text, Debug, Use, "off", "Log per material slot which part of its texture a mesh shows (display texts).";
    OMSI_DEBUG_MISSING: Bool, Debug, Use, "off", "Log where missing textures were looked for.";
    OMSI_DEBUG_NAN: Bool, Debug, Once, "off", "Warn at every write of a NaN or infinity into a script variable.";
    OMSI_DEBUG_NAV: Bool, Debug, Use, "off", "Log navigation details (e.g. stops whose tiles are not loaded).";
    OMSI_DEBUG_OBJECTS: Bool, Debug, Use, "off", "Log objects placed outside their tile.";
    OMSI_DEBUG_OBJMAT: Text, Debug, Use, "-", "Log how the material slots of the objects whose file name contains this text are made.";
    OMSI_DEBUG_PAD: Bool, Debug, Use, "off", "Log every game controller button event: the raw buttons the assignment menu waits for, and the system gamepad ones.";
    OMSI_DEBUG_PARTICLES: Bool, Debug, Use, "off", "Log the smoke particles.";
    OMSI_DEBUG_PASS: Bool, Debug, Use, "off", "Log twice a second why a car standing behind something does not go round it.";
    OMSI_DEBUG_PAX: Bool, Debug, Use, "off", "Log every change of state of the passengers.";
    OMSI_DEBUG_PHYSICS: Num, Debug, Use, "off", "Log the player's pose, speed, wheel contacts and crashes (offscreen: =secs, the interval).";
    OMSI_DEBUG_POPULATION: Bool, Debug, Use, "off", "Log where cars appear and vanish relative to the view.";
    OMSI_DEBUG_PROPS: Bool, Debug, Use, "off", "Log the destination-display (matrix) variables.";
    OMSI_DEBUG_PUDDLES: Num, Debug, Use, "0", "Puddle debug view (a number selects it).";
    OMSI_DEBUG_RAIL: Bool, Switch, Use, "off", "Log a rail vehicle's speed, the drive and brake the scripts ask for and the adhesion, twice a second.";
    OMSI_DEBUG_RAIN: Bool, Debug, Use, "off", "Log the tyres' spray and puddles.";
    OMSI_DEBUG_RASTER: Text, Debug, Use, "-", "x,y: log the ground raster at that point.";
    OMSI_DEBUG_REPEATERS: Bool, Debug, Use, "off", "Log repeater objects whose spline chain disagrees with the map.";
    OMSI_DEBUG_REST: Bool, Debug, Use, "off", "Log where the bus came to rest on the ground after spawning.";
    OMSI_DEBUG_ROUTES: Bool, Debug, Use, "off", "Log where consecutive lanes of an AI route do not join.";
    OMSI_DEBUG_RT: Num, Debug, Use, "off", "Log the ray tracing structures every 30 frames (with a number: a debug view).";
    OMSI_DEBUG_SEAT: Bool, Debug, Use, "off", "Log the driver seat's suspension meshes.";
    OMSI_DEBUG_SERVICES: Bool, Debug, Use, "off", "Log petrol station boxes and the bus's distance to them.";
    OMSI_DEBUG_SHADOW: Num, Debug, Frame, "off", "Shadow debug overlay (with a number: its radius, default 3).";
    OMSI_DEBUG_SHADOW_FAR: Bool, Debug, Frame, "off", "Log each redraw of the far shadow map.";
    OMSI_DEBUG_SIGNALS: Bool, Debug, Use, "off", "Log what each railway signal shows.";
    OMSI_DEBUG_SKY: Bool, Debug, Frame, "off", "Log the sky and sun values per frame.";
    OMSI_DEBUG_SOUND: Num, Debug, Once, "5", "Log which sounds were heard (number: the interval in seconds).";
    OMSI_DEBUG_SPLINES: Bool, Debug, Use, "off", "Log the splines and lanes built per tile.";
    OMSI_DEBUG_STARTUP: Bool, Debug, Use, "off", "Log the start-up steps of a vehicle's systems.";
    OMSI_DEBUG_STOPS: Bool, Debug, Use, "off", "Log the bus stops a bus missed.";
    OMSI_DEBUG_STUCK: Bool, Debug, Use, "off", "Log the report of stuck AI cars (also explains junction waits).";
    OMSI_DEBUG_SURFACES: Bool, Debug, Use, "off", "Log the painted ground layers per tile.";
    OMSI_DEBUG_SWITCHES: Bool, Debug, Use, "off", "Log railway switches thrown for a train.";
    OMSI_DEBUG_TUNNELS: Bool, Debug, Use, "off", "Log the points of the tunnel tubes near the camera (every few seconds).";
    OMSI_DEBUG_TEXT: Bool, Debug, Once, "off", "Log the scripts' string variable operations.";
    OMSI_DEBUG_TEXTURES: Bool, Debug, Use, "off", "Log all textures by size and format.";
    OMSI_DEBUG_TRAFFIC: Bool, Debug, Use, "off", "Log traffic light programs, cars standing for long and hard bends.";
    OMSI_DEBUG_TRAILER: Bool, Debug, Use, "off", "Log a trailer's rest, sag and lift on the ground.";
    OMSI_DEBUG_TRAILERS: Bool, Debug, Use, "off", "Log coupled parts off the level of what pulls them.";
    OMSI_DEBUG_TRIGGERS: Bool, Debug, Use, "off", "Log the variables a mouse trigger changed.";
    OMSI_DEBUG_TROLLEY: Num, Debug, Use, "off", "Log the trolleybus gear (offscreen: =secs, the interval): voltage, current, controller position, the poles, and every event of the poles (frogs, insulators, dewirings).";
    OMSI_DEBUG_UNLINKED: Bool, Debug, Use, "off", "Log lane ends with an untaken lane start near them.";
    OMSI_DEBUG_UPLOAD: Bool, Debug, Use, "off", "Log slow GPU uploads item by item.";
    OMSI_DEBUG_VARIANTS: Text, Debug, Use, "-", "Log material variants whose variable name contains this text.";
    OMSI_DEBUG_VARS: Num, Debug, Use, "-", "Offscreen: log these script variables of the player's bus (comma-separated).";
    OMSI_DEBUG_VARS_EVERY: Num, Debug, Use, "-", "With OMSI_DEBUG_VARS: log them every this many seconds through the drive.";
    OMSI_DEBUG_VAR_SYNC: Text, Debug, Use, "-", "LAN: log this variable, ours every two seconds and theirs as it comes.";
    OMSI_DEBUG_VIEW_LAMPS: Bool, Debug, Frame, "off", "Log the view lamps value per frame.";
    OMSI_DEBUG_WALLS: Bool, Debug, Use, "off", "Log the walls a walking player slides along.";
    OMSI_DEBUG_WARP: Bool, Debug, Use, "off", "Log crossings whose ground was moved by more than a metre.";
    OMSI_DEBUG_WHEELS: Bool, Debug, Use, "off", "Log where the wheel meshes of every vehicle type turn.";
    OMSI_DRIVER_HANDS: Text, Test, Use, "-", "left,right: both driver hands held at these angles (grip close-ups).";
    OMSI_DRIVER_SHIFTER: Text, Test, Use, "-", "Part of a variable or file name: force the shifter the driver's hand uses; off: both hands on the wheel.";
    OMSI_DRIVE_PROFILE: Text, Test, Use, "-", "Offscreen: \"t throttle brake [steer [km/h]]/...\" piecewise constant pedals (crash/kerb tests); with a speed the throttle holds it.";
    OMSI_DRIVE_TRACE: Text, Debug, Use, "-", "Offscreen CSV: the driven bus at every tick, in the columns of tools/conformance (docs/CONFORMANCE.md).";
    OMSI_DRIVE_V0: Num, Test, Use, "-", "Offscreen: the bus's speed in km/h on the first frame.";
    OMSI_DUMP_CLASSES: Bool, Debug, Use, "off", "mapgen_dump example: paint the paving by class (road, footway, yard) in telling colours.";
    OMSI_DUMP_CUT: Text, Debug, Use, "-", "Directory: write each tile's road-cut alpha masks as images.";
    OMSI_DUMP_GROUND: Text, Debug, Use, "-", "File: every loaded tile's final terrain and road cut as text.";
    OMSI_DUMP_SCENERY_TEXT: Text, Debug, Use, "-", "Directory: write the scenery objects' text textures as drawn.";
    OMSI_DUMP_SCRIPTTEX: Text, Debug, Use, "-", "Directory: write the player's bus's script (display) textures.";
    OMSI_ENHANCED: Bool, Tuning, Use, "settings", "Enhanced graphics for this run.";
    OMSI_ENHANCED_PLUS: Bool, Tuning, Use, "settings", "Enhanced with Real-Time Ray Tracing for this run.";
    OMSI_ENV_PHOTO: Num, Debug, Use, "1", "0 leaves the environment photo out of the debug views.";
    OMSI_FAKE_GPU_ERROR: Text, Test, Frame, "-", "Fault injection: open, open-panic, pipeline, lost-build, build, lost, frame, mesh - the GPU error to simulate. Only in builds with omsi-render's `test-hooks` feature (on by default).";
    OMSI_FG_SHOW: Text, Debug, Use, "-", "Frame generation: generated or drawn - the window shows only that kind of frame, to look at it alone.";
    OMSI_FIXED_SCALE: Bool, Switch, Use, "off", "Keep the render scale fixed (no dynamic resolution).";
    OMSI_FLASHLIGHT: Bool, Test, Use, "off", "Offscreen: the player's flashlight is on (in the window it is Alt+F).";
    OMSI_FLEET_AHEAD: Num, Test, Use, "FLEET_AHEAD", "Minutes ahead the timetable fleet is planned (for tests).";
    OMSI_FLEET_IDLE: Num, Test, Use, "FLEET_IDLE", "Seconds a fleet vehicle idles (shortened for tests).";
    OMSI_FOLLOW_CAM: Text, Test, Use, "-", "right,ahead,up,yaw,pitch: a camera in the followed car's frame.";
    OMSI_FOOT_RUN: Num, Tuning, Use, "3.8", "On foot: the pace of a run (Shift) in m/s.";
    OMSI_FOOT_WALK: Num, Tuning, Use, "1.4", "On foot: the walking pace in m/s.";
    OMSI_FORCE_LOD: Bool, Debug, Use, "off", "Draw the lower levels of detail of the AI vehicles at any size (to look at them).";
    OMSI_FORCE_OPAQUE: Bool, Switch, Use, "off", "Draw transmap-masked materials opaque.";
    OMSI_FRAME_ORDER: Bool, Debug, Once, "off", "Log the window's frame and the offscreen run's step as their ordered stages (phase, what each reads and writes, its profile key), once at start.";
    OMSI_FRIENDS_URL: Text, Setup, Use, "built-in", "Base URL of the friends service.";
    OMSI_FSR1: Text, Switch, Once, "off", "Experimental FSR 1 spatial upscaling (EASU + RCAS) for scaled window views: 1, true or on enables it; off by default; requires restart.";
    OMSI_FSR_RAW_INPUT: Bool, Switch, Use, "off", "FSR 1 reads the scene through a view that is not sRGB: no square roots in EASU (not on OpenGL) - to measure.";
    OMSI_FULL_GPU: Bool, Switch, Use, "off", "Keep the requested settings on a small or shared graphics chip, and 8x MSAA with Real-Time Ray Tracing.";
    OMSI_GLASS_WIND: Num, Test, Use, "-", "Offscreen: the rain on the glass as met at this speed in m/s.";
    OMSI_GL_TEXTURE_UNITS: Bool, Switch, Use, "off", "Use the texture-unit layout of the OpenGL backend on any device.";
    OMSI_GPU_ARRAYS: Text, Switch, Use, "-", "textures, nostorage or lighttextures: take that texture array path on any device.";
    OMSI_GPU_LIMITS: Text, Test, Use, "-", "default or downlevel: request only the WebGPU default (or downlevel) limits. Set by the small_chip test.";
    OMSI_GPU_TEXTURES: Bool, Debug, Use, "off", "Log every GPU texture the renderer makes (label, size, format, bytes) - created, not net of frees.";
    OMSI_GPU_TIMERS: Bool, Debug, Use, "off", "Measure GPU time per pass with timestamp queries.";
    OMSI_GPU_TIMERS_RAW: Bool, Debug, Use, "off", "With OMSI_GPU_TIMERS: the passes in the order the GPU finished them.";
    OMSI_GPU_TIMERS_SECTIONS: Bool, Debug, Use, "off", "With OMSI_GPU_TIMERS: time Main Pass sections (may perturb GPU scheduling).";
    OMSI_GRADE: Text, Tuning, Once, "on", "0: Enhanced draws without its colour grade (white balance, saturation, the shadows' lift by the sun's height and the weather), for comparisons.";
    OMSI_GRAPHICS: Text, Tuning, Use, "settings", "vanilla, vanilla_plus or enhanced: another renderer for one run.";
    OMSI_GROUND_GAP: Text, Debug, Use, "-", "Offscreen CSV (or -): how far every drawn tyre stands over or sinks into the ground.";
    OMSI_GROUND_GAP_RADIUS: Num, Debug, Use, "150", "With OMSI_GROUND_GAP: the radius in metres.";
    OMSI_GROUND_LANES: Bool, Debug, Use, "off", "Along every street lane, every metre, how far the ground lies over or under the lane.";
    OMSI_GROUND_SAMPLE: Text, Test, Use, "-", "Offscreen CSV: what the wheels stand on every metre along the lanes near the start.";
    OMSI_GUARD_DEADLINE: Num, Switch, Use, "120", "The start guard: seconds the launcher may take to its first frames before its start counts as hung (it is then ended and the guard heals the installation).";
    OMSI_GUARD_DIALOG_ANSWER: Text, Test, Use, "-", "With OMSI_GUARD_DIALOG_FILE: yes answers the start guard's questions with Yes (scripts/guard-e2e.sh).";
    OMSI_GUARD_DIALOG_FILE: Text, Test, Use, "-", "The start guard writes the messages it would show the player into this file instead (scripts/guard-e2e.sh).";
    OMSI_GUARD_FORCE: Bool, Test, Use, "off", "The start guard also watches a development build (one run from a cargo target folder).";
    OMSI_GUARD_STATE: Text, Setup, Use, "-", "Set by the start guard for the process it notes: <pid>:<its state file> (what the watcher reads).";
    OMSI_GUARD_TEST_BREAK: Bool, Test, Use, "off", "With it, a file guard-test-break beside the program (panic, exit, hang or nothing) breaks this start before its first frames on purpose (scripts/guard-e2e.sh).";
    OMSI_HEALTH_URL: Text, Setup, Use, "built-in", "Another list of broken releases (URL or file:///...json) for the start guard instead of release/health.json on GitHub.";
    OMSI_HEIGHTPROFILE_GROUND: Bool, Switch, Once, "off", "The wheels stand on the splines' [heightprofile]s again (A/B).";
    OMSI_HIDDEN_WINDOW: Bool, Test, Use, "off", "The game's window is made and never shown (no Dock icon on macOS): a run of the whole game (its frame, the plugins, --exit-after) beside whoever works at the screen; its frames are drawn into a texture, for benchmarks.";
    OMSI_HIDE_MESH: Text, Test, Use, "-", "a|b: leave out the meshes whose file names contain one of the parts.";
    OMSI_HIDE_WINDOW: Text, Test, Use, "-", "from,to: treat the window as hidden between these seconds.";
    OMSI_HOLE_PHOTO: Bool, Test, Use, "off", "With OMSI_ROAD_PHOTO: photograph from above down to 25 m under the lane (holes in the world).";
    OMSI_HTML_ENGINE: Text, Switch, Use, "classic", "`modern` runs every [htmltexture] page on the modern engine (flexbox, modern JavaScript) instead of only those that ask with <meta name=\"omsi-engine\" content=\"modern\">; for comparing the two.";
    OMSI_HTML_FALLBACK_FONT: Text, Switch, Use, "-", "Font file for the html pages' characters Inter lacks (Hangul, CJK); else the system's Korean and Chinese fonts.";
    OMSI_HTML_FALLBACK_FONT_BOLD: Text, Switch, Use, "-", "With OMSI_HTML_FALLBACK_FONT: its bold face.";
    OMSI_IBIS_BUDGET: Num, Tuning, Use, "10", "Seconds the IBIS typist may take per entry.";
    OMSI_IGNORE_TRANSPORT: Bool, Switch, Use, "off", "Run a vehicle on a map built for other transport modes (the log still says so).";
    OMSI_INPUT: Text, Test, Use, "-", "Scripted keyboard, mouse and camera input for window runs.";
    OMSI_INSTANCE: Text, Setup, Use, "-", "The id of a game instance started by the launcher (set for the child process).";
    OMSI_INTEL_FULL_GPU: Bool, Switch, Use, "off", "Keep the requested settings on an Intel Vulkan adapter.";
    OMSI_JOINT_ANGLE: Num, Test, Use, "-", "Degrees: the rear section of an articulated bus held at that angle.";
    OMSI_KEEP_ALLOCATOR: Bool, Switch, Use, "off", "Skip the restart that swaps in the faster allocator at start.";
    OMSI_LAMP_SHADOWS_EVERY_FRAME: Bool, Switch, Frame, "off", "Redraw the street lamps' shadow tiles every frame (not only when they change).";
    OMSI_LANES_NEAR: Text, Test, Use, "-", "x,y,r: log the driving lanes passing there.";
    OMSI_LAN_AUDIO: Bool, Test, Use, "off", "Offscreen LAN: with the other buses' sounds.";
    OMSI_LAN_IP: Text, Setup, Use, "-", "a.b.c.d[,e.f.g.h]: LAN addresses to offer first (when the detection gets them wrong).";
    OMSI_LAN_JOIN_TIMEOUT: Num, Tuning, Use, "default", "LAN: seconds to wait when joining a game.";
    OMSI_LAN_SAY: Text, Test, Use, "-", "\"30=Hallo;45=Bye\": LAN chat lines said at these seconds of the session.";
    OMSI_LAN_TRACE: Text, Debug, Use, "-", "LAN CSV file: where the host's people are drawn.";
    OMSI_LAUNCHER: Text, Setup, Use, "-", "Program a plain start opens as the launcher instead of the desktop launcher (openomsi-launcher-app) beside the game.";
    OMSI_LIGHT_GRID_SQUARES: Bool, Switch, Frame, "off", "A light goes into every cell of the light grid's square round its range, the corners its range misses too (A/B).";
    OMSI_LIST_ALIGNED: Bool, Debug, Use, "off", "Log the splines aligned to the terrain.";
    OMSI_MAIN_SPLIT: Bool, Switch, Frame, "off", "Split the main pass's bundles in two (encoded apart, the second part loads what the first stored).";
    OMSI_MAX_FPS: Num, Tuning, Use, "settings", "Frame rate limit for this run.";
    OMSI_METER: Text, Tuning, Use, "-", "gain,target,dark,bright,bias,night: the exposure metering.";
    OMSI_MIRROR_ENHANCED: Bool, Switch, Frame, "off", "Draw the mirrors with the enhanced shading again.";
    OMSI_MIRROR_HUD: Num, Tuning, Use, "settings", "Mirror HUD mode (number).";
    OMSI_MOBILE: Bool, Test, Use, "off", "The phone layout on a computer (screen cut-outs).";
    OMSI_MOD_UPLOAD_KIB_PER_SEC: Num, Tuning, Once, "10240", "Aggregate encrypted mod upload rate in KiB/s across all workers; 0 is unlimited, positive values clamp to 64-1048576. Read at first upload; gameplay UDP is separate.";
    OMSI_MUTE: Bool, Test, Use, "off", "Mix everything as usual but play nothing.";
    OMSI_NAV_2D: Bool, Test, Use, "off", "Navigator pictures with flat houses (the nav_3d setting off).";
    OMSI_NAV_CONTOURS: Bool, Test, Use, "off", "Offscreen: the city map in its terrain view (contour lines and their heights, when the map's package has them).";
    OMSI_NAV_LINES: Text, Test, Use, "-", "Offscreen: open the city map's lines panel on the line with this number (a route, then a departure time, after semicolons: 5;1 or 5;1;14:07, which opens its timetable).";
    OMSI_NAV_MAP: Bool, Test, Use, "off", "Open the navigation map.";
    OMSI_NAV_MAP_MPP: Num, Test, Use, "2.5", "Navigation map zoom in metres per pixel.";
    OMSI_NAV_ORIENT: Text, Test, Use, "map", "Offscreen: how the city map is turned: map (as it is drawn), north (real north up, where the package says it lies) or heading (the bus's heading up).";
    OMSI_NAV_PROBE: Text, Test, Use, "-", "x,y[,r]: the network lanes that start or end within r of that point.";
    OMSI_NAV_SCHEDULE: Bool, Test, Use, "off", "Navigation map shows the schedule.";
    OMSI_NET_STATS: Num, Debug, Use, "-", "LAN host or dedicated server: log what the session sends and receives by kind of message every this many seconds.";
    OMSI_NOZCHECK_BIAS: Bool, Switch, Use, "off", "The old reading of [matl_noZcheck] (A/B).";
    OMSI_NO_ADAPTIVE_GPU_TIMERS: Bool, Debug, Use, "off", "Disable automatic shadow-budget GPU timing (explicit profiling still works).";
    OMSI_NO_ANIMPARENT: Bool, Switch, Use, "off", "Every mesh animated on its own, without [animparent] (A/B).";
    OMSI_NO_AO: Bool, Switch, Frame, "off", "No ambient occlusion pass.";
    OMSI_NO_AO_REACH: Bool, Switch, Frame, "off", "The depth prepass that only the ambient occlusion needs draws the far scenery too, past the occlusion's reach (A/B).";
    OMSI_NO_ATTACH_FALLBACK: Bool, Switch, Use, "off", "Drop attachments that have no fallback instead of placing them (A/B).";
    OMSI_NO_BC: Bool, Switch, Use, "off", "Upload all textures as RGBA instead of keeping BC compression.";
    OMSI_NO_BEAM_SHADOWS: Bool, Switch, Use, "off", "Enhanced: the headlamps' and street lamps' beams in fog, rain and snow are not cut by what stands in them (the old picture).";
    OMSI_NO_BEND_CACHE: Bool, Switch, Use, "off", "AI cars look for the bends ahead anew every step (A/B).";
    OMSI_NO_BOUNDS_CACHE: Bool, Switch, Use, "off", "No cache of instance bounds.";
    OMSI_NO_BRIDGE: Bool, Switch, Use, "off", "LAN: leave the internet alone - no rendezvous bridge, no tunnel (tests, LAN parties).";
    OMSI_NO_BUMP: Bool, Switch, Use, "off", "No bump maps.";
    OMSI_NO_BUNDLES: Bool, Switch, Frame, "off", "Record the main pass directly instead of from render bundles.";
    OMSI_NO_CABIN_SHADOWS: Bool, Switch, Frame, "off", "Enhanced: the lamps of the player's saloon cast no shadows (A/B).";
    OMSI_NO_CLOUDS: Bool, Switch, Use, "off", "No clouds.";
    OMSI_NO_CLOUD_SHADOW_FIELD: Bool, Switch, Use, "off", "Enhanced: the clouds' shadow is one number for the whole picture again, not a field over the land (A/B).";
    OMSI_NO_CORONAS: Bool, Switch, Frame, "off", "No light coronas.";
    OMSI_NO_CULL: Bool, Switch, Once, "off", "Draw every mesh from both sides (A/B).";
    OMSI_NO_DRAW_ORDER_DEPTH: Bool, Switch, Once, "off", "An object's surfaces in one plane, two objects of a tile in one plane, and a spline laid on an earlier one at its height, without the draw order's depth step (A/B).";
    OMSI_NO_DRY_SHADING: Bool, Switch, Use, "off", "Draw dry weather with the full shading, the rain's and the snow's code in it (A/B).";
    OMSI_NO_ENHANCED: Bool, Switch, Frame, "off", "Enhanced settings drawn with the plain path.";
    OMSI_NO_ENVMAP: Bool, Switch, Use, "off", "No environment maps.";
    OMSI_NO_FAR_TEXTURES: Bool, Switch, Use, "off", "Far tiles' textures go up whole, without holding back the levels nobody sees from there (A/B).";
    OMSI_NO_FRAME_THREAD: Bool, Switch, Use, "off", "The end of a frame (commands finished, submitted, shown) stays on the game's own thread.";
    OMSI_NO_FSR_MIP_BIAS: Bool, Switch, Frame, "off", "FSR 1 without its textures' mip bias (to compare).";
    OMSI_NO_FXAA: Bool, Switch, Frame, "off", "No FXAA.";
    OMSI_NO_GLARE: Bool, Switch, Frame, "off", "No sun glare.";
    OMSI_NO_GLASS_PICTURE: Bool, Switch, Frame, "off", "No picture behind the glass (rain films).";
    OMSI_NO_GROUND_PAINT: Bool, Switch, Use, "off", "No painted ground layers.";
    OMSI_NO_GROUND_PASS: Bool, Switch, Frame, "off", "The terrain's paint layers lit one by one again, not laid into one albedo picture first (A/B).";
    OMSI_NO_GROUND_SPLINE_BATCHING: Bool, Switch, Use, "off", "No batching of ground splines.";
    OMSI_NO_GUARD: Bool, Switch, Use, "off", "No start guard: a start that crashes or hangs is not healed by an update or by going back to the version before.";
    OMSI_NO_HARDWARE_ID: Bool, Switch, Once, "off", "LAN: the game sends no hardware identifier (a host can then turn the player away, and cannot ban the machine).";
    OMSI_NO_INTERP: Bool, Switch, Once, "off", "The old way without interpolation, for comparing.";
    OMSI_NO_LAMP_SIGHT: Bool, Switch, Use, "off", "Enhanced by night: every lamp near the line of sight dazzles, hidden or not.";
    OMSI_NO_LAN_MODS: Bool, Switch, Use, "off", "LAN: do not exchange mods.";
    OMSI_NO_LIGHT_MAP: Bool, Switch, Use, "off", "No night light maps on the tiles (A/B).";
    OMSI_NO_MAP_CACHE: Bool, Test, Use, "off", "Read the map's navigator layers (houses, ground, paving) again instead of from the cache.";
    OMSI_NO_MATERIAL_SPLINE_BATCHING: Bool, Switch, Use, "off", "No batching of splines by material.";
    OMSI_NO_MIRROR_OCCLUSION: Bool, Debug, Use, "off", "Render all requested mirrors without GPU visibility queries for A/B profiling.";
    OMSI_NO_MODEL_ORDER: Bool, Switch, Use, "off", "Draw the opaque parts of ordered models first again (A/B).";
    OMSI_NO_MSAA_PREPASS: Bool, Switch, Frame, "off", "No depth prepass with multisampling.";
    OMSI_NO_NAV_CULL: Bool, Switch, Use, "off", "The navigator draws all of its ground and houses every frame, not only what its camera sees (A/B).";
    OMSI_NO_OPAQUE_DEPTH_SORT: Bool, Switch, Frame, "off", "Force original material batch ordering even when depth sorting is enabled.";
    OMSI_NO_OWN_VEHICLE_LAMP_BLOCK: Bool, Switch, Frame, "off", "Other vehicles' lamps light the player's vehicle inside and the street beyond it through its body again (A/B).";
    OMSI_NO_PBR: Bool, Switch, Use, "off", "No PBR materials.";
    OMSI_NO_PIPELINE_CACHE: Bool, Switch, Use, "off", "Compile every pipeline at each start (no ~/.openomsi/cache/pipelines-*.bin).";
    OMSI_NO_PLUGINS: Bool, Switch, Use, "off", "No plugins loaded.";
    OMSI_NO_POLL_THREAD: Bool, Switch, Use, "off", "No device poll thread.";
    OMSI_NO_POST_SPLIT: Bool, Switch, Frame, "off", "Finish the passes after the main pass in the main pass's own command buffer (A/B).";
    OMSI_NO_PRECIP_ROOF: Bool, Switch, Frame, "off", "Rain and snow fall through roofs (no roof map).";
    OMSI_NO_PRESENCE: Bool, Switch, Use, "off", "No presence (\"playing now\") service.";
    OMSI_NO_PUDDLE_GLASS_DEPTH: Bool, Switch, Use, "off", "Puddles without glass depth.";
    OMSI_NO_PUDDLE_REFLECTIONS: Bool, Switch, Frame, "off", "No puddle reflections.";
    OMSI_NO_PUDDLE_VEHICLE: Bool, Switch, Use, "off", "No vehicles in puddle reflections.";
    OMSI_NO_RAIN: Bool, Switch, Frame, "off", "No rainfall.";
    OMSI_NO_RENDER_POOL: Bool, Switch, Use, "off", "No encoding thread pool for rendering.";
    OMSI_NO_RT: Bool, Switch, Use, "off", "No ray queries (Real-Time Ray Tracing is left out).";
    OMSI_NO_RT_FRAME: Bool, Switch, Frame, "off", "Ray queries kept but nothing traced.";
    OMSI_NO_RT_GRADE: Bool, Switch, Frame, "off", "Real-Time Ray Tracing without its colour grade.";
    OMSI_NO_SHADOWS: Bool, Switch, Use, "off", "No shadows.";
    OMSI_NO_SHADOW_SWEEP: Bool, Switch, Frame, "off", "The near and close shadow maps take what stands all round the camera, not only what can shade the picture (A/B).";
    OMSI_NO_SMOKE: Bool, Switch, Frame, "off", "No smoke.";
    OMSI_NO_SNOWFALL: Bool, Switch, Frame, "off", "No snowfall.";
    OMSI_NO_SPLINE_BATCHING: Bool, Switch, Use, "off", "No spline batching.";
    OMSI_NO_SPLINE_HOLES: Bool, Switch, Use, "off", "Keep the unfitted terrain mesh beneath aligned splines.";
    OMSI_NO_SPRAY: Bool, Switch, Use, "off", "No tyre spray.";
    OMSI_NO_STATE_BATCH: Bool, Switch, Use, "off", "LAN: the game asks the host for each datagram on its own, as before the bundles (A/B).";
    OMSI_NO_SURF: Bool, Switch, Once, "off", "Every road as smooth as before (no surface texture) (A/B).";
    OMSI_NO_TEXCOMPRESS: Bool, Switch, Use, "off", "No runtime texture compression.";
    OMSI_NO_TEXTURE_CACHE: Bool, Switch, Once, "off", "Compress every texture at each start (no ~/.openomsi/cache/textures).";
    OMSI_NO_TUNNEL: Bool, Switch, Use, "off", "LAN: no tunnel.";
    OMSI_NO_TUNNEL_DARK: Bool, Switch, Frame, "off", "A tunnel (`[tunnel]` in a `.sco` or a `.sli`) keeps the sky's light as it is (not dimmed).";
    OMSI_NO_TUNNEL_ROOFCHECK: Bool, Switch, Frame, "off", "The track-high pieces of a tunnel's tube are dark wherever they lie, also in the open cutting before a portal with no roof tube (as before the roof check).";
    OMSI_NO_UPDATE: Bool, Switch, Use, "off", "No update check.";
    OMSI_NO_VAR_SYNC: Bool, Switch, Use, "off", "LAN: no variable sync.";
    OMSI_NO_WHEEL_SLIP: Bool, Switch, Use, "off", "Every wheel grips, as before wheels turned on their own (A/B).";
    OMSI_OFFICIAL_KEY: Text, Setup, Use, "-", "File of the official server's signing key.";
    OMSI_OLD_WORLD_GRID: Bool, Switch, Use, "off", "Maps with world coordinates take the one tile size of 371.9 m (comparison).";
    OMSI_ONLY_MESH: Text, Test, Use, "-", "a|b: draw only the meshes whose file names contain one of the parts.";
    OMSI_ONLY_OBJECT: Text, Test, Use, "-", "Load only the objects whose file name contains this text.";
    OMSI_ONLY_SURFACES: Bool, Test, Frame, "off", "Draw only the surfaces.";
    OMSI_OPAQUE_DEPTH_SORT: Bool, Switch, Frame, "off", "Opt into front-to-back opaque batch ordering for controlled GPU-overdraw benchmarks.";
    OMSI_OPENXR: Bool, Tuning, Use, "off", "Start in OpenXR (VR) mode.";
    OMSI_OPENXR_MIRROR_RATE: Num, Tuning, Use, "settings", "VR: mirror redraw rate (negative: every mirror each frame).";
    OMSI_OPENXR_SCALE: Num, Tuning, Use, "settings", "VR: render scale of the eyes.";
    OMSI_ORBIT_DIST: Num, Test, Use, "18", "Offscreen: the outside camera's distance from the vehicle in metres.";
    OMSI_ORIGINAL: Text, Test, Test, "-", "vehicle_vars example: the original OMSI folder.";
    OMSI_PARKED_PULL_OUT: Num, Tuning, Use, "0.035", "Chance per step a parked car pulls out.";
    OMSI_PARK_IN: Num, Tuning, Use, "0.04", "Chance per step a car parks.";
    OMSI_PAX_ANIMATION: Text, Tuning, Use, "settings", "Override the passenger animation for a game session: original (OMSI) or enhanced (procedural IK).";
    OMSI_PAX_CAM: Num, Test, Use, "-", "Offscreen --view pax: the n-th passenger camera.";
    OMSI_PAX_CARRY: Text, Test, Use, "-", "What every new person carries (handbag, shoppingbag, shoppingbags, backpack, briefcase, suitcase, cane, rollator, pram, wheelchair), or all: each of them in turn.";
    OMSI_PAX_CROSS: Text, Test, Use, "-", "x,y: send pedestrians across the signalised crossing nearest that point.";
    OMSI_PAX_WAITING: Num, Test, Use, "-", "Number of passengers waiting at each stop.";
    OMSI_PHONE_SHADOWS: Bool, Switch, Once, "off", "The phones' sun shadow filter on a computer: one hardware 2x2 comparison instead of the soft tent (A/B).";
    OMSI_PHOTO: Text, Test, Use, "-", "Photo mode settings for a test, key=value by commas: orbit (dist, around, up), kmh (the bus moving), focal (mm), dof, fstop (f-number), focus (m; none: on the bus), motion, shutter (1/s), filter (0..10), vignette, grain, exposure (EV), aspect (0..7), grid (0..3), quality (0..3).";
    OMSI_PICK_BUSES: Text, Test, Use, "-", "cargo test -p omsi-app installed_switches_stay_reachable_from_inside: more .bus files to check, by commas (under the root, or absolute).";
    OMSI_PLAIN_PREPASS: Bool, Switch, Once, "off", "Vanilla and Vanilla+ lay the scenery's depth before its colours, as on Android (A/B).";
    OMSI_PLUGIN_FULL_ACCESS_DEV: Text, Setup, Use, "none", "Plugin names, comma separated, that get full access without the question (a developer's own plugins while they change; a warning is logged for each).";
    OMSI_PLUGIN_HOST32: Text, Setup, Use, "beside the game", "Path of omsi-plugin-host32.exe.";
    OMSI_PLUGIN_PROCESS_ALLOW: Text, Setup, Use, "none", "Optional native process preapproval: absolute path to a JSON manifest binding plugin content and in-folder helpers to SHA256 hashes. The interactive game otherwise asks the player. Changes revoke consent; packages must declare process. Approved programs run with the game account permissions.";
    OMSI_POPULATION_SHOTS: Bool, Test, Use, "off", "Offscreen: pictures of the framed population spawns.";
    OMSI_PRESENCE_URL: Text, Setup, Use, "built-in", "Base URL of the presence (\"playing now\") service.";
    OMSI_PRESENT_MODE: Text, Tuning, Use, "auto", "How frames reach the screen: fifo (vsync), fifo_relaxed, mailbox, immediate or auto. Vsync is `auto` (AutoVsync); a mode the surface lacks falls back to auto.";
    OMSI_PROBE: Text, Test, Use, "-", "x0,y0,x1,y1[,n]: print terrain and road surface heights along a line.";
    OMSI_PROBE_GRID: Text, Test, Use, "-", "x,y,half,step: the wheels' ground on a grid around a point.";
    OMSI_PROFILE: Bool, Debug, Use, "off", "Time per stage of the frame, logged; the session summary comes after --exit-after or when the game is closed.";
    OMSI_PROFILE_GPU: Bool, Debug, Use, "off", "Profile: wait for the GPU so its time shows as a stage of its own.";
    OMSI_PROFILE_JSON: Text, Debug, Use, "-", "With OMSI_PROFILE: the session summary written after --exit-after or when the game is closed (after the 15 s warm-up) as JSON into this file, see scripts/compare-performance.py.";
    OMSI_PROPS_DIR: Text, Setup, Use, "props in the user folder", "Folder of the models of what people carry (<piece>.glb).";
    OMSI_PUDDLE_F0: Num, Tuning, Use, "0.08", "Puddle reflectance at normal incidence (0.02 to 0.2).";
    OMSI_PUDDLE_THICKNESS: Num, Tuning, Use, "0.12", "Puddle water film thickness.";
    OMSI_RAIL_BRAKE: Num, Tuning, Use, "1.6", "Rail vehicles: factor on the grip the brakes have on the rails (the magnetic track brake and the sand of a tram; 1 = the same grip as the driving wheels, held to 0.35).";
    OMSI_RAIL_CURVE: Num, Tuning, Use, "1", "Rail vehicles: factor on the curve resistance (0 = none, 1 = the full value). Applies on curves and switch branches.";
    OMSI_RAIL_ROLLING: Num, Tuning, Use, "2", "Rail vehicles: factor on the rolling resistance of the wheels on the rails (0 = none, 2 = double).";
    OMSI_RAIL_SLIP: Num, Tuning, Use, "1.5", "Rail vehicles: how much grip rain and snow take from the rails (1 = the textbook figures, 1.5 = a wet rail holds 0.55 of the dry grip, 2 = slipperier still).";
    OMSI_REALISTIC_ROAD: Bool, Switch, Use, "off", "Developer only: drive with the withdrawn realistic road model (slip-angle tyres, surfaces, road roughness, wind) instead of OMSI 2's; not supported for play.";
    OMSI_RECORD: Num, Test, Use, "-", "Offscreen --drive: a picture every 1/this second into <out>_frames/ and the run's mixed sound into <out>.wav (films with sound).";
    OMSI_RECORD_FROM: Num, Test, Use, "0", "With OMSI_RECORD: start the film this many seconds into the drive.";
    OMSI_RELAY: Text, Setup, Use, "-", "host:port of an openOMSI relay (relay.openomsi.net:27000): a hosted session is reached through it before a Cloudflare tunnel is tried. Over a dedicated server's `relay`.";
    OMSI_REMOTE_SCRIPTS_FULL: Bool, Switch, Use, "off", "LAN: every other player's bus runs its scripts every frame, far from the camera too (A/B).";
    OMSI_RENDER_CLOCK: Num, Test, Use, "0", "Seconds the animation clock starts on (offscreen pictures).";
    OMSI_RENDER_OCCLUDED: Bool, Test, Use, "off", "Draw frames into a texture while the window is hidden (macOS gives none).";
    OMSI_REPAIR_BODY_DEPTH: Bool, Switch, Use, "off", "The old guess for [matl_alpha] 2 vehicle bodies (A/B).";
    OMSI_ROAD_CUT: Bool, Switch, Once, "off", "Take the ground away under every road surface (Omsi.exe does not).";
    OMSI_ROAD_DIRT: Text, Test, Use, "-", "spray,film,dust,wet[,slush,mud,snow]: the road dirt every vehicle carries (0..1 each), whatever it gathered - pictures of the procedural dirt without driving for an hour first.";
    OMSI_ROAD_DIRT_RATE: Num, Test, Use, "1", "How many times faster the vehicles gather road dirt (procedural_dirt): 60 lays an hour's dirt in a minute of driving, for trying it out.";
    OMSI_ROAD_PHOTO: Bool, Test, Use, "off", "Map check: photograph the road network from above and report grass where a carriageway should be.";
    OMSI_ROAD_PHOTO_N: Num, Test, Use, "400", "With OMSI_ROAD_PHOTO: number of sample points.";
    OMSI_ROAD_PHOTO_SIDE: Num, Test, Use, "0", "With OMSI_ROAD_PHOTO: metres to either side of the carriageway.";
    OMSI_ROAD_PHOTO_SLANT: Num, Test, Use, "-", "With OMSI_ROAD_PHOTO: from a driver's eye this far back instead of from above.";
    OMSI_ROAD_SNOW: Text, Switch, Use, "settings", "Built-up snow on the roads and roofs, whatever the road_snow setting says: off for the weather's on/off snow on road, a number 0..1 for the cover to start with.";
    OMSI_ROAD_SNOW_GRID: Bool, Test, Use, "off", "With the roads' snow: a 4 m grid in the track field instead of the lanes' ruts (to see it lie on the world).";
    OMSI_ROAD_SNOW_LOG: Bool, Test, Use, "off", "With the roads' snow: log its cover, the snow fallen, the weather and what it costs a frame (mean, worst, rut texels drawn) every ten seconds.";
    OMSI_ROOT: Text, Setup, Use, "found", "The OMSI 2 installation folder (also the content root for tests that need real content).";
    OMSI_RT_REFL_FULL: Bool, Switch, Use, "off", "Trace reflections at full size (half size by default).";
    OMSI_RUNNER_CHANCE: Num, Tuning, Use, "0.05", "Chance a late passenger runs for a bus standing at a stop (0: never, 1: every bus).";
    OMSI_SAFE_GPU: Num, Setup, Use, "0", "Restarts after a lost graphics device: lighter on the card each time. Set at runtime on Android and by the restart.";
    OMSI_SAFE_MODE: Bool, Setup, Use, "off", "Safe mode, set by the start guard after failed starts: the basic render pipelines and no plugins.";
    OMSI_SCENE_BRANCH_MODE: Text, Debug, Use, "auto", "Enhanced shader branch strategy: auto, conservative, or optimized for A/B profiling.";
    OMSI_SCENE_DIGEST: Bool, Test, Use, "off", "Log a hash of the renderer's scene (its instances in order, their places, materials and parameters) before each offscreen picture: two runs whose renderers saw the same calls log the same digests.";
    OMSI_SCREEN_AT: Text, Setup, Once, "-", "x,y: the screen (a point on the desktop, pixels) the game window opens on; the launcher sets it to where it stands.";
    OMSI_SEED: Num, Test, Use, "random", "Seed of the session's random numbers: scripts, traffic, passengers, the day's mood (repeat a session).";
    OMSI_SERIAL_PIPELINES: Bool, Switch, Use, "off", "Compile the renderer's pipelines one after the other on one thread, as before (A/B).";
    OMSI_SHADER_HOT: Text, Test, Use, "-", "Read the renderer's WGSL from this copy of a renderer crate's `src` folder (1: the source tree the game was built from), not the copy compiled in: trying shaders without a rebuild.";
    OMSI_SHADOW_FAR_EVERY_FRAME: Bool, Switch, Frame, "off", "Redraw the far shadow map every frame.";
    OMSI_SHADOW_NEAR_EVERY_FRAME: Bool, Switch, Frame, "off", "Redraw the near shadow map every frame.";
    OMSI_SIM_THREAD: Text, Switch, Use, "the setting", "Window: the AI traffic's, the people's and the scenery scripts' steps on a thread of their own while the picture is drawn (one frame later): 0 / false / off / no: on the main thread, anything else: on their thread, over the `sim_thread` setting (on by default, off on phones); the offscreen run ignores it.";
    OMSI_SKIN_CPU: Bool, Test, Use, "off", "Skin people on the CPU again and upload their vertices, as before the GPU skinning (A/B).";
    OMSI_SKIN_GPU: Bool, Test, Use, "off", "Skin people on the GPU even where the automatic choice keeps them on the CPU (A/B: integrated graphics, original animation).";
    OMSI_SKIP_OBJECT: Text, Test, Use, "-", "Leave out the objects whose file name contains this text.";
    OMSI_SKIP_PIPE: Text, Test, Frame, "-", "Pipeline kinds to leave out of the main pass (comma-separated numbers).";
    OMSI_SKY_CUBE_EVERY_FRAME: Bool, Switch, Frame, "off", "Enhanced: redraw a slice of the sky cube every frame again, not at most 60 a second (A/B).";
    OMSI_SPOT_SELECT: Num, Test, Use, "-", "Turn on spotlight n (headlight pictures).";
    OMSI_SSAO_CHEAP: Bool, Switch, Use, "off", "Opt into quarter-resolution, eight-sample SSAO when enabled; permits Cheap AO on modest non-GL GPUs.";
    OMSI_STEAM_TRACE: Bool, Debug, Use, "off", "Print the Steam connection's packets to stderr (the launcher's OMSI 2 download).";
    OMSI_STORM: Text, Tuning, Use, "-", "activity[,azimuth]: a thunderstorm of this activity (0..1) over the place whatever the weather; with an azimuth (degrees, 0 east, 90 north) the flash stands frozen there at its first stroke (for checks).";
    OMSI_SUN_GLOW_SHOT: Text, Test, Test, "-", "Test only: a folder the sun glow tests write their pictures to (`cargo test -p omsi-render sun_glow -- --ignored`, with OMSI_ROOT for the stock pictures).";
    OMSI_SURFACE_BIAS: Num, Tuning, Use, "-24", "Depth bias of road surfaces.";
    OMSI_SURFACE_FLUSH: Num, Tuning, Once, "0.12", "Height in metres under which a surface counts as flush with the road.";
    OMSI_SUSP_TRACE: Text, Debug, Use, "-", "Offscreen CSV: body height and each wheel's travel and load every frame.";
    OMSI_SUSP_TRACE_WINDOW: Text, Debug, Use, "-", "Window CSV: each wheel's travel every frame.";
    OMSI_TERRAIN_ALIGN: Bool, Switch, Use, "off", "Align the terrain to the splines again at load (A/B; Omsi.exe does not).";
    OMSI_TEST_AVATAR: Text, Test, Test, "-", "Test only: an avatar FBX for the avatar loading test (`cargo test -p omsi-sim a_rocketbox_avatar_loads -- --ignored`).";
    OMSI_TEST_CLIPS: Text, Test, Test, "-", "Test only: a folder of Rocketbox motion clips (`f_walk_neutral_01.fbx`, ...) for the clip test (`cargo test -p omsi-sim rocketbox_clips -- --ignored`, with OMSI_TEST_AVATAR).";
    OMSI_TEST_CONTENT: Text, Test, Test, "-", "Content root for tests that need real OMSI content.";
    OMSI_TEST_LEGACY_TROLLEY_DRIVE: Bool, Test, Test, "off", "Test only: set by the trolley test on the child process it starts to run itself with the realistic physics on.";
    OMSI_TEST_NEEDS_FRAME: Bool, Test, Test, "off", "Test only: the free content test fails where no graphics adapter can draw its picture, instead of leaving the picture out (set by the CI jobs).";
    OMSI_TEST_PACKAGE_MAP: Text, Test, Test, "-", "Test only: the global.cfg of a map that carries a package, for the launcher route map test (`cargo test -p omsi-launcher-model the_package_of_a_real_map_is_exported -- --ignored`).";
    OMSI_TEST_REUSE_RICH_SCENE_VARIANTS: Bool, Test, Test, "off", "Test only: share full-feature scene pipelines in the DX12 WARP pixel test; production builds ignore this flag.";
    OMSI_TEST_WINE_DIR: Text, Test, Test, "-", "Plugin demo test: folder holding omsi-plugin-host.exe for Wine.";
    OMSI_TEXTURE_MEMORY: Num, Tuning, Use, "settings", "Texture budget in MB.";
    OMSI_TEXTURE_RAIN: Bool, Switch, Use, "off", "OMSI 2's own texture rain on the glass instead of the drops.";
    OMSI_TOBII_DLL: Text, Setup, Use, "-", "The Tobii Stream Engine DLL to load instead of the Tobii Experience's.";
    OMSI_TOBII_RAW: Text, Test, Test, "-", "Tests: a file for the Tobii tracker's raw poses (record_the_tracker_here).";
    OMSI_TOBII_SECS: Num, Test, Test, "8", "Tests: how long the Tobii tracker is recorded.";
    OMSI_TOMORROW_API_KEY: Text, Setup, Use, "private key file", "Private Tomorrow.io API key for map-selected weather; never include it in map configs or logs.";
    OMSI_TOMORROW_CACHE_DIR: Text, Setup, Use, "settings/weather-cache", "Private Tomorrow.io response cache and shared request-budget directory.";
    OMSI_TOMORROW_KEY_FILE: Text, Setup, Use, "settings/tomorrow-api-key.txt", "Private text file containing the player's Tomorrow.io API key.";
    OMSI_TONEMAP: Text, Tuning, Once, "agx", "natural, agx or neutral: Enhanced's tone curve (the old natural curve, AgX, Khronos PBR Neutral).";
    OMSI_TONE_CONTRAST: Text, Tuning, Once, "1", "day[,night]: tone mapping contrast.";
    OMSI_TOUCH: Bool, Test, Use, "off", "The on-screen touch controls on a computer.";
    OMSI_TRACE_AI: Text, Debug, Use, "-", "CSV: every AI car's pose, steering and speed every frame.";
    OMSI_TRACE_AI_BUSES: Bool, Debug, Use, "off", "With OMSI_TRACE_AI: the timetable buses only.";
    OMSI_TRACE_FFB: Text, Debug, Use, "-", "CSV: the force feedback frame by frame (Windows): the wheel's position and the force sent.";
    OMSI_TRACE_LOOK: Text, Debug, Use, "-", "CSV: the mouse look frame by frame and event by event - the cursor, the head's turn and the camera drawn.";
    OMSI_TRACE_PAX: Text, Debug, Use, "-", "File: trace the passengers.";
    OMSI_TRACE_REMOTE: Text, Debug, Use, "-", "LAN CSV: where each other player's bus is drawn every frame.";
    OMSI_TRACE_STEER: Text, Debug, Use, "-", "CSV: the mouse steering frame by frame.";
    OMSI_TRACE_VARS: Text, Debug, Use, "-", "a,b,$c: the listed variables every half second of the run.";
    OMSI_TRACKIR_NATIVE: Text, Switch, Use, "on", "0 turns the native TrackIR interface off.";
    OMSI_TRAFFIC_ALL_GROUPS: Bool, Switch, Use, "off", "Let restricted AI groups (aircraft, depot fleets) drive everywhere.";
    OMSI_TRAFFIC_STATS: Text, Debug, Use, "-", "CSV: the traffic's flow every minute (standing cars, waits-for cycles, junction entries, red runs, overlaps), a summary at the end.";
    OMSI_TRIGGER_ALL: Bool, Test, Use, "off", "Check: fire every [mouseevent] of the model and compare the variables before and after.";
    OMSI_TROLLEY_DEAD: Text, Debug, Use, "-", "Section ids of the overhead wire (comma separated) that carry no current, whatever trolley.txt says.";
    OMSI_TROLLEY_DEAD_AT: Text, Test, Use, "-", "x,y,r;...: the overhead wire the map derives within r metres of each point carries no current (a dead section between two insulators).";
    OMSI_TROLLEY_FILE: Text, Setup, Use, "-", "The overhead wire description (trolley.txt) to use instead of the map's own.";
    OMSI_TROLLEY_HANDS: Text, Test, Use, "-", "Offscreen: scripted hands on the poles' ropes, \"from-to:raise|pull:poles\" separated by \";\" (seconds; poles 0, 1 or 01): the player aims at the wire behind the bus.";
    OMSI_TROLLEY_UP: Bool, Test, Use, "off", "Start with the trolleybus's poles put on the wire by themselves (tests and demos).";
    OMSI_TUNNEL_URL: Text, Setup, Use, "built-in", "Base URL of the service that opens a backup tunnel when the quick tunnel does not answer.";
    OMSI_TYRE_SUSPENSION: Bool, Switch, Once, "off", "The old suspension with wheel mass, tyre and bump stops (A/B).";
    OMSI_UI_PREVIEW: Text, Test, Use, "target/ui-preview.png", "Plugin UI preview test: the picture's path.";
    OMSI_UPDATE_KEY: Text, Test, Use, "-", "With OMSI_UPDATE_URL: one more Ed25519 public key (hex) the signed manifests of those releases may be signed with (scripts/guard-e2e.sh).";
    OMSI_UPDATE_URL: Text, Setup, Use, "built-in", "Another release description (URL or file:///...json) for the update check.";
    OMSI_USER_DIR: Text, Setup, Use, "~/.openomsi", "The settings folder (settings, logs, caches), instead of ~/.openomsi or the one openomsi-folders.cfg names.";
    OMSI_VARIABLE_SEASONS: Bool, Switch, Use, "off", "Let each plant change its seasonal texture on its own date in the 15 days before or after the map's [addseason] date, by date (the date's look still prevails). A season chosen with --season is unchanged.";
    OMSI_VIDEO_MEMORY: Num, Tuning, Use, "settings", "What the game may hold on the graphics card all together (textures, meshes, render targets), in MB.";
    OMSI_VOICE_TEST_TONE: Text, Test, Use, "-", "Voice chat: the microphone is a synthetic tone (1 = 440 Hz, or a pitch in Hz) and the device is never opened - tests of the whole chain without a person.";
    OMSI_WARM_FRAMES: Num, Test, Use, "0", "Offscreen: frames drawn before the picture.";
    OMSI_WATCH_VARS: Text, Debug, Use, "-", "a,b: log every change of these variables of the player's bus.";
    OMSI_WETNESS: Num, Test, Use, "weather", "Ground wetness the picture is drawn with.";
    OMSI_WHEEL_TRACE: Bool, Debug, Use, "off", "Log the deepest a drawn tyre goes into the road, once a second.";
    OMSI_WIDE_AO: Text, Tuning, Use, "-", "reach,strength,gain,max: the street-scale occlusion of the sky and the bounced light (m, 0..1, 0..1, radiance).";
    OMSI_WINDY_TREES: Text, Tuning, Use, "settings", "0 or 1: trees in the wind off or on (A/B renders).";
    OMSI_WINE: Text, Setup, Use, "PATH", "The Wine binary for Windows plugins.";
    OMSI_ZFIGHT_PROBE: Num, Debug, Once, "-", "Z-fighting check: the draw order's depth steps within an object from a hash (1) or its reverse (2); offscreen pictures of both differ where an object's surfaces lie in one plane.";
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target") {
                    rust_files(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// Every `OMSI_*` name the workspace's Rust code names outside comments - a string
    /// literal `"OMSI_X"` or a flag `flags::OMSI_X` - with the crates it is in. This file is
    /// left out: it is the list.
    fn names_in_source() -> BTreeMap<String, BTreeSet<String>> {
        let mut files = Vec::new();
        let crates = repo().join("crates");
        rust_files(&crates, &mut files);
        let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for f in files {
            let rel = f.strip_prefix(&crates).unwrap_or(&f);
            if rel == Path::new("omsi-cfg/src/flags.rs") {
                continue;
            }
            let krate = rel
                .components()
                .next()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .unwrap_or_default();
            for line in std::fs::read_to_string(&f).unwrap_or_default().lines() {
                let code = code_part(line);
                for (pat, close) in [("\"OMSI_", true), ("flags::OMSI_", false)] {
                    let mut rest = code;
                    while let Some(i) = rest.find(pat) {
                        let name = &rest[i + pat.len() - 5..];
                        let end = name
                            .find(|c: char| {
                                !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                            })
                            .unwrap_or(name.len());
                        if end > 5 && (!close || name[end..].starts_with('"')) {
                            out.entry(name[..end].to_string())
                                .or_default()
                                .insert(krate.clone());
                        }
                        rest = &name[end..];
                    }
                }
            }
        }
        out
    }

    /// A line without its `//` comment (a `//` inside a string literal stays).
    fn code_part(line: &str) -> &str {
        let mut in_str = false;
        let mut prev = ' ';
        for (i, c) in line.char_indices() {
            match c {
                '"' if prev != '\\' => in_str = !in_str,
                '/' if !in_str && prev == '/' => return &line[..i - 1],
                _ => {}
            }
            prev = if prev == '\\' && c == '\\' { ' ' } else { c };
        }
        line
    }

    #[test]
    fn flags_sorted_and_unique() {
        for w in ALL.windows(2) {
            assert!(w[0].name < w[1].name, "{} before {}", w[0].name, w[1].name);
        }
        assert!(find("OMSI_MUTE").is_some_and(|f| f.name == "OMSI_MUTE"));
        assert!(find("OMSI_NOT_A_FLAG").is_none());
    }

    #[test]
    fn flags_match_source() {
        let src = names_in_source();
        let missing: Vec<&String> = src.keys().filter(|n| find(n).is_none()).collect();
        assert!(
            missing.is_empty(),
            "OMSI_* names in the code but not in omsi_cfg::flags (add them there): {missing:?}"
        );
        let unused: Vec<&str> = ALL
            .iter()
            .map(|f| f.name)
            .filter(|n| !src.contains_key(*n))
            .collect();
        assert!(
            unused.is_empty(),
            "flags no code names any more (remove them from omsi_cfg::flags): {unused:?}"
        );
    }

    #[test]
    fn flags_doc_up_to_date() {
        // docs/DEBUG_FLAGS.md is written by hand, grouped by area: every name the code
        // reads must have its row there
        let doc = std::fs::read_to_string(repo().join("docs/DEBUG_FLAGS.md")).unwrap_or_default();
        let missing: Vec<String> = names_in_source()
            .into_keys()
            .filter(|n| !doc.contains(&format!("`{n}`")))
            .collect();
        assert!(
            missing.is_empty(),
            "docs/DEBUG_FLAGS.md does not document {missing:?}"
        );
    }

    #[test]
    fn cached_as_env() {
        // the flag reads through `env`'s cache: what `env` saw first is what the flag sees
        unsafe { std::env::set_var("OMSI_FLAGS_TEST_PROBE", "2.5") };
        let f = Flag::new(
            "OMSI_FLAGS_TEST_PROBE",
            Ty::Num,
            Kind::Test,
            Read::Test,
            "-",
            "",
        );
        let f: &'static Flag = Box::leak(Box::new(f));
        assert_eq!(
            crate::env::var("OMSI_FLAGS_TEST_PROBE").as_deref(),
            Ok("2.5")
        );
        unsafe { std::env::set_var("OMSI_FLAGS_TEST_PROBE", "7") };
        assert!(f.is_set());
        assert_eq!(f.var(), Some("2.5"));
        assert_eq!(f.parse::<f32>(), Some(2.5));
        assert_eq!(f.parse::<u32>(), None);
        assert_eq!(f.live_var().as_deref(), Ok("7"));
        unsafe { std::env::remove_var("OMSI_FLAGS_TEST_PROBE") };
    }
}
