//! The window's game: `App`, its state and its per-frame work.

use super::*;

mod groups;
pub(crate) use groups::*;
mod parts;
mod session_setup;
pub(crate) use parts::*;
pub(crate) use session_setup::SessionBuild;
use session_setup::SessionEntry;

const SLOW_UPLOAD_MB_S: f64 = 300.0;

use omsi_loading::{Phase, Progress};

type OpenedMap = Result<(World, Camera, DVec3)>;
pub(crate) type MapOpening = std::thread::JoinHandle<OpenedMap>;

pub(crate) struct WindowBootstrap {
    instance: Option<std::thread::JoinHandle<wgpu::Instance>>,
    show: bool,
    resolution: Option<(u32, u32)>,
}

/// The game window's start while its renderer is being built (see `App::create_window`).
#[rustfmt::skip]
pub(crate) struct WindowStart {
    start: crate::startup::RendererStart,
    /// The map of a session given on the command line, opened on a worker meanwhile.
    world: Option<MapOpening>,
    /// The window was made hidden: it is shown with its first picture.
    show: bool,
    tries: u32,
    /// A surface was made on the device at the start (see `window_ready`).
    had_surface: bool,
    /// The bar's place, in thousandths: a new group of shaders never takes it back.
    shaders: usize,
}

/// The log's word on the window's first picture (how long the start took to show anything).
/// (A hidden window's - OMSI_HIDDEN_WINDOW - is drawn and not shown: said all the same.)
#[rustfmt::skip]
fn first_picture(started: Instant, shown: bool) {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if (shown || omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set())
        && !SAID.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        log::info!(
            "window: first picture {} {:.2} s after the start",
            if shown {
                "shown"
            } else {
                "drawn (the window is hidden)"
            },
            started.elapsed().as_secs_f64()
        );
    }
}

#[rustfmt::skip]
pub(crate) struct App {
    pub(crate) args: Args,
    /// What draws the picture besides the renderer and the scene (see `GfxState`).
    pub(crate) gfx: GfxState,
    pub(crate) window: Option<Arc<Window>>,
    pub(crate) renderer: Option<Renderer>,
    /// The VR headset and what goes with it (see `VrState`).
    pub(crate) xr: VrState,
    pub(crate) scene: Option<Scene>,
    pub(crate) camera: Option<Camera>,
    pub(crate) player: Option<Player>,
    /// The simulated world around the player's bus (see `SessionState`).
    pub(crate) session: SessionState,
    /// The menus, lists, editor and on-screen panels (see `MenuState`).
    pub(crate) menus: MenuState,
    pub(crate) world: Option<Arc<World>>,
    /// Where the camera looks from and to, per view (see `ViewState`).
    pub(crate) cam: ViewState,
    /// Chat, mouse-over names and name tags (Inter).
    pub(crate) ui: Option<ui::Ui>,
    /// Frame timing, profiling and the test hooks (see `PerfState`).
    pub(crate) perf: PerfState,
    /// What the game sounds out: the engine, the world around, the radio, the voice chat.
    pub(crate) sound: SoundState,
    pub(crate) clock: omsi_sim::SimClock,
    pub(crate) started: Instant,
    pub(crate) view: String,
    /// The keyboard, the mouse, controllers, head tracking and touch (see `InputState`).
    pub(crate) input: InputState,
    pub(crate) last: Instant,
    /// The simulation stands still (OMSI's `sim_pause`, P, or the menu): nothing moves,
    /// the clock stops, the picture and the camera go on.
    pub(crate) paused: bool,
    /// Plugins and the services outside the game (see `Integrations`).
    pub(crate) integrations: Integrations,
    /// The multiplayer session and the other players (see `NetState`).
    pub(crate) net: NetState,
    /// Last workshop / fuel pump / wash message, and how long it still shows.
    pub(crate) service_msg: Option<(String, f32)>,
    pub(crate) settings: settings::Settings,
    /// The exit is under way.
    pub(crate) exiting: bool,
    /// The pause menu, its windows and the photo mode, drawn with the launcher's toolkit.
    pub(crate) shell: crate::shell::Shell,
    /// The photo mode, while it is on.
    pub(crate) photo: Option<crate::photo::Photo>,
    /// The photo mode's settings, kept from one photo to the next in the session.
    pub(crate) photo_settings: Option<crate::photo::Settings>,
    /// The developer tools, while they are open (Ctrl+Shift+D).
    pub(crate) devtools: Option<Box<crate::devtools::DevTools>>,
    /// The simulation's fixed step (see `app_events/frame/ticked.rs`).
    pub(crate) fixed_tick: omsi_sim::tick::SimTicks,
    /// The sim thread and the steps out on it while the picture is drawn (`OMSI_SIM_THREAD`).
    pub(crate) pipeline: crate::sim_thread::Pipeline,
}

#[cfg(not(windows))]
const _: () = assert!(
    size_of::<App>() <= 200 << 10,
    "App is too large for the 1 MB stack of an iPhone's main thread: box one of its large parts"
);

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_HEADSET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(windows)]
pub(crate) fn could_not_start_vr(e: &anyhow::Error) -> String {
    omsi_ui::i18n::tr_fill_words("Could not start VR ({e})", &[("{e}", e)])
}

#[rustfmt::skip]
impl App {
    #[cfg(windows)]
    pub(crate) fn vr_active(&self) -> bool {
        #[cfg(test)]
        if TEST_HEADSET.get() {
            return true;
        }
        self.xr.vr.is_some()
    }

    #[cfg(not(windows))]
    pub(crate) fn vr_active(&self) -> bool {
        #[cfg(test)]
        if TEST_HEADSET.get() {
            return true;
        }
        false
    }

    pub(crate) fn resumed_impl(&mut self, event_loop: &ActiveEventLoop) {
        omsi_audio::mixer::set_away(false);
        crate::frame_stages::log_order();
        if let Some(window) = self.window.clone() {
            if self.gfx.bootstrap.is_some() {
                self.gfx.loading.start_native(window.clone());
            }
            // back from the background (a phone): the window's surface is made again (on the
            // device whose renderer is still being built, while it is)
            if self.gfx.surface.is_none() {
                let size = crate::platform::surface_size(&window);
                if let Some(r) = self.renderer.as_ref() {
                    let vsync = self.settings.vsync && !self.vr_active();
                    self.gfx.surface = SurfaceState::new_with(
                        self.gfx.instance.as_ref().expect("graphics instance"),
                        window.clone(),
                        r,
                        size.width.max(1),
                        size.height.max(1),
                        vsync,
                        self.settings.frame_generation_kind(),
                    )
                    .ok();
                    self.last = Instant::now();
                } else if let Some(build) = self.gfx.session_build.as_mut() {
                    build.surface_owed = true;
                } else if let Some(ws) = self.gfx.starting.as_ref().filter(|ws| ws.start.early()) {
                    self.gfx.surface = SurfaceState::early(
                        self.gfx.instance.as_ref().expect("graphics instance"),
                        window.clone(),
                        &ws.start.device,
                        ws.start.format,
                        size.width.max(1),
                        size.height.max(1),
                        self.settings.vsync,
                        self.settings.frame_generation_kind(),
                    )
                    .ok();
                }
            }
            return;
        }
        self.create_window(event_loop, None);
    }

    /// The game's window (or the launcher's, handed over on a phone), its surface and the
    /// renderer; then the menu or, when the session is given, the world.
    pub(crate) fn create_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        given: Option<Arc<Window>>,
    ) {
        // --size sets the window's size in points as well (1600x900 unless given)
        let (lw, lh) = self
            .args
            .size
            .split_once('x')
            .map(|(a, b)| {
                (
                    a.parse::<u32>().unwrap_or(1600),
                    b.parse::<u32>().unwrap_or(900),
                )
            })
            .unwrap_or((1600, 900));
        let (fit, at) = crate::startup::fit_window(event_loop, lw as f64, lh as f64);
        let mut attrs = Window::default_attributes()
            .with_title("openOMSI")
            .with_inner_size(fit)
            .with_window_icon(crate::startup::window_icon());
        if let Some(at) = at {
            attrs = attrs.with_position(at);
        }
        // the window size of the settings (pixels, #904) unless --size names one
        let resolution = crate::settings::Settings::resolution()
            .filter(|_| self.args.size == crate::cli::DEFAULT_SIZE);
        if let Some((w, h)) = resolution {
            attrs = attrs.with_inner_size(winit::dpi::PhysicalSize::new(w, h));
            if let Some(m) = crate::startup::home_monitor(event_loop) {
                let (sw, sh) = (m.size().width as i32, m.size().height as i32);
                attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(
                    m.position().x + ((sw - w as i32) / 2).max(0),
                    m.position().y + ((sh - h as i32) * 2 / 5).max(0),
                ));
            }
        }
        // (a Steam Deck's Gaming Mode: gamescope shows one window over the whole screen and
        // scales whatever size it has to it - a window fitted to 90 % of the screen came out
        // blurred and letterboxed. There the window is the screen's, unless a size is set)
        let gamescope = resolution.is_none() && crate::startup::under_gamescope();
        if gamescope {
            log::info!("gamescope (Steam Deck Gaming Mode): the window fills the screen");
        }
        if self.settings.fullscreen || gamescope {
            attrs = attrs.with_fullscreen(Some(winit::window::Fullscreen::Borderless(
                crate::startup::home_monitor(event_loop),
            )));
        }
        if self.settings.triple.enabled
            && self.settings.triple_span
            && !self.settings.vr_requested()
        {
            let mut monitors: Vec<_> = event_loop.available_monitors().collect();
            monitors.sort_by_key(|m| m.position().x);
            let places: Vec<_> = monitors
                .iter()
                .map(|m| (m.position().x, m.position().y, m.size().width, m.size().height))
                .collect();
            let home = crate::startup::home_monitor(event_loop)
                .and_then(|home| monitors.iter().position(|m| *m == home));
            let layout = self.settings.triple.layout;
            let screens = layout.count();
            if let Some(first) = layout.row(&places, home).map(|i| &monitors[i]) {
                let size = first.size();
                if self.settings.fullscreen
                    || gamescope
                    || resolution.is_some()
                    || self.args.size != crate::cli::DEFAULT_SIZE
                {
                    log::info!(
                        "triple screen: spanning {screens} monitors instead of the fullscreen / window size settings"
                    );
                }
                self.gfx.spanned = true;
                attrs = attrs
                    .with_fullscreen(None)
                    .with_decorations(false)
                    .with_position(first.position())
                    .with_inner_size(winit::dpi::PhysicalSize::new(size.width * screens, size.height));
                log::info!("triple screen: spanning {}x{}", size.width * screens, size.height);
            } else {
                log::warn!(
                    "triple screen: no equal horizontal monitor row found; using configured window size (Surround/Eyefinity can expose one wide display)"
                );
            }
        }
        // OMSI_BACKGROUND=1: a test window that does not take the keyboard from whoever is
        // working at the screen (OMSI_INPUT drives the handlers directly, it needs no focus)
        if omsi_cfg::flags::OMSI_BACKGROUND.is_set() || omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set()
        {
            attrs = attrs.with_active(false);
        }
        // OMSI_HIDDEN_WINDOW=1: the window is never shown at all, so a benchmark of the
        // window's own frame (its steps, OMSI_PROFILE's stages) can run beside whoever works
        // at the screen; macOS then reports it occluded and the frames are drawn into a
        // texture of its size (see `frame_acquire`)
        if omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set() {
            attrs = attrs.with_visible(false);
        }
        // The window is shown once it has a picture. Shown when it was made, Windows put it
        // up at its windowed size, enlarged it to the full screen and painted neither: a
        // white rectangle in the corner of a black screen for the seconds the renderer was
        // built and the map opened. (Not a phone's window, which is on the screen already;
        // nor OMSI_BACKGROUND's, which is shown without the focus only when it is made; nor
        // on macOS, whose windows have a background of their own and whose full screen is a
        // transition of its own on a window that is shown.)
        let show_later = given.is_none()
            && !omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set()
            && !omsi_cfg::flags::OMSI_BACKGROUND.is_set()
            && !cfg!(target_os = "macos");
        if show_later {
            attrs = attrs.with_visible(false);
        }
        let window = match given {
            Some(w) => w,
            // (no display to open it on, a compositor that refuses it: said so, not a panic
            // report about "window")
            None => match event_loop.create_window(attrs) {
                Ok(w) => Arc::new(w),
                Err(e) => {
                    fatal_message(
                        &omsi_ui::tr("The game cannot open its window: {e}")
                            .replace("{e}", &e.to_string()),
                    );
                    crate::platform::exit(event_loop);
                    return;
                }
            },
        };
        self.gfx.loading.update(
            Phase::Bootstrap,
            omsi_ui::tr("Initializing engine"),
            omsi_ui::tr("Detecting graphics adapters"),
            Progress::Indeterminate,
        );
        let software = !omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set()
            && self.gfx.loading.start_native(window.clone());
        if software && show_later {
            window.set_visible(true);
        }
        if software && self.gfx.loading.present_native(&window) {
            first_picture(self.started, true);
        }
        let instance = std::thread::Builder::new()
            .name("graphics adapter discovery".into())
            .spawn(crate::startup::window_instance)
            .ok();
        self.gfx.bootstrap = Some(WindowBootstrap {
            instance,
            show: show_later && !software,
            resolution,
        });
        self.window = Some(window);
        // (the mouse steering's kept cursor is hidden by a clear one on Windows: mouse_grab.rs)
        #[cfg(windows)]
        {
            self.input.mouse_grab.blank = crate::app_impl::mouse_grab_blank(event_loop);
        }
    }

    fn begin_window_renderer(&mut self, event_loop: &ActiveEventLoop, bootstrap: WindowBootstrap) {
        let Some(window) = self.window.clone() else { return };
        let instance = bootstrap.instance.and_then(|job| job.join().ok())
            .unwrap_or_else(crate::startup::window_instance);
        self.gfx.instance = Some(instance);
        // The software drawable must be dropped before the graphics API owns the surface.
        self.gfx.loading.release_native();
        self.gfx.loading.update(
            Phase::Shaders,
            omsi_ui::tr("Compiling shaders"),
            omsi_ui::tr("Building graphics pipelines"),
            Progress::Indeterminate,
        );
        if let Some(preset) = crate::first_graphics::choose(self) {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill(
                    "Graphics set to {preset} for this computer (Options › Graphics changes it)",
                    &[("{preset}", &omsi_ui::tr(preset))],
                ),
                8.0,
            ));
        }
        let session = self.args.bus.is_some() || self.args.cam.is_some() || self.args.no_menu;
        let start = match crate::startup::RendererStart::begin(
            self.gfx.instance.as_mut().expect("graphics instance"),
            &window,
            omsi_render::RenderOptions {
                max_scene: self.settings.fullscreen_scene_cap(
                    self.gfx.spanned,
                    self.args.size == crate::cli::DEFAULT_SIZE,
                    bootstrap.resolution,
                ),
                starts_dry: session && self.net.lan.is_none() && starts_dry(&self.args),
                ..self.args.session_settings.render_options(&self.settings)
            },
        ) {
            Ok(s) => s,
            Err(e) => {
                fatal_message(
                    &omsi_ui::tr("The game cannot draw on this computer: {e:#}")
                        .replace("{e:#}", &omsi_ui::tr(&format!("{e:#}"))),
                );
                crate::platform::exit(event_loop);
                return;
            }
        };
        // the window's surface on the device already, for the pictures until the renderer
        // is there
        // Win32's software presenter can keep drawing while native WGPU builds
        // its pipelines. Keep it off the device being compiled on until handoff.
        // (OpenGL: a present waits for the context the compile holds, and panics after 30 s)
        let native = cfg!(windows)
            && !bootstrap.show
            && !omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set()
            && start.early()
            && self.gfx.loading.start_native(window.clone());
        let blocked = cfg!(windows) && start.backend == wgpu::Backend::Gl;
        let early = (start.early() && !native && !blocked)
            .then(|| {
                let size = crate::platform::surface_size(&window);
                SurfaceState::early(
                    self.gfx.instance.as_ref().expect("graphics instance"),
                    window.clone(),
                    &start.device,
                    start.format,
                    size.width,
                    size.height,
                    self.settings.vsync,
                    self.settings.frame_generation_kind(),
                )
                .ok()
            })
            .flatten();
        self.gfx.loading.set_backend(start.backend);
        let had_surface = early.is_some();
        self.gfx.surface = early;
        // the map of a session given on the command line is opened meanwhile (it needs no
        // renderer; a player joining another's game takes the host's world first, so not
        // that one)
        let world =
            (session && !self.args.all && self.args.radius.is_none() && self.net.lan.is_none())
                .then(|| {
                    let args = self.args.clone();
                    std::thread::Builder::new()
                        .name("map opening".into())
                        .spawn(move || open_world(&args))
                        .ok()
                })
                .flatten();
        self.window = Some(window);
        self.gfx.starting = Some(WindowStart {
            start,
            world,
            show: bootstrap.show,
            tries: 0,
            had_surface,
            shaders: 0,
        });
    }

    /// The window still hidden at its start, waiting for its first picture (see `create_window`).
    pub(crate) fn starts_hidden(&self) -> bool {
        self.gfx.bootstrap.as_ref().is_some_and(|boot| boot.show)
            || self.gfx.starting.as_ref().is_some_and(|ws| ws.show)
    }

    /// Present the loading screen while device discovery, shaders or map opening are pending.
    /// Returns true while the startup operation owns the frame.
    pub(crate) fn drive_window_start(&mut self, event_loop: &ActiveEventLoop) -> bool {
        if let Some(bootstrap) = self.gfx.bootstrap.as_ref() {
            if bootstrap.instance.as_ref().is_some_and(|job| !job.is_finished()) {
                if let Some(window) = &self.window {
                    self.gfx.loading.present_native(window);
                }
                return true;
            }
            let bootstrap = self.gfx.bootstrap.take().expect("window bootstrap");
            self.begin_window_renderer(event_loop, bootstrap);
            return true;
        }
        let Some(ws) = self.gfx.starting.as_mut() else {
            return false;
        };
        let ready = ws.start.is_done() && ws.world.as_ref().is_none_or(|h| h.is_finished());
        if !ready {
            if !ws.start.is_done() {
                self.gfx.loading.set_backend(ws.start.backend);
                let done = ws.start.completed_pipeline_groups();
                let detail = match done {
                    0 => "Building lighting and scene resources",
                    1 => "Building scene pipelines",
                    2 => "Building post-processing pipelines",
                    3 => "Building presentation pipelines",
                    _ => "Validating graphics pipelines",
                };
                ws.shaders = ws.shaders.max(omsi_render::shaders_made(done));
                self.gfx.loading.update(
                    Phase::Shaders,
                    omsi_ui::tr("Compiling shaders"),
                    omsi_ui::tr(detail),
                    Progress::count(ws.shaders, 1000),
                );
            } else {
                self.gfx.loading.update(
                    Phase::Map,
                    omsi_ui::tr("Opening map"),
                    &self.args.map,
                    Progress::Indeterminate,
                );
            }
            if let (None, Some(window)) = (self.gfx.surface.as_ref(), self.window.as_ref()) {
                self.gfx.loading.present_native(window);
            }
            if let (Some(surface), Some(window)) = (self.gfx.surface.as_mut(), self.window.as_ref()) {
                let shown = self.gfx.loading.present(
                    surface, &ws.start.device, &ws.start.queue, ws.start.format, window,
                );
                if shown {
                    first_picture(self.started, true);
                }
                ws.tries += 1;
                if (shown || ws.tries >= 3) && std::mem::take(&mut ws.show) {
                    window.set_visible(true);
                }
            }
            if let Some(limit) = self.args.exit_after {
                if self.started.elapsed().as_secs_f32() > limit {
                    log::info!("exit after {limit} s while the renderer was built");
                    crate::platform::exit(event_loop);
                }
            }
            return true;
        }
        let Some(result) = ws.start.poll(self.gfx.instance.as_mut().expect("graphics instance")) else {
            return true;
        };
        let ws = self.gfx.starting.take().expect("window start");
        let device = ws.start.device.clone();
        self.gfx.loading.release_native();
        self.gfx.loading.reset_presenter();
        let renderer = match result {
            Ok(r) => r,
            Err(e) => {
                fatal_message(
                    &omsi_ui::tr("The game cannot draw on this computer: {e:#}")
                        .replace("{e:#}", &omsi_ui::tr(&format!("{e:#}"))),
                );
                crate::platform::exit(event_loop);
                return true;
            }
        };
        if let Some(adapter) = renderer.adapter() {
            self.gfx.loading.set_backend(adapter.get_info().backend);
        }
        let world = ws.world.and_then(|h| h.join().ok());
        self.window_ready(
            event_loop,
            renderer,
            &device,
            world,
            ws.show,
            ws.had_surface,
        );
        false
    }

    /// The rest of the window's start, with its renderer: the surface, the scene, then the
    /// menu or, when the session is given, the world (`world`: its map opened meanwhile).
    fn window_ready(
        &mut self,
        event_loop: &ActiveEventLoop,
        mut renderer: Renderer,
        device: &wgpu::Device,
        world: Option<Result<(World, Camera, DVec3)>>,
        show: bool,
        had_surface: bool,
    ) {
        let Some(window) = self.window.clone() else {
            return;
        };
        #[cfg(windows)]
        if self.settings.vr_requested() {
            let image_scale = renderer.start_xr(self.settings.vr_scale);
            match crate::openxr::Vr::new(
                &mut renderer,
                image_scale,
                self.settings.vr_desktop_mirror,
            ) {
                Ok(vr) => self.xr.vr = Some(vr),
                Err(e) => {
                    log::error!("OpenXR could not start: {e:#}");
                    self.service_msg = Some((could_not_start_vr(&e), 15.0));
                }
            }
        }
        let upload = renderer.upload_speed_mb_s();
        log::info!("graphics: {upload:.0} MB/s copied towards the card");
        if upload < SLOW_UPLOAD_MB_S {
            log::warn!(
                "graphics: the driver copies only {upload:.0} MB/s towards the card (thousands are usual); every texture and buffer the game sends waits on it, down to a few frames a second - restarting the computer usually brings it back"
            );
            self.service_msg = Some((
                format!(
                    "Graphics driver is slow ({upload:.0} MB/s): the game will stutter. Restarting the computer usually fixes it."
                ),
                30.0,
            ));
        }
        crate::lights::load_smoke_texture(&mut renderer, &self.args.root);
        crate::lights::set_corona_root(&self.args.root);
        let size = crate::platform::surface_size(&window);
        let vsync = self.settings.vsync && !self.vr_active();
        // the early surface goes on with the renderer; made anew when the renderer is on
        // another device, or when there was none (ANGLE's, see `RendererStart::begin`). A
        // phone that took it away meanwhile (the app went to the background) gets it again
        // when it comes back (`resumed_impl`).
        let adopted = self
            .gfx
            .surface
            .as_mut()
            .is_some_and(|s| s.adopt(&renderer, device));
        if !adopted && (self.gfx.surface.is_some() || !had_surface) {
            self.gfx.surface = None;
            match SurfaceState::new_with(
                self.gfx.instance.as_ref().expect("graphics instance"),
                window.clone(),
                &renderer,
                size.width,
                size.height,
                vsync,
                self.settings.frame_generation_kind(),
            ) {
                Ok(s) => self.gfx.surface = Some(s),
                Err(e) => {
                    fatal_message(
                        &omsi_ui::tr("The game's window cannot be drawn into: {e:#}")
                            .replace("{e:#}", &format!("{e:#}")),
                    );
                    crate::platform::exit(event_loop);
                    return;
                }
            }
        }
        renderer.set_frame_generation(self.gfx.surface.as_ref().and_then(|s| s.frame_generation()));
        if let Some(surface) = self.gfx.surface.as_mut() {
            if surface.config.width != size.width.max(1)
                || surface.config.height != size.height.max(1)
            {
                surface.resize(&renderer, size.width, size.height);
            }
            surface.set_vsync(
                &renderer,
                vsync,
                (1..1000).contains(&self.settings.max_fps) && !cfg!(target_os = "android"),
            );
            let (sw, sh) = renderer.scene_size(size.width, size.height);
            log::info!(
                "window: {}x{} pixels (scale factor {:.2}), 3D picture {sw}x{sh}, present mode {:?}",
                size.width,
                size.height,
                window.scale_factor(),
                surface.config.present_mode
            );
            // (a window that had no picture yet - ANGLE's, or one whose device was lost - is
            // given one before it is shown)
            if show {
                let shown = self.gfx.loading.present(
                    surface, &renderer.device, &renderer.queue, renderer.format(), &window,
                );
                first_picture(self.started, shown);
            }
        }
        if show {
            window.set_visible(true);
        }
        let scene = renderer.new_scene();
        self.renderer = Some(renderer);
        self.scene = Some(scene);
        // fully specified runs skip the menu
        if self.args.bus.is_some() || self.args.cam.is_some() || self.args.no_menu {
            self.load_world_with(event_loop, world);
        } else {
            let mut fonts = omsi_sim::texttex::FontLibrary::new(&self.args.root);
            self.menus.hud = Some(hud::Hud::new(&mut fonts));
            self.menus.menu = Some(menu::Menu::new(&self.args.root, &self.args.map));
            self.gfx.loading.finish();
        }
    }

    /// Load the map, vehicle and traffic according to `args`.
    pub(crate) fn load_world_now(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.map_opening.is_some() {
            return;
        }
        self.gfx.loading.update(
            Phase::Map,
            omsi_ui::tr("Opening map"),
            &self.args.map,
            Progress::Indeterminate,
        );
        // (every way of loading comes here: the map's own loading pictures from now on)
        if let Some(dir) = omsi_cfg::resolve_path(&self.args.root, &self.args.map).parent() {
            self.gfx.loading.set_map_dir(dir);
        }
        if self.net.lan.is_none() && !self.args.all && self.args.radius.is_none() {
            let args = self.args.clone();
            self.gfx.map_opening = std::thread::Builder::new()
                .name("map opening".into())
                .spawn(move || open_world(&args))
                .ok();
            if self.gfx.map_opening.is_some() {
                self.present_loading();
                return;
            }
        }
        self.present_loading();
        self.load_world_with(event_loop, None);
    }

    pub(crate) fn drive_map_opening(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let Some(job) = &self.gfx.map_opening else { return false };
        if !job.is_finished() {
            self.present_loading();
            return true;
        }
        let result = self.gfx.map_opening.take().expect("map opening").join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("map opening worker stopped")));
        self.load_world_with(event_loop, Some(result));
        true
    }

    /// `load_world_now`, with the map opened already (on a worker while the window started).
    fn load_world_with(
        &mut self,
        event_loop: &ActiveEventLoop,
        opened: Option<Result<(World, Camera, DVec3)>>,
    ) {
        // a joining player loads the host's date, time, weather and season (after the menu)
        if let Some(l) = self.net.lan.as_mut() {
            let mut c = self.args.lan_config();
            lan::adopt_host_world(
                &mut c,
                &crate::app_impl::lan_tick::AppLanHost {
                    args: &self.args,
                    world: None,
                },
                l,
                &mut self.net.remotes,
            );
            self.args.take_lan_config(&c);
        }
        let renderer = self.renderer.take().expect("renderer");
        let mut scene = renderer.new_scene();
        applog::log_phone_memory("as the map starts to load", &renderer, &scene);
        self.session.envir = omsi_content::Envir::load(&self.args.root.join("envir.cfg")).ok();
        // the weather cycle: a first weather that suits the month, the others after it
        if crate::weather_cycle::is_cycle(self.args.weather.as_deref()) {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(7);
            let mut c = crate::weather_cycle::Cycle::new(seed);
            let month = start_clock(&self.args).day_month().1;
            let all = crate::weather_cycle::installed();
            let clear = omsi_content::weather::Weather {
                fog: (50000.0, 1.0),
                ..Default::default()
            };
            let r = c.rand();
            self.args.weather = crate::weather_cycle::pick(&all, &clear, "", month, r);
            log::info!("weather cycle: starting with {:?}", self.args.weather);
            // (the others are told which one it is: told "cycle", each picked its own)
            if let Some(l) = self.net.lan.as_mut().filter(|l| l.role == omsi_net::Role::Host) {
                let file = self.args.weather.as_deref().unwrap_or_default();
                l.set_weather_over(&omsi_content::own_weather::told(file), 1.0);
            }
            self.session.weather_cycle = Some(c);
        }
        let (weather, model) = load_weather_run(&self.args);
        self.session.weather = Some(weather);
        self.session.sky.model = model;
        // the roads start in the state this weather has already left them in, as they do
        // offscreen: a session begun in the rain used to open on a bone-dry street
        self.session.wetness = self
            .session
            .weather
            .as_ref()
            .map(initial_wetness)
            .unwrap_or(0.0);
        self.clock = start_clock(&self.args);
        setup_sky(
            &self.args,
            &renderer,
            &mut scene,
            self.session.envir.as_ref(),
            self.session.weather.as_ref(),
            &mut self.session.sky.clouds,
        );
        // the window streams the tiles around the camera unless a fixed area was asked for
        if !self.args.all && self.args.radius.is_none() {
            match opened.unwrap_or_else(|| open_world(&self.args)) {
                Ok((w, cam, _)) => {
                    let w = Arc::new(w);
                    let distance = self
                        .args
                        .view_distance
                        .or_else(settings::view_distance)
                        .unwrap_or(tiles::DEFAULT_VIEW_DISTANCE)
                        .clamp(omsi_map::tile_size(), tiles::MAX_VIEW_DISTANCE);
                    w.set_fast_texture_loads(true);
                    let video = video_memory_limit(&self.settings);
                    let textures = texture_budget(video);
                    w.set_texture_budget(textures);
                    w.set_video_memory_limit(video);
                    w.set_texture_memory_saver(effective_texture_memory_saver(
                        self.settings.texture_vram_saver,
                    ));
                    log::info!(
                        "texture budget: {:.0} MB, video memory: {:.0} MB (0 = the driver's budget)",
                        textures as f64 / 1e6,
                        video as f64 / 1e6
                    );
                    self.gfx.streamer = Some(tiles::Streamer::new(
                        w.clone(),
                        &start_centers(&self.args, &cam, Some(&w)),
                        distance,
                        self.settings.force_minimum_loading,
                        tiles::start_neighbours(self.settings.start_tiles),
                        crate::release_free_memory,
                    ));
                    self.world = Some(w);
                    self.cam.starting = Some(cam);
                }
                Err(e) => {
                    log::error!("{e:#}");
                    crate::platform::exit(event_loop);
                }
            }
            self.renderer = Some(renderer);
            self.scene = Some(scene);
            self.last = Instant::now();
            return;
        }
        self.begin_session_setup(event_loop, SessionEntry::Fixed, renderer, scene);
    }

    /// Finalize a session on backends that must keep graphics work on this thread.
    pub(crate) fn start_world(
        &mut self,
        world: Arc<World>,
        camera: Camera,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        let mut setup = session_setup::SessionSetup::take(self);
        let lan_seed = self.net.lan.as_ref().map(lan::population_seed);
        setup.prepare(&self.args, &self.settings, &world, camera, renderer, scene, lan_seed, |_| true);
        setup.install(self, world);
    }

    /// The first area of a streamed map is loading, then what holds the start (`omsi_lan::game::start_held`):
    /// show how far it got, start the world once it is there. False while the loading screen is up.
    pub(crate) fn drive_start(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let Some(cam) = self.cam.starting.take() else {
            let Some((caption, fraction)) = omsi_lan::game::start_held() else {
                self.gfx.loading.finish();
                return true;
            };
            let progress = if fraction.is_finite() && fraction > 0.0 {
                Progress::count((fraction * 100.0) as usize, 100)
            } else {
                Progress::Indeterminate
            };
            self.gfx.loading.update(Phase::Room, omsi_ui::tr("Loading room"), &caption, progress);
            self.present_loading();
            // (--exit-after holds while the start waits - our bus on its way - as while loading)
            if let Some(limit) = self
                .args
                .exit_after
                .filter(|l| self.started.elapsed().as_secs_f32() > *l)
            {
                log::info!("exit after {limit} s while the start waited: {caption}");
                crate::platform::exit(event_loop);
            }
            return false;
        };
        let (Some(renderer), Some(mut scene)) = (self.renderer.take(), self.scene.take()) else {
            self.cam.starting = Some(cam);
            return true;
        };
        let centers = start_centers(&self.args, &cam, self.world.as_deref());
        let progress = match self.gfx.streamer.as_mut() {
            Some(streamer) => {
                if let Some(w) = self.world.as_deref().filter(|_| self.settings.start_tiles > 0) {
                    keep_start_within_memory(w, streamer, &renderer, &mut scene, &centers);
                }
                streamer.update(
                    &renderer,
                    &mut scene,
                    &centers,
                    std::time::Duration::from_millis(30),
                    None,
                );
                streamer.initial_progress()
            }
            None => None,
        };
        let dry = self.session.weather.as_ref().is_none_or(|w| is_dry(w, self.session.wetness));
        if progress.is_none() && !renderer.ready_for_weather(dry) {
            self.gfx.loading.update(
                Phase::Shaders,
                omsi_ui::tr("Compiling shaders"),
                omsi_ui::tr("Building graphics pipelines"),
                Progress::Indeterminate,
            );
            self.renderer = Some(renderer);
            self.scene = Some(scene);
            self.present_loading();
            self.cam.starting = Some(cam);
            return false;
        }
        let Some((done, total)) = progress else {
            let w = self.world.clone().expect("world");
            log::info!(
                "map ready after {:.2} s: {} tiles loaded",
                self.started.elapsed().as_secs_f64(),
                w.loaded_tiles().len()
            );
            applog::log_phone_memory("with the map loaded", &renderer, &scene);
            self.begin_session_setup(event_loop, SessionEntry::Streamed(w, cam), renderer, scene);
            return false;
        };
        let name = self
            .world
            .as_ref()
            .map(|w| {
                if w.global.friendly_name.trim().is_empty() {
                    w.global.name.clone()
                } else {
                    w.global.friendly_name.clone()
                }
            })
            .unwrap_or_default();
        let status = if name.trim().is_empty() {
            omsi_ui::tr("Loading map").into_owned()
        } else {
            name.trim().to_owned()
        };
        let detail = format!("{} · {done} / {total}", omsi_ui::tr("Loading map tiles"));
        self.gfx.loading.update(
            Phase::Map, status, detail, Progress::count(done as usize, total as usize),
        );
        if let Some(w) = &self.world {
            self.gfx.loading.set_map_dir(&w.map_dir);
        }
        self.renderer = Some(renderer);
        self.scene = Some(scene);
        self.present_loading();
        self.cam.starting = Some(cam);
        if let Some(limit) = self.args.exit_after {
            if self.started.elapsed().as_secs_f32() > limit {
                log::info!("exit after {limit} s while loading: {done} of {total} tiles");
                crate::platform::exit(event_loop);
            }
        }
        false
    }

    fn finish_session_setup(&mut self, announce_drive: bool) {
        self.gfx.loading.finish();
        if !announce_drive {
            return;
        }
        // Started again after the graphics card was lost (`restart_after_device_loss`):
        // said on the screen. The restart with lighter graphics, and on Windows another
        // graphics interface, was silent, and players took the blurred picture and the
        // lower frame rate it left for a slower game, never for a crash of the driver.
        if let Some(n) = omsi_cfg::flags::OMSI_SAFE_GPU
            .parse::<u32>()
            .filter(|n| *n > 0)
        {
            log::warn!(
                "this run was started again after the graphics device was lost ({n}): lighter graphics for this run"
            );
            self.service_msg = Some(("The graphics driver reset the card: the game started again with lighter graphics for this drive. Settings → Graphics keeps yours for the next start.".into(), 12.0));
        }
        omsi_lan::game::drive_started(
            &self.args.lan_config(),
            &self.args.root,
            self.player.as_ref().map(|p| &p.vehicle),
        );
    }

    /// While the GPU worker owns the renderer, draw through GDI on Windows.
    pub(crate) fn separate_loading_drawable(&mut self) -> bool {
        if !cfg!(windows)
            || omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set()
            || !self.gfx.surface.as_ref().is_some_and(|s| s.frame_generation().is_none())
            || !self.window.as_ref().is_some_and(|window| self.gfx.loading.start_native(window.clone()))
        {
            return false;
        }
        self.gfx.loading.reset_presenter();
        self.gfx.surface = None;
        true
    }

    pub(crate) fn restore_loading_drawable(&mut self) -> Result<()> {
        self.gfx.loading.release_native();
        let (Some(window), Some(renderer), Some(instance)) = (
            self.window.as_ref(), self.renderer.as_ref(), self.gfx.instance.as_ref(),
        ) else { return Ok(()) };
        let size = crate::platform::surface_size(window);
        let vsync = self.settings.vsync && !self.vr_active();
        let mut surface = SurfaceState::new_with(
            instance, window.clone(), renderer, size.width, size.height, vsync, None,
        )?;
        surface.set_vsync(renderer, vsync, (1..1000).contains(&self.settings.max_fps));
        self.gfx.surface = Some(surface);
        Ok(())
    }

    /// (a resize while a worker held the renderer was not taken)
    pub(crate) fn fit_surface_to_window(&mut self) {
        let (Some(window), Some(surface), Some(renderer)) = (
            self.window.as_ref(), self.gfx.surface.as_mut(), self.renderer.as_ref(),
        ) else { return };
        let size = crate::platform::surface_size(window);
        if (surface.config.width, surface.config.height) != (size.width, size.height) {
            surface.resize(renderer, size.width, size.height);
        }
    }

    pub(crate) fn present_loading(&mut self) {
        let (Some(renderer), Some(surface), Some(window)) = (
            self.renderer.as_ref(), self.gfx.surface.as_mut(), self.window.as_ref(),
        ) else { return };
        if self.gfx.loading.needs_backend()
            && let Some(adapter) = renderer.adapter()
        {
            self.gfx.loading.set_backend(adapter.get_info().backend);
        }
        if self.gfx.loading.present(surface, &renderer.device, &renderer.queue, renderer.format(), window) {
            if let Some((path, _)) = self.perf.shot.take() {
                self.gfx.loading.save_screenshot(&path);
            }
        }
    }
}

/// Where a streamed map loads around while it starts: the vehicle's spawn point (a bus must
/// stand on ground when it appears, whatever `--cam` says), and the camera unless the view
/// follows the bus (every view but the free camera does, `--cam` or not).
#[rustfmt::skip]
pub(crate) fn start_centers(args: &Args, cam: &Camera, world: Option<&World>) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = spawn_point(args, world).into_iter().collect();
    let view_in_bus = args.bus.is_some() && args.view != "free";
    if out.is_empty() || !view_in_bus {
        out.push(cam.position);
    }
    out
}

/// What the map needs and this installation lacks, said on the screen and written to
/// `~/.openomsi/missing_content.txt` by add-on folder: a map short of an add-on showed
/// holes, bare roads and white objects, and nobody could tell that from a fault of the game.
#[rustfmt::skip]
pub(crate) fn report_missing_content(w: &World, msg: &mut Option<(String, f32)>) {
    let (files, textures) = w.missing_content();
    if files.is_empty() && textures.is_empty() {
        return;
    }
    // the add-on a file comes with: the folder under Sceneryobjects / Splines / Vehicles
    let addon = |f: &str| f.split('/').take(2).collect::<Vec<_>>().join("/");
    let mut by_addon: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for (f, what) in &files {
        by_addon
            .entry(addon(f))
            .or_default()
            .push(format!("{what}: {f}"));
    }
    let mut text = format!(
        "openOMSI: content this map uses that is not installed\nmap: {}\n\n",
        w.map_dir.display()
    );
    for (a, list) in &by_addon {
        text.push_str(&format!("{a} ({} files)\n", list.len()));
        for l in list {
            text.push_str(&format!("  {l}\n"));
        }
    }
    if !textures.is_empty() {
        text.push_str(&format!("\ntextures not found ({}):\n", textures.len()));
        for t in &textures {
            text.push_str(&format!("  {t}\n"));
        }
    }
    let Some(dir) = crate::lan::data_dir() else {
        return;
    };
    let path = dir.join("missing_content.txt");
    let _ = std::fs::write(&path, text);
    let objects = files.iter().filter(|(_, w)| *w != "spline").count();
    let splines = files.len() - objects;
    let mut addons = by_addon
        .keys()
        .take(4)
        .map(|a| a.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if by_addon.len() > 4 {
        addons.push_str(", …");
    }
    log::warn!(
        "missing content: {objects} objects, {splines} splines, {} textures (list: {})",
        textures.len(),
        path.display()
    );
    if !files.is_empty() {
        *msg = Some((
            format!(
                "This map uses {objects} objects and {splines} splines that are not installed (add-ons: {addons}). The list is in {}",
                path.display()
            ),
            15.0,
        ));
    }
}

#[rustfmt::skip]
fn wrap_deg(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// A bus whose mirrors are frozen, and the seconds since they were first drawn.
#[rustfmt::skip]
pub(crate) struct FrozenMirrors {
    pub(crate) bus: u64,
    pub(crate) since: f32,
}

#[rustfmt::skip]
#[derive(Default)]
#[rustfmt::skip]
pub(crate) struct CamBlend {
    /// (view, camera numbers) of the last frame: a change of the numbers inside the same
    /// view is a camera switch.
    pub key: Option<(String, (usize, usize))>,
    /// The coupled part the camera hangs on (None: the front): the frame of `from` and `shown`.
    pub part: Option<usize>,
    /// Where the glide has come to (in the bus's frame), while one is under way.
    pub from: Option<omsi_vehicle::Camera>,
    /// The cockpit camera as it was drawn last frame (in the bus's frame): where the next
    /// glide starts from.
    pub shown: Option<omsi_vehicle::Camera>,
    /// Just sat down at the wheel (from on foot): the next cockpit frame glides in from where
    /// the walker's eyes were.
    pub entering: bool,
    /// What the glide's last picture was off from the plain camera by, let go of over a
    /// fraction of a second after the hand-over (so that nothing is left to jump).
    pub carry: Option<CamCarry>,
    /// The zoom the picture has come to while it glides from the camera left's zoom to the
    /// one taken's (each cab camera keeps its own, #2183; it jumped, #2306).
    pub zoom_from: Option<f32>,
    /// The zoom drawn last frame: where the next glide's zoom starts from.
    pub zoom_drawn: Option<f32>,
}

/// A small difference between two pictures of the camera (world position, angles in degrees,
/// field of view) that is eased out instead of being cut.
#[rustfmt::skip]
#[derive(Clone, Copy)]
#[rustfmt::skip]
pub(crate) struct CamCarry {
    pub pos: glam::DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub fov: f32,
}

#[rustfmt::skip]
impl CamCarry {
    /// `a` minus `b`.
    pub fn between(a: &omsi_render::Camera, b: &omsi_render::Camera) -> Self {
        Self {
            pos: a.position - b.position,
            yaw: wrap_deg(a.yaw - b.yaw),
            pitch: a.pitch - b.pitch,
            roll: wrap_deg(a.roll - b.roll),
            fov: a.fov_deg - b.fov_deg,
        }
    }

    /// Put on a camera.
    pub fn apply(&self, c: &mut omsi_render::Camera) {
        c.position += self.pos;
        c.yaw += self.yaw;
        c.pitch = (c.pitch + self.pitch).clamp(-89.0, 89.0);
        c.roll += self.roll;
        c.fov_deg += self.fov;
    }

    /// Ease out by one frame; false once nothing is left.
    pub fn decay(&mut self, dt: f32) -> bool {
        let k = (-dt.clamp(0.0, 0.1) * 12.0).exp();
        self.pos *= k as f64;
        self.yaw *= k;
        self.pitch *= k;
        self.roll *= k;
        self.fov *= k;
        self.pos.length() > 1e-4
            || self.yaw.abs() > 0.01
            || self.pitch.abs() > 0.01
            || self.roll.abs() > 0.01
            || self.fov.abs() > 0.01
    }
}

/// What `streaming` does for the memory in a drive, while the loading screen waits for more tiles.
fn keep_start_within_memory(
    w: &World,
    streamer: &mut tiles::Streamer,
    renderer: &Renderer,
    scene: &mut Scene,
    centers: &[DVec3],
) {
    if crate::memory::short_of_memory() {
        // (most of the drive is not on the card yet)
        let held = renderer
            .gpu_memory(scene)
            .total()
            .max(w.texture_budget_bytes());
        omsi_scene::memory_recovery::hold_card_memory(w, held);
        streamer.shorten_start(Some(1.0));
        crate::release_free_memory();
    }
    w.update_texture_budget(renderer, scene, centers, false);
    streamer.shorten_start(omsi_scene::card_strain(
        w.video_memory_limit_bytes(),
        renderer.gpu_memory(scene),
    ));
}

#[rustfmt::skip]
crate::app::stage_ctx!(
    /// The streaming stage's part of the game.
    StreamingCx {
        reads: [view, net, sound, weather, world],
        writes: [gfx, player, traffic, menus]
    }
);

/// Stream the tiles around the camera and the player's bus (whose ground must stay when
/// the free camera flies off); when the loaded set changed, hand the new data to whatever
/// keeps its own copy (the bus's obstacles, the traffic network, the navigator, the
/// street lamps).
#[rustfmt::skip]
pub(crate) fn streaming(cx: StreamingCx) {
    let mut centers: Vec<DVec3> = cx.view.camera.iter().map(|c| c.position).collect();
    centers.extend(cx.player.player.iter().map(|p| p.vehicle.position));
    // a LAN host simulates the world around every player: the ground and the roads there
    if cx
        .net
        .lan
        .as_ref()
        .map(|l| l.role == omsi_net::Role::Host)
        .unwrap_or(false)
    {
        centers.extend(
            cx.net
                .remotes
                .remotes
                .values()
                .map(|r| r.vehicle().position),
        );
        if let Some(lan) = cx.net.lan.as_ref() {
            // A conductor or walker may be far from the vehicle they left parked.
            centers.extend(
                lan.peers()
                    .filter(|p| p.has_pose && p.pose.walker.is_some())
                    .filter_map(|p| {
                        crate::lan_world::peer_streaming_center(
                            &p.pose,
                            cx.net.remotes.remotes.contains_key(&p.pose.id),
                        )
                    }),
            );
        }
    }
    let (Some(streamer), Some(w), Some(r), Some(scene)) = (
        cx.gfx.gfx.streamer.as_mut(),
        cx.world.world.as_ref(),
        cx.gfx.renderer.as_mut(),
        cx.gfx.scene.as_mut(),
    ) else {
        return;
    };
    // textures uploaded as RGBA to spare a frame, compressed on the workers since, and the
    // texture budget
    w.apply_texture_upgrades(
        r,
        scene,
        Some(Instant::now() + std::time::Duration::from_millis(2)),
    );
    r.trim_targets_for_budget(scene, w.video_memory_limit_bytes());
    w.set_camera_view(cx.view.camera.as_ref().map(|c| {
        let yaw = (c.yaw as f64).to_radians();
        ((yaw.sin(), yaw.cos()), c.fov_deg)
    }));
    w.update_texture_budget(r, scene, &centers, false);
    if let Some(c) = cx.view.camera.as_ref() {
        w.leaves_near(r, scene, c.position, cx.weather.rain.snow_cover());
    }
    if centers.is_empty() {
        return;
    }
    {
        let strain = omsi_scene::card_strain(
            video_memory_limit(&cx.common.settings),
            r.gpu_memory(scene),
        );
        if cx.gfx.gfx.window_hidden {
            streamer.pause_pressure();
        } else {
            let limit = cx.common.settings.max_fps;
            streamer.note_pressure(
                strain,
                (1..1000).contains(&limit).then_some(limit as f32),
            );
        }
    }
    let changed = streamer.update(
        r,
        scene,
        &centers,
        std::time::Duration::from_millis(6),
        cx.sound.audio.as_ref(),
    );
    // Uploads can temporarily exceed the texture budget before the next frame's
    // housekeeping pass. Recheck immediately after streaming so far textures are
    // reduced before the renderer allocates more frame resources (only when over it).
    if !changed {
        return;
    }
    w.texture_budget_after_streaming(r, scene, &centers);
    if let Some(p) = cx.player.player.as_mut() {
        // (OMSI's [no_collision]: no solid object stops the bus)
        p.vehicle.collision = cx
            .common
            .settings
            .collision_objects
            .then(|| w.data.peek().lists.collision.clone());
        p.vehicle.wheel_walls = cx.common.settings.collision_objects;
    }
    match cx.traffic.traffic.as_mut() {
        Some(t) => {
            t.add_tiles(w);
        }
        None => {
            // no traffic system: the navigator keeps the roads for its map
            let lanes = omsi_sim::world_data::TrafficArrivals::gather(w.traffic_inbox.take()).lanes;
            if let Some(n) = cx.menus.menus.navigator.as_mut() {
                n.add_lanes(lanes);
            }
        }
    }
    if let Some(on) = *cx.weather.lamps_on {
        w.set_lamps(r, scene, on);
    }
}
