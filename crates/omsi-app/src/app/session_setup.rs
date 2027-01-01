//! Final session preparation using only the state owned by the operation.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const SESSION_STEPS: usize = 6;
const OPENING_FIXED_MAP: usize = SESSION_STEPS + 1;

pub(super) enum SessionEntry {
    Fixed,
    Streamed(Arc<World>, Camera),
}

impl SessionEntry {
    fn open(
        self,
        args: &Args,
        renderer: &Renderer,
        scene: &mut Scene,
    ) -> Result<(Arc<World>, Camera)> {
        match self {
            Self::Fixed => {
                let (world, camera) = load_world(args, renderer, scene)?;
                Ok((Arc::new(world), camera))
            }
            Self::Streamed(world, camera) => Ok((world, camera)),
        }
    }
}

pub(super) struct SessionSetup {
    player: Option<Player>,
    camera: Option<Camera>,
    service_msg: Option<(String, f32)>,
    audio: Option<omsi_audio::AudioEngine>,
    ambience: Option<ambience::Ambience>,
    soundscape: Option<crate::soundscape::Soundscape>,
    placed: Vec<Player>,
    navigator: Option<navigator::Navigator>,
    career: career::Career,
    humans: Option<humans::Humans>,
    people_view: crate::view_sync::PeopleView,
    traffic: Option<traffic::Traffic>,
    schedule: Option<schedule::Schedule>,
    timetable_book: Option<schedule::Schedule>,
    duty: Option<schedule::PlayerDuty>,
    journey: Option<crate::journey::Journey>,
    reset_traffic_view: bool,
    texture_cut_at: Option<Instant>,
}

impl SessionSetup {
    pub(super) fn take(app: &mut App) -> Self {
        Self {
            player: std::mem::take(&mut app.player),
            camera: std::mem::take(&mut app.camera),
            service_msg: std::mem::take(&mut app.service_msg),
            audio: std::mem::take(&mut app.sound.audio),
            ambience: std::mem::take(&mut app.sound.ambience),
            soundscape: std::mem::take(&mut app.sound.soundscape),
            placed: std::mem::take(&mut app.session.placed),
            navigator: std::mem::take(&mut app.menus.navigator),
            career: std::mem::take(&mut app.session.career),
            humans: std::mem::take(&mut app.session.humans),
            people_view: std::mem::take(&mut app.gfx.sim_view.people),
            traffic: std::mem::take(&mut app.session.traffic),
            schedule: std::mem::take(&mut app.session.schedule),
            timetable_book: std::mem::take(&mut app.session.timetable_book),
            duty: std::mem::take(&mut app.session.duty),
            journey: std::mem::take(&mut app.session.journey),
            reset_traffic_view: false,
            texture_cut_at: app.perf.texture_cut_at,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare(
        &mut self,
        args: &Args,
        settings: &settings::Settings,
        w: &Arc<World>,
        cam: Camera,
        renderer: &Renderer,
        scene: &mut Scene,
        lan_seed: Option<u64>,
        mut advance: impl FnMut(usize) -> bool,
    ) {
        report_missing_content(w, &mut self.service_msg);
        // (read beside the player's bus and the traffic, which do not need it)
        let timetable = {
            let (root, w, clock) = (args.root.clone(), w.clone(), start_clock(args));
            let wanted =
                args.schedule || (!crate::rail_drive::args_rail(args) && args.lan_join.is_none());
            wanted.then(|| std::thread::spawn(move || schedule::Schedule::new(&root, &w, &clock)))
        };
        self.prepare_player(args, settings, w, &cam, renderer, scene);
        if !advance(1) {
            return;
        }
        // a situation's further vehicles, each as it was saved
        for o in args.situation_others.clone() {
            let one = Args {
                bus: Some(o.bus.clone()),
                spawn: Some(o.spawn.clone()),
                hof: o.hof.clone(),
                paint: o.paint.clone(),
                situation_vars: o.vars.clone(),
                situation_strvars: o.strvars.clone(),
                situation_cars: o.cars.clone(),
                situation_odometer_km: o.odometer_km,
                situation_others: Vec::new(),
                line: None,
                tour: None,
                trip: None,
                autostart: false,
                situation_next_stop: None,
                ..args.clone()
            };
            match spawn_player(&one, w, renderer, scene) {
                Ok(Some(q)) => {
                    log::info!("situation: {} placed at {}", o.bus, o.spawn);
                    self.placed.push(q);
                }
                Ok(None) => {}
                Err(e) => log::warn!("situation vehicle {}: {e:#}", o.bus),
            }
        }
        if !advance(2) {
            return;
        }
        if self.camera.is_none() {
            self.camera = Some(cam);
        }
        let laws =
            omsi_sim::ai_traffic::laws::TrafficLaws::for_map(w.global.traffic_rules.as_deref());
        self.navigator = Some(navigator::Navigator::new(
            settings.navigator,
            settings.ui_opacity,
            &settings.navigator_corner,
            &laws,
        ));
        if let Some(n) = self.navigator.as_mut() {
            n.arrows = settings.nav_dynamic_arrows;
            n.show_ai = settings.nav_ai;
            n.show_cars = settings.nav_ai_cars;
            n.show_ai_all = settings.nav_ai_all;
            n.show_surface = settings.nav_surface;
            n.light = settings.is_light_theme();
            n.show_3d = settings.nav_3d;
            n.classic_2d = settings.nav_classic_2d;
            n.widget = settings.nav_widget;
            n.size = settings.nav_size;
        }
        if let Some(d) = args.driver.as_deref() {
            self.career = career::Career::load(&args.root, d);
        }
        // (and a player who joins another's game sees the host's people)
        if args.passengers || args.lan_join.is_some() {
            let mut h = humans::Humans::new(&args.root, &mut self.people_view);
            if let Some(seed) = lan_seed {
                h.set_lan_seed(seed);
            }
            // Until owner handoff is validated, connections are single-player only.
            let transfers = args.passenger_connections_allowed(lan_seed.is_some());
            h.apply_settings(settings, transfers, Some(&w.global));
            if let Some(p) = self.player.as_mut() {
                h.set_cabin(&mut p.vehicle);
                h.ticket_key = ticket_key_name(&args.root, &p.bindings);
                h.tickets = p.vehicle.host.tickets.clone();
                if !w.global.money_system.trim().is_empty() {
                    h.money = Some(money::Money::new(&args.root, &w.global.money_system));
                }
            }
            // (the map's figures start being read now: begun with the first people tick, the
            // read came too late for them and that tick took a quarter of a second)
            h.use_map_humans(&*w.data());
            crate::view_sync::apply_people(&mut h, &mut self.people_view, w, renderer, scene);
            if let Some(p) = self.player.as_ref() {
                if args.riders > 0 {
                    let centre = p.vehicle.position;
                    h.populate(w, centre);
                    crate::view_sync::apply_people(
                        &mut h,
                        &mut self.people_view,
                        w,
                        renderer,
                        scene,
                    );
                    h.seed_riders(args.riders, &p.vehicle, w);
                    crate::view_sync::apply_people(
                        &mut h,
                        &mut self.people_view,
                        w,
                        renderer,
                        scene,
                    );
                }
            }
            self.humans = Some(h);
        }
        if !advance(3) {
            return;
        }
        // (a player who joins draws the host's traffic in it, whatever their own count
        // says: the host's cars had nowhere to go without it)
        let populated = args.traffic > 0
            || args.schedule
            || crate::rail_drive::args_rail(args)
            || args.lan_join.is_some();
        // Without traffic it still runs the light programs and switches the lamps:
        // they stood frozen with red, yellow and green all lit (#727).
        {
            match traffic::Traffic::new(&args.root, w, args.traffic) {
                Ok(mut t) => {
                    t.lights_only = !populated;
                    t.trolley_source = Some(crate::trolley_net::Source::new(args));
                    t.no_timetable_buses = args.no_timetable_buses;
                    t.drive_through_parked =
                        traffic::drive_through_parked(t.drive_through_parked, args);
                    if let Some(seed) = lan_seed {
                        t.set_lan_seed(seed);
                    }
                    if args.traffic > 0 {
                        let centers: Vec<glam::DVec3> = self
                            .player
                            .as_ref()
                            .map(|player| player.vehicle.position)
                            .into_iter()
                            .collect();
                        t.precache_random(w, renderer, scene, &centers, &mut self.texture_cut_at);
                    }
                    t.day_time = parse_time(&args.time);
                    self.reset_traffic_view = true;
                    self.traffic = Some(t);
                }
                Err(e) => log::error!("traffic: {e:#}"),
            }
            crate::perf_report::log_load_memory("the first tiles and the traffic", renderer, scene);
            if !advance(4) {
                return;
            }
            let timetable =
                timetable.map(|t| t.join().unwrap_or_else(|p| std::panic::resume_unwind(p)));
            if !args.schedule {
                // (the timetable is still the map's to read and pick a duty from: a
                // book, nothing of it runs - see `SessionState::timetable_book`)
                self.timetable_book = timetable;
            } else if let Some(mut sch) = timetable {
                // (the tours' buses drawn alike on every machine of a LAN game)
                if let Some(seed) = lan_seed {
                    sch.sim.vehicle_seed = omsi_script::mix_seed(seed ^ 0x746f_7572_5f62_7573);
                }
                let centers: Vec<glam::DVec3> = self
                    .player
                    .as_ref()
                    .map(|p| p.vehicle.position)
                    .into_iter()
                    .collect();
                sch.precache(
                    w,
                    renderer,
                    scene,
                    self.traffic.as_mut(),
                    parse_time(&args.time),
                    &centers,
                    &mut self.texture_cut_at,
                );
                crate::perf_report::log_load_memory("the timetable's vehicles", renderer, scene);
                if let (Some(line), Some(p)) = (&args.line, self.player.as_mut()) {
                    self.duty = match sch.player_duty(
                        w,
                        line,
                        args.tour.as_deref().unwrap_or(""),
                        parse_time(&args.time),
                        args.trip.as_deref(),
                        args.whole_tour,
                    ) {
                        Ok(mut d) => {
                            if let Some(k) = args.duty_trip {
                                d.start_at(k, args.duty_first_stop);
                            }
                            if args.is_resuming() && !args.same_bus {
                                d.resume(
                                    &mut p.vehicle,
                                    parse_time(&args.time),
                                    args.situation_next_stop,
                                );
                                // the IBIS keeps its saved trip; with --autostart
                                // the duty's next trips are typed into it again
                                p.duty_typed = args.autostart;
                                // the journey's log as it was saved (#4638)
                                self.journey = crate::situation::situation_file(args)
                                    .and_then(|f| crate::journey::saved_beside(&f));
                            }
                            Some(d)
                        }
                        Err(e) => {
                            log::warn!("no player duty: {e}");
                            self.service_msg = Some((
                                omsi_ui::i18n::tr_fill_words("No duty ({e})", &[("{e}", &e)]),
                                20.0,
                            ));
                            None
                        }
                    };
                    // --autostart in the window puts the duty on the IBIS as well
                    // (it only ever did offscreen: the duty did not exist yet when
                    // the start-up began, and the displays stayed dark)
                    if let (true, Some(d)) = (
                        args.autostart && (args.same_bus || !args.is_resuming()),
                        self.duty.as_mut(),
                    ) {
                        d.update(&mut p.vehicle, parse_time(&args.time));
                        let (trip, stop) = d.trip_for_ibis();
                        p.set_duty_destination(trip, stop);
                    }
                    if let Some(d) = self.duty.as_ref() {
                        let mut fonts = w.fonts.lock();
                        if let Err(e) =
                            crate::schedule_paper::update_vehicle(&mut p.vehicle, d, &mut fonts)
                        {
                            log::warn!("driver timetable paper: {e:#}");
                        }
                    }
                }
                sch.start_transit(w.clone());
                self.schedule = Some(sch);
            }
        }
        if self.traffic.is_none() {
            if let Some(n) = self.navigator.as_mut() {
                n.add_lanes(
                    omsi_sim::world_data::TrafficArrivals::gather(w.traffic_inbox.take()).lanes,
                );
            }
        }
        let _ = advance(5);
    }

    fn prepare_player(
        &mut self,
        args: &Args,
        settings: &settings::Settings,
        w: &World,
        cam: &Camera,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        // (once more when it fails: a file read while the start was still reading
        // others; a failure is said on the screen - the game went on without a bus
        // and the player found himself on foot, with no word why)
        let first = spawn_player(args, w, renderer, scene);
        let spawned = match first {
            Err(e) if args.bus.is_some() => {
                log::warn!("the bus could not be put down ({e:#}); trying again");
                spawn_player(args, w, renderer, scene).map_err(|e2| {
                    self.service_msg = Some((
                        format!(
                            "The bus could not be loaded ({})",
                            format!("{e2:#}").lines().next().unwrap_or_default()
                        ),
                        15.0,
                    ));
                    e2
                })
            }
            other => other,
        };
        match spawned {
            Ok(mut p) => {
                let audio = omsi_audio::AudioEngine::new();
                audio.set_doppler(settings.doppler);
                if let Some(p) = p.as_mut() {
                    p.vehicle.host.auto_clutch = if settings.auto_clutch { 1.0 } else { 0.0 };
                    p.load_sounds(&audio);
                    p.ibis_background = true;
                    // --autostart applies in the window too, not only offscreen
                    if args.autostart && !args.is_resuming() {
                        let msg = p.start_up();
                        self.service_msg = Some((msg, 6.0));
                    }
                    // a pack this bus borrows parts from is not installed: say so
                    // once, it explains dark displays and missing devices
                    if !p.vehicle.ty.missing_packs.is_empty() {
                        let packs: Vec<String> = p
                            .vehicle
                            .ty
                            .missing_packs
                            .iter()
                            .map(|(n, _)| n.clone())
                            .collect();
                        let msg = format!(
                            "This bus takes parts from vehicle pack(s) that are not installed: {} (install them for its displays and devices)",
                            packs.join(", ")
                        );
                        self.service_msg = Some(match self.service_msg.take() {
                            Some((m, _)) => (format!("{m}   |   {msg}"), 12.0),
                            None => (msg, 12.0),
                        });
                    }
                }
                self.ambience = Some(ambience::Ambience::load(&audio, &args.root));
                self.soundscape = Some(crate::soundscape::Soundscape::new(
                    settings.ambient,
                    settings.vol_ambient,
                ));
                self.audio = Some(audio);
                if let Some(p) = &p {
                    if args.cam.is_none() && args.view != "free" {
                        self.camera = Some(p.camera(&args.view, cam));
                    }
                }
                self.player = p;
            }
            Err(e) => log::error!("{e:#}"),
        }
    }

    pub(super) fn install(self, app: &mut App, world: Arc<World>) {
        app.perf.texture_cut_at = self.texture_cut_at;
        app.player = self.player;
        if app.player.is_none() {
            app.args.depot = None;
        }
        app.camera = self.camera;
        app.service_msg = self.service_msg;
        app.sound.audio = self.audio;
        app.sound.ambience = self.ambience;
        app.sound.soundscape = self.soundscape;
        app.session.placed = self.placed;
        app.menus.navigator = self.navigator;
        app.session.career = self.career;
        app.session.humans = self.humans;
        app.gfx.sim_view.people = self.people_view;
        app.session.traffic = self.traffic;
        app.session.schedule = self.schedule;
        app.session.timetable_book = self.timetable_book;
        app.session.duty = self.duty;
        app.session.journey = self.journey;
        if self.reset_traffic_view {
            app.gfx.sim_view.traffic = Default::default();
        }
        if let (Some(lan), Some(player)) = (app.net.lan.as_mut(), app.player.as_mut()) {
            lan::settle_spawn(
                lan,
                &mut app.net.remotes,
                player,
                &app.args,
                &world,
                app.session.traffic.as_ref().map(|t| &t.net),
                Duration::from_millis(1500),
            );
        }
        if let Some(player) = app.player.as_mut() {
            crate::duty_start::set_starting_cabin_temperature(&app.args, &mut player.vehicle);
        }
        if !app.args.passengers && app.args.lan_join.is_none() {
            log::info!(
                "people: switched off for this drive (the launcher's Passengers switch, --passengers)"
            );
            let depot = (app.world.as_ref()).is_some_and(|w| !w.global.bays.is_empty());
            if !depot && app.settings.tells(omsi_hud::notes::Topic::Other) {
                crate::ui::push_notice(
                    &mut app.menus.notices,
                    crate::ui::Notice::new(
                        crate::ui::NoticeKind::Info,
                        omsi_ui::i18n::tr(
                            "Passengers are switched off. Turn them on in the launcher, under Day & weather",
                        ),
                    ),
                );
            }
        }
        app.world = Some(world);
        app.last = Instant::now();
    }
}

type PreparedSession = (SessionSetup, Renderer, Scene, Arc<World>);

pub(crate) struct SessionBuild {
    job: Option<std::thread::JoinHandle<Result<PreparedSession>>>,
    steps: Arc<AtomicUsize>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    announce_drive: bool,
    pub(crate) surface_owed: bool,
    native: bool,
}

impl Drop for SessionBuild {
    fn drop(&mut self) {
        self.steps.store(usize::MAX, Ordering::Relaxed);
    }
}

impl App {
    pub(super) fn begin_session_setup(
        &mut self,
        event_loop: &ActiveEventLoop,
        entry: SessionEntry,
        renderer: Renderer,
        mut scene: Scene,
    ) {
        let announce_drive = matches!(entry, SessionEntry::Streamed(..));
        let initial = if announce_drive { 0 } else { OPENING_FIXED_MAP };
        show_session_step(&mut self.gfx.loading, initial);
        let off_thread = !cfg!(target_os = "ios")
            && !self.vr_active()
            && renderer.options.temporal.is_none()
            && renderer.adapter().is_some_and(|adapter| {
                matches!(
                    adapter.get_info().backend,
                    wgpu::Backend::Vulkan | wgpu::Backend::Dx12 | wgpu::Backend::Metal
                )
            });
        if !off_thread {
            if let (Some(surface), Some(window)) = (self.gfx.surface.as_mut(), self.window.as_ref())
            {
                self.gfx.loading.present(
                    surface,
                    &renderer.device,
                    &renderer.queue,
                    renderer.format(),
                    window,
                );
            }
            match entry.open(&self.args, &renderer, &mut scene) {
                Ok((world, cam)) => {
                    self.start_world(world, cam, &renderer, &mut scene);
                    self.renderer = Some(renderer);
                    self.scene = Some(scene);
                    self.finish_session_setup(announce_drive);
                }
                Err(error) => {
                    log::error!("{error:#}");
                    self.gfx.loading.finish();
                    crate::platform::exit(event_loop);
                }
            }
            return;
        }

        let native = self.separate_loading_drawable();
        let mut setup = SessionSetup::take(self);
        let args = self.args.clone();
        let settings = self.settings.clone();
        let lan_seed = self.net.lan.as_ref().map(lan::population_seed);
        let steps = Arc::new(AtomicUsize::new(initial));
        let progress = steps.clone();
        let device = renderer.device.clone();
        let queue = renderer.queue.clone();
        let format = renderer.format();
        match std::thread::Builder::new()
            .name("session setup".into())
            .stack_size(crate::startup::BUILD_STACK)
            .spawn(move || {
                let advance = |done| {
                    progress
                        .try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                            (old != usize::MAX).then_some(done)
                        })
                        .is_ok()
                };
                let (world, cam) = entry.open(&args, &renderer, &mut scene)?;
                if advance(0) {
                    setup.prepare(
                        &args, &settings, &world, cam, &renderer, &mut scene, lan_seed, advance,
                    );
                }
                Ok((setup, renderer, scene, world))
            }) {
            Ok(job) => {
                self.gfx.session_build = Some(SessionBuild {
                    job: Some(job),
                    steps,
                    device,
                    queue,
                    format,
                    announce_drive,
                    surface_owed: false,
                    native,
                });
            }
            Err(error) => {
                log::error!("could not start session setup: {error}");
                self.gfx.loading.finish();
                crate::platform::exit(event_loop);
            }
        }
    }

    pub(crate) fn drive_session_setup(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let Some(build) = self.gfx.session_build.as_ref() else {
            return false;
        };
        if build.job.as_ref().is_some_and(|job| job.is_finished()) {
            let mut build = self.gfx.session_build.take().expect("session setup");
            let prepared = build
                .job
                .take()
                .expect("session setup worker")
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("session setup worker stopped")));
            match prepared {
                Ok((setup, renderer, scene, world)) => {
                    setup.install(self, world);
                    self.renderer = Some(renderer);
                    self.scene = Some(scene);
                    if build.native
                        && let Err(error) = self.restore_loading_drawable()
                    {
                        log::error!("could not restore the game window: {error:#}");
                        self.gfx.loading.finish();
                        crate::platform::exit(event_loop);
                        return true;
                    }
                    if let (Some(window), Some(surface), Some(renderer)) = (
                        self.window.as_ref(),
                        self.gfx.surface.as_mut(),
                        self.renderer.as_ref(),
                    ) {
                        let size = crate::platform::surface_size(window);
                        if (surface.config.width, surface.config.height)
                            != (size.width, size.height)
                        {
                            surface.resize(renderer, size.width, size.height);
                        }
                    }
                    if build.surface_owed {
                        self.resumed_impl(event_loop);
                    }
                    self.finish_session_setup(build.announce_drive);
                }
                Err(error) => {
                    log::error!("{error:#}");
                    self.gfx.loading.finish();
                    crate::platform::exit(event_loop);
                }
            }
            return true;
        }

        let done = build.steps.load(Ordering::Relaxed);
        show_session_step(&mut self.gfx.loading, done);
        if let Some(window) = self.window.as_ref() {
            if build.native {
                self.gfx.loading.present_native(window);
            } else if let Some(surface) = self.gfx.surface.as_mut() {
                self.gfx.loading.present(
                    surface,
                    &build.device,
                    &build.queue,
                    build.format,
                    window,
                );
            }
        }
        if let Some(lan) = self.net.lan.as_mut() {
            let pose = omsi_net::Pose {
                bus: self.args.bus.clone().unwrap_or_default().replace('\\', "/"),
                ..Default::default()
            };
            let now = Instant::now();
            lan.keepalive(
                now.saturating_duration_since(self.last).as_secs_f32(),
                &pose,
            );
            self.last = now;
        }
        if self
            .args
            .exit_after
            .is_some_and(|limit| self.started.elapsed().as_secs_f32() > limit)
        {
            crate::platform::exit(event_loop);
        }
        true
    }
}

fn show_session_step(loading: &mut omsi_loading::LoadingScreenController, done: usize) {
    if done == OPENING_FIXED_MAP {
        loading.update(
            Phase::Map,
            omsi_ui::tr("Loading map"),
            omsi_ui::tr("Preparing map scenery"),
            Progress::Indeterminate,
        );
        return;
    }
    let detail = match done {
        0 => "Loading the player's vehicle and audio",
        1 => "Loading the saved vehicles",
        2 => "Preparing passengers and navigation",
        3 => "Loading traffic",
        4 => "Preparing the timetable",
        _ => "Finishing the session",
    };
    loading.update(
        Phase::Session,
        omsi_ui::tr("Preparing the session"),
        omsi_ui::tr(detail),
        Progress::count(done, SESSION_STEPS),
    );
}
