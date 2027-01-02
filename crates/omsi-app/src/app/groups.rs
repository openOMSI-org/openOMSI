//! The groups of `App`'s state, one per part of the game (see `App`).

use super::*;

/// The game's sound: the audio engine and what plays through it.
pub(crate) struct SoundState {
    /// The player's bus radio as internet radio.
    pub(crate) radio: radio::Radio,
    /// The MileZero card on the navigator (settings `milezero`).
    pub(crate) milezero: crate::milezero::Milezero,
    pub(crate) switch_sound: omsi_audio::trolley::SwitchSound,
    pub(crate) audio: Option<omsi_audio::AudioEngine>,
    /// Sounds of the world around the camera (rain, footsteps).
    pub(crate) ambience: Option<ambience::Ambience>,
    /// openOMSI's ambience from recordings (settings `ambient`, `vol_ambient`).
    pub(crate) soundscape: Option<crate::soundscape::Soundscape>,
    /// Voice chat in a session (`voice_chat`), alive while the settings have it on.
    pub(crate) voice: Option<crate::voice_chat::VoiceChat>,
    /// The players whose voice this player muted (by name, kept between sessions).
    pub(crate) voice_mutes: omsi_voice::mutes::MuteList,
    /// The players whose chat and voice this player blocked (kept the same way).
    pub(crate) blocked: omsi_voice::mutes::MuteList,
    /// How far the walker's eyes are inside the player's bus, as the sound follows them
    /// (see `App::foot_sound_amount`); None when nobody walks about it.
    pub(crate) foot_in: Option<f32>,
    /// Passengers' lines whose clip is still being read, with when they were said (see the
    /// surroundings stage: spoken once read, let go after two seconds).
    pub(crate) voices_waiting: Vec<(omsi_sim::people::VoiceLine, Instant)>,
    /// The player's bus scraping along something, while it does.
    pub(crate) scrape: Option<omsi_audio::VoiceId>,
    /// Who is crying out in the player's bus, which takes the sound along.
    pub(crate) cries: Vec<(omsi_audio::VoiceId, u32)>,
}

impl SoundState {
    pub(crate) fn new(radio: radio::Radio) -> SoundState {
        SoundState {
            radio,
            milezero: Default::default(),
            switch_sound: Default::default(),
            audio: None,
            ambience: None,
            soundscape: None,
            voice: None,
            voice_mutes: crate::voice_chat::load_mutes("voice_mutes.txt"),
            blocked: crate::voice_chat::load_mutes("blocked_players.txt"),
            foot_in: None,
            voices_waiting: Vec::new(),
            scrape: None,
            cries: Vec::new(),
        }
    }
}

/// The VR headset: its session (Windows), the navigator shown in it, the cockpit pointer
/// and the picture zoom.
pub(crate) struct VrState {
    #[cfg(windows)]
    pub(crate) vr: Option<crate::openxr::Vr>,
    pub(crate) vr_nav_profiles: crate::vr_navigator::Profiles,
    pub(crate) vr_nav_edit: Option<crate::vr_navigator::Editing>,
    /// Last Windows mouse position used for the unbounded VR cockpit pointer.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) vr_cursor_physical: Option<(f32, f32)>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) vr_cursor_warp_pending: Option<(f32, f32)>,
    /// Right mouse button toggles the headset picture zoom.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) vr_zoom_active: bool,
}

/// The bus path the host check last saw.
#[derive(Default)]
pub(crate) struct HostBusCheck {
    pub(crate) path: Option<std::path::PathBuf>,
}

/// The multiplayer session: the LAN or server connection and the other players seen in it.
/// (none at the start)
#[derive(Default)]
pub(crate) struct NetState {
    pub(crate) room: crate::app_impl::rooms::RoomSwitch,
    /// Other players on foot whose avatars are drawn: their ids and figures (`kind`).
    pub(crate) remote_walkers: Vec<u32>,
    /// Where they are drawn, between two states of theirs.
    pub(crate) walker_glides: hashbrown::HashMap<u32, omsi_lan::walkers::Glide>,
    /// The player on foot is in this other player's bus (see `lan`: drawn from inside).
    pub(crate) inside_remote: Option<u32>,
    /// A dedicated server said we administer it (`admin`).
    pub(crate) is_admin: bool,
    /// What that server told its menu (`admin_panel`).
    pub(crate) admin_panel: omsi_lan::admin::panel::Panel,
    /// LAN session, and the other players' buses (drawn and heard like AI vehicles) with the
    /// chat line.
    pub(crate) lan: Option<omsi_net::LanSession>,
    /// Negotiate once per welcome/reconnect; never poll old servers every 180 frames.
    pub(crate) speed_limit_welcome: Option<u32>,
    /// Set only by the dedicated server's teleport capability response.
    /// None means an older server or a player-hosted LAN session.
    pub(crate) dedicated_teleport: Option<bool>,
    /// Where we last asked the host to move our bus.
    pub(crate) asked_move: Option<glam::DVec3>,
    /// The buses the session we host drives, from `--session-buses` (#1464), parsed once:
    /// empty, every bus.
    pub(crate) session_buses: Option<Vec<String>>,
    /// Peers whose vehicle has already been checked against `session_buses` (#1464).
    pub(crate) session_buses_checked: std::collections::HashMap<u32, String>,
    /// The host's own vehicle checked against `session_buses` (#1464), so a path is read only
    /// when the vehicle changes.
    pub(crate) host_bus_checked: Option<HostBusCheck>,
    /// Who of the other players serves our bus's cash desk (#2859): the conductor we named.
    pub(crate) crew: omsi_lan::crew::Crew,
    /// Whose bus another player is the conductor of, as each bus's driver announces it
    /// (#2859): the bus owner's number -> the conductor's.
    pub(crate) conductors: std::collections::HashMap<u32, u32>,

    pub(crate) mods_server: Option<omsi_lan::mods::Server>,
    pub(crate) succession: crate::app_impl::succession::Succession,
    pub(crate) remotes: lan::LanGame,
    /// The shared world: the host's traffic and people, sent (host) or mirrored (client).
    pub(crate) lan_world: crate::lan_world::LanWorld,
}

/// What the game talks to besides itself: the OMSI and Lua plugins, Discord, Steam, the
/// website's "playing now" and the look for a newer release.
pub(crate) struct Integrations {
    /// Keys pressed (true) and let go since the Lua plugins' last frame.
    pub(crate) plugin_keys: Vec<omsi_plugin::KeyEvent>,
    /// What happened since the Lua plugins' last frame: crashes, people knocked down,
    /// stops skipped, services and moves of the bus, trips ended, jolts, tickets sold (see
    /// `plugins::queue_event`).
    pub(crate) plugin_events: Vec<omsi_plugin::GameEvent>,
    /// The same for events whose values are tables (see `plugins::queue_event_ex`).
    pub(crate) plugin_events_ex: Vec<(&'static str, Vec<omsi_plugin::api::Value>)>,
    /// The passengers who decided about their ticket since the plugins' last frame (the
    /// `passenger_ticket` event, `AccessTicketRequest`).
    pub(crate) plugin_ticket_asks: Vec<omsi_plugin::TicketAsk>,
    /// The mouse on the script textures `.opl` plugins draw (clicked like a bus's pages).
    pub(crate) plugin_pointer: omsi_plugin::TexturePointer,
    /// The plugins' sounds playing, and whether each moves with the player's bus.
    pub(crate) plugin_voices: Vec<(u64, bool)>,
    /// What the plugins' events last saw of the game (see `plugins::Seen`).
    pub(crate) plugin_seen: crate::plugins::Seen,
    /// A plugin's `omsi.command` is running: what it does is the plugin's (the `service`
    /// event's `by`).
    pub(crate) plugin_command: bool,
    /// The Lua plugins' panels and notifications on the screen (`omsi.ui`).
    pub(crate) plugin_panels: crate::plugin_ui::PluginPanels,
    /// Discord's "Playing openOMSI" status, and when it was last brought up to date.
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    pub(crate) discord: Option<crate::discord::Discord>,
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    pub(crate) discord_t: f32,
    pub(crate) discord_max: crate::discord::ServerLimit,
    // Steamworks API layer and it's last updated time
    #[cfg(steam)]
    pub(crate) steam: Option<crate::steam::Steam>,
    /// The look for a newer release during the session (cards over the navigator).
    pub(crate) update_watch: crate::update_watch::UpdateWatch,
    /// "Playing now" on the website (None: not counted, setting `presence`).
    pub(crate) presence: Option<crate::presence::Presence>,
    /// The OMSI plugins (`plugins/*.opl`), loaded with the first frame.
    pub(crate) plugins: Option<omsi_plugin::Plugins>,
    /// The vehicle (its file) whose `[vehicle_script]` scripts are running as plugins.
    pub(crate) vehicle_scripts_of: Option<std::path::PathBuf>,
    /// The scenery objects whose Lua scripts run (see `plugin_io::object`).
    pub(crate) object_scripts: crate::plugin_io::object::ObjectScripts,
    pub(crate) remote: crate::remote::RemoteCockpit,
    pub(crate) overlay: omsi_remote::overlay::Overlay,
    pub(crate) ai: Option<omsi_ai_director::Director>,
    pub(crate) voices: Option<omsi_ai_voice::Voices>,
}

impl Integrations {
    pub(crate) fn new(
        #[cfg(steam)] steam: Option<crate::steam::Steam>,
        update_watch: crate::update_watch::UpdateWatch,
        presence: Option<crate::presence::Presence>,
    ) -> Integrations {
        Integrations {
            plugin_keys: Vec::new(),
            plugin_events: Vec::new(),
            plugin_events_ex: Vec::new(),
            plugin_ticket_asks: Vec::new(),
            plugin_pointer: Default::default(),
            plugin_voices: Vec::new(),
            plugin_seen: Default::default(),
            plugin_command: false,
            plugin_panels: Default::default(),
            discord: None,
            discord_t: 0.0,
            discord_max: Default::default(),
            #[cfg(steam)]
            steam,
            update_watch,
            presence,
            plugins: None,
            vehicle_scripts_of: None,
            object_scripts: Default::default(),
            remote: Default::default(),
            overlay: Default::default(),
            ai: None,
            voices: None,
        }
    }
}

/// How the frames go and what is measured or scripted about them: the frame rate, the
/// profile, the stutters, the frame-rate governor, the `OMSI_INPUT` script, screenshots and
/// the log.
pub(crate) struct PerfState {
    pub(crate) fps: f32,
    /// Frame generation: its count when the last second ended, and the frames it made in that second.
    pub(crate) generated: (u64, f32),
    /// Frame rate readings in a row with frame generation on and under 30 drawn frames a second;
    /// at `GENERATION_SLOW_READINGS` it is off for the drive.
    pub(crate) generation_too_slow: u8,
    /// When frame generation made its first frame this drive (None: it has made none).
    pub(crate) generation_since: Option<Instant>,
    /// Per-stage frame time accumulators (OMSI_PROFILE), seconds.
    pub(crate) profile: crate::profile_keys::ProfileTimes,
    /// `profile` as it was at the start of the last frame: what a slow frame spent where.
    pub(crate) profile_prev: crate::profile_keys::ProfileTimes,
    pub(crate) total_frames: u32,
    /// `OMSI_INPUT` script: (seconds after start, command), in order.
    pub(crate) input_script: Vec<(f32, String)>,
    /// A pending screenshot: its output path and whether touch controls are composited over it.
    /// Scripted `shot <file>` captures keep the controls for visual tests; player screenshots
    /// leave them out so the camera button produces a clean image.
    pub(crate) shot: Option<(PathBuf, bool)>,
    pub(crate) frames: u32,
    pub(crate) fps_t: Instant,
    /// The limiter's last frame boundary and the time chosen to present that frame.
    pub(crate) frame_deadline: Option<(Instant, std::time::Duration)>,
    pub(crate) present_at: Option<Instant>,
    /// One bit for each of the last eight capped frames with little time left after present.
    tight_frames: u8,
    /// What the log has said (see applog.rs).
    pub(crate) log_state: crate::applog::LogState,
    /// Frames longer than 50 ms (stutters) and the worst frame, for the exit summary.
    pub(crate) spikes: u32,
    /// When a stutter's stages were last written to the log without profiling.
    pub(crate) stutter_logged: Option<Instant>,
    /// The processor time the frame's thread had used when this frame began (s).
    pub(crate) frame_cpu: Option<f64>,
    pub(crate) worst_ms: f32,
    /// The frame-rate governor's two-second window.
    /// Window seconds, frames, time waiting on presentation/GPU and longest frame in that window.
    pub(crate) governor: (f32, u32, f32, f32),
    /// Readings in a row at the smallest render scale still waiting for the card.
    pub(crate) governor_low: u32,
    /// Readings in a row under the frame limit (two: the screen at its fastest, see `frame_pace`).
    pub(crate) under_limit: u8,
    /// Cumulative presentation wait at the previous frame, independent of OMSI_PROFILE.
    pub(crate) governor_wait_prev: f64,
    /// The simulation's steps where V-sync paces the frames.
    pub(crate) steady: crate::app_events::SteadySteps,
    /// OMSI_PROFILE: the first frame of play (the map loaded), which the warm-up counts from.
    pub(crate) play_started: Option<Instant>,
    /// OMSI_PROFILE: process CPU seconds, time and frame count once the start-up is over,
    /// for the CPU time a frame costs (the wall time says little on a busy machine).
    pub(crate) cpu_mark: Option<(f64, Instant, u32)>,
    /// OMSI_PROFILE: the CPU time of the thread that runs the frames when `cpu_mark` was
    /// taken (s), for the CPU time the frame's own steps cost.
    pub(crate) thread_cpu_mark: Option<f64>,
    /// OMSI_PROFILE: the process's retired instructions then (macOS).
    pub(crate) instructions_mark: Option<u64>,
    /// OMSI_PROFILE: the stages when the warm-up ended (15 s of play), and every frame's time
    /// since then (s), for the exit summary's percentiles (see `perf_report`).
    pub(crate) profile_mark: Option<crate::perf_report::ProfileMark>,
    pub(crate) track: crate::perf_report::RunTrack,
    pub(crate) gpu_reported: bool,
    pub(crate) frame_times: Vec<f32>,
    /// Each kept frame's stage times, `ProfKey::ALL` in order (seconds; OMSI_PROFILE only).
    pub(crate) frame_stages: Vec<f32>,
    /// OMSI_PROFILE: the session's summary has been written (`App::log_profile_summary`).
    pub(crate) profile_written: bool,
    pub(crate) overlay: crate::perf_overlay::PerfOverlay,
    /// The benchmark recording (the `bench_log` setting).
    pub(crate) bench: omsi_bench::BenchLog,
    pub(crate) texture_cut_at: Option<Instant>,
    pub(crate) optimiser: crate::optimiser::Optimiser,
    pub(crate) min_fps: crate::min_fps::MinFps,
}

#[test]
fn presentation_slack_recovers_and_resets() {
    let mut perf = PerfState::new(Vec::new(), Instant::now());
    let tight = Some(std::time::Duration::from_micros(499));
    let spare = Some(std::time::Duration::from_micros(500));
    for i in 1..=8 {
        perf.record_slack(tight);
        assert_eq!(perf.short_on_time(), i >= 4);
    }
    for i in 1..=5 {
        perf.record_slack(spare);
        assert_eq!(perf.short_on_time(), i <= 4);
    }
    for _ in 0..4 {
        perf.record_slack(tight);
    }
    assert!(perf.short_on_time());
    perf.record_slack(None);
    assert!(!perf.short_on_time());
}

impl PerfState {
    /// With less than half of the 1 ms present reserve left on at least
    /// four of eight frames, keep the CPU and GPU running in parallel.
    pub(crate) fn short_on_time(&self) -> bool {
        self.tight_frames.count_ones() >= 4
    }

    /// Sample the time left *after* present, even when skipping the GPU
    /// wait. Once spare time returns, resume spacing finished pictures.
    pub(crate) fn record_slack(&mut self, remaining: Option<std::time::Duration>) {
        self.tight_frames = match remaining {
            Some(left) => (self.tight_frames << 1) | u8::from(left.as_micros() < 500),
            None => 0,
        };
    }

    /// Nothing measured yet: the `OMSI_INPUT` script to play and when the frame count began.
    pub(crate) fn new(input_script: Vec<(f32, String)>, fps_t: Instant) -> PerfState {
        PerfState {
            fps: 0.0,
            generated: (0, 0.0),
            generation_too_slow: 0,
            generation_since: None,
            profile: Default::default(),
            profile_prev: Default::default(),
            total_frames: 0,
            input_script,
            shot: None,
            frames: 0,
            fps_t,
            frame_deadline: None,
            present_at: None,
            tight_frames: 0,
            log_state: Default::default(),
            spikes: 0,
            stutter_logged: None,
            frame_cpu: None,
            worst_ms: 0.0,
            governor: (0.0, 0, 0.0, 0.0),
            governor_low: 0,
            under_limit: 0,
            governor_wait_prev: 0.0,
            steady: Default::default(),
            play_started: None,
            cpu_mark: None,
            thread_cpu_mark: None,
            instructions_mark: None,
            profile_mark: None,
            track: Default::default(),
            gpu_reported: false,
            profile_written: false,
            frame_times: Vec::new(),
            frame_stages: Vec::new(),
            overlay: crate::perf_overlay::new(),
            bench: omsi_bench::BenchLog::with_cpu_sources(
                crate::startup::process_cpu_seconds,
                crate::startup::thread_cpu_seconds,
            ),
            texture_cut_at: None,
            optimiser: Default::default(),
            min_fps: Default::default(),
        }
    }
}

/// The drawing around the renderer: the wgpu instance and surface, the tile streaming, the
/// bus mirrors, the window's visibility and what stands in for it, and the view sync's
/// state.
pub(crate) struct GfxState {
    pub(crate) instance: Option<wgpu::Instance>,
    pub(crate) bootstrap: Option<super::WindowBootstrap>,
    pub(crate) loading: omsi_loading::LoadingScreenController,
    pub(crate) map_opening: Option<super::MapOpening>,
    pub(crate) session_build: Option<super::SessionBuild>,
    pub(crate) surface: Option<SurfaceState<'static>>,
    /// Tile streaming around the camera (the window's default).
    pub(crate) streamer: Option<tiles::Streamer>,
    /// The window spans the triple screen's three monitors: fullscreen would shrink it to one.
    pub(crate) spanned: bool,
    /// Mirror pictures due (see `MIRROR_RATE`).
    pub(crate) mirror_budget: f32,
    /// The frame time the mirrors' count a frame follows (see `mirror_updates`).
    pub(crate) mirror_dt: f32,
    pub(crate) mirrors_seen: usize,
    pub(crate) mirrors_planned: usize,
    /// Mirror pictures the last redraw took, for the performance details line.
    pub(crate) mirrors_drawn: usize,
    /// The mirrors the panels show, drawn every frame (kept for its room).
    pub(crate) mirror_panel_cams: Vec<usize>,
    /// With no real-time reflections: the bus whose mirrors are frozen (see
    /// `MIRROR_FREEZE_REDRAW`).
    pub(crate) frozen_mirrors: Option<FrozenMirrors>,
    /// The mirror panels laid over the picture (see `mirror_hud`).
    pub(crate) mirror_hud: crate::mirror_hud::MirrorHud,
    /// The window is minimised or out of sight, as its events last said.
    pub(crate) window_hidden: bool,
    /// OMSI 2's route arrows over the road (the `nav_dynamic_arrows` setting).
    pub(crate) route_arrows: crate::route_arrows::RouteArrows,
    /// The plugins' cables (`omsi.cable`) and cameras in the scene.
    pub(crate) plugin_drawn: crate::plugin_io::Drawn,
    /// The plugins' own meshes in the world (`omsi.mesh`).
    pub(crate) plugin_meshes: omsi_scene::plugin_meshes::PluginMeshes,
    /// Frames the window was hidden for (they are not drawn).
    pub(crate) hidden_frames: u32,
    /// Stand-in for the window's frame while the window is hidden (OMSI_RENDER_OCCLUDED).
    pub(crate) stand_in: Option<wgpu::Texture>,
    /// What the renderer shows of the AI traffic and the people (`view_sync`): their
    /// renders, kept apart from `session.traffic` and `session.humans`.
    pub(crate) sim_view: crate::view_sync::SimView,
    /// The window's start while its renderer is still being built (see `WindowStart`).
    pub(crate) starting: Option<super::WindowStart>,
}

/// The camera's state besides the camera itself: the head turned and zoomed per view, the
/// switch between cameras, the outside camera's distance, the free camera's speed and the
/// pedestrian view.
pub(crate) struct ViewState {
    /// The map is open but the first area is still loading: the view to start with.
    pub(crate) starting: Option<Camera>,
    pub(crate) speed: f32,
    /// The idle head sway waiting where it is while the cursor is on a control
    /// (see `head_idle::Hold`).
    pub(crate) head_idle_hold: crate::head_idle::Hold,
    pub(crate) eyes: crate::app_events::EyeBlend,
    /// OMSI's pedestrian ("ego") view: the free camera walking at eye height on whatever
    /// people stand on (`view_set_ego`, F11).
    pub(crate) ego: bool,
    /// The bus as the free camera rides with it (the keys handed to the bus in the free
    /// view, #633): where it is drawn this frame, and where it was last frame.
    pub(crate) free_ride: FreeRide,
    /// The AI vehicle the free camera follows (#5274), and its ride along with it.
    pub(crate) follow: Option<u64>,
    pub(crate) follow_ride: FreeRide,
    /// The player's flashlight is on (Alt+F, `flashlight` in keyboard.cfg's `[game]`): a lamp
    /// held at the eye that shines where the view looks, in every view.
    pub(crate) flashlight: bool,
    pub(crate) flashlight_aim: Option<glam::Vec3>,
    /// The camera is in the own bus's cab this frame (see RedrawRequested).
    pub(crate) in_cab: bool,
    pub(crate) heard_inside: bool,
    /// How far the player has turned the head (driver, passenger) or swung the outside
    /// camera around the bus, and how far that camera sits from it.
    pub(crate) look: (f32, f32),
    /// Where the view is drawn between that angle and the one of the frame before: the way
    /// the mouse (or the stick, or the keys) went is eased in, so the head glides to the
    /// angle asked for rather than jumping to it (`look_smoothing_ms`; 0 keeps it equal to
    /// `look`). Only the camera reads this - everything that turns the view writes `look`.
    pub(crate) look_smooth: (f32, f32),
    /// Each view keeps its own `look` (as OMSI's cameras do): turning the outside camera
    /// (F3) leaves the driver's head (F1) where it was. `look_view` is the view `look`
    /// belongs to now; see `App::sync_view_look`.
    pub(crate) view_looks: std::collections::HashMap<String, (f32, f32)>,
    pub(crate) look_view: String,
    /// Smooth switch between two cockpit cameras (arrow keys), see `CamBlend`.
    pub(crate) cam_blend: CamBlend,
    /// The zoom of the views inside the bus (driver, passenger): their field of view is
    /// the camera's times this (the mouse wheel, + and -, a pinch), per view.
    pub(crate) view_zoom: std::collections::HashMap<String, f32>,
    pub(crate) zoom_hold: crate::app_impl::ZoomHold,
    /// The zoom each camera of a view was left with (by `App::look_key`), put back when it
    /// is taken again: each of Omsi.exe's cameras keeps its own (#2183).
    pub(crate) cam_zooms: std::collections::HashMap<String, f32>,
    /// Eased Space return in flight (F1 only): ((look from), (zoom from), seconds in,
    /// look key it started from). A hand on the view cancels it; other views reset
    /// instantly. If the camera changes mid-glide, the originating camera is
    /// finalized straight ahead instead of keeping a partial angle.
    pub(crate) f1_reset: Option<((f32, f32), f32, f32, String)>,
    /// The driver's view of this bus turned by the view editor (degrees, on top of the
    /// look), and its field of view there (None: the camera's own or the setting's).
    pub(crate) view_yaw: f32,
    pub(crate) view_fov: Option<f32>,
    /// The other views of this bus as the player changed them, and those added (#5150).
    pub(crate) own_views: std::sync::Arc<omsi_vehicle::own_views::OwnViews>,
    /// How far the player set the outside camera (None: the bus's own distance).
    pub(crate) orbit: Option<f32>,
    /// The cinematic camera, while it films the bus from the outside view.
    pub(crate) cinema: Option<crate::cinematic::Director>,
    /// The recording of the drive, and the replay while it is shown (#902).
    pub(crate) replay: crate::app_impl::replay::Replay,
}

impl ViewState {
    /// How far the outside camera is asked to stand from the bus.
    pub(crate) fn orbit_dist(&self, player: Option<&Player>) -> f32 {
        self.orbit
            .unwrap_or_else(|| player.map_or(ORBIT_DEFAULT, |p| p.orbit_default()))
    }
}

/// What the player's hands and head do: the keys and buttons held, the cursor, mouse and
/// controller driving, head tracking, the phone's touch controls and the switch being
/// dragged.
pub(crate) struct InputState {
    pub(crate) cursor: (f32, f32),
    pub(crate) window_focused: bool,
    /// The window lost the focus or was minimised or hidden: the keyboard and the mouse
    /// work nothing until it has the focus again (`App::input_lost` / `input_back`).
    pub(crate) input_away: bool,
    pub(crate) keys: hashbrown::HashSet<KeyCode>,
    /// Door trigger groups currently held by the Shift+number shortcut. Keeping the
    /// release until physical key-up prevents latched button states and door chatter.
    pub(crate) door_key_triggers: hashbrown::HashMap<KeyCode, Vec<String>>,
    /// The key or mouse button held for the momentary high-beam flash (#2184). Its release
    /// ends the flash even when the chord has changed since the press.
    pub(crate) headlight_flash_scan: Option<i32>,
    /// Whether a full-beam flash is held, by a key, a button or a controller (#2184).
    pub(crate) headlight_flash_active: bool,
    pub(crate) mouse_look: bool,
    /// The left and right mouse buttons held.
    pub(crate) buttons_held: (bool, bool),
    /// The middle button held (looks round; the right button zooms).
    pub(crate) mmb_held: bool,
    /// The right button (or both) held: OMSI's mouse zoom (0x82c5f8) - moving the mouse up
    /// widens the view in the bus or takes the outside camera further away, by the value at
    /// the press over 500 pixels: (the cursor's height then, the zoom or distance then).
    pub(crate) both_drag: Option<(f32, f32)>,
    /// Seconds Ctrl+Shift+Page Up/Down has been held (the clock runs faster the longer).
    pub(crate) clock_hold: f32,
    /// A controller button held for looking left, right, up, down (`view_look_*`).
    pub(crate) pad_look: [bool; 4],
    pub(crate) pad_repeat: Vec<String>,
    /// The gamepad in the menus, and what it asked of them this frame.
    pub(crate) menu_pad: omsi_input::pad_now::MenuPad,
    pub(crate) menu_presses: Vec<omsi_input::pad_now::MenuPress>,
    /// Seconds until the gear the bus took is told (`App::gear_answer`).
    pub(crate) gear_asked: Option<f32>,
    /// A controller button held for the multiplayer bus radio (`voice_radio`).
    pub(crate) pad_voice_radio: bool,
    /// The same for the nearby talk key (`voice_nearby`).
    pub(crate) pad_voice_nearby: bool,
    /// A controller button held for `view_zoom_in`, `view_zoom_out`, `view_zoom_hold`.
    pub(crate) pad_zoom: [bool; 3],
    /// The arrow keys, and the look left/right keys or buttons, turned the head (a glance that
    /// comes back when they are let go), in the view named (`look_view`).
    pub(crate) glance: ([bool; 2], String),
    /// Head tracking (Settings → head tracking), started with the first frame that wants it.
    pub(crate) headtrack: Option<crate::headtrack::HeadTracker>,
    /// The head tracker's pose made calm for the camera, frame by frame.
    pub(crate) head_filter: crate::head_filter::HeadFilter,
    /// When head tracking last failed to start (tried again a few seconds later).
    pub(crate) headtrack_failed: Option<std::time::Instant>,
    /// Last TrackIR/OpenTrack output scales, used to keep the displayed camera position
    /// fixed while a sensitivity slider is changed.
    pub(crate) headtrack_scale_last: Option<[f32; 6]>,
    /// Per-axis compensation for a live sensitivity change.
    pub(crate) headtrack_scale_bias: [f32; 6],
    /// Last inversion state; inversion is a direction change, not a new camera origin.
    pub(crate) headtrack_invert_last: Option<[bool; 6]>,
    /// Steering wheels, pedals, joysticks and gamepads (`Inputs/gamectrler.cfg`).
    pub(crate) controllers: Option<crate::controllers::Controllers>,
    /// The cab wheel's shaking for a player without force feedback (#3555).
    pub(crate) wheel_shake: crate::cab_wheel_shake::WheelShake,
    /// OMSI's mouse control (`toggel_mouse_ctrl`, O): the cursor's place steers (across) and
    /// works the pedals (up throttle, down brake).
    pub(crate) mouse_drive: bool,
    /// Mouse steering: the steering it gives (fraction of the full lock) and how long (s)
    /// it still eases in after being switched on (OMSI: a second, see app_events).
    pub(crate) mouse_steer: (f32, f32),
    /// Mouse steering's own point, past the window's edges too, and the cursor held while
    /// the mouse steers. OMSI divides the width by the speed, and at 30 km/h the edge of the
    /// screen was a third of the lock, with nowhere further to move (app_impl/mouse_grab.rs).
    pub(crate) mouse_grab: crate::app_impl::MouseGrab,
    /// Where the cursor steered when the right button began to look round: it goes back
    /// there when the button is let go, so the wheel does not jump to where looking left it.
    pub(crate) steer_cursor: Option<(f32, f32)>,
    /// The cursor is put in the middle of the window before the mouse steers for the first
    /// time (a game started with the mouse steering on: wherever the cursor was, the wheel
    /// turned and the bus drove off on full throttle).
    pub(crate) center_cursor: bool,
    /// `OMSI_INPUT`'s `cruise <km/h>`: the player's bus held at this speed (m/s) along its
    /// heading until its next crash (the count of crashes when it began), for collision tests.
    pub(crate) cruise: Option<(f32, u32)>,
    /// The autopilot, while it drives the player's bus (#1027).
    pub(crate) autopilot: Option<crate::app_impl::autopilot::AutoDrive>,
    /// Looking round with a mouse button: the cursor locked and hidden where it stands and
    /// the view turned by the mouse's own movement (`App::sync_look_hold`); `true`: the look
    /// locked it itself, `false`: it was the mouse steering's locked cursor already.
    pub(crate) look_lock: Option<bool>,
    /// The cursor hidden while a controller drives: where it stood.
    pub(crate) cursor_hidden: Option<(f32, f32)>,
    pub(crate) cursor_stale: bool,
    /// The wheel's place when it last counted as moved.
    pub(crate) last_ctl_steer: Option<f32>,
    /// The player's bus's cab-wheel lock to lock (`cab_wheel_lock_to_lock`) and what it was
    /// found for (the vehicle type, the rotation override, the axle lock): read from the
    /// model's animations once, not every frame (#4154).
    pub(crate) cab_wheel_lock: Option<((usize, u32, u32), Option<f32>)>,
    /// The mouse's throttle and brake (eased in with the steering).
    pub(crate) mouse_pedals: (f32, f32),
    /// The speed mouse steering divides by, smoothed.
    pub(crate) mouse_kmh: f32,
    /// When the mouse wheel last zoomed the view: a turn of the wheel that goes on zooms on,
    /// also where the zoom has brought a cockpit switch under the cursor (#1224).
    pub(crate) wheel_zoomed_at: Option<std::time::Instant>,
    /// The free camera's keys handed to the bus (`view_camera_keys_toggle`, #1779): W, A, S,
    /// D, Q, E, Space, Shift and the arrows drive and work the bus in the free view, the
    /// mouse still turns the camera.
    pub(crate) camera_keys_off: bool,
    /// The speed a gamepad stick's steering divides by, smoothed (as `mouse_kmh`).
    pub(crate) pad_kmh: f32,
    /// Where a gamepad stick turns the wheel to, smoothed (`pad_steer_smooth`).
    pub(crate) pad_steer_target: f32,
    /// OMSI's global key actions from `Inputs/keyboard.cfg` ([game]).
    pub(crate) game_keys: Vec<omsi_content::KeyBinding>,
    /// Keys (DirectInput scan codes, no modifier) the player bound on the Controls page to
    /// something the original's keyboard.cfg does not have there: a driving preset (W A S D,
    /// the arrows) leaves them alone - D bound to the gearbox is the gearbox, not "steer right".
    pub(crate) own_keys: std::collections::HashSet<i32>,
    /// The same for keys held with Shift (a Shift+number of the player's own is not a door key).
    pub(crate) own_shift: std::collections::HashSet<i32>,
    /// The left button is held on a switch: mouse movement turns it.
    pub(crate) dragging: bool,
    /// The left button is held on a page of the bus (an `[htmltexture]`): its script texture
    /// index and the place on it the pointer was last seen.
    pub(crate) html_pressed: Option<(usize, f32, f32)>,
    /// The same for a page of a scenery object: its map id, script texture index and place.
    pub(crate) html_object_pressed: Option<(i64, usize, f32, f32)>,
    /// The currently held scenery object switch: its map id and event name.
    pub(crate) pressed_scenery_object: Option<(i64, String)>,
    pub(crate) pressed_placed: Option<u64>,
    /// Cursor movement (logical pixels) while dragging a switch, not yet handed to the
    /// script: `<event>_drag` fires once a frame with it (see `Player::drag`).
    pub(crate) drag_delta: (f32, f32),
    /// The mouse cursor currently shows the hand (it is over a switch).
    pub(crate) cursor_kind: u8,
    /// The on-screen controls of a phone (see `touch.rs`).
    pub(crate) touch: crate::touch::Touch,
}

/// What is open over the picture and how it is being worked: the start and game menus with
/// their lists and drop-downs, the object editor, the vehicle placer, the tutorial, the
/// hover, the HUD, the navigator and the timetable.
pub(crate) struct MenuState {
    /// The game menu's vehicle chooser is open, with this vehicle chosen (index into
    /// `vehicle_list`), and the vehicles it offers (name, path).
    pub(crate) chooser: Option<usize>,
    /// The object editor, while it is on (`crate::editor`).
    pub(crate) editor: Option<crate::editor::Editor>,
    pub(crate) vehicle_list: Vec<(String, String)>,
    /// The drop-down open over a row of the settings window, if one is.
    pub(crate) dropdown: Option<crate::game_lists::Dropdown>,
    /// A value of the open settings window really changed (set by `option_do` and the
    /// like): its list is out of date (see `App::list_adjust`).
    pub(crate) list_dirty: bool,
    /// Original graphics values until the player confirms or cancels.
    pub(crate) graphics_before: Option<crate::game_lists::GraphicsBefore>,
    pub(crate) graphics_apply: Option<crate::game_lists::GraphicsApply>,
    /// The resume-time confirmation popup over the pause menu: `Some(apply)` is its chosen button.
    pub(crate) graphics_popup: Option<bool>,
    /// The open settings window's page titles, kept for a moment (asked every frame, see
    /// `game_lists::page_titles`).
    pub(crate) page_titles: std::cell::RefCell<crate::game_lists::TitlesCache>,
    /// Installed weather names, loaded once for online snapshots or local administration.
    pub(crate) online_weather: std::cell::OnceCell<Vec<(String, String)>>,
    /// (manufacturer, type) of each vehicle of `vehicle_list`, by its path.
    pub(crate) vehicle_meta: std::collections::HashMap<String, (String, String)>,
    /// What is open in the list of the vehicles to place, and the line last chosen in it.
    pub(crate) place_list: crate::game_lists::place_list::State,
    /// (description, standard paint's name) of each vehicle of `vehicle_list`, by its path.
    pub(crate) vehicle_about: std::collections::HashMap<String, (String, String)>,
    pub(crate) hud: Option<hud::Hud>,
    /// The route navigator (ETS2-style map in a corner).
    pub(crate) navigator: Option<navigator::Navigator>,
    pub(crate) menu: Option<menu::Menu>,
    pub(crate) hover_look: crate::app_impl::HoverLook,
    /// The cockpit switch the cursor is over, shown in the HUD.
    pub(crate) hover: Option<String>,
    /// The part under the cursor when it is not a switch, so the HUD can say so.
    pub(crate) hover_part: Option<String>,
    /// A `[mouseevent]` mesh is under the cursor (named in `hover` or not): the hand cursor.
    pub(crate) hover_hand: bool,
    /// The game menu (Escape, OMSI's `open_mainmenue`): the chosen line of it.
    pub(crate) game_menu: Option<usize>,
    /// The first line of the game menu (or chooser) shown, when a finger has scrolled it
    /// (in lines, fractional while dragged); `None`: the chosen line is kept in view.
    pub(crate) menu_top: Option<f32>,
    pub(crate) menu_scroll_drag: bool,
    /// The scroll bar of an open drop-down held with the mouse: where on its thumb it was
    /// taken (pixels from the thumb's top).
    pub(crate) dd_scroll_drag: Option<f32>,
    /// The same for the scroll bar of the timetable beside a line's tours.
    pub(crate) pane_scroll_drag: Option<f32>,
    /// The timetable beside the tours scrolled with the wheel: (the tour's line in the list,
    /// the first stop shown).
    pub(crate) pane_scroll: Option<(usize, usize)>,
    /// The digits of a time being typed in the world page of the game menu (None: not typing).
    pub(crate) menu_edit: Option<String>,
    /// (loaded at the start of the next frame, where the event loop can end this session)
    pub(crate) load_request: Option<std::path::PathBuf>,
    pub(crate) menu_edit_icao: bool,
    /// The WebSocket host allow-list being edited in the game options (0..2).
    pub(crate) menu_edit_ws_host: Option<usize>,
    /// The fleet number being edited in the vehicle page
    pub(crate) menu_edit_number: bool,
    /// The plate being edited in the vehicle page
    pub(crate) menu_edit_ident: bool,
    /// `menu_edit` is the search of the open list being typed (see `game_lists::searchable`).
    pub(crate) menu_edit_search: bool,
    pub(crate) streets_seen: usize,
    /// The search the open list is filtered by (empty: none).
    pub(crate) menu_search: String,
    /// The vehicle being chosen in "Place a vehicle" takes the place of the one driven
    /// (the game menu's "Swap for another vehicle", #728).
    pub(crate) swap_pending: bool,
    pub(crate) swapped: crate::depot_bus::Swapped,
    /// The taking of a server's parked bus under way (`on_foot::parked`).
    pub(crate) parked_transfer: Option<crate::on_foot::ParkedTransfer>,
    /// The vehicle chosen being read on a worker thread (see `App::place_vehicle`).
    pub(crate) pending_placement: Option<crate::spawn::PendingPlacement>,
    /// The line of the open list whose slider the mouse button holds (it follows the cursor).
    pub(crate) menu_drag: Option<usize>,
    /// The keyboard chose the line of the menu last (the mouse moved since: false), so the
    /// chosen line is shown lit; with the mouse only the line under it is.
    pub(crate) menu_kbd: bool,
    /// The next click on the city map puts the bus there (Esc → Move the bus on the map).
    pub(crate) teleport_pick: bool,
    pub(crate) map_place_from: Option<(glam::DVec2, [f32; 2])>,
    /// The game's own panels: the quick menu, the trip summary, the destination form, the
    /// view editor (`game_panels`).
    pub(crate) game_panels: crate::game_panels::GamePanels,
    /// The tutorial being run (`--tutorial`), loaded on the first frame.
    pub(crate) tutorial: Option<crate::tutorial::Tutorial>,
    /// The mouse wheel over the menu, notches not yet turned into lines.
    pub(crate) wheel_acc: f32,
    /// The object editor: an object dragged with the mouse; seconds to the next resend of
    /// all edits to the others (LAN host); the copies the host made, as this client shows them.
    pub(crate) editor_drag: bool,
    pub(crate) editor_sync_t: f32,
    pub(crate) remote_added: std::collections::HashMap<i64, crate::scene::TileGpu>,
    /// Placing a vehicle with the mouse (the spawner): see `placing`.
    pub(crate) placing: Option<crate::placing::Placing>,
    /// The chooser shows the administration's lines (label, action) instead of vehicles.
    pub(crate) admin_list: Option<Vec<(String, String)>>,
    /// Which of the game menu's lists `admin_list` holds (see `game_lists`).
    pub(crate) list_kind: Option<crate::game_lists::ListKind>,
    /// What stands beside a line's tours while they are listed.
    pub(crate) duty_page: Option<crate::game_lists::duty_page::DutyPage>,
    /// A binding chosen in the pause menu that is waiting for the next physical key:
    /// (true: [game], false: [vehicles], index in that section).
    pub(crate) key_capture: Option<(bool, usize)>,
    pub(crate) key_ask: Option<crate::game_lists::key_page::KeyAsk>,
    pub(crate) ctrl_add_action: bool,
    /// Whether the game stood paused before the menu opened (closing it goes back to that).
    pub(crate) menu_prev_pause: bool,
    /// OMSI's information bar (`view_toggle_informationdisplay`, Ctrl+Y): time, speed, the
    /// air and cabin temperatures, the passengers aboard, the trip and its next stop along
    /// the top of the picture.
    pub(crate) info_bar: bool,
    pub(crate) clean_screen: bool,
    /// OMSI's timetable window (`view_set_schedule`, Insert).
    pub(crate) timetable: bool,
    pub(crate) hud_resize: Option<(usize, f32, [f32; 2], f32)>,
    /// The mouse arranges the panels (`hud_arrange`), and the one it holds: which, where it
    /// was taken and its size.
    pub(crate) hud_arrange: bool,
    pub(crate) hud_drag: Option<(usize, [f32; 2], [f32; 2])>,
    /// The notifications on the screen (the server's `notify`, the plugins', the update
    /// check's and the game's own), oldest first.
    pub(crate) notices: Vec<crate::ui::Notice>,
    /// What the game tells the driver to do, turned into notifications when it starts.
    pub(crate) note_watch: crate::ui::NoteWatch,
}

/// The simulated session besides the map, the player's bus and the clock: the other
/// vehicles, the AI traffic and people, the duty and timetable, the weather and the wet
/// roads, the driver's career and the player on foot.
pub(crate) struct SessionState {
    /// A situation's further vehicles and those placed from the game menu, standing.
    pub(crate) placed: Vec<Player>,
    /// The sim date and the season's texture folder the loaded world shows (see
    /// `follow_date`).
    pub(crate) world_day: Option<(i32, Option<String>)>,
    pub(crate) traffic: Option<traffic::Traffic>,
    /// The scripts and variables of the map's scripted scenery objects (the world's tile
    /// loader hands them over, see `World::scenery_sync`).
    pub(crate) scenery: omsi_sim::scenery::SceneryState,
    pub(crate) schedule: Option<schedule::Schedule>,
    /// The map's timetable read for the menu while it does not run (timetable traffic off):
    /// its lines and tours can be looked at and picked, as in OMSI 2. Picking a duty makes
    /// it `schedule`, without timetable buses (`timetable_for_duty`).
    pub(crate) timetable_book: Option<schedule::Schedule>,
    pub(crate) humans: Option<humans::Humans>,
    pub(crate) duty: Option<schedule::PlayerDuty>,
    /// The duty was told the places of the stops beyond the loaded tiles.
    pub(crate) duty_places: bool,
    pub(crate) rain: rain::Rain,
    /// The player's bus's cabin air and the condensation on its glass.
    pub(crate) cabin_air: crate::condensation::CabinAir,
    /// What the tyres throw up from the water on the roads (see `puddles`).
    pub(crate) spray: puddles::Spray,
    pub(crate) lamps_on: Option<bool>,
    pub(crate) populate_t: f32,
    pub(crate) humans_populate_t: f32,
    /// The traffic put out vehicles or departures this frame (`populate_seen` /
    /// `schedule_tick`, or a slice of them): the people's own filling of the map waits a
    /// frame, so that the two never land in the same frame.
    pub(crate) traffic_heavy_frame: bool,
    pub(crate) first_populate: bool,
    pub(crate) envir: Option<omsi_content::Envir>,
    pub(crate) weather: Option<omsi_content::weather::Weather>,
    /// How far the clock was set since the timetable was last put out again (s; see
    /// `shift_clock`).
    pub(crate) clock_jump: f64,
    /// The bus whose seat (`settings::bus_seats`) `settings.seat` holds now.
    pub(crate) seat_bus: String,
    /// The player out of the seat, walking about (`on_foot`).
    pub(crate) on_foot: Option<crate::on_foot::OnFoot>,
    /// Where the bus last stood on the ground (and facing where): it is put back there when
    /// it falls through the world (see `admin::guard_fall`).
    pub(crate) safe_pose: Option<(glam::DVec3, f64)>,
    /// Seconds since `safe_pose` was taken.
    pub(crate) safe_age: f32,
    /// A time of day the bus's script wrote (`(S.S.Time)`), for the clock at the next frame.
    pub(crate) pending_time: Option<f64>,
    pub(crate) autosave: crate::app_impl::saves::Autosave,
    /// The fuel pump or the bus wash running (`run_service`).
    pub(crate) pumping: Option<Pumping>,
    /// The driver's personnel file and this session's statistics.
    pub(crate) career: career::Career,
    pub(crate) depot_base: omsi_launcher_lib::depot::Outing,
    pub(crate) depot_prev: Option<crate::depot_bus::DepotSwitch>,
    pub(crate) depot_ids: crate::depot_bus::DepotIds,
    /// The duty's stops with their times as driven, kept in a file (`journey`).
    pub(crate) journey: Option<crate::journey::Journey>,
    /// How wet the roads are (0..1), built up by rain and dried by the sun.
    pub(crate) wetness: f32,
    /// How far the cloud cover has drifted with the wind (fractions of its tiling), summed
    /// up frame by frame so that a change of wind does not throw the sky around.
    pub(crate) cloud_drift: [f64; 4],
    /// A change of weather coming in (see `weather_cycle`).
    pub(crate) weather_blend: Option<crate::weather_cycle::Blend>,
    /// The weather cycle, when the weather chosen is `cycle`.
    pub(crate) weather_cycle: Option<crate::weather_cycle::Cycle>,
    /// The METAR sync's download under way (see `tick_metar`), and the seconds to the next one.
    pub(crate) metar_rx: Option<std::sync::mpsc::Receiver<Option<omsi_content::weather::Weather>>>,
    /// The current METAR receiver is a single manual fetch rather than the continuous sync.
    pub(crate) metar_once: bool,
    pub(crate) metar_next: f64,
    pub(crate) tomorrow: crate::weather_tomorrow::Tomorrow,
    /// The sky's cloud type and the physical weather model (see `weather_setup::SkyState`).
    pub(crate) sky: crate::weather_setup::SkyState,
}

/// The fuel pump or the bus wash running (`SessionState::pumping`).
#[derive(Clone, Copy)]
pub(crate) struct Pumping {
    /// "refuel" or "wash".
    pub(crate) kind: &'static str,
    /// The seconds the tank or the dirt has not changed (it ends after `SERVICE_SETTLE`).
    pub(crate) idle: f32,
    /// The litres in the tank (the % of a battery) when the pump started (the `service` event's amount).
    pub(crate) from: f32,
    /// Who started it (the `service` event's `by`).
    pub(crate) by: &'static str,
}

/// A bus's place and heading.
/// The bus (its `uid`, so a ride never carries over to another one), its place and heading.
pub(crate) type BusPose = (u64, glam::DVec3, f64);

/// The bus the free camera rides with (#633).
#[derive(Default, Clone, Copy)]
pub(crate) struct FreeRide {
    /// Where the frame draws it (set while it stands at its drawn pose, taken by the ride).
    pub(crate) drawn: Option<BusPose>,
    /// Where it was last frame while the camera rode with it; None flying on its own.
    pub(crate) last: Option<BusPose>,
}
