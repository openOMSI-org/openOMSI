//! The user's settings: graphics and gameplay switches, kept as `key=value` lines in
//! `~/.openomsi/settings.cfg` (the launcher writes the same file). Anything missing
//! keeps its default, so an old file never breaks a new build.

use std::path::PathBuf;

mod graphics_values;

/// Version of the settings file (`version=`); files without it are version 1.
#[cfg(test)]
#[rustfmt::skip]
pub const SETTINGS_VERSION: u32 = 10;

#[derive(Debug, Clone, PartialEq)]
#[rustfmt::skip]
pub struct Settings {
    /// Samples per pixel: 1, 2, 4 or 8.
    pub msaa: u32,
    /// Anisotropic filtering 1..16.
    pub anisotropy: u16,
    pub ssao: bool,
    pub ssao_cheap: bool,
    /// The picture made lighter by itself when the card cannot keep up (#4569): ambient
    /// occlusion and frame generation turned off for the drive. Off, the player's graphics
    /// settings stay as set, however low the frame rate (the render scale still follows it).
    pub auto_lighten: bool,
    pub shadows: bool,
    pub shadow_size: u32,
    /// Draw the models' `[isshadow]` shadow meshes: OMSI's flat blob under a vehicle,
    /// standing in for the sky light the body keeps off the road. Off, only the sun shadow
    /// map shades under a vehicle (the blob is a fake OMSI draws whatever the depth).
    pub shadow_blobs: bool,
    /// Enhanced: the street lamps' and headlamps' shadow maps (`lamp_shadows`; on by default).
    pub lamp_shadows: bool,
    /// The route navigator in the lower right corner.
    pub navigator: bool,
    /// How much of the interface's backgrounds shows - the navigator's, the menu's, the
    /// timetable's, the notes' plates - 0.2 .. 1, the texts staying solid: 0.85 (the default)
    /// as designed (`ui::backdrop`). `navigator_opacity` in older files: it was the
    /// navigator's alone.
    pub ui_opacity: f32,
    /// The shared palette for all game UI: `dark` (default) or `light`.
    pub ui_theme: String,
    pub colour_vision: String,
    /// Which corner the navigator sits in: `bottom-left` (default), `bottom-right`,
    /// `top-left` or `top-right`.
    pub navigator_corner: String,
    /// How passengers board: `auto` - they pay at the cash desk and take the ticket
    /// themselves; `pay` - they wait at the desk for the driver to sell the ticket (the
    /// ticket key or the printer); `walk` - they just walk into the saloon (a flat-fare
    /// or ticket-machine service).
    pub boarding: String,
    pub rear_door_boarding: bool,
    pub lan_player_teleport: bool,
    pub pax_stand_near_stop: bool,
    /// The chance (0..1) a boarding passenger stands although a seat is free
    /// (`standing_chance`, in percent in the file).
    pub standing_chance: f32,
    /// Passenger poses: `original` (the OMSI animation, default) or `enhanced` (experimental IK).
    pub passenger_animation: String,
    /// Allow a rider to make a subsequent valid journey after alighting.
    pub passenger_connections: bool,
    /// Probability (0..100) for eligible onward transfers; inert when disabled.
    pub passenger_transfer_percent: f32,
    /// Opt-in passenger behavior; false preserves original OMSI semantics.
    pub passenger_hailing: bool,
    pub passenger_hailing_requests: bool,
    /// Passengers add their weight to the bus's physics (#4014; see settings/passenger_mass.rs).
    pub passenger_mass: bool,
    pub passenger_weight_kg: f32,
    pub passenger_weight_fixed: bool,
    pub passenger_weight_spread: f32,
    /// Independent opt-in full-bus visual reaction; off by default.
    pub passenger_full_bus_reaction: bool,
    pub pax_short_rides_stand: bool,
    /// Passengers carry bags, push prams, use canes, rollators and wheelchairs.
    pub pax_belongings: bool,
    /// The photo mode's panel: "simple" (a few settings, the look) or "advanced" (a camera's
    /// body: the exposure triangle, metering, white balance in kelvin, tilt-shift, ...).
    pub photo_mode: String,
    /// The people as drawn: `original` (the content's own, default) or `improved` (the
    /// Microsoft Rocketbox avatars with living faces, on this computer only).
    pub character_models: String,
    /// The player's own figure at the wheel and on foot (`driver::character`; "": the map's
    /// driver).
    pub driver_character: String,
    /// Procedural detail (fractal) texturing of the ground and large walls when close.
    pub detail_textures: bool,
    /// Enhanced: fine relief read from a ground texture that has no normal map beside it.
    pub ground_bump: bool,
    /// Passengers pay the exact fare (no change to give at the cash desk). Off by default:
    /// they put down money as in OMSI, most often more than the fare (#2741).
    pub exact_fare: bool,
    pub pax_bad_driving: bool, pub pax_need_sign: bool, pub pax_make_way: bool, pub pax_sway: bool, pub pax_ask_early: bool, pub cash_till: bool, pub pax_ride_back: bool, pub pax_payment: String,
    /// Which doors the passengers may get in through (#3124): `as_bus` (as the vehicle
    /// says), `first` (the front door only), `first_two`, or `last` (the rear door only).
    pub pax_entry_doors: String,
    /// The IBIS's stop follows the duty's as the bus serves them (#2267): off, the driver
    /// presses the IBIS's "next stop" key as in OMSI; only where the game types the IBIS.
    pub ibis_auto_stop: bool,
    /// The fare is paid without a ticket (#2742): the passenger pays, gets the change and
    /// goes on, instead of waiting at the desk for a ticket.
    pub pax_no_ticket: bool,
    /// How late the player's bus may be before boarding passengers complain about it
    /// (#2718), in minutes: OMSI's five unless this says otherwise. Zero turns it off.
    pub pax_late_tolerance_min: f32,
    /// The chance (%, 0 to 10) that a validator rejects a valid ticket's first scan (#1435).
    pub pax_stamp_reject_percent: f32,
    /// Whether the stops of the map fill in free drive (#2712): `auto` (the default) - yes,
    /// while the player has no duty; `on` - always; `off` - only where a trip is due.
    pub pax_free_drive: String,
    /// The stop's passengers walk to the bus only once it stands still with a door open (#2757)
    /// or, with `pax_board_at_standstill`, once it stands still (#4331); off, as OMSI had it.
    pub pax_board_when_stopped: bool, pub pax_board_at_standstill: bool,
    /// Read a stop's `pass_enter_min/max` as the map writes them (0.7 stays 0.7, #3154).
    pub pax_stop_numbers_exact: bool,
    /// At each stop of a depot file that keeps two recordings per stop, the game presses the
    /// IBIS's "next stop" key so that the arrival recording is heard as well (see
    /// `auto_announce`).
    pub auto_announce: bool,
    /// The arrival recording is pressed at the stop (the `auto_announce` switch's first box).
    pub announce_arrival: bool,
    /// The "next stop is …" recording, as the scripts themselves play it on leaving a stop:
    /// off leaves a script that does not step its counter to its silence (#4033).
    pub announce_departure: bool,
    /// The "next stop is …" recording is also played on the way in, `announce_approach_m`
    /// metres before the stop: the cities that announce on approach rather than on leaving.
    pub announce_approach: bool, pub announce_universal: bool,
    /// How far before the stop the approach announcement plays (m); two stops closer
    /// together than twice that announce halfway between them.
    pub announce_approach_m: f32,
    /// Enhanced graphics: the physically based renderer (its own lighting, sky, exposure).
    pub enhanced: bool,
    /// The graphics: `vanilla` (as OMSI 2 draws it: no sun shadows, no ambient occlusion,
    /// no detail grain, no snow cover or rain drops of our own), `vanilla_plus` (the same
    /// renderer with those extras, the default) or `enhanced` (`enhanced` follows it).
    pub graphics: String,
    /// Start a PC OpenXR headset session when the game starts (Windows only).
    pub vr: bool,
    /// Fraction of the OpenXR runtime's recommended eye resolution.
    pub vr_scale: f32,
    /// Optional VR head pose smoothing time in milliseconds; zero uses raw tracking.
    pub vr_head_smoothing_ms: f32,
    /// Total bus mirror redraws per second in VR; zero freezes them,
    /// and -1 redraws every mirror once per game frame.
    pub vr_mirror_rate: f32,
    /// Copy the left eye to the desktop while VR is active.
    pub vr_desktop_mirror: bool,
    pub triple: omsi_render::TripleScreen,
    pub triple_span: bool,
    pub triple_hud_center: bool,
    /// Keep the 2D interface inside a centred 16:9 area on a wide desktop window. Off (the
    /// default) anchors it to the window edges at any aspect, as OMSI 2 does; phones never
    /// narrow their touch controls.
    pub hud_safe_area: bool,
    pub fullscreen: bool,
    /// macOS: the fullscreen 3D picture's size (`fullscreen_resolution=WxH`), scaled to the
    /// screen; the display's resolution stays put. None: the window size's, as elsewhere.
    pub fullscreen_resolution: Option<(u32, u32)>,
    pub vsync: bool,
    /// Master volume 0..1.
    pub volume: f32,
    /// Control preset: "simple", "wasd", "arrows" or "omsi".
    pub drive_keys: String,
    /// Overrides of the app's built-in shortcuts, as `id=chord;id=off` (#930).
    pub shortcuts: omsi_input::shortcuts::Bindings,
    /// Mobile screen-door controls: standard physical grouping or direct OMSI script triggers.
    pub touch_door_mode: String,
    /// The screen pedals' length against their standard one (0.8 .. 1.6, #1458): a longer
    /// pedal gives a finger more travel for the same press.
    pub touch_pedal_length: f32,
    /// The share at the foot of a screen pedal where a resting finger presses nothing
    /// (0 .. 0.4): a thumb laid on the pedal is not yet a brake.
    pub touch_pedal_deadzone: f32,
    /// The vehicle's touch HUD beside the walking controls in On-Foot mode (Android only, off by default).
    pub touch_on_foot_hud: bool,
    pub touch_camera_mode: String,
    pub touch_camera_return: bool,
    pub touch_steer_calm: bool,
    pub touch_hide_with_pad: bool,
    pub touch_hud: omsi_input::touch_hud::TouchHud,
    /// Anti-aliasing of the enhanced picture after tone mapping: `fxaa` (default) or `off`.
    pub post_aa: String,
    /// OMSI's maintenance condition (`[wear_lifespan]`): 0 infinite (no wear), 1 very bad,
    /// 2 bad, 3 normal, 4 good - the player's bus's `wearlifespan` 1.5e6, 0.01, 0.1, 1, 10
    ///; AI vehicles never wear.
    pub maintenance: u8,
    /// `[AIUnschedFactor]`: the share of the random traffic (percent of the map's density).
    pub ai_unsched_factor: f32,
    /// `ai_reaction`: the AI drivers' reaction time as a factor of the default (percent in the
    /// file, 25 to 200; below 100 a queue pulls away closer together).
    pub ai_reaction: f32,
    /// `ai_honk_factor`: how patient AI drivers are before they honk at a vehicle that just
    /// stands in front of them (percent in the file, 25 to 400; below 100 they honk sooner).
    pub ai_honk_factor: f32,
    /// `[AIMaxCountScheduled]`: timetable vehicles on the road at once (0 = no limit).
    pub ai_max_scheduled: u32,
    /// `[AIMaxCountParked]`: parked cars placed in the loaded tiles (0 = every space, -1 =
    /// none at all).
    pub ai_max_parked: i32,
    /// `[AIMaxCountRandom]`'s second line: Omsi.exe makes this many people at the start and
    /// no more (0x709274, "Create Humans") - everybody waiting, walking and riding comes out
    /// of them, and at most half walk the pavements (0x62463c).
    pub ai_max_humans: u32,
    /// The parked buses of a server drawn at most, the nearest (`omsi_net::parked`): each
    /// costs what another player's bus does, and the server's owner chose their number.
    /// -1 (the default): as many as the machine's textures have room for
    /// (`on_foot::parked_drawn`). Other players' buses are never among them.
    pub parked_buses_drawn: i32,
    /// An early timetable bus waits for its departure only at the stops the timetable times
    /// itself (#1773); off (the default) it waits at every stop it serves, as in OMSI.
    pub ai_wait_timed_stops_only: bool,
    /// An early timetable bus waits nowhere on its way, the timed stops too (#4557).
    pub ai_never_wait_early: bool,
    /// The AI drives on through a parked car standing in its lane, as Omsi.exe's does
    /// (`--ai-drive-through-parked`); off (the default) it stops and goes round it.
    pub ai_drive_through_parked: bool,
    /// Timetable bus drivers each wait their own while in a queue for the stop (#4680).
    pub ai_queue_styles: bool, pub ai_overtake_buses: bool, pub ai_greet: bool, pub ai_greet_flash: bool, pub ai_cyclists: bool, pub ai_varied_days: bool,
    /// How often cars stop in the road with their hazards on (#2372), and how often a driver runs a late red (#4901): 0-100, 0 never.
    pub ai_double_parking: f32, pub ai_recklessness: f32,
    /// OMSI 2's "Driving as Amplifyer": the AI's bus of the player's tour runs as well.
    pub extra_bus: bool,
    /// `[no_collision_vehToVeh]` off: the player's bus collides with the traffic.
    pub collision_vehicles: bool,
    /// `[no_collision]` off: the player's bus collides with the map's solid objects.
    pub collision_objects: bool,
    /// `[no_collision_pedastrians]` off: people are knocked down.
    pub collision_pedestrians: bool,
    /// Realistic damage (on by default; off, none, as in OMSI 2; see `omsi_sim::vehicle::damage`).
    pub realistic_damage: bool,
    /// With it, lamps that fail, a steering and an engine that suffer (all on by default).
    pub damage_lamps: bool, pub damage_steering: bool, pub damage_engine: bool,
    /// `[driverview_moving]`: the driver's head moves with the bus (braking, bends, bumps).
    pub head_movement: bool,
    /// The interior camera glides between viewpoints (OMSI's `[driverview_smooth]`).
    pub driverview_smooth: bool,
    /// The driver's hands on the wheel in the cab view (the rest of the figure left out).
    pub hands_in_cab: bool,
    /// The driver's body in the cab view, only his head folded away (#3893).
    pub body_in_cab: bool,
    /// The driver sits back on the seat with his hands off the wheel, as in OMSI 2, instead of
    /// leaning forward to hold it.
    pub driver_like_omsi: bool,
    /// OMSI's `[altView]` (options.cfg): the right mouse button turns the view and
    /// Shift+right zooms. Off, the right button zooms and the middle one turns the view
    /// (TForm_main.Panel1MouseMove 0x82c5f8) - OMSI's default, but on here by default: a
    /// laptop's touchpad has no middle button to look round with, and right-drag looking
    /// is what openOMSI always did.
    pub alt_view: bool,
    /// Precision zoom: the both-drag zoom follows the FOV-multiplier curve
    /// instead of OMSI's linear way over 500 px. Off (OMSI's way).
    pub precision_zoom: bool,
    pub zoom_hold_amount: f32,
    pub zoom_hold_latch: bool,
    pub flashlight_cursor: bool,
    pub others_detail: bool,
    /// The game draws the mouse cursor itself and the system's is left alone (#1247): moving
    /// the hardware cursor under Windows stops G-SYNC when there is no MPO plane for it.
    pub software_cursor: bool,
    /// The 3D picture drawn at this fraction of the window's size and scaled up (0.5..1),
    /// 0 = automatic (full size unless the window has more pixels than a 2560x1080 screen,
    /// as a Retina window does). The HUD is always drawn at full size.
    pub render_scale: f32,
    /// Upscaling method for the main game picture: default or experimental fsr1.
    pub upscaler: String,
    /// How much DLSS, AMD FSR 3 or Apple MetalFX scale up (`temporal::TemporalQuality`).
    pub upscale_quality: String,
    /// Frame generation (`omsi_cfg::upscaler_files::frame_generation_word`): on Windows (DirectX
    /// 12) `fsr3` with DLSS or FSR 3 on, `dlss2x` to `dlss4x` with DLSS on; on a Mac `metalfx`
    /// with Apple MetalFX upscaling on; else `off`.
    pub frame_generation: String,
    /// FSR1 internal resolution preset, or custom to use render_scale.
    pub fsr_quality: String,
    /// FidelityFX RCAS sharpening strength (0 .. 1).
    pub fsr_sharpness: f32,
    /// How much DLSS's picture is sharpened after it (0 .. 1; 0.25, as before the setting).
    pub dlss_sharpness: f32,
    /// Language of the texts the game shows about the cockpit: `ENG` (default), `DEU` or
    /// `FRA` - OMSI's own language file codes.
    pub language: String,
    /// What passengers say: `all`, `tickets` (only what they ask for) or `off`.
    pub pax_voices: String,
    /// The units of the game's own texts: `metric`, `uk` or `us` (see `units`).
    pub units: String,
    pub time_format: String,
    /// OMSI 2's route arrows over the road (as well as or instead of the navigator).
    pub nav_dynamic_arrows: bool,
    /// Route arrows placed by the map author.
    pub nav_map_arrows: bool,
    /// The other (AI) vehicles as dots on the navigator's and the city map.
    pub nav_ai: bool,
    pub nav_ai_cars: bool, /** The timetable's buses all over the map on the city map, not only those near (#3082). */ pub nav_ai_all: bool,
    /// The map's package's surface under the roads of the navigator and the city map, and their light look.
    pub nav_surface: bool, pub nav_light: bool,
    /// The navigator's houses stand in 3D (and the city map tilts when zoomed in).
    pub nav_3d: bool,
    /// Minimal top-down navigator without the detailed ground or 3D buildings.
    pub nav_classic_2d: bool, /** The bus is a badge with its plate on the maps, no arrow (#5110). */ pub nav_badge: bool,
    /// The navigator is a widget: dragged anywhere and sized at its corner.
    pub nav_widget: bool,
    /// The MileZero radio card over the navigator (`milezero`).
    pub milezero: bool,
    /// How loud the MileZero stream plays (`milezero_volume`, 0..1).
    pub milezero_volume: f32,
    /// The navigator's size against the usual one (0.6 - 2).
    pub nav_size: f32,
    pub hud_sizes: [f32; 3],
    /// The driver may get up from the seat and walk about (Ctrl+Shift+G).
    pub get_up: bool,
    /// A summary of each trip of a duty as it ends: its stops with their times as planned and
    /// as driven (`game_panels::trip_summary`).
    pub trip_summary: bool,
    /// Predict expected stop arrival times every 5 s (and on reroute) from live speed, route
    /// speed limits, traffic lights and congestion instead of using the map's authored timetable times.
    pub live_timetable_prediction: bool,
    /// Maximum bus speed (km/h) used by live timetable prediction (depends on vehicle/country).
    pub live_prediction_max_speed_kmh: f32,
    /// The AI traffic, the people and the scenery scripts stepped on a thread of their own
    /// while the picture is drawn (`omsi_sim::sim_thread`; the AI cars one frame later), from
    /// the next start; `OMSI_SIM_THREAD` over it.
    pub sim_thread: bool,
    /// A new bus starts with its tank full, filled by its own fuel pump (`veh_tank`) as at a
    /// petrol station; off, it has what its script gives it. A saved situation keeps its own.
    pub full_tank: bool,
    /// Uncompressed texture files are compressed on loading where that leaves the picture
    /// close (DXT files always stay compressed on a GPU that takes them).
    pub texture_compression: bool,
    /// DXT/BC textures stay compressed on a GPU that takes them (on by default); off, every
    /// texture is decoded to RGBA on loading - for a driver that mishandles block formats.
    /// (RGBA takes four to eight times the memory: the automatic texture memory then
    /// holds fewer fine mip levels.) `OMSI_NO_BC=1` turns it off as well.
    pub gpu_texture_compression: bool,
    /// Video memory (MB) for all the game holds on the graphics card, before far textures lose
    /// their finest mip levels; 0 = automatic (see `memory::video_memory_limit`). The old
    /// `texture_memory=` and `[texmemlimit]` were texture budgets and are not read into it.
    pub video_memory: u32,
    /// Textures may lose resolution when the card runs short of memory (off by default: they
    /// always keep it, and a small card may run out of memory instead).
    pub texture_vram_saver: bool,
    /// Force the minimum loading: one neighbouring tile (nine tiles) whatever the
    /// view distance says, never adapting up.
    pub force_minimum_loading: bool,
    /// OMSI's automatic clutch (`AutoClutch`, on unless `[no_automaticClutch]`): the
    /// manual-gearbox scripts work the clutch themselves while it is on.
    pub auto_clutch: bool,
    /// Manual gate buttons return the gearbox to neutral when released.
    pub momentary_gears: bool,
    /// The automated manual: a gear lever's gates are worked by the engine speed (#713).
    pub auto_shift: bool,
    /// The original's `performance_minObjSize`: objects smaller on the screen than this are
    /// not drawn (its presets say 0.013; 0.020 for slow machines, smaller keeps more).
    pub min_obj_size: f32,
    /// The original's `maxcomplexity`: decoration marked less important than this is left out
    /// (3 shows everything, see `omsi_scene::complexity`).
    pub object_complexity: u8,
    /// The original's `performance_maxObjDist` (m): objects farther away are not drawn
    /// (0 = no limit). `auto` (-1) takes `view_distance` when the file sets one, else 900 m
    /// (the original's high presets).
    pub max_obj_dist: f32,
    /// Frames a second at most (the original's `[maxFPS]`); 0 = no limit. The frame waits
    /// asleep, so a limit also saves power and heat, and the CPU time for the rest.
    pub max_fps: u32,
    pub min_fps: u32,
    /// The chat of a LAN session (V shows and hides it, / types); off leaves it out altogether.
    pub chat: bool,
    /// The chat's own size on top of the interface's (`ui_scale`): 0.5 .. 3, also set with
    /// Ctrl + the mouse wheel over the chat.
    pub chat_size: f32,
    /// The name of what the cursor points at, shown next to the cursor.
    pub tooltips: bool,
    /// The other players' names above their buses.
    pub name_tags: bool,
    pub player_collisions: bool,
    /// The driver sits in the player's bus, turning the wheel, seen from outside and the
    /// passengers' seats and in the mirrors (`driver`), never in the driver's own view.
    pub driver: bool,
    /// The frame rate in the HUD.
    pub show_fps: bool,
    /// The benchmark recording: a line of frame times and stages every ten seconds into
    /// `benchmarks/` in the settings folder (`crate::bench_log`).
    pub bench_log: bool,
    pub perf_overlay: String,
    /// The driving hints: why the bus does not move, the change due, what a service did, as
    /// short notifications when they start (off, the game keeps them to itself; the server's
    /// and the plugins' notifications still come). The key keeps its old name, `notes`.
    pub notes: bool,
    pub notes_driving: bool,
    pub notes_script: bool,
    pub notes_trip: bool,
    pub notes_tickets: bool,
    /// Keep the ticket and change note in a panel on the right, for head tracking (TrackIR):
    /// maps that have the ticket machine there can be watched without turning away.
    pub notes_tickets_right: bool, pub notes_change: bool,
    /// The other notes, a switch for each `omsi_hud::notes::Topic`.
    pub note_topics: [bool; omsi_hud::notes::KEYS.len()],
    /// The information bar along the top (Shift+Y), as the last session left it (#1164).
    pub info_bar: bool,
    pub hud_look: crate::ui::HudLook,
    /// The size of the game's interface over the picture - texts, the menu, the timetable,
    /// the navigator - on top of the screen's own scale and the window's height (see
    /// `ui::size_factor`): 0.5 .. 2 (1 = as designed).
    pub ui_scale: f32,
    /// Ordered pause-menu action IDs as JSON; "default" keeps the built-in shortcuts.
    pub pause_quick_actions: String,
    /// The interface theme (`themes`): its id, "" for openOMSI's own look.
    pub ui_theme_pack: String,
    /// The interface grows with a window taller than 1080 lines (`ui::size_factor`); off,
    /// it keeps its size on any window, as before.
    pub ui_scale_window: bool,
    /// Clouds in the sky (volumetric with enhanced graphics, OMSI's cloud layer without).
    pub clouds: bool,
    /// How finely the enhanced graphics' volumetric clouds are marched: `high` (the default)
    /// or `low`, the same clouds in fewer steps (`Lighting::low_clouds`).
    pub cloud_quality: String,
    /// The Enhanced picture's street-scale light - the sky's occlusion by houses and trees
    /// over 18 m and the light the surfaces send to each other: `off` by default, `on`,
    /// or `auto` (on except on a small or shared graphics chip; see `RenderOptions::street_light`).
    pub street_light: String, pub light_mode: String, pub light_auto_found: bool,
    /// Enhanced: Real-Time Ray Tracing - the sun's shadows, the ambient occlusion and the
    /// reflections traced with hardware ray queries where the card has them (what Enhanced+ was;
    /// a file that says `graphics=enhanced_plus` is read as `enhanced` with this on).
    pub ray_tracing_on: bool,
    /// Experimental, with Real-Time Ray Tracing: ray-traced global illumination - the light
    /// the surfaces round a point send back to it (off by default; see `RenderOptions::rt_gi`).
    pub rt_gi: bool,
    /// Enhanced: which lights cast shadows - `off`, `street` (the street lamps and the vehicles'
    /// headlamps) or `all` (the spots along their own axis, the lamps that shine every way in
    /// cube maps; see `RenderOptions::light_shadows`).
    pub light_shadows: String,
    /// Enhanced: the clouds' shadow over the land and the sun's shafts through the gaps.
    pub cloud_shadows: bool,
    /// Enhanced: the glare round bright lights and the lamps' halo in the night air.
    pub light_glow: bool,
    /// Enhanced: fog you can see the light in - the sun's shafts, drifting banks of mist, the
    /// clouds' shadows in the air (on by default).
    pub volumetric_fog: bool,
    /// How much the rain costs to draw: `high` (the default: the drops on the glass painted
    /// 30 times a second, every vehicle's spray, the full curtain of falling streaks),
    /// `medium` (the glass 15 times a second, the player's spray only, half the streaks) or
    /// `low` (OMSI 2's own texture rain on the glass, no spray, a quarter of the streaks).
    pub rain_quality: String,
    /// Dry tyre dust on dirt, grass and gravel: off by default as in OMSI 2 (spray above Low).
    pub tyre_dust: bool,
    /// Vehicle [smoke] sprites: all (default), player, or off; scenery remains untouched.
    pub vehicle_smoke: String,
    /// When the drive is saved by itself: minutes of play, `stop` or `off`.
    pub autosave: String,
    /// The wet roads' reflections: `high` (as they were), `low` (near the bus, cheaper) or `off`.
    pub puddles: String,
    /// Windy trees: the trees' foliage bends and sways in the weather's wind and its gusts
    /// (above the trunk only; with no wind nothing moves).
    pub windy_trees: bool, pub moving_tree_shadows: bool, pub stars_twinkle: bool,
    /// Lights in the houses in a downpour: by day in a heavy rain some of the windows round
    /// the street are lit, as people switch the light on when it gets that dark.
    pub rain_lights: bool,
    /// Frost on the player's bus's panes in freezing weather, on the same glass as the rain
    /// drops; a warm cabin and the defroster clear it.
    pub window_frost: bool,
    pub detailed_trees: bool,
    /// Vanilla and Vanilla+: the sun's glow and star while the sun is in sight (OMSI 2's
    /// *Sun glow*, options.cfg `[sunglow]`).
    pub sun_glow: bool,
    /// Vanilla+: the sky, the clouds and the sunlight of Enhanced (#1343).
    pub enhanced_sky: bool,
    /// Built-up snow: while it snows, snow builds up on the roads and the vehicles' roofs,
    /// with ruts and tyre tracks, and thaws again (omsi_scene::road_snow); off, the weather's
    /// on/off snow on road as in OMSI 2. A set `OMSI_ROAD_SNOW` overrides it.
    pub road_snow: bool,
    /// The vehicles gather road dirt where it lands (#1386,
    /// omsi_scene::road_dirt), in place of their own dirt overlays; off, those overlays as in
    /// OMSI 2. On by default.
    pub procedural_dirt: bool,
    /// How many people wait and ride against the map's numbers (OMSI's `AIPassFactor`, 1 = 100 %).
    pub pax_density: f32,
    /// Volume of the AI vehicles and the scenery's sounds (OMSI's `sound_ai`, `sound_scenery`), 0..1.
    pub vol_ai: f32,
    pub vol_scenery: f32,
    /// Volumes 0..1: traction motor (`vol_traction`, #3336), announcements (`vol_announce`,
    /// #4402), own bus and bus radio (#4039), what the passengers say (#4875).
    pub vol_traction: f32, pub vol_announce: f32,
    pub vol_wet_road: f32, pub vol_own_bus: f32, pub vol_radio: f32, pub vol_passengers: f32,
    /// openOMSI's ambience from recordings (the place, the weather, the creatures, the town's
    /// life and the map's objects - see `soundscape`), and its volume 0..1.
    pub ambient: bool,
    pub vol_ambient: f32,
    /// What the bus radio's own sound does to a station (`radio_speaker`, `radio_hiss`,
    /// `radio_dropouts`, each 0..1, all 0 at first: see `omsi_audio::radio_fx`).
    pub radio_fx: omsi_audio::radio_fx::RadioFxParams,
    /// Edge of the mirrors' pictures in pixels (OMSI's `performance_reflTexSize`, 2^n); 0 disables mirror rendering.
    pub mirror_size: u32,
    /// How often the mirrors are drawn (OMSI's `performance_realreflexions`): `off` once
    /// for each bus and then still, `eco` 15 times a second at most, `full` 30 (the default),
    /// `every` each of them every frame - the street moves through them as smoothly as
    /// through the windscreen, where in turns it went by in steps, the longer the faster.
    pub mirror_refresh: String,
    /// How the mirrors are shaded in the Enhanced pictures: `standard` with the plain light
    /// (the cost of a small picture), `enhanced` as the window's picture is.
    pub mirror_quality: String,
    /// The mirrors show the sun's shadows (`mirror_shadows`, off by default).
    pub mirror_shadows: bool,
    /// The mirrors show smoke and spray (`mirror_particles`, off by default; OMSI's `No PS in reflections`).
    pub mirror_particles: bool,
    /// Copies of the main side mirrors in the corners of the window while in the cab: 0 off, 1 the right one, 2 the left, 3 both, + 4 the front one.
    pub mirror_hud: u8,
    /// The mirror panels (Ctrl+M) drawn every frame, as ETS2 draws its screen mirrors, rather than
    /// in turn with the other mirrors within `mirror_refresh`.
    pub mirror_hud_every_frame: bool, pub mirror_hud_blinkers: bool,
    /// OMSI's `sound_doppler`: approaching sounds higher, receding ones lower.
    pub doppler: bool,
    /// The sound goes to five speakers of a 5.1 system, each `[3d]` source to the ones it faces
    /// (off: everything across two, as OMSI 2 does) - #2037.
    pub audio_surround: bool,
    /// `[3d]` sounds placed around the head; buildings that hide sounds, and echoes.
    pub audio_headphones: String, pub audio_acoustics: bool,
    /// OMSI's `[sound_maxcount]`: how many sound entries the sound packs nearest the camera
    /// may have before the farther ones fall silent (see `omsi_audio::packs`); 200 as in
    /// the options.cfg OMSI comes with.
    pub sound_maxcount: i32,
    /// How fast the clock runs (1 real time .. 30); in LAN play the host's decides.
    pub time_speed: f64,
    /// The game's date and time follow this device's clock (the host's in LAN play); the
    /// time cannot be changed while it is on.
    pub time_sync: bool,
    /// The weather follows the METAR report of the airport nearest the map (refreshed every
    /// few minutes); the weather cannot be changed while it is on.
    pub metar_sync: bool,
    /// Use the selected METAR station's coordinates for the solar cycle in single player.
    pub metar_sun_sync: bool,
    /// The airport (ICAO) whose report the METAR sync follows; empty: the one nearest the map.
    pub metar_station: String,
    /// WebSocket feeds a plugin may open (#3098): up to 3 host names or wss:// addresses.
    /// Empty entries are unset; merged with websocket-hosts.txt in the plugins folder.
    pub ws_host_1: String,
    pub ws_host_2: String,
    pub ws_host_3: String,
    /// Texts the interface has no translation of are translated on this machine by a
    /// neural translation model (downloaded once, ~620 MB), for the languages OMSI has no
    /// language files of.
    pub machine_translation: bool,
    /// Which meshes cast sun shadows: "all" solid ones, or "omsi" - only those the models
    /// mark `[shadow]`, as OMSI 2's shadows do.
    pub shadow_casters: String,
    /// How far smaller things cast shadows (#3053): `normal`, `far` or `farthest`.
    pub shadow_distance: String,
    /// Dead zone round the centre of a set-up game controller's axes (0..0.3).
    pub ctrl_deadzone: f32,
    /// The axes that have a dead zone of their own instead of it, `throttle=0.12;brake=0.08`
    /// (#1344); those not named here take `ctrl_deadzone`.
    pub ctrl_deadzone_axes: String,
    /// Use a gamepad's right stick for automatic camera movement.
    pub right_stick_look: bool,
    pub ctrl_background: bool,
    /// How long (ms) a gamepad stick's steering takes to settle where the stick points
    /// (0..300; 0 = the stick as it reads).
    pub pad_steer_smooth: f32,
    /// A gamepad stick steers as a wheel's axis: the wheel where the stick points, as far
    /// at any speed - for the cheap wheels the system calls an Xbox controller (#1653).
    pub pad_steer_linear: bool,
    /// Seconds a gamepad stick takes to turn the wheel from the middle to the full lock
    /// (0.8..5): the wheel followed the stick in 1.2 s, which is quick for twelve tonnes.
    pub pad_steer_speed: f32,
    /// The dead zone round a gamepad stick's centre (0..0.4).
    pub pad_deadzone: f32,
    /// The gamepad family the buttons are named for: `auto`, `xbox`, `ps4` or `ps5`.
    pub pad_type: String,
    /// A gamepad nobody set up buttons for drives the cabin with its default buttons
    /// (`gamepad_profile`).
    pub pad_buttons: bool,
    /// With a wheel steering, Left/Right switch the interior cameras as without one (as in
    /// Omsi.exe, whose view_interiorcam keys, 0x706a3c, ask for no controller), instead of
    /// turning the head (a glance), #1345; off by default.
    pub arrows_switch_cams: bool, pub arrow_look_stays: bool,
    /// Game controllers switched off, by name (`|` between them).
    pub ctrl_off: String,
    /// Keyboard steering at OMSI's steady pace (`KeyboardAxes::linear`).
    pub steering_linear: bool,
    /// The wheel stays where the keys left it (`KeyboardAxes::old_steering`).
    pub old_steering: bool,
    /// OMSI's `[redSteerSpd]`: the steering keys slower at speed (`KeyboardAxes::red_steer_spd`).
    pub red_steer_spd: bool,
    /// The materials' reflection maps (`RenderOptions::reflections`).
    pub reflections: f32,
    /// Enhanced: direct road and ground sunlight glare (0..2, 1 = original).
    pub road_glare: f32,
    /// Vanilla / Vanilla+: other vehicles' white headlamp sprites and classic beams (0..2).
    pub traffic_headlights: f32,
    /// How bright an LED panel's dots burn (`Lighting::led_glow`): 0 (off) .. 15, 16 levels.
    pub led_glow: u8,
    /// How much of the mip chain an LED panel is held at (`Lighting::led_mips`): its own
    /// picture and its `\S:n` mask are sampled at the level their screen footprint asks
    /// for, never coarser than this. 0 point-samples them (the sharpest dots, and the
    /// worst shimmer); 1.3 (the default) leaves a matrix's dots a couple of pixels across
    /// when the panel is small; 4 is near the calm of the full chain.
    pub led_mips: f32,
    /// Enhanced: strength of the glow around surfaces lit by a night map (0 .. 4, 0 = off).
    /// The effect is drawn for the window's own view only: mirrors, photos, off-screen
    /// pictures and headset eyes keep their original look.
    pub nightmap_glow: f32,
    /// Enhanced graphics: how much brighter the night is shown, in exposure steps (0 .. 3).
    pub night_brightness: f32,
    /// How bright the world's light is in every graphics mode, whatever the weather or the
    /// map: a multiplier of the daylight and the ambient light (0 .. 1.5, 1 = original).
    pub brightness: f32,
    /// Enhanced post-processing controls; tone_mapping 0 follows the environment/default.
    pub colour_grade: f32,
    pub colour_saturation: f32,
    pub colour_contrast: f32,
    pub tone_mapping: f32,
    /// Driving motion blur: the world streaks away from the view centre with the player's
    /// speed. Off by default; the HUD is always drawn sharp over it.
    pub driving_motion_blur: bool,
    /// How strong the driving motion blur is at full speed (0 .. 1).
    pub driving_motion_blur_intensity: f32,
    /// Mouse steering: how far the wheel turns for the same hand movement (1 = OMSI's: the
    /// window's width is the full lock).
    pub mouse_sens: f32,
    pub mouse_pedal_strength: f32,
    /// The graphics interface: `auto` (Vulkan, else DirectX 12, else OpenGL), `vulkan`,
    /// `dx12`, `gl` or `angle` (OpenGL ES on ANGLE over DirectX 11, Windows; see
    /// `startup::backend_order`).
    pub graphics_api: String,
    /// Default motor polarity for wheels without a saved per-device direction.
    pub ff_invert: bool,
    /// Force feedback and rumble at all (off: the controller neither pushes nor shakes).
    pub ff_enabled: bool,
    /// The constant trembling of the tarmac under the wheels (0 = none .. 4 = strong).
    pub ff_road_vib: f32,
    /// Separate strength for wheel impacts and potholes (0 = none .. 4 = strong).
    pub ff_impact_vib: f32,
    /// The engine's buzz in the wheel, whatever gear the bus is in (0 = none .. 4 =
    /// strong).
    pub ff_engine_vib: f32,
    /// How long (s) a jolt's or a script's vibration eases away once it stops (0: it stops
    /// where it stands; 1.5 = a long easing-off).
    pub ff_fade: f32,
    /// OMSI's held brake on the keyboard (see `KeyboardAxes::pedal_hold`); `brake_hold` in
    /// the file - the old `pedal_hold` (off unless set, and holding the throttle as well)
    /// is left behind.
    pub brake_hold: bool,
    /// Mouse steering as it was left last time (O or the menu switches it; the game
    /// starts with it as the player had it).
    pub mouse_steering: bool,
    /// A right click ends the mouse steering, as in Omsi.exe (0x6f44aa: the right button
    /// held while the mouse steers fires `toggel_mouse_ctrl`). Off by default: looking
    /// round with the right button dragged switched it off every time.
    pub mouse_right_off: bool,
    /// The mouse steering's wheel and pedals ease after the cursor (~60 ms); off, they follow
    /// it at once, as in Omsi.exe (#1092).
    pub mouse_smooth: bool,
    /// The cursor is caught while the mouse steers, so the wheel reaches its full lock at any
    /// speed (0.2.17). Off: the system's crosshair cursor stays free and shows where the mouse
    /// steers without the frame's delay, and the window's edges are the lock, as in OMSI
    /// (#1948).
    pub mouse_hold: bool,
    /// The mouse steering works the pedals too (up the throttle, down the brake), as in
    /// Omsi.exe; off, it only steers and the pedals stay on the keys or a controller (#1704).
    pub mouse_pedals: bool,
    /// How fast the throttle and brake keys push their pedals, against OMSI's (1), #1371.
    pub key_pedal_speed: f32,
    /// How fast the view turns for the mouse's way while looking round (1 = Omsi.exe's
    /// field of view / 78.75 degrees per pixel in the views of the bus; #859).
    pub look_sens: f32,
    /// How long the view takes to come round to where the mouse (or the stick, or the
    /// arrow keys) turned it (milliseconds; 0 = off, the view goes there at once, as it
    /// always did). A little of this takes the edge off a mouse that reports in jumps and
    /// off a hand that shakes: the view glides to the angle instead of jumping to it.
    pub look_smoothing_ms: f32,
    /// The bus's script may cancel the indicator after a turn (#451: off, an indicator set
    /// stays on until the player turns it off).
    pub blinker_cancel: bool,
    /// The steering wheel's own rotation, lock to lock (degrees; a G29 turns 900).
    pub wheel_range: f32,
    /// How far the wheel is turned, lock to lock, for the bus's full lock (degrees); 0 = the
    /// whole of the wheel's rotation, as OMSI; `WHEEL_LOCK_BUS` = as far as the cab's wheel.
    pub wheel_lock: f32,
    /// How far the steering wheel in the cab turns, lock to lock (degrees, 180..=1800; 0 = as
    /// the bus's model.cfg turns it - the SD200 1450 x its lock, about 2200°). Set to the
    /// player's own wheel's rotation, the one in the cab turns alike (only the player's bus;
    /// see `VehicleInstance::set_cab_wheel_rotation`).
    pub cab_wheel_rotation: u32, /** The cab wheel shaken with the road and the scripts, as a force feedback wheel is, for the eye (#3555): 0 off, 1 as designed, up to 2. */ pub cab_wheel_shake: f32,
    /// Field of view of the views from the bus (degrees; 0 = the bus's own cameras).
    pub fov: f32,
    /// The outside camera is pulled in in front of what stands between it and the bus
    /// (off: it goes through everything, as in OMSI).
    pub camera_collision: bool,
    /// The driver's view turns a little into the steering (off: it stays fixed to the bus,
    /// as in OMSI, which has no such thing).
    pub steer_look: bool,
    /// Maximum automatic driver's-view yaw at full steering lock (degrees).
    pub steer_look_angle: f32,
    /// Steering-view smoothing time constant (seconds).
    pub steer_look_response: f32,
    /// How much the view sways on its own when nothing is done to it: a head at rest breathes
    /// and shifts its weight, and most of that is seen while the bus waits at a stop. 0 is not
    /// at all (as OMSI, and the default); 1 is the whole of the sway `head_idle` makes.
    pub head_idle: f32,
    /// How fast that sway moves, against the pace it is designed at (1: as designed; below 1
    /// slower, above it quicker).
    pub head_idle_pace: f32,
    /// How strongly the analog throttle and brake pedals act: the response curve's
    /// strength (1 = linear, below 1 softer at the start, above 1 stronger).
    pub pedal_throttle: f32,
    pub pedal_brake: f32,
    /// The driver's eye moved from the bus's own camera (m, bus frame: right, forward, up).
    pub seat: [f32; 3],
    /// The driver's default head pitch (degrees; positive looks up).
    pub seat_pitch_deg: f32,
    /// Head tracking through opentrack's UDP output (TrackIR, webcams, phones), and its port.
    pub head_tracking: bool,
    pub head_tracking_port: u16,
    /// Axes of the tracker turned the other way (`yaw,pitch,roll`): trackers disagree.
    pub head_tracking_invert: String,
    /// Head-tracking rotation sensitivity for yaw, pitch and roll.
    pub head_tracking_yaw_sens: f32,
    pub head_tracking_pitch_sens: f32,
    pub head_tracking_roll_sens: f32,
    /// Head-tracking translation sensitivity for X/Y/Z (percentage, 100 = 1:1).
    pub head_tracking_x_sens: f32,
    pub head_tracking_y_sens: f32,
    pub head_tracking_z_sens: f32,
    /// Explicit per-axis inversion for native TrackIR/head tracking rotation.
    pub head_tracking_invert_yaw: bool,
    pub head_tracking_invert_pitch: bool,
    pub head_tracking_invert_roll: bool,
    /// Explicit per-axis inversion for native TrackIR/head tracking translation.
    pub head_tracking_invert_x: bool,
    pub head_tracking_invert_y: bool,
    pub head_tracking_invert_z: bool,
    /// Where the head's pose comes from: "auto", "opentrack" or "tobii" (`crate::tobii`), and
    /// for a Tobii eye tracker whether a look at the screen's edges turns the view further.
    pub head_tracking_source: String,
    pub tobii_edges: bool,
    /// A Tobii tracker's pose steadied (0..1) and the dead zone round where the view is
    /// (degrees of the head), `crate::head_filter`.
    pub head_tracking_smoothing: f32,
    pub head_tracking_dead_zone: f32,
    /// Discord's "Playing" status (Rich Presence) and the Discord application it shows as.
    pub discord_status: bool,
    pub discord_app_id: String,
    pub discord_show: crate::discord::Show,
    /// Voice chat in multiplayer (`voice`): off until switched on, and then the microphone is
    /// opened only while a talk key is held (`voice_mode` `ptt`) or, in the open mode, always.
    pub voice_enabled: bool,
    /// `ptt` (talk keys) or `open` (what is loud enough is sent to the players nearby).
    pub voice_mode: String,
    /// Microphone gain (multiplier), the open microphone's threshold (dB full scale) and the
    /// microphone to use (empty: the system's).
    pub voice_mic_gain: f32,
    pub voice_threshold_db: f32,
    pub voice_input_device: String,
    /// Loudness of everybody's voice chat, and of the nearby and the radio channel alone.
    pub voice_volume: f32,
    pub voice_volume_nearby: f32,
    pub voice_volume_radio: f32,
    /// How far a player is heard on the nearby channel (m) in a session this game hosts.
    pub voice_range: f32,
    /// The list of who is talking on the screen.
    pub voice_talker_list: bool,
    /// Every other player's voice chat off (the players' list mutes one at a time).
    pub voice_all_off: bool,
    pub remote_cockpit: bool,
    pub remote_cockpit_port: u16,
    pub stream_overlay: bool,
    pub stream_overlay_port: u16,
    /// The game has told this player about the overlay (or they have used it).
    pub stream_overlay_offered: bool,
    /// A session hosted tells nobody this computer's address: the others join with a short
    /// code, through the tunnel.
    pub streamer_mode: bool,
}

#[rustfmt::skip]
impl Settings {
    pub(crate) fn tells(&self, topic: omsi_hud::notes::Topic) -> bool {
        self.notes && self.note_topics[topic as usize]
    }
}

impl Default for Settings {
    fn default() -> Self {
        // a phone's graphics chip and battery: 2x MSAA (cheap on a tiled GPU), no
        // ambient occlusion, a smaller shadow map and mirrors redrawn less often, a shorter view,
        // no procedural ground grain
        if crate::platform::MOBILE {
            Self::phone()
        } else {
            Self::desktop()
        }
    }
}

/// The 16:9 area an opt-in `hud_safe_area` keeps. A wider window gives the 3D view more to show
/// (its projection keeps the window's own aspect); without the option the HUD stays edge to
/// edge, as OMSI 2 draws it.
const HUD_ASPECT: f32 = 16.0 / 9.0;

#[rustfmt::skip]
impl Settings {
    pub fn is_light_theme(&self) -> bool {
        self.ui_theme == "light"
    }
    pub(crate) fn phone() -> Self {
        Self { ai_cyclists: false, audio_headphones: "off".into(), audio_acoustics: false, msaa: 2, anisotropy: 4, ssao: false, shadow_size: 1024, mirror_size: 128, max_fps: 60, max_obj_dist: 900.0, pax_density: 0.7, navigator_corner: "top-center".into(), mirror_refresh: "eco".into(), detail_textures: false, sim_thread: false, min_fps: 0, ..Self::desktop() }
    }
    /// The defaults of a computer.
    fn desktop() -> Self {
        Self { ai_greet_flash: false, cash_till: false, audio_headphones: "auto".into(), audio_acoustics: true, lan_player_teleport: false, pax_stand_near_stop: false, announce_universal: false, vol_passengers: 1.0, vol_wet_road: 1.0, notes_change: true, note_topics: [true; omsi_hud::notes::KEYS.len()], ai_greet: false, ai_varied_days: false, object_complexity: omsi_scene::complexity::ALL, extra_bus: false, pax_belongings: true, force_minimum_loading: false, driver_character: String::new(), msaa: 2, anisotropy: 8, ssao: true, ssao_cheap: false, auto_lighten: true, shadows: true, shadow_size: 2048, shadow_blobs: true, lamp_shadows: true, navigator: true, ui_opacity: 0.85, ui_theme: "dark".into(), colour_vision: "off".into(), notes: true, notes_driving: true, notes_script: true, notes_trip: true, notes_tickets: true, ui_scale: 1.0, pause_quick_actions: "default".into(), ui_theme_pack: String::new(), ui_scale_window: true, navigator_corner: "bottom-left".into(), boarding: "auto".into(), rear_door_boarding: false, passenger_animation: "original".into(), passenger_hailing: false, passenger_hailing_requests: false, passenger_mass: true, passenger_weight_kg: passenger_mass::DEFAULT_WEIGHT_KG, passenger_weight_fixed: false, passenger_weight_spread: 0.0, passenger_full_bus_reaction: false, pax_short_rides_stand: false, passenger_connections: false, passenger_transfer_percent: 20.0, units: "metric".into(), time_format: "24h".into(), photo_mode: "simple".into(), character_models: "original".into(), standing_chance: 0.05, ambient: true, vol_ambient: 0.8, radio_fx: Default::default(), detail_textures: true, exact_fare: false, pax_bad_driving: true, pax_need_sign: false, pax_make_way: false, pax_ask_early: false, pax_ride_back: false, pax_entry_doors: "as_bus".into(), ibis_auto_stop: false, pax_no_ticket: false, pax_late_tolerance_min: 5.0, pax_free_drive: "auto".into(), pax_board_when_stopped: false, pax_board_at_standstill: false, pax_stop_numbers_exact: false, auto_announce: false, announce_arrival: true, announce_departure: true, announce_approach: false, announce_approach_m: 120.0, enhanced: false, graphics: "vanilla_plus".into(), triple: Default::default(), triple_span: true, triple_hud_center: true, vr: false, vr_scale: 0.65, vr_head_smoothing_ms: 0.0, vr_mirror_rate: 16.0, vr_desktop_mirror: true, fullscreen: false, vsync: true, volume: 0.6, drive_keys: "simple".into(), touch_door_mode: "standard".into(), touch_camera_mode: "both".into(), touch_camera_return: true, touch_steer_calm: true, touch_hide_with_pad: true, touch_hud: Default::default(), touch_pedal_length: 1.0, touch_pedal_deadzone: 0.15, post_aa: "fxaa".into(), render_scale: 0.0, upscaler: "default".into(), upscale_quality: "quality".into(), frame_generation: "off".into(), fsr_quality: "quality".into(), fsr_sharpness: 0.8, dlss_sharpness: omsi_render::DLSS_SHARPEN, language: "ENG".into(), pax_voices: "all".into(), nav_dynamic_arrows: false, nav_map_arrows: false, nav_ai: true, nav_ai_cars: true, nav_surface: true, nav_light: false, nav_3d: true, nav_classic_2d: false, nav_badge: false, nav_widget: true, milezero: false, milezero_volume: 0.8, nav_size: 1.0, get_up: false, trip_summary: true, live_timetable_prediction: false, live_prediction_max_speed_kmh: 80.0, full_tank: true, sim_thread: true, texture_compression: true, gpu_texture_compression: true, video_memory: 0, texture_vram_saver: false, auto_clutch: true, momentary_gears: false, auto_shift: false, min_obj_size: 0.013, max_obj_dist: -1.0, max_fps: 0, min_fps: 30, chat: true, chat_size: 1.0, tooltips: true, name_tags: true, player_collisions: false, show_fps: false, bench_log: false, perf_overlay: "off".into(), clouds: true, cloud_quality: "high".into(), street_light: "off".into(), ray_tracing_on: false, rt_gi: false, light_shadows: "off".into(), cloud_shadows: false, light_glow: false, rain_quality: "high".into(), vehicle_smoke: "all".into(), autosave: "5".into(), puddles: "high".into(), rain_lights: true, volumetric_fog: true, windy_trees: true, moving_tree_shadows: false, stars_twinkle: true, detailed_trees: true, sun_glow: true, enhanced_sky: false, road_snow: false, procedural_dirt: true, pax_density: 1.0, vol_ai: 1.0, vol_scenery: 1.0, vol_traction: 1.0, vol_announce: 1.0, vol_own_bus: 1.0, vol_radio: 1.0, mirror_size: 256, mirror_hud: 0, mirror_hud_every_frame: false, mirror_hud_blinkers: false, mirror_refresh: "full".into(), mirror_quality: "standard".into(), mirror_shadows: false, mirror_particles: false, doppler: true, audio_surround: false, sound_maxcount: 200, driver: true, maintenance: 0, ai_unsched_factor: 1.0, ai_reaction: 1.0, ai_max_scheduled: 0, ai_max_parked: 0, ai_max_humans: 200, parked_buses_drawn: -1, ai_wait_timed_stops_only: false, ai_drive_through_parked: false, collision_vehicles: true, collision_objects: true, collision_pedestrians: true, realistic_damage: true, head_movement: true, driverview_smooth: true, hands_in_cab: false, driver_like_omsi: false, alt_view: true, precision_zoom: false, zoom_hold_amount: 0.5, zoom_hold_latch: false, flashlight_cursor: false, others_detail: false, time_speed: 1.0, time_sync: false, metar_sync: false, metar_sun_sync: false, metar_station: String::new(), machine_translation: false, shadow_casters: "all".into(), shadow_distance: "normal".into(), ctrl_deadzone: 0.0, ctrl_deadzone_axes: String::new(), right_stick_look: true, ctrl_background: false, pad_steer_smooth: 120.0, pad_steer_linear: false, pad_steer_speed: 2.0, pad_deadzone: 0.08, pad_type: "auto".into(), pad_buttons: true, arrows_switch_cams: false, arrow_look_stays: true, ctrl_off: String::new(), steering_linear: false, old_steering: false, red_steer_spd: false, reflections: 1.0, road_glare: 1.0, traffic_headlights: 1.0, led_glow: 6, led_mips: 1.3, night_brightness: 0.0, brightness: 1.0, colour_grade: 1.0, colour_saturation: 1.0, colour_contrast: 1.0, tone_mapping: 0.0, mouse_sens: 1.0, mouse_pedal_strength: 1.0, graphics_api: "auto".into(), ff_invert: false, ff_enabled: true, ff_road_vib: 1.0, ff_impact_vib: 1.0, ff_engine_vib: 1.0, ff_fade: 0.28, brake_hold: true, mouse_steering: false, mouse_right_off: false, mouse_smooth: true, mouse_hold: true, mouse_pedals: true, key_pedal_speed: 1.0, look_sens: 1.0, look_smoothing_ms: 0.0, blinker_cancel: true, wheel_range: 900.0, wheel_lock: 0.0, cab_wheel_rotation: 0, fov: 0.0, camera_collision: true, steer_look: false, steer_look_angle: 30.0, steer_look_response: 0.25, head_idle: 0.0, head_idle_pace: 1.0, pedal_throttle: 1.0, pedal_brake: 1.0, seat: [0.0; 3], seat_pitch_deg: 0.0, head_tracking: false, head_tracking_port: 4242, head_tracking_invert: String::new(), head_tracking_yaw_sens: 100.0, head_tracking_pitch_sens: 100.0, head_tracking_roll_sens: 100.0, head_tracking_x_sens: 100.0, head_tracking_y_sens: 100.0, head_tracking_z_sens: 100.0, head_tracking_invert_yaw: false, head_tracking_invert_pitch: false, head_tracking_invert_roll: false, head_tracking_invert_x: false, head_tracking_invert_y: false, head_tracking_invert_z: false, head_tracking_source: "auto".into(), tobii_edges: false, head_tracking_smoothing: 0.5, head_tracking_dead_zone: 0.1, discord_status: true, discord_app_id: String::new(), discord_show: Default::default(), voice_enabled: false, voice_mode: "ptt".into(), voice_mic_gain: 1.0, voice_threshold_db: -45.0, voice_input_device: String::new(), voice_volume: 1.0, voice_volume_nearby: 1.0, voice_volume_radio: 1.0, voice_range: 75.0, voice_talker_list: true, voice_all_off: false, info_bar: false, hud_look: Default::default(), hud_sizes: [1.0; 3], remote_cockpit: false, remote_cockpit_port: 8642, stream_overlay: false, stream_overlay_port: 8643, stream_overlay_offered: false, streamer_mode: false, software_cursor: false, driving_motion_blur: false, driving_motion_blur_intensity: 0.5, ws_host_1: String::new(), ws_host_2: String::new(), ws_host_3: String::new(), shortcuts: Default::default(), ground_bump: false, nightmap_glow: 0.0, hud_safe_area: false, window_frost: false, ai_honk_factor: 1.0, notes_tickets_right: false, fullscreen_resolution: None, touch_on_foot_hud: false, tyre_dust: false, cab_wheel_shake: 0.0, nav_ai_all: true, pax_stamp_reject_percent: 0.0, ai_never_wait_early: false, ai_queue_styles: false, ai_overtake_buses: false, body_in_cab: false, ai_double_parking: 0.0, light_mode: "auto".into(), light_auto_found: false, ai_recklessness: 0.0, damage_lamps: true, damage_steering: true, damage_engine: true, pax_payment: "pack".into() }
        Self { ai_greet_flash: false, ai_cyclists: true, cash_till: false, audio_headphones: "auto".into(), audio_acoustics: true, lan_player_teleport: false, pax_stand_near_stop: false, announce_universal: false, vol_passengers: 1.0, vol_wet_road: 1.0, notes_change: true, note_topics: [true; omsi_hud::notes::KEYS.len()], ai_greet: false, ai_varied_days: false, object_complexity: omsi_scene::complexity::ALL, extra_bus: false, pax_belongings: true, force_minimum_loading: false, driver_character: String::new(), msaa: 2, anisotropy: 8, ssao: true, ssao_cheap: false, auto_lighten: true, shadows: true, shadow_size: 2048, shadow_blobs: true, lamp_shadows: true, navigator: true, ui_opacity: 0.85, ui_theme: "dark".into(), notes: true, notes_driving: true, notes_script: true, notes_trip: true, notes_tickets: true, ui_scale: 1.0, pause_quick_actions: "default".into(), ui_theme_pack: String::new(), ui_scale_window: true, navigator_corner: "bottom-left".into(), boarding: "auto".into(), rear_door_boarding: false, passenger_animation: "original".into(), passenger_hailing: false, passenger_hailing_requests: false, passenger_mass: true, passenger_weight_kg: passenger_mass::DEFAULT_WEIGHT_KG, passenger_weight_fixed: false, passenger_weight_spread: 0.0, passenger_full_bus_reaction: false, pax_short_rides_stand: false, passenger_connections: false, passenger_transfer_percent: 20.0, units: "metric".into(), time_format: "24h".into(), photo_mode: "simple".into(), character_models: "original".into(), standing_chance: 0.05, ambient: true, vol_ambient: 0.8, radio_fx: Default::default(), detail_textures: true, exact_fare: false, pax_bad_driving: true, pax_need_sign: false, pax_make_way: false, pax_sway: false, pax_ask_early: false, pax_ride_back: false, pax_entry_doors: "as_bus".into(), ibis_auto_stop: false, pax_no_ticket: false, pax_late_tolerance_min: 5.0, pax_free_drive: "auto".into(), pax_board_when_stopped: false, pax_board_at_standstill: false, pax_stop_numbers_exact: false, auto_announce: false, announce_arrival: true, announce_departure: true, announce_approach: false, announce_approach_m: 120.0, enhanced: false, graphics: "vanilla_plus".into(), triple: Default::default(), triple_span: true, triple_hud_center: true, vr: false, vr_scale: 0.65, vr_head_smoothing_ms: 0.0, vr_mirror_rate: 16.0, vr_desktop_mirror: true, fullscreen: false, vsync: true, volume: 0.6, drive_keys: "simple".into(), touch_door_mode: "standard".into(), touch_camera_mode: "both".into(), touch_camera_return: true, touch_steer_calm: true, touch_hide_with_pad: true, touch_hud: Default::default(), touch_pedal_length: 1.0, touch_pedal_deadzone: 0.15, post_aa: "fxaa".into(), render_scale: 0.0, upscaler: "default".into(), upscale_quality: "quality".into(), frame_generation: "off".into(), fsr_quality: "quality".into(), fsr_sharpness: 0.8, dlss_sharpness: omsi_render::DLSS_SHARPEN, language: "ENG".into(), pax_voices: "all".into(), nav_dynamic_arrows: false, nav_map_arrows: false, nav_ai: true, nav_ai_cars: true, nav_surface: true, nav_light: false, nav_3d: true, nav_classic_2d: false, nav_badge: false, nav_widget: true, milezero: false, milezero_volume: 0.8, nav_size: 1.0, get_up: false, trip_summary: true, live_timetable_prediction: false, live_prediction_max_speed_kmh: 80.0, full_tank: true, sim_thread: true, texture_compression: true, gpu_texture_compression: true, video_memory: 0, texture_vram_saver: false, auto_clutch: true, momentary_gears: false, auto_shift: false, min_obj_size: 0.013, max_obj_dist: -1.0, max_fps: 0, min_fps: 30, chat: true, chat_size: 1.0, tooltips: true, name_tags: true, player_collisions: false, show_fps: false, bench_log: false, perf_overlay: "off".into(), clouds: true, cloud_quality: "high".into(), street_light: "off".into(), ray_tracing_on: false, rt_gi: false, light_shadows: "off".into(), cloud_shadows: false, light_glow: false, rain_quality: "high".into(), vehicle_smoke: "all".into(), autosave: "5".into(), puddles: "high".into(), rain_lights: true, volumetric_fog: true, windy_trees: true, moving_tree_shadows: false, stars_twinkle: true, detailed_trees: true, sun_glow: true, enhanced_sky: false, road_snow: false, procedural_dirt: true, pax_density: 1.0, vol_ai: 1.0, vol_scenery: 1.0, vol_traction: 1.0, vol_announce: 1.0, vol_own_bus: 1.0, vol_radio: 1.0, mirror_size: 256, mirror_hud: 0, mirror_hud_every_frame: false, mirror_hud_blinkers: false, mirror_refresh: "full".into(), mirror_quality: "standard".into(), mirror_shadows: false, mirror_particles: false, doppler: true, audio_surround: false, sound_maxcount: 200, driver: true, maintenance: 0, ai_unsched_factor: 1.0, ai_reaction: 1.0, ai_max_scheduled: 0, ai_max_parked: 0, ai_max_humans: 200, parked_buses_drawn: -1, ai_wait_timed_stops_only: false, ai_drive_through_parked: false, collision_vehicles: true, collision_objects: true, collision_pedestrians: true, realistic_damage: true, head_movement: true, driverview_smooth: true, hands_in_cab: false, driver_like_omsi: false, alt_view: true, precision_zoom: false, zoom_hold_amount: 0.5, zoom_hold_latch: false, flashlight_cursor: false, others_detail: false, time_speed: 1.0, time_sync: false, metar_sync: false, metar_sun_sync: false, metar_station: String::new(), machine_translation: false, shadow_casters: "all".into(), shadow_distance: "normal".into(), ctrl_deadzone: 0.0, ctrl_deadzone_axes: String::new(), right_stick_look: true, ctrl_background: false, pad_steer_smooth: 120.0, pad_steer_linear: false, pad_steer_speed: 2.0, pad_deadzone: 0.08, pad_type: "auto".into(), pad_buttons: true, arrows_switch_cams: false, arrow_look_stays: true, ctrl_off: String::new(), steering_linear: false, old_steering: false, red_steer_spd: false, reflections: 1.0, road_glare: 1.0, traffic_headlights: 1.0, led_glow: 6, led_mips: 1.3, night_brightness: 0.0, brightness: 1.0, colour_grade: 1.0, colour_saturation: 1.0, colour_contrast: 1.0, tone_mapping: 0.0, mouse_sens: 1.0, mouse_pedal_strength: 1.0, graphics_api: "auto".into(), ff_invert: false, ff_enabled: true, ff_road_vib: 1.0, ff_impact_vib: 1.0, ff_engine_vib: 1.0, ff_fade: 0.28, brake_hold: true, mouse_steering: false, mouse_right_off: false, mouse_smooth: true, mouse_hold: true, mouse_pedals: true, key_pedal_speed: 1.0, look_sens: 1.0, look_smoothing_ms: 0.0, blinker_cancel: true, wheel_range: 900.0, wheel_lock: 0.0, cab_wheel_rotation: 0, fov: 0.0, camera_collision: true, steer_look: false, steer_look_angle: 30.0, steer_look_response: 0.25, head_idle: 0.0, head_idle_pace: 1.0, pedal_throttle: 1.0, pedal_brake: 1.0, seat: [0.0; 3], seat_pitch_deg: 0.0, head_tracking: false, head_tracking_port: 4242, head_tracking_invert: String::new(), head_tracking_yaw_sens: 100.0, head_tracking_pitch_sens: 100.0, head_tracking_roll_sens: 100.0, head_tracking_x_sens: 100.0, head_tracking_y_sens: 100.0, head_tracking_z_sens: 100.0, head_tracking_invert_yaw: false, head_tracking_invert_pitch: false, head_tracking_invert_roll: false, head_tracking_invert_x: false, head_tracking_invert_y: false, head_tracking_invert_z: false, head_tracking_source: "auto".into(), tobii_edges: false, head_tracking_smoothing: 0.5, head_tracking_dead_zone: 0.1, discord_status: true, discord_app_id: String::new(), discord_show: Default::default(), voice_enabled: false, voice_mode: "ptt".into(), voice_mic_gain: 1.0, voice_threshold_db: -45.0, voice_input_device: String::new(), voice_volume: 1.0, voice_volume_nearby: 1.0, voice_volume_radio: 1.0, voice_range: 75.0, voice_talker_list: true, voice_all_off: false, info_bar: false, hud_look: Default::default(), hud_sizes: [1.0; 3], remote_cockpit: false, remote_cockpit_port: 8642, stream_overlay: false, stream_overlay_port: 8643, stream_overlay_offered: false, streamer_mode: false, software_cursor: false, driving_motion_blur: false, driving_motion_blur_intensity: 0.5, ws_host_1: String::new(), ws_host_2: String::new(), ws_host_3: String::new(), shortcuts: Default::default(), ground_bump: false, nightmap_glow: 0.0, hud_safe_area: false, window_frost: false, ai_honk_factor: 1.0, notes_tickets_right: false, fullscreen_resolution: None, touch_on_foot_hud: false, tyre_dust: false, cab_wheel_shake: 0.0, nav_ai_all: true, pax_stamp_reject_percent: 0.0, ai_never_wait_early: false, ai_queue_styles: false, ai_overtake_buses: false, body_in_cab: false, ai_double_parking: 0.0, light_mode: "auto".into(), light_auto_found: false, ai_recklessness: 0.0, damage_lamps: true, damage_steering: true, damage_engine: true, pax_payment: "pack".into() }
    }
}

#[rustfmt::skip]
impl Settings {
    pub fn perf_overlay_on(&self) -> bool {
        self.perf_overlay != "off"
    }

    pub(crate) fn route_arrows_shown(&self) -> bool {
        self.nav_dynamic_arrows || self.nav_map_arrows
    }

    /// The launcher setting, with the old environment switch kept for existing VR runs.
    pub fn vr_requested(&self) -> bool {
        cfg!(windows) && (self.vr || omsi_cfg::flags::OMSI_OPENXR.is_set())
    }

    /// `~/.openomsi/settings.cfg` (or `%USERPROFILE%` on Windows).
    pub fn path() -> Option<PathBuf> {
        Some(omsi_cfg::folders::user_dir()?.join("settings.cfg"))
    }

    /// The window's size in pixels the settings ask for (`resolution=WxH`, #904); None:
    /// automatic (fitted to the screen, the whole of it under gamescope).
    pub fn resolution() -> Option<(u32, u32)> {
        let text = std::fs::read_to_string(Self::path()?).ok()?;
        resolution_of(&text)
    }

    pub fn load() -> Settings {
        let Some(p) = Self::path() else { return Settings::default() };
        let mut text = std::fs::read_to_string(&p).unwrap_or_default();
        // OMSI_GRAPHICS=vanilla|vanilla_plus|enhanced: another renderer for one run
        if let Some(g) = omsi_cfg::flags::OMSI_GRAPHICS.var() {
            text.push_str(&format!("\ngraphics={g}\n"));
        }
        // The settings made of the text read last, while the file says just the same: a
        // start asked for them some twenty times, and each time parsed the file anew.
        // (Compared by its text, not its time of change: a menu's change saved and read
        // back within the same second must not be missed.)
        static LAST: parking_lot::Mutex<Option<(PathBuf, String, Settings)>> = parking_lot::Mutex::new(None);
        if let Some((path, was, s)) = LAST.lock().as_ref() {
            if *path == p && *was == text {
                return s.clone();
            }
        }
        let mut s = Self::from_text(&text);
        // OMSI_SAFE_GPU=<n>: the game was started again after its graphics device was lost
        // (see `App::restart_after_device_loss`): lighter on the card each time
        if let Some(n) = omsi_cfg::flags::OMSI_SAFE_GPU.parse::<u32>().filter(|n| *n > 0) {
            s.apply_safe_gpu(n);
        }
        log::info!("settings from {}: msaa {} af {} ssao {} shadows {} ({}) navigator {} graphics {} post aa {} vsync {} render scale {} boarding {} min object size {} max object distance {} max fps {}", p.display(), s.msaa, s.anisotropy, s.ssao, s.shadows, s.shadow_size, s.navigator, s.graphics, s.post_aa, s.vsync, s.render_scale_text(), s.boarding, s.min_obj_size, s.object_distance(), s.max_fps);
        *LAST.lock() = Some((p, text, s.clone()));
        s
    }

    /// The player's random-traffic schedule, applied on top of each map's own curve.
    pub fn traffic_density_curve() -> Vec<(f32, f32)> {
        let text = Self::path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        Self::traffic_density_curve_from_text(&text)
    }

    fn traffic_density_curve_from_text(text: &str) -> Vec<(f32, f32)> {
        const KEYS: [&str; 5] = [
            "ai_traffic_00",
            "ai_traffic_06",
            "ai_traffic_09",
            "ai_traffic_15",
            "ai_traffic_18",
        ];
        const HOURS: [f32; 5] = [0.0, 6.0, 9.0, 15.0, 18.0];
        let mut values = [1.0; 5];
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if let Some(i) = KEYS.iter().position(|k| key.trim().eq_ignore_ascii_case(k)) {
                if let Some(value) = value
                    .trim()
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .ok()
                    .filter(|x| x.is_finite())
                {
                    values[i] = value.clamp(0.0, 300.0) / 100.0;
                }
            }
        }
        let mut curve: Vec<_> = HOURS.into_iter().zip(values).collect();
        curve.push((24.0, values[0]));
        curve
    }

    /// One of the Tobii head-tracking lines, the pause menu's shortcuts or the interface theme of the settings file (`from_text`).
    fn read_extra(&mut self, k: &str, v: &str) {
        match k {
            "head_tracking_source" => self.head_tracking_source = omsi_launcher_lib::head_tracking_source(v).to_string(),
            "pause_quick_actions" => self.pause_quick_actions = v.to_string(),
            "ui_theme_pack" => self.ui_theme_pack = crate::themes::setting(v),
            "tobii_edges" => self.tobii_edges = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            "zoom_hold_latch" => self.zoom_hold_latch = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            "zoom_hold_amount" => self.zoom_hold_amount = bounded_float(v, 0.15, 1.0, self.zoom_hold_amount),
            "flashlight_cursor" => self.flashlight_cursor = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            "others_detail" => self.others_detail = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            _ => {
                let x = omsi_launcher_lib::head_tracking_value(k, v.parse::<f64>().ok()) as f32;
                if k == "head_tracking_smoothing" { self.head_tracking_smoothing = x } else { self.head_tracking_dead_zone = x }
            }
        }
    }
    fn read_voice(&mut self, k: &str, v: &str) {
        match k {
            "voice_enabled" => self.voice_enabled = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            "voice_mode" => self.voice_mode = if v.trim().eq_ignore_ascii_case("open") { "open".into() } else { "ptt".into() },
            "voice_mic_gain" => self.voice_mic_gain = bounded_float(v, 0.0, 4.0, self.voice_mic_gain),
            "voice_threshold_db" => self.voice_threshold_db = bounded_float(v, -80.0, -10.0, self.voice_threshold_db),
            "voice_input_device" => self.voice_input_device = v.trim().to_string(),
            "voice_volume" => self.voice_volume = bounded_float(v, 0.0, 2.0, self.voice_volume),
            "voice_volume_nearby" => self.voice_volume_nearby = bounded_float(v, 0.0, 2.0, self.voice_volume_nearby),
            "voice_volume_radio" => self.voice_volume_radio = bounded_float(v, 0.0, 2.0, self.voice_volume_radio),
            "voice_range" => self.voice_range = bounded_float(v, 5.0, 1000.0, self.voice_range),
            "voice_talker_list" => self.voice_talker_list = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            "voice_all_off" => self.voice_all_off = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            _ => {}
        }
    }
    /// The upscaler's lines of settings.cfg (`from_text`): unknown values fall back to the
    /// standard upscaler, the Quality preset and 80 % sharpening.
    fn read_upscaler(&mut self, k: &str, v: &str) {
        match k {
            "upscaler" => self.upscaler = omsi_launcher_lib::upscaler_word(v).into(),
            "upscale_quality" => self.upscale_quality = omsi_render::TemporalQuality::parse(v).as_str().into(),
            "frame_generation" => self.frame_generation = omsi_cfg::upscaler_files::frame_generation_word(v).into(),
            "fsr_quality" => self.fsr_quality = match v.to_ascii_lowercase().as_str() {
                "ultra" => "ultra", "balanced" => "balanced", "performance" => "performance",
                "custom" => "custom", "auto" => "auto", _ => "quality",
            }.into(),
            "dlss_sharpness" => self.dlss_sharpness = bounded_float(v, 0.0, 1.0, omsi_render::DLSS_SHARPEN),
            _ => self.fsr_sharpness = bounded_float(v, 0.0, 1.0, 0.8),
        }
    }

    pub fn from_text(text: &str) -> Settings {
        Self::from_text_for_platform(text, cfg!(any(target_os = "android", target_os = "ios")))
    }

    fn from_text_for_platform(text: &str, mobile: bool) -> Settings {
        let mut s = Settings::default();
        let mut version = 0u32;
        let mut graphics: Option<String> = None;
        let mut theme = (false, None);
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with(';')) {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            let b = |v: &str| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes");
            match k.as_str() {
                "version" => version = v.parse().unwrap_or(0),
                "msaa" => s.msaa = v.parse().unwrap_or(s.msaa),
                "anisotropy" | "af" => s.anisotropy = v.parse().unwrap_or(s.anisotropy),
                "ssao" | "ambient_occlusion" => s.ssao = b(v), "ssao_cheap" => s.ssao_cheap = b(v),
                "shadows" => s.shadows = b(v),
                "shadow_size" => s.shadow_size = v.parse().unwrap_or(s.shadow_size),
                "shadow_blobs" | "lamp_shadows" => { let on = b(v); if k == "lamp_shadows" { s.lamp_shadows = on } else { s.shadow_blobs = on } }
                "navigator" => s.navigator = b(v),
                "ui_opacity" | "navigator_opacity" => s.ui_opacity = bounded_float(v, 0.2, 1.0, s.ui_opacity),
                "ui_theme" => { theme.0 = true; s.ui_theme = if v.eq_ignore_ascii_case("light") { "light" } else { "dark" }.into(); }
                "navigator_corner" => s.navigator_corner = v.to_ascii_lowercase(),
                "boarding" => s.boarding = v.to_ascii_lowercase(),
                "rear_door_boarding" => s.rear_door_boarding = b(v),
                "lan_player_teleport" => s.lan_player_teleport = b(v),
                "pax_stand_near_stop" => s.pax_stand_near_stop = b(v),
                "standing_chance" => s.standing_chance = v.trim_end_matches('%').parse::<f32>().ok().filter(|x| x.is_finite()).map(|x| (x / 100.0).clamp(0.0, 1.0)).unwrap_or(s.standing_chance),
                "photo_mode" => s.photo_mode = if v.eq_ignore_ascii_case("advanced") { "advanced" } else { "simple" }.into(),
                "passenger_connections" => s.passenger_connections = b(v),
                "passenger_transfer_percent" => s.passenger_transfer_percent = bounded_float(v, 0.0, 100.0, 20.0),
                "passenger_hailing" => s.passenger_hailing = b(v),
                "passenger_hailing_requests" => s.passenger_hailing_requests = b(v),
                k if s.read_passenger_mass(k, v) => {}
                "passenger_full_bus_reaction" => s.passenger_full_bus_reaction = b(v),
                "pax_short_rides_stand" => s.pax_short_rides_stand = b(v),
                "pax_belongings" => s.pax_belongings = b(v),
                "passenger_animation" => s.passenger_animation = if v.eq_ignore_ascii_case("enhanced") { "enhanced" } else { "original" }.into(),
                "character_models" => s.character_models = match v.to_ascii_lowercase().as_str() { "improved" => "improved", "mixed" => "mixed", _ => "original" }.into(),
                "driver_character" => s.driver_character = crate::driver::character::all().find(|c| c.0 == v.trim()).map(|c| c.0).unwrap_or_default(),
                "detail_textures" | "fractal" => s.detail_textures = b(v),
                "ground_bump" => s.ground_bump = b(v),
                "exact_fare" => s.exact_fare = b(v),
                "pax_bad_driving" => s.pax_bad_driving = b(v), "pax_need_sign" => s.pax_need_sign = b(v), "pax_make_way" => s.pax_make_way = b(v), "pax_ask_early" => s.pax_ask_early = b(v), "pax_sway" => s.pax_sway = b(v), "pax_payment" => s.pax_payment = omsi_sim::people::card_payment::Payment::from_word(v).map_or_else(|| "pack".into(), |_| v.trim().to_ascii_lowercase()), "cash_till" => s.cash_till = b(v), "pax_ride_back" => s.pax_ride_back = b(v),
                "pax_entry_doors" => s.pax_entry_doors = omsi_sim::people::entry_doors::EntryDoors::from_setting(v).writing().to_string(),
                "pax_no_ticket" => s.pax_no_ticket = b(v),
                "pax_stamp_reject_percent" => s.pax_stamp_reject_percent = bounded_float(v, 0.0, 10.0, 0.0),
                "ai_double_parking" => s.ai_double_parking = bounded_float(v, 0.0, 100.0, 0.0),
                "ai_recklessness" => s.ai_recklessness = bounded_float(v, 0.0, 100.0, 0.0),
                "pax_late_tolerance_min" => s.pax_late_tolerance_min = bounded_float(v, 0.0, 120.0, s.pax_late_tolerance_min),
                "pax_free_drive" => s.pax_free_drive = omsi_sim::people::free_drive::FreeDriveFill::from_setting(v).setting_name().to_string(),
                "pax_board_when_stopped" => s.pax_board_when_stopped = b(v), "pax_board_at_standstill" => s.pax_board_at_standstill = b(v),
                "pax_stop_numbers_exact" => s.pax_stop_numbers_exact = b(v),
                "auto_announce" => s.auto_announce = b(v),
                "announce_arrival" => s.announce_arrival = b(v),
                "announce_departure" => s.announce_departure = b(v),
                "announce_approach" => s.announce_approach = b(v), "announce_universal" => s.announce_universal = b(v),
                "announce_approach_m" => s.announce_approach_m = bounded_float(v, 0.0, 1000.0, 120.0),
                "enhanced" => s.enhanced = b(v),
                "graphics" | "renderer" => graphics = Some(graphics_mode(v).to_string()),
                "vr" => s.vr = b(v),
                "vr_scale" => s.vr_scale = bounded_float(v, 0.5, 1.0, s.vr_scale),
                "vr_head_smoothing_ms" => s.vr_head_smoothing_ms = bounded_float(v, 0.0, 30.0, s.vr_head_smoothing_ms),
                "vr_mirror_rate" => s.vr_mirror_rate = bounded_float(v, -1.0, 360.0, s.vr_mirror_rate),
                "vr_desktop_mirror" => s.vr_desktop_mirror = b(v),
                "triple_screen" => s.triple.enabled = b(v),
                "triple_span" => s.triple_span = b(v),
                "triple_hud_center" => s.triple_hud_center = b(v),
                "hud_safe_area" => s.hud_safe_area = b(v),
                "fullscreen" => s.fullscreen = b(v),
                "fullscreen_resolution" => s.fullscreen_resolution = resolution_value(v),
                "vsync" => s.vsync = b(v),
                "software_cursor" => s.software_cursor = b(v),
                "volume" => s.volume = v.parse().unwrap_or(s.volume),
                "upscaler" | "upscale_quality" | "frame_generation" | "fsr_quality" | "fsr_sharpness" | "dlss_sharpness" => s.read_upscaler(&k, v),
                // "auto", a fraction (0.75) or a percentage (75)
                "render_scale" => {
                    s.render_scale = if v.eq_ignore_ascii_case("auto") {
                        0.0
                    } else {
                        match v.trim_end_matches('%').parse::<f32>() {
                            Ok(x) if x > 2.0 => (x / 100.0).clamp(0.5, omsi_render::MAX_RENDER_SCALE),
                            Ok(x) if x > 0.0 => x.clamp(0.5, omsi_render::MAX_RENDER_SCALE),
                            Ok(_) => 0.0,
                            Err(_) => s.render_scale,
                        }
                    }
                }
                "language" | "lang" => s.language = crate::describe::language_code(v),
                "units" => s.units = crate::units::Units::from_setting(v).setting().into(), "colour_vision" => s.colour_vision = omsi_ui::vision::Vision::from_setting(v).setting().into(),
                "time_format" => s.time_format = crate::units::ClockFormat::from_setting(v).setting().into(),
                "pax_voices" => s.pax_voices = match v.to_ascii_lowercase().as_str() { "tickets" => "tickets".into(), "off" | "0" | "none" => "off".into(), _ => "all".into() },
                "nav_ai" => s.nav_ai = b(v), "nav_ai_cars" => s.nav_ai_cars = b(v), "nav_ai_all" => s.nav_ai_all = b(v), "nav_surface" => s.nav_surface = b(v), "nav_light" => { let light = b(v); s.nav_light = light; theme.1 = Some(light); }, "nav_3d" => s.nav_3d = b(v), "nav_classic_2d" => s.nav_classic_2d = b(v), "nav_badge" => s.nav_badge = b(v), "nav_widget" => s.nav_widget = b(v), "milezero" => s.milezero = b(v), "milezero_volume" => s.milezero_volume = bounded_float(v, 0.0, 1.0, s.milezero_volume), "nav_size" => s.nav_size = bounded_float(v, 0.6, 2.0, 1.0),
                "get_up" => s.get_up = b(v),
                "trip_summary" => s.trip_summary = b(v),
                "live_timetable_prediction" => s.live_timetable_prediction = b(v),
                "live_prediction_max_speed_kmh" => s.live_prediction_max_speed_kmh = bounded_float(v, 40.0, 160.0, 80.0),
                "sim_thread" => s.sim_thread = b(v),
                "full_tank" => s.full_tank = b(v),
                "texture_compression" => s.texture_compression = b(v),
                "gpu_texture_compression" => s.gpu_texture_compression = gpu_texture_compression(v),
                "auto_clutch" | "automatic_clutch" => s.auto_clutch = b(v),
                "momentary_gears" | "gear_buttons_hold" => s.momentary_gears = b(v),
                "auto_shift" => s.auto_shift = b(v),
                "min_obj_size" | "performance_minobjsize" => s.min_obj_size = v.parse::<f32>().map(|x| x.clamp(0.0, 0.2)).unwrap_or(s.min_obj_size),
                "object_complexity" | "maxcomplexity" => s.object_complexity = v.parse::<u8>().map(|x| x.min(omsi_scene::complexity::ALL)).unwrap_or(s.object_complexity),
                "max_obj_dist" | "performance_maxobjdist" => s.max_obj_dist = if v.eq_ignore_ascii_case("off") { 0.0 } else if v.eq_ignore_ascii_case("auto") { -1.0 } else { v.parse::<f32>().map(|x| x.max(0.0)).unwrap_or(s.max_obj_dist) },
                "max_fps" | "maxfps" => {
                    if let Ok(value) = v.parse::<f32>() {
                        let fps = value.max(0.0) as u32;
                        // Only the legacy PC setting gets the mobile default.
                        s.max_fps = if mobile && k == "maxfps" && fps == 30 {
                            60
                        } else {
                            fps
                        };
                    }
                }
                "chat" => s.chat = b(v),
                "tooltips" | "mouseover" => s.tooltips = b(v),
                "name_tags" | "nametags" => s.name_tags = b(v),
                "player_collisions" => s.player_collisions = b(v),
                "driver" => s.driver = b(v),
                "show_fps" | "fps" => s.show_fps = b(v), "bench_log" => s.bench_log = b(v),
                "perf_overlay" => s.perf_overlay = omsi_launcher_lib::perf_overlay_mode(v).into(),
                "clouds" => s.clouds = b(v),
                "cloud_quality" => s.cloud_quality = cloud_quality(v).into(),
                "street_light" => s.street_light = street_light(v).into(), "light_mode" => s.light_mode = omsi_launcher_lib::light_mode(v).into(), "light_auto_found" => s.light_auto_found = b(v), "ray_tracing" | "rt" | "rt_gi" | "light_shadows" | "cloud_shadows" | "light_glow" | "volumetric_fog" => s.set_light_option(k.as_str(), v),
                "rain_quality" => s.rain_quality = rain_quality(v).into(),
                "autosave" => s.autosave = omsi_launcher_lib::autosave(v).into(),
                "vehicle_smoke" => s.vehicle_smoke = omsi_launcher_lib::vehicle_smoke(v).into(),
                "puddles" => s.puddles = omsi_launcher_lib::puddles(v).into(), "shadow_distance" => s.shadow_distance = omsi_launcher_lib::shadow_distance(v).into(),
                "tyre_dust" => s.tyre_dust = b(v), "enhanced_sky" => s.enhanced_sky = b(v), "auto_lighten" => s.auto_lighten = b(v), "min_fps" => s.min_fps = v.parse::<f32>().map_or(0, |x| x.clamp(0.0, 240.0) as u32), "windy_trees" => s.windy_trees = b(v), "moving_tree_shadows" => s.moving_tree_shadows = b(v), "stars_twinkle" => s.stars_twinkle = b(v), "rain_lights" => s.rain_lights = b(v), "window_frost" => s.window_frost = b(v), "detailed_trees" => s.detailed_trees = b(v), "sun_glow" => s.sun_glow = b(v), "road_snow" => s.road_snow = b(v), "procedural_dirt" => s.procedural_dirt = b(v),
                "pax_density" | "aipassfactor" => s.pax_density = v.trim_end_matches('%').parse::<f32>().map(|x| if x > 5.0 { x / 100.0 } else { x }).map(|x| x.clamp(0.0, 3.0)).unwrap_or(s.pax_density),
                "vol_ai" => s.vol_ai = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_ai),
                "vol_scenery" => s.vol_scenery = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_scenery),
                "vol_traction" => s.vol_traction = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_traction), "vol_announce" => s.vol_announce = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_announce), "vol_own_bus" => s.vol_own_bus = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_own_bus), "vol_radio" => s.vol_radio = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_radio), "vol_passengers" => s.vol_passengers = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_passengers), "vol_wet_road" => s.vol_wet_road = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_wet_road),
                "ambient" => s.ambient = b(v),
                "vol_ambient" => s.vol_ambient = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.vol_ambient),
                "radio_speaker" => s.radio_fx.speaker = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.radio_fx.speaker),
                "radio_hiss" => s.radio_fx.hiss = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.radio_fx.hiss),
                "radio_dropouts" => s.radio_fx.dropouts = v.parse::<f32>().map(|x| x.clamp(0.0, 1.0)).unwrap_or(s.radio_fx.dropouts),
                "doppler" | "sound_doppler" => s.doppler = b(v),
                "audio_surround" => s.audio_surround = b(v),
                "audio_headphones" => s.audio_headphones = omsi_launcher_lib::light_mode(v).into(),
                "audio_acoustics" => s.audio_acoustics = b(v),
                "sound_maxcount" => s.sound_maxcount = v.parse().unwrap_or(s.sound_maxcount),
                "mirror_hud" => s.mirror_hud = v.parse::<u8>().map(|x| x.min(7)).unwrap_or(s.mirror_hud),
                "mirror_hud_every_frame" => s.mirror_hud_every_frame = b(v), "mirror_hud_blinkers" => s.mirror_hud_blinkers = b(v),
                "mirror_size" => s.mirror_size = v.parse::<u32>().map(|x| if x == 0 { 0 } else { x.clamp(64, 2048).next_power_of_two() }).unwrap_or(s.mirror_size),
                "mirror_refresh" | "performance_realreflexions" => s.mirror_refresh = match v.trim().to_ascii_lowercase().as_str() {
                    "off" | "none" => "off",
                    "eco" | "economy" => "eco",
                    "every" | "every_frame" => "every",
                    _ => "full",
                }
                .into(),
                "mirror_shadows" => s.mirror_shadows = b(v),
                "mirror_particles" => s.mirror_particles = b(v),
                "mirror_quality" => s.mirror_quality = if v.trim().eq_ignore_ascii_case("enhanced") { "enhanced" } else { "standard" }.into(),
                "video_memory" => s.video_memory = v.parse::<f32>().map(|x| x.max(0.0) as u32).unwrap_or(s.video_memory),
                "texture_vram_saver" => s.texture_vram_saver = b(v),
                "force_minimum_loading" => s.force_minimum_loading = b(v),
                "maintenance" | "wear_lifespan" => s.maintenance = v.parse::<u8>().map(|x| x.min(4)).unwrap_or(s.maintenance),
                "ai_unsched_factor" | "aiunschedfactor" => s.ai_unsched_factor = v.trim_end_matches('%').parse::<f32>().map(|x| (x / 100.0).clamp(0.0, 3.0)).unwrap_or(s.ai_unsched_factor),
                "ai_reaction" => s.ai_reaction = v.trim_end_matches('%').parse::<f32>().map(|x| (x / 100.0).clamp(0.25, 2.0)).unwrap_or(s.ai_reaction),
                "ai_honk_factor" => s.ai_honk_factor = v.trim_end_matches('%').parse::<f32>().map(|x| (x / 100.0).clamp(0.25, 4.0)).unwrap_or(s.ai_honk_factor),
                "ai_max_scheduled" | "aimaxcountscheduled" => s.ai_max_scheduled = v.parse().unwrap_or(s.ai_max_scheduled),
                "ai_max_humans" | "aimaxhumans" => s.ai_max_humans = v.parse::<u32>().map(|x| x.max(1)).unwrap_or(s.ai_max_humans),
                "parked_buses_drawn" => s.parked_buses_drawn = v.parse::<i32>().map(|x| x.max(-1)).unwrap_or(s.parked_buses_drawn),
                "ai_wait_timed_stops_only" => s.ai_wait_timed_stops_only = b(v), "ai_never_wait_early" => s.ai_never_wait_early = b(v), "ai_queue_styles" => s.ai_queue_styles = b(v), "ai_overtake_buses" => s.ai_overtake_buses = b(v), "ai_greet" => s.ai_greet = b(v), "ai_greet_flash" => s.ai_greet_flash = b(v), "ai_cyclists" => s.ai_cyclists = b(v), "ai_varied_days" => s.ai_varied_days = b(v), "ai_drive_through_parked" => s.ai_drive_through_parked = b(v),
                "ai_max_parked" | "aimaxcountparked" => s.ai_max_parked = v.parse::<i32>().map(|x| x.max(-1)).unwrap_or(s.ai_max_parked),
                "extra_bus" => s.extra_bus = b(v),
                "collision_vehicles" => s.collision_vehicles = b(v),
                "collision_objects" => s.collision_objects = b(v),
                "collision_pedestrians" => s.collision_pedestrians = b(v),
                "realistic_damage" => s.realistic_damage = b(v), "damage_lamps" => s.damage_lamps = b(v), "damage_steering" => s.damage_steering = b(v), "damage_engine" => s.damage_engine = b(v),
                "head_movement" | "driverview_moving" => s.head_movement = b(v),
                "driverview_smooth" => s.driverview_smooth = b(v),
                "hands_in_cab" => s.hands_in_cab = b(v), "body_in_cab" => s.body_in_cab = b(v),
                "driver_like_omsi" => s.driver_like_omsi = b(v),
                "alt_view" => s.alt_view = b(v),
                "precision_zoom" => s.precision_zoom = b(v),
                "time_speed" => s.time_speed = v.trim_start_matches(['x', 'X']).parse::<f64>().ok().filter(|x| x.is_finite()).map(|x| x.clamp(1.0, 30.0)).unwrap_or(s.time_speed),
                "time_sync" | "real_time_sync" => s.time_sync = b(v),
                "metar_sync" => s.metar_sync = b(v),
                "metar_sun_sync" => s.metar_sun_sync = b(v),
                "metar_station" => s.metar_station = v.trim().chars().filter(|c| c.is_ascii_alphabetic()).take(4).collect::<String>().to_ascii_uppercase(),
                "ws_host_1" => s.ws_host_1 = v.trim().to_string(),
                "ws_host_2" => s.ws_host_2 = v.trim().to_string(),
                "ws_host_3" => s.ws_host_3 = v.trim().to_string(),
                "machine_translation" => s.machine_translation = b(v),
                "ctrl_deadzone" => s.ctrl_deadzone = bounded_float(v, 0.0, 0.3, s.ctrl_deadzone),
                "ctrl_deadzone_axes" => s.ctrl_deadzone_axes = v.trim().to_string(),
                "right_stick_look" => s.right_stick_look = b(v),
                "ctrl_background" => s.ctrl_background = b(v),
                "pad_steer_linear" => s.pad_steer_linear = b(v),
                "pad_steer_speed" => s.pad_steer_speed = bounded_float(v, 0.8, 5.0, s.pad_steer_speed),
                "pad_deadzone" => s.pad_deadzone = bounded_float(v, 0.0, 0.4, s.pad_deadzone),
                "pad_type" => s.pad_type = pad_type(v).into(),
                "pad_buttons" => s.pad_buttons = b(v),
                "arrows_switch_cams" => s.arrows_switch_cams = b(v), "arrow_look_stays" => s.arrow_look_stays = b(v),
                "pad_steer_smooth" => s.pad_steer_smooth = bounded_float(v, 0.0, 300.0, s.pad_steer_smooth),
                "reflections" | "envmap" => s.reflections = v.trim().parse::<f32>().ok().filter(|x| x.is_finite()).map_or_else(|| if b(v) { 1.0 } else { 0.0 }, |x| x.clamp(0.0, 1.0)),
                "road_glare" => s.road_glare = bounded_float(v, 0.0, 2.0, 1.0),
                "traffic_headlights" => s.traffic_headlights = bounded_float(v, 0.0, 2.0, 1.0),
                "led_glow" | "nightmap_glow" | "night_brightness" | "brightness" | "colour_grade" | "colour_saturation" | "colour_contrast" | "tone_mapping" | "driving_motion_blur" | "driving_motion_blur_intensity" | "led_mips" | "graphics_api" => s.read_graphics(&k, v),
                "ibis_auto_stop" => s.ibis_auto_stop = b(v),
                "ctrl_off" => s.ctrl_off = v.trim().to_string(),
                "steering_linear" => s.steering_linear = b(v),
                "old_steering" => s.old_steering = b(v),
                "red_steer_spd" => s.red_steer_spd = b(v),
                "ff_invert" => s.ff_invert = b(v),
                "ff_enabled" => s.ff_enabled = b(v),
                "ff_road_vib" => s.ff_road_vib = bounded_float(v, 0.0, 4.0, s.ff_road_vib),
                "ff_impact_vib" => s.ff_impact_vib = bounded_float(v, 0.0, 4.0, s.ff_impact_vib),
                "ff_engine_vib" => s.ff_engine_vib = bounded_float(v, 0.0, 4.0, s.ff_engine_vib),
                "ff_fade" => s.ff_fade = bounded_float(v, 0.0, 1.5, s.ff_fade),
                "brake_hold" => s.brake_hold = b(v),
                "mouse_steering" => s.mouse_steering = b(v),
                "mouse_right_off" => s.mouse_right_off = b(v),
                "mouse_smooth" => s.mouse_smooth = b(v),
                "mouse_hold" => s.mouse_hold = b(v),
                "mouse_pedals" => s.mouse_pedals = b(v),
                "key_pedal_speed" => s.key_pedal_speed = bounded_float(v, 0.25, 2.0, s.key_pedal_speed),
                "mouse_pedal_strength" => s.mouse_pedal_strength = bounded_float(v, 0.25, 4.0, s.mouse_pedal_strength),
                "blinker_cancel" => s.blinker_cancel = b(v),
                "look_sens" => s.look_sens = bounded_float(v, 0.1, 2.0, s.look_sens),
                "look_smoothing_ms" => s.look_smoothing_ms = bounded_float(v, 0.0, 200.0, s.look_smoothing_ms),
                "wheel_range" => s.wheel_range = bounded_float(v, 90.0, 2880.0, s.wheel_range),
                "cab_wheel_rotation" => s.cab_wheel_rotation = cab_wheel_rotation(v.parse::<f32>().unwrap_or(0.0)),
                "wheel_lock" => s.wheel_lock = v.parse::<f32>().ok().filter(|x| x.is_finite()).map(|x| if x == WHEEL_LOCK_BUS { x } else if x < 45.0 { 0.0 } else { x.min(2880.0) }).unwrap_or(s.wheel_lock),
                "camera_collision" => s.camera_collision = b(v),
                "steer_look" => s.steer_look = b(v),
                "steer_look_angle" => s.steer_look_angle = bounded_float(v, 0.0, 60.0, s.steer_look_angle),
                "steer_look_response" => s.steer_look_response = bounded_float(v, 0.05, 1.0, s.steer_look_response),
                "cab_wheel_shake" => s.cab_wheel_shake = bounded_float(v, 0.0, 2.0, s.cab_wheel_shake), "head_idle" => s.head_idle = bounded_float(v, 0.0, 1.0, s.head_idle),
                "head_idle_pace" => s.head_idle_pace = bounded_float(v, 0.5, 2.0, s.head_idle_pace),
                "head_tracking" => s.head_tracking = b(v),
                "head_tracking_invert" => s.head_tracking_invert = v.to_ascii_lowercase(),
                "head_tracking_yaw_sens" => s.head_tracking_yaw_sens = head_tracking_sens(v, s.head_tracking_yaw_sens),
                "head_tracking_pitch_sens" => s.head_tracking_pitch_sens = head_tracking_sens(v, s.head_tracking_pitch_sens),
                "head_tracking_roll_sens" => s.head_tracking_roll_sens = head_tracking_sens(v, s.head_tracking_roll_sens),
                "head_tracking_x_sens" => s.head_tracking_x_sens = head_tracking_sens(v, s.head_tracking_x_sens),
                "head_tracking_y_sens" => s.head_tracking_y_sens = head_tracking_sens(v, s.head_tracking_y_sens),
                "head_tracking_z_sens" => s.head_tracking_z_sens = head_tracking_sens(v, s.head_tracking_z_sens),
                "head_tracking_invert_yaw" => s.head_tracking_invert_yaw = b(v),
                "head_tracking_invert_pitch" => s.head_tracking_invert_pitch = b(v),
                "head_tracking_invert_roll" => s.head_tracking_invert_roll = b(v),
                "head_tracking_invert_x" => s.head_tracking_invert_x = b(v),
                "head_tracking_invert_y" => s.head_tracking_invert_y = b(v),
                "head_tracking_invert_z" => s.head_tracking_invert_z = b(v),
                "head_tracking_source" | "tobii_edges" | "head_tracking_smoothing" | "head_tracking_dead_zone" | "pause_quick_actions" | "ui_theme_pack" | "zoom_hold_amount" | "zoom_hold_latch" | "flashlight_cursor" | "others_detail" => s.read_extra(&k, v),
                "discord_status" => s.discord_status = b(v),
                "discord_app_id" => s.discord_app_id = v.trim().to_string(),
                k if crate::discord::Show::KEYS.contains(&k) => s.discord_show.set(k, b(v)),
                "voice_enabled" | "voice_mode" | "voice_mic_gain" | "voice_threshold_db" | "voice_input_device" | "voice_volume" | "voice_volume_nearby" | "voice_volume_radio" | "voice_range" | "voice_talker_list" | "voice_all_off" => s.read_voice(&k, v),
                "remote_cockpit" => s.remote_cockpit = b(v),
                "stream_overlay" => s.stream_overlay = b(v),
                "stream_overlay_offered" => s.stream_overlay_offered = b(v), "streamer_mode" => s.streamer_mode = b(v),
                "stream_overlay_port" => s.stream_overlay_port = v.parse::<u16>().ok().filter(|p| *p > 0).unwrap_or(s.stream_overlay_port),
                "remote_cockpit_port" => s.remote_cockpit_port = v.parse::<u16>().ok().filter(|p| *p > 0).unwrap_or(s.remote_cockpit_port),
                "head_tracking_port" => s.head_tracking_port = v.parse::<u16>().ok().filter(|p| *p > 0).unwrap_or(s.head_tracking_port),
                "pedal_throttle" => s.pedal_throttle = bounded_float(v, 0.25, 4.0, s.pedal_throttle),
                "pedal_brake" => s.pedal_brake = bounded_float(v, 0.25, 4.0, s.pedal_brake),
                "seat_x" | "seat_y" | "seat_z" => {
                    let k = (k.as_bytes()[5] - b'x') as usize;
                    s.seat[k] = bounded_float(v, -1.5, 1.5, 0.0);
                }
                "seat_pitch_deg" => s.seat_pitch_deg = bounded_float(v, -45.0, 45.0, s.seat_pitch_deg),
                "fov" => s.fov = v.parse::<f32>().ok().filter(|x| x.is_finite()).map(|x| if x < 20.0 { 0.0 } else { x.min(120.0) }).unwrap_or(s.fov),
                "mouse_sens" => s.mouse_sens = bounded_float(v, 0.1, 3.0, s.mouse_sens),
                "ui_scale_window" => s.ui_scale_window = b(v),
                "notes" => s.notes = b(v),
                "notes_driving" => s.notes_driving = b(v),
                "notes_script" => s.notes_script = b(v),
                "notes_trip" => s.notes_trip = b(v),
                "notes_tickets" => s.notes_tickets = b(v),
                "notes_tickets_right" => s.notes_tickets_right = b(v), "notes_change" => s.notes_change = b(v),
                "info_bar" => s.info_bar = b(v), "hud_style" | "info_bar_detail" | "info_at" | "timetable_at" | "perf_at" => s.hud_look.read(&k, v), "hud_delay_box" => s.hud_look.delay_box = b(v),
                k if k.starts_with("triple_") => s.read_triple_setting(&k, v),
                k if let Some(at) = omsi_hud::notes::at(k) => s.note_topics[at] = b(v),
                k if let Some(at) = crate::ui::SIZE_KEYS.iter().position(|key| *key == k) => s.hud_sizes[at] = v.parse::<f32>().ok().filter(|x| x.is_finite()).map(crate::ui::window_size).unwrap_or(s.hud_sizes[at]),
                "chat_size" => s.chat_size = bounded_float(v, 0.5, 3.0, s.chat_size),
                "ui_scale" => s.ui_scale = bounded_float(v, 0.5, 2.0, s.ui_scale),
                "shadow_casters" => s.shadow_casters = if v.eq_ignore_ascii_case("omsi") { "omsi".into() } else { "all".into() },
                "post_aa" => s.post_aa = if matches!(v.to_ascii_lowercase().as_str(), "off" | "0" | "none" | "false") { "off".into() } else { "fxaa".into() },
                "drive_keys" => s.drive_keys = match v.to_ascii_lowercase().as_str() { "wasd" | "arrows" | "omsi" | "simple" => v.to_ascii_lowercase(), _ => s.drive_keys },
                "shortcuts" => s.shortcuts = omsi_input::shortcuts::Bindings::parse(v),
                "touch_pedal_length" => s.touch_pedal_length = bounded_float(v, 0.8, 1.6, s.touch_pedal_length),
                "touch_pedal_deadzone" => s.touch_pedal_deadzone = bounded_float(v, 0.0, 0.4, s.touch_pedal_deadzone),
                "touch_camera_mode" => s.touch_camera_mode = match v.to_ascii_lowercase().as_str() { "drag" | "arrows" | "both" => v.to_ascii_lowercase(), _ => s.touch_camera_mode },
                "touch_camera_return" => s.touch_camera_return = b(v), "touch_steer_calm" => s.touch_steer_calm = b(v), "touch_hide_with_pad" => s.touch_hide_with_pad = b(v),
                "touch_door_mode" => s.touch_door_mode = if v.eq_ignore_ascii_case("direct") { "direct" } else { "standard" }.into(), "touch_on_foot_hud" => s.touch_on_foot_hud = b(v),
                k => s.touch_hud.set(k, v),
            }
        }
        if !theme.0 && theme.1 == Some(true) { s.ui_theme = "light".into(); }
        (s.nav_dynamic_arrows, s.nav_map_arrows) = omsi_launcher_lib::route_arrows_from_text(text);
        s.settle_after_reading(graphics, version);
        s
    }

    fn read_triple_setting(&mut self, key: &str, v: &str) {
        match key {
            "triple_layout" => self.triple.layout = omsi_render::Layout::from_setting(omsi_launcher_lib::triple_layout(v)),
            "triple_fov_deg" => {
                self.triple.fov_deg = v
                    .parse::<f32>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .map(|x| if x < 20.0 { 0.0 } else { x.min(120.0) })
                    .unwrap_or(self.triple.fov_deg)
            }
            "triple_width_mm" => {
                self.triple.width_mm = bounded_float(v, 200.0, 2000.0, self.triple.width_mm)
            }
            "triple_distance_mm" => {
                self.triple.distance_mm = bounded_float(v, 200.0, 3000.0, self.triple.distance_mm)
            }
            "triple_bezel_mm" => {
                self.triple.bezel_mm = bounded_float(v, 0.0, 100.0, self.triple.bezel_mm)
            }
            "triple_left_angle_deg" => {
                self.triple.left_angle_deg =
                    bounded_float(v, 0.0, 90.0, self.triple.left_angle_deg)
            }
            "triple_right_angle_deg" => {
                self.triple.right_angle_deg =
                    bounded_float(v, 0.0, 90.0, self.triple.right_angle_deg)
            }
            "triple_eye_height_mm" => {
                self.triple.eye_height_mm =
                    bounded_float(v, -500.0, 500.0, self.triple.eye_height_mm)
            }
            _ => {}
        }
    }

    /// One of Enhanced's light options as a settings file says it (`ray_tracing`, `light_shadows`,
    /// `cloud_shadows`, `light_glow`, `volumetric_fog`).
    fn set_light_option(&mut self, key: &str, v: &str) {
        let on = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes");
        match key {
            "ray_tracing" | "rt" => self.ray_tracing_on = on,
            "rt_gi" => self.rt_gi = on,
            "light_shadows" => self.light_shadows = light_shadows(v).into(),
            "cloud_shadows" => self.cloud_shadows = on,
            "volumetric_fog" => self.volumetric_fog = on,
            _ => self.light_glow = on,
        }
    }

    fn settle_after_reading(&mut self, graphics: Option<String>, version: u32) {
        // `graphics` decides; a file without it (older builds) says only `enhanced`, and
        // its vanilla renderer is what is now called Vanilla+
        self.graphics = graphics.unwrap_or_else(|| if self.enhanced { "enhanced" } else { "vanilla_plus" }.to_string());
        // (a file of the days of Enhanced+ names it as a mode: it is Enhanced with ray tracing on)
        if self.graphics == "enhanced_plus" {
            self.graphics = "enhanced".to_string();
            self.ray_tracing_on = true;
        }
        self.enhanced = self.graphics == "enhanced";
        // Ray tracing traces the ambient occlusion and the reflections: they belong to it and
        // cannot be switched off apart. Sun shadows stay a separate choice in every mode (#2743).
        if self.ray_tracing() {
            self.ssao = true;
            self.reflections = 1.0;
        }
        if self.classic() {
            self.ssao = false;
            self.detail_textures = false;
            self.ground_bump = false;
        }
        // Files older than version 2 say `boarding=pay` because that was the launcher's
        // default, not because anybody chose it: passengers then stood at the cash desk
        // waiting for a driver who did not know he had to sell them a ticket.
        if version < 2 && self.boarding == "pay" {
            log::info!("settings: boarding=pay from an old settings file taken as auto (choose pay again in the launcher to keep it)");
            self.boarding = "auto".into();
        }
        if version == 3 && self.passenger_animation == "enhanced" {
            log::info!("settings: passenger_animation=enhanced from a version 3 settings file taken as Original OMSI (choose Natural again to keep it)");
            self.passenger_animation = "original".into();
        }
        // Files older than version 5 may carry `graphics=vanilla` with `shadows=1` because that
        // was the launcher default while Vanilla forced sun shadows off (#2743).
        if version < 5 && self.classic() && self.shadows {
            log::info!("settings: shadows=1 with graphics=vanilla from a version < 5 settings file taken as off (turn Sun shadows on again to keep it)");
            self.shadows = false;
        }
        self.passenger_mass_from_old_file(version);
        self.launcher_defaults_from_old_file(version);
    }

    /// The settings as the file holds them. The game only ever reads the file - the
    /// launcher's settings page writes it - so this is here for the round-trip test that
    /// every key read is written back.
    #[cfg(test)]
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "# openOMSI settings\nversion={}\nmsaa={}\nanisotropy={}\nssao={}\nshadows={}\nshadow_size={}\nshadow_blobs={}\nlamp_shadows={}\nnavigator={}\nui_opacity={}\nnavigator_corner={}\nboarding={}\ndetail_textures={}\nground_bump={}\nexact_fare={}\nenhanced={}\ngraphics={}\nvr={}\nvr_scale={}\nfullscreen={}\nvsync={}\nvolume={}\ndrive_keys={}\npost_aa={}\nrender_scale={}\nlanguage={}\ntexture_compression={}\nvideo_memory={}\nauto_clutch={}\nmomentary_gears={}\nmin_obj_size={}\nmax_obj_dist={}\nmax_fps={}\nchat={}\ntooltips={}\nname_tags={}\nshow_fps={}\nclouds={}\npax_density={}\nvol_ai={}\nvol_scenery={}\nvol_traction={}\nvol_announce={}\nvol_own_bus={}\nvol_radio={}\nvol_passengers={}\nmirror_size={}\nmirror_hud={}\nmirror_refresh={}\naudio_headphones={}\naudio_acoustics={}\ndoppler={}\naudio_surround={}\ndriver={}\ndriverview_smooth={}\nhead_tracking_port={}\nvol_wet_road={}\nnotes_change={}\n",
            SETTINGS_VERSION, self.msaa, self.anisotropy, self.ssao as u8, self.shadows as u8, self.shadow_size, self.shadow_blobs as u8, self.lamp_shadows as u8, self.navigator as u8, self.ui_opacity, self.navigator_corner, self.boarding, self.detail_textures as u8, self.ground_bump as u8, self.exact_fare as u8, self.enhanced as u8, self.graphics, self.vr as u8, self.vr_scale, self.fullscreen as u8, self.vsync as u8, self.volume, self.drive_keys, self.post_aa, self.render_scale_text(), self.language, self.texture_compression as u8, self.video_memory, self.auto_clutch as u8, self.momentary_gears as u8, self.min_obj_size, if self.max_obj_dist < 0.0 { "auto".to_string() } else { self.max_obj_dist.to_string() }, self.max_fps, self.chat as u8, self.tooltips as u8, self.name_tags as u8, self.show_fps as u8, self.clouds as u8, self.pax_density, self.vol_ai, self.vol_scenery, self.vol_traction, self.vol_announce, self.vol_own_bus, self.vol_radio, self.vol_passengers, self.mirror_size, self.mirror_hud, self.mirror_refresh, self.audio_headphones, self.audio_acoustics as u8, self.doppler as u8, self.audio_surround as u8, self.driver as u8, self.driverview_smooth as u8, self.head_tracking_port, self.vol_wet_road, self.notes_change as u8
        );
        text.push_str(&format!(
            "nav_dynamic_arrows={}\nnav_map_arrows={}\n",
            self.nav_dynamic_arrows as u8, self.nav_map_arrows as u8
        ));
        text.push_str(&format!("graphics_api={}\n", self.graphics_api));
        text.push_str(&format!("ssao_cheap={}\n", self.ssao_cheap as u8));
        text.push_str(&format!("ui_theme={}\n", self.ui_theme));
        text.push_str(&format!("shortcuts={}\n", self.shortcuts.text()));
        text.push_str(&format!("sound_maxcount={}\n", self.sound_maxcount));
        for (key, on) in omsi_hud::notes::KEYS.iter().zip(self.note_topics) {
            text.push_str(&format!("{key}={}\n", on as u8));
        }
        text.push_str(&format!("notes_driving={}\nnotes_script={}\nnotes_trip={}\nnotes_tickets={}\nnotes_tickets_right={}\n", self.notes_driving as u8, self.notes_script as u8, self.notes_trip as u8, self.notes_tickets as u8, self.notes_tickets_right as u8));
        text.push_str(&format!(
            "vr_head_smoothing_ms={}\nvr_mirror_rate={}\nvr_desktop_mirror={}\nled_glow={}\nled_mips={}\nnightmap_glow={}\nnight_brightness={}\nbrightness={}\ncolour_grade={}\ncolour_saturation={}\ncolour_contrast={}\ntone_mapping={}\ndriving_motion_blur={}\ndriving_motion_blur_intensity={}\nui_scale={}\nui_scale_window={}\nchat_size={}\nnotes={}\nff_road_vib={}\nff_impact_vib={}\nff_engine_vib={}\nff_fade={}\n",
            self.vr_head_smoothing_ms, self.vr_mirror_rate, self.vr_desktop_mirror as u8, self.led_glow, self.led_mips, self.nightmap_glow, self.night_brightness, self.brightness, self.colour_grade, self.colour_saturation, self.colour_contrast, self.tone_mapping, self.driving_motion_blur as u8, self.driving_motion_blur_intensity, self.ui_scale, self.ui_scale_window as u8, self.chat_size, self.notes as u8, self.ff_road_vib, self.ff_impact_vib, self.ff_engine_vib, self.ff_fade,
        ));
        text.push_str(&format!("pause_quick_actions={}\nnav_classic_2d={}\nnav_badge={}\nui_theme_pack={}\n", self.pause_quick_actions, self.nav_classic_2d as u8, self.nav_badge as u8, if self.ui_theme_pack.is_empty() { crate::themes::OWN } else { &self.ui_theme_pack }));
        text.push_str(&format!("upscaler={}\nupscale_quality={}\nframe_generation={}\nfsr_quality={}\nfsr_sharpness={}\ndlss_sharpness={}\n", self.upscaler, self.upscale_quality, self.frame_generation, self.fsr_quality, self.fsr_sharpness, self.dlss_sharpness));
        text.push_str(&format!("road_glare={}\ntraffic_headlights={}\n", self.road_glare, self.traffic_headlights));
        text.push_str(&format!("mouse_pedal_strength={}\n", self.mouse_pedal_strength));
        text.push_str(&format!("pax_bad_driving={}\npax_need_sign={}\npax_make_way={}\npax_ask_early={}\ncash_till={}\npax_ride_back={}\n", self.pax_bad_driving as u8, self.pax_need_sign as u8, self.pax_make_way as u8, self.pax_ask_early as u8, self.cash_till as u8, self.pax_ride_back as u8));
        text.push_str(&format!("ibis_auto_stop={}\n", self.ibis_auto_stop as u8));
        text.push_str(&format!("pax_no_ticket={}\n", self.pax_no_ticket as u8));
        text.push_str(&format!("pax_late_tolerance_min={}\npax_stamp_reject_percent={}\nai_double_parking={}\nai_recklessness={}\nai_varied_days={}\nai_greet_flash={}\nai_cyclists={}\n", self.pax_late_tolerance_min, self.pax_stamp_reject_percent, self.ai_double_parking, self.ai_recklessness, self.ai_varied_days as u8, self.ai_greet_flash as u8, self.ai_cyclists as u8));
        text.push_str(&format!("pax_free_drive={}\n", self.pax_free_drive));
        text.push_str(&format!("pax_board_when_stopped={}\npax_board_at_standstill={}\n", self.pax_board_when_stopped as u8, self.pax_board_at_standstill as u8));
        text.push_str(&format!("rear_door_boarding={}\n", self.rear_door_boarding as u8));
        text.push_str(&format!("lan_player_teleport={}\n", self.lan_player_teleport as u8));
        text.push_str(&format!("pax_stand_near_stop={}\n", self.pax_stand_near_stop as u8));
        text.push_str(&format!("pax_stop_numbers_exact={}\n", self.pax_stop_numbers_exact as u8));
        text.push_str(&format!("auto_announce={}\n", self.auto_announce as u8));
        text.push_str(&format!(
            "announce_arrival={}\nannounce_departure={}\nannounce_approach={}\nannounce_universal={}\nannounce_approach_m={}\n",
            self.announce_arrival as u8, self.announce_departure as u8, self.announce_approach as u8, self.announce_universal as u8, self.announce_approach_m
        ));
        text.push_str(&format!(
            "triple_hud_center={}\nhud_safe_area={}\ntriple_fov_deg={}\nfov={}\n",
            self.triple_hud_center as u8, self.hud_safe_area as u8, self.triple.fov_deg, self.fov
        ));
        text.push_str(&format!("triple_screen={}\ntriple_layout={}\ntriple_span={}\ntriple_width_mm={}\ntriple_distance_mm={}\ntriple_bezel_mm={}\ntriple_left_angle_deg={}\ntriple_right_angle_deg={}\ntriple_eye_height_mm={}\n", self.triple.enabled as u8, self.triple.layout.setting(), self.triple_span as u8, self.triple.width_mm, self.triple.distance_mm, self.triple.bezel_mm, self.triple.left_angle_deg, self.triple.right_angle_deg, self.triple.eye_height_mm));
        text.push_str(&format!("steer_look={}\nsteer_look_angle={}\nsteer_look_response={}\nhead_idle={}\nhead_idle_pace={}\ncab_wheel_shake={}\nlook_sens={}\nlook_smoothing_ms={}\nblinker_cancel={}\nzoom_hold_amount={}\nzoom_hold_latch={}\nflashlight_cursor={}\nothers_detail={}\nsoftware_cursor={}\n", self.steer_look as u8, self.steer_look_angle, self.steer_look_response, self.head_idle, self.head_idle_pace, self.cab_wheel_shake, self.look_sens, self.look_smoothing_ms, self.blinker_cancel as u8, self.zoom_hold_amount, self.zoom_hold_latch as u8, self.flashlight_cursor as u8, self.others_detail as u8, self.software_cursor as u8));
        text.push_str(&format!("seat_pitch_deg={}\n", self.seat_pitch_deg));
        text.push_str(&format!("cab_wheel_rotation={}\n", self.cab_wheel_rotation));
        text.push_str(&format!("head_tracking_yaw_sens={}\nhead_tracking_pitch_sens={}\nhead_tracking_roll_sens={}\nhead_tracking_x_sens={}\nhead_tracking_y_sens={}\nhead_tracking_z_sens={}\nhead_tracking_invert_yaw={}\nhead_tracking_invert_pitch={}\nhead_tracking_invert_roll={}\nhead_tracking_invert_x={}\nhead_tracking_invert_y={}\nhead_tracking_invert_z={}\n", self.head_tracking_yaw_sens, self.head_tracking_pitch_sens, self.head_tracking_roll_sens, self.head_tracking_x_sens, self.head_tracking_y_sens, self.head_tracking_z_sens, self.head_tracking_invert_yaw as u8, self.head_tracking_invert_pitch as u8, self.head_tracking_invert_roll as u8, self.head_tracking_invert_x as u8, self.head_tracking_invert_y as u8, self.head_tracking_invert_z as u8));
        text.push_str(&format!("head_tracking_source={}\ntobii_edges={}\nhead_tracking_smoothing={}\nhead_tracking_dead_zone={}\n", self.head_tracking_source, self.tobii_edges as u8, self.head_tracking_smoothing, self.head_tracking_dead_zone));
        text.push_str(&format!("discord_status={}\ndiscord_app_id={}\n", self.discord_status as u8, self.discord_app_id));
        text.push_str(&format!("ws_host_1={}\nws_host_2={}\nws_host_3={}\n", self.ws_host_1, self.ws_host_2, self.ws_host_3));
        text.push_str(&self.discord_show.to_text());
        text.push_str(&format!("auto_shift={}\n", self.auto_shift as u8));
        text.push_str(&format!("sim_thread={}\n", self.sim_thread as u8));
        text.push_str(&format!("vehicle_smoke={}\n", self.vehicle_smoke));
        text.push_str(&format!("touch_door_mode={}\ntouch_camera_mode={}\ntouch_camera_return={}\ntouch_steer_calm={}\ntouch_hide_with_pad={}\n", self.touch_door_mode, self.touch_camera_mode, self.touch_camera_return as u8, self.touch_steer_calm as u8, self.touch_hide_with_pad as u8));
        text.push_str(&format!("touch_pedal_length={}\ntouch_pedal_deadzone={}\ntouch_on_foot_hud={}\n{}", self.touch_pedal_length, self.touch_pedal_deadzone, self.touch_on_foot_hud as u8, self.touch_hud.to_text()));
        text.push_str(&format!("right_stick_look={}\nctrl_background={}\n", self.right_stick_look as u8, self.ctrl_background as u8));
        text.push_str(&format!("ctrl_deadzone={}\n", self.ctrl_deadzone));
        text.push_str(&format!("ctrl_deadzone_axes={}\n", self.ctrl_deadzone_axes));
        text.push_str(&format!("pad_steer_smooth={}\n", self.pad_steer_smooth));
        text.push_str(&format!("pad_steer_linear={}\n", self.pad_steer_linear as u8));
        text.push_str(&format!("pad_steer_speed={}\n", self.pad_steer_speed));
        text.push_str(&format!("pad_deadzone={}\n", self.pad_deadzone));
        text.push_str(&format!("pad_type={}\n", self.pad_type));
        text.push_str(&format!("pad_buttons={}\n", self.pad_buttons as u8));
        text.push_str(&format!("arrows_switch_cams={}\narrow_look_stays={}\n", self.arrows_switch_cams as u8, self.arrow_look_stays as u8));
        text.push_str(&format!("voice_enabled={}\nvoice_mode={}\nvoice_mic_gain={}\nvoice_threshold_db={}\nvoice_input_device={}\n", self.voice_enabled as u8, self.voice_mode, self.voice_mic_gain, self.voice_threshold_db, self.voice_input_device));
        text.push_str(&format!("voice_volume={}\nvoice_volume_nearby={}\nvoice_volume_radio={}\nvoice_range={}\nvoice_talker_list={}\nvoice_all_off={}\n", self.voice_volume, self.voice_volume_nearby, self.voice_volume_radio, self.voice_range, self.voice_talker_list as u8, self.voice_all_off as u8));
        text.push_str(&format!("player_collisions={}\nremote_cockpit={}\nremote_cockpit_port={}\n", self.player_collisions as u8, self.remote_cockpit as u8, self.remote_cockpit_port));
        text.push_str(&format!("stream_overlay={}\nstream_overlay_port={}\nstream_overlay_offered={}\nstreamer_mode={}\n", self.stream_overlay as u8, self.stream_overlay_port, self.stream_overlay_offered as u8, self.streamer_mode as u8));
        text.push_str(&format!("windy_trees={}\nmoving_tree_shadows={}\nstars_twinkle={}\n", self.windy_trees as u8, self.moving_tree_shadows as u8, self.stars_twinkle as u8));
        text.push_str(&format!("rain_lights={}\n", self.rain_lights as u8));
        text.push_str(&format!("window_frost={}\n", self.window_frost as u8));
        text.push_str(&format!("texture_vram_saver={}\n", self.texture_vram_saver as u8));
        text.push_str(&format!("force_minimum_loading={}\nobject_complexity={}\n", self.force_minimum_loading as u8, self.object_complexity));
        text.push_str(&format!("detailed_trees={}\nsun_glow={}\nenhanced_sky={}\n", self.detailed_trees as u8, self.sun_glow as u8, self.enhanced_sky as u8));
        text.push_str(&format!("road_snow={}\npax_sway={}\n", self.road_snow as u8, self.pax_sway as u8));
        text.push_str(&format!("procedural_dirt={}\n", self.procedural_dirt as u8));
        text.push_str(&format!("realistic_damage={}\ndamage_lamps={}\ndamage_steering={}\ndamage_engine={}\n", self.realistic_damage as u8, self.damage_lamps as u8, self.damage_steering as u8, self.damage_engine as u8));
        text.push_str(&format!("mirror_hud_every_frame={}\nmirror_hud_blinkers={}\n", self.mirror_hud_every_frame as u8, self.mirror_hud_blinkers as u8));
        text.push_str(&format!("mirror_quality={}\n", self.mirror_quality));
        text.push_str(&format!("mirror_shadows={}\nmirror_particles={}\n", self.mirror_shadows as u8, self.mirror_particles as u8));
        text.push_str(&format!("perf_overlay={}\nbench_log={}\n{}", self.perf_overlay, self.bench_log as u8, self.hud_look));
        text.push_str(&format!("standing_chance={}\n", (self.standing_chance * 100.0).round() as i32));
        text.push_str(&format!("ambient={}\nvol_ambient={}\n", self.ambient as u8, self.vol_ambient));
        text.push_str(&format!("radio_speaker={}\nradio_hiss={}\nradio_dropouts={}\n", self.radio_fx.speaker, self.radio_fx.hiss, self.radio_fx.dropouts));
        text.push_str(&format!("cloud_quality={}\n", self.cloud_quality));
        text.push_str(&format!("street_light={}\nlight_mode={}\nlight_auto_found={}\n", self.street_light, self.light_mode, self.light_auto_found as u8));
        text.push_str(&format!("rt_gi={}\n", self.rt_gi as u8));
        text.push_str(&format!("ray_tracing={}\nlight_shadows={}\ncloud_shadows={}\nlight_glow={}\nvolumetric_fog={}\n", self.ray_tracing_on as u8, self.light_shadows, self.cloud_shadows as u8, self.light_glow as u8, self.volumetric_fog as u8));
        text.push_str(&format!("rain_quality={}\ntyre_dust={}\nauto_lighten={}\n", self.rain_quality, self.tyre_dust as u8, self.auto_lighten as u8));
        text.push_str(&format!("puddles={}\nshadow_distance={}\nmin_fps={}\n", self.puddles, self.shadow_distance, self.min_fps));
        text.push_str(&format!("gpu_texture_compression={}\n", self.gpu_texture_compression as u8));
        text.push_str(&format!("passenger_animation={}\n", self.passenger_animation));
        text.push_str(&format!("pax_entry_doors={}\npax_payment={}\n", self.pax_entry_doors, self.pax_payment));
        text.push_str(&format!("autosave={}\n", self.autosave));
        text.push_str(&format!("passenger_connections={}\npassenger_transfer_percent={}\n", self.passenger_connections as u8, self.passenger_transfer_percent));
        text.push_str(&format!("passenger_hailing={}\npassenger_hailing_requests={}\n", self.passenger_hailing as u8, self.passenger_hailing_requests as u8));
        self.write_passenger_mass(&mut text);
        text.push_str(&format!("passenger_full_bus_reaction={}\n", self.passenger_full_bus_reaction as u8));
        text.push_str(&format!("pax_short_rides_stand={}\npax_belongings={}\n", self.pax_short_rides_stand as u8, self.pax_belongings as u8));
        text.push_str(&format!("photo_mode={}\n", self.photo_mode));
        text.push_str(&format!("character_models={}\n", self.character_models));
        text.push_str(&format!("driver_character={}\n", self.driver_character));
        text.push_str(&format!("units={}\n", self.units));
        text.push_str(&format!("colour_vision={}\n", self.colour_vision));
        text.push_str(&format!("time_format={}\n", self.time_format));
        text
    }

    /// Real-Time Ray Tracing, with Enhanced graphics: ray-traced sun shadows, ambient occlusion
    /// and reflections (and the graded look that goes with them).
    pub fn ray_tracing(&self) -> bool {
        self.graphics == "enhanced" && self.ray_tracing_on
    }

    /// The graphics mode the renderer runs in, ray tracing counted as a mode of its own: `vanilla`,
    /// `vanilla_plus`, `enhanced` or `enhanced_plus` (Enhanced with Real-Time Ray Tracing).
    pub fn mode(&self) -> &'static str {
        if self.ray_tracing() { "enhanced_plus" } else { graphics_mode(&self.graphics) }
    }

    /// Windy trees, unless `OMSI_WINDY_TREES=0`/`1` says otherwise (A/B renders).
    pub fn windy_trees(&self) -> bool {
        match omsi_cfg::flags::OMSI_WINDY_TREES.var() {
            Some(v) => v.trim() != "0",
            None => self.windy_trees,
        }
    }

    /// Vanilla graphics: the picture as OMSI 2 draws it.
    pub fn classic(&self) -> bool {
        self.graphics == "vanilla"
    }

    /// How far objects are drawn (m, 0 = no limit): `max_obj_dist`, or when that is `auto`
    /// the visible distance the launcher sets, else the original's 900 m.
    pub fn object_distance(&self) -> f32 {
        if self.max_obj_dist >= 0.0 {
            self.max_obj_dist
        } else {
            view_distance().map(|v| v as f32).unwrap_or(900.0)
        }
    }

    /// `auto` or the fraction, as the file and the log write it.
    pub fn render_scale_text(&self) -> String {
        if self.render_scale > 0.0 { format!("{}", self.render_scale) } else { "auto".into() }
    }

    /// Lighter graphics after the graphics device was lost `n` times this session: no
    /// multisampling, no SSAO, forces `texture_vram_saver` on (overriding `OMSI_FULL_GPU=1`),
    /// smaller shadow and mirror maps, fewer textures kept; a second loss cuts picture/shadows.
    pub fn apply_safe_gpu(&mut self, n: u32) {
        self.msaa = 1;
        self.ssao = false;
        self.texture_vram_saver = true;
        if omsi_render::TemporalUpscaler::parse(&self.upscaler).is_some() {
            self.upscaler = "default".into();
        }
        self.frame_generation = "off".into();
        self.shadow_size = self.shadow_size.min(2048);
        self.mirror_size = self.mirror_size.min(256);
        // (the Enhanced extras are what the driver gave up on in the reports of 0.3.42: they
        // go at once, the mode itself after a second loss)
        self.ray_tracing_on = false;
        self.rt_gi = false;
        self.cloud_shadows = false;
        self.light_glow = false;
        self.volumetric_fog = false;
        self.lamp_shadows = false;
        if self.light_shadows == "all" {
            self.light_shadows = "street".into();
        }
        if n >= 2 {
            if graphics_mode(&self.graphics) == "enhanced" {
                self.graphics = "vanilla_plus".into();
            }
            self.light_shadows = "off".into();
            self.shadows = false;
            self.shadow_size = 1024;
            self.render_scale = if self.render_scale > 0.0 { self.render_scale.min(0.75) } else { 0.75 };
            self.mirror_size = self.mirror_size.min(128);
        }
        log::warn!("safer graphics after a lost graphics device ({n}): msaa 1, SSAO off, texture memory saver on, shadows {} ({}), video memory {} of its limit, render scale {}", self.shadows, self.shadow_size, if n >= 2 { "half" } else { "two thirds" }, self.render_scale_text());
    }

    /// The announcement policy the options ask for (#4033): which of the three the game
    /// presses, and how near a stop the approach one plays. The old `auto_announce` switch
    /// stays the master one - off, nothing is pressed at all, as before.
    pub fn announce_policy(&self) -> omsi_sim::timetable_run::announce::Policy {
        let on = self.auto_announce;
        omsi_sim::timetable_run::announce::Policy {
            departure: on && self.announce_departure,
            arrival: on && self.announce_arrival,
            approach: on && self.announce_approach,
            approach_m: self.announce_approach_m,
            universal: self.announce_universal,
        }
    }

    pub fn temporal_upscaling(&self) -> Option<omsi_render::Temporal> {
        let upscaler = omsi_render::TemporalUpscaler::parse(&self.upscaler).filter(|_| !self.vr_requested() && !self.triple.enabled)?;
        let files = omsi_cfg::upscaler_files::available(&omsi_cfg::upscaler_files::program_dir());
        files.contains(&upscaler.as_str()).then(|| omsi_render::Temporal { upscaler, quality: omsi_render::TemporalQuality::parse(&self.upscale_quality) })
    }

    /// Windows' frame generation where it can run: read when the window is made and when the
    /// graphics menu applies.
    pub fn frame_generation_kind(&self) -> Option<omsi_render::FrameGenerationKind> {
        omsi_render::FrameGenerationKind::runnable(&self.frame_generation, self.temporal_upscaling(), &self.graphics_api)
    }

    /// Frame generation as asked for, with the upscaler it works with chosen (asked every frame:
    /// no file is looked at; whether the Mac can run it is found when it starts).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn frame_generation(&self) -> bool {
        let upscaler = omsi_render::TemporalUpscaler::parse(&self.upscaler).filter(|_| !self.vr_requested() && !self.triple.enabled);
        omsi_render::FrameGenerationKind::parse(&self.frame_generation).is_some_and(|k| upscaler.is_some_and(|u| k.takes(u)))
    }

    pub fn render_options(&self) -> omsi_render::RenderOptions {
        let fsr1 = self.upscaler == "fsr1";
        let render_scale = self.scene_render_scale();
        omsi_render::RenderOptions { in_window: false, msaa: self.msaa, msaa_fallback: 0, anisotropy: self.anisotropy, shadow_size: self.shadow_size, ssao: self.ssao, ssao_cheap: self.ssao_cheap, render_scale, fsr1, temporal: self.temporal_upscaling(), fsr_sharpness: self.fsr_sharpness, dlss_sharpness: self.dlss_sharpness, xr_scale: 1.0, compress_textures: self.texture_compression, gpu_texture_compression: self.gpu_texture_compression, fxaa: self.post_aa != "off", min_obj_size: self.min_obj_size, max_obj_dist: if self.light() { match self.object_distance() { d if d > 0.0 => d.min(600.0), _ => 600.0 } } else { self.object_distance() }, mirror_enhanced: self.mirror_quality == "enhanced", mirror_shadows: self.mirror_shadows, mirror_particles: self.mirror_particles, omsi_shadow_casters: self.shadow_casters == "omsi", distant_shadows: match self.shadow_distance.as_str() { "far" => 1, "farthest" => 2, _ => 0 }, shadow_blobs: self.shadow_blobs, reflections: self.reflections > 0.0, preview_only: false, studio: false, classic_only: false, no_enhanced: !matches!(graphics_mode(&self.graphics), "enhanced" | "enhanced_plus"), ray_tracing: self.ray_tracing(), rt_gi: self.ray_tracing() && self.rt_gi, light_shadows: match self.light_shadows.as_str() { "off" => 0, "all" => 2, _ => 1 }, cloud_shadows: self.cloud_shadows, light_glow: self.light_glow, volumetric_fog: self.volumetric_fog, street_light: match self.street_light.as_str() { "on" => Some(true), "off" => Some(false), _ => None }, puddle_reflections: true, max_scene: None, detailed_trees: self.detailed_trees, sun_glow: self.sun_glow, enhanced_sky: false, light: self.light() }
    }
}

#[path = "settings/values.rs"]
mod values;
pub use values::{
    WHEEL_LOCK_BUS, cab_wheel_rotation, cloud_quality, gpu_texture_compression, graphics_mode,
    light_shadows, pad_type, rain_quality, street_light, view_distance,
};
use values::{bounded_float, head_tracking_sens};

pub mod light;
#[cfg(test)]
#[rustfmt::skip]
mod tests;

#[cfg(test)]
mod renderer_migration_tests;

#[path = "settings/mirrors.rs"]
mod mirrors;
pub use mirrors::{mirror_fovs, mirror_offsets, mirror_shifts, save_mirror_state};

#[path = "settings/resolution.rs"]
mod resolution;
pub(crate) use resolution::headset_viewport;
pub use resolution::resolution_of;
use resolution::resolution_value;

#[cfg(test)]
#[path = "settings/resolution_tests.rs"]
#[rustfmt::skip]
mod resolution_tests;

#[cfg(test)]
#[rustfmt::skip]
mod right_stick_look_tests;
#[cfg(test)]
#[rustfmt::skip]
mod sim_thread_tests;
#[cfg(test)]
#[rustfmt::skip]
mod full_tank_tests;
#[cfg(test)]
#[rustfmt::skip]
mod road_snow_tests;
#[cfg(test)]
mod enhanced_sky_tests;

#[path = "settings/bus_seats.rs"]
#[rustfmt::skip]
pub mod bus_seats;

#[cfg(test)]
mod body_in_cab_tests;
#[cfg(test)]
mod others_detail_tests;
#[cfg(test)]
mod player_collisions_tests;

mod old_files;
#[path = "settings/passenger_mass.rs"]
mod passenger_mass;

#[cfg(test)]
#[path = "settings/passenger_connections_tests.rs"]
#[rustfmt::skip]
mod passenger_connections_tests;

#[cfg(test)]
#[path = "settings/pax_stop_numbers_exact_tests.rs"]
mod pax_stop_numbers_exact_tests;

#[cfg(test)]
mod axis_dead_zones_tests;
#[cfg(test)]
mod pax_late_tolerance_tests;
