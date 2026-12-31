//! LAN play once a frame, and what the host's world and the other players' games ask of ours.

use super::*;

impl App {
    /// LAN play, once a frame: send our bus, take in the others', and keep a drawn
    /// vehicle for each of them.
    pub(crate) fn tick_lan(&mut self, dt: f32) {
        let lan_tick_started = std::time::Instant::now();
        if self.net.lan.is_none() {
            omsi_lan::commands::set_speed_limit_kmh(0);
            self.net.speed_limit_welcome = None;
            self.net.dedicated_teleport = None;
        }
        self.enforce_host_session_bus();
        let walker = self.walker_pose();
        let radio_keyed = self.voice_radio_keyed();
        self.tell_took_parked(dt);
        let Some(lan) = self.net.lan.as_mut() else {
            self.gfx.sim_view.lan.stop_freetex();
            // (the session is over: voice chat with it)
            if let Some(mut v) = self.sound.voice.take() {
                v.stop(self.sound.audio.as_ref());
            }
            if let Some(p) = self.player.as_mut() {
                p.vehicle.peers = Default::default();
                for texture in &mut p.vehicle.host.script_textures {
                    texture.disable_network_snapshot();
                }
                p.vehicle.host.capture_sound_triggers = false;
                p.vehicle.host.network_sound_triggers.clear();
            }
            return;
        };
        if lan.role == omsi_net::Role::Client {
            lan.set_parked_drawn(crate::on_foot::parked_drawn(
                self.settings.parked_buses_drawn,
                self.world
                    .as_ref()
                    .map(|w| w.texture_budget_bytes())
                    .unwrap_or(0),
            ));
            if !lan.connected {
                self.net.speed_limit_welcome = None;
                self.net.dedicated_teleport = None;
                omsi_lan::commands::set_speed_limit_kmh(0);
            } else if self.net.speed_limit_welcome != Some(lan.welcomes) {
                // A welcome is generated on first join and on reconnect. One question per
                // welcome avoids spamming older hosts that do not implement this policy.
                self.net.speed_limit_welcome = Some(lan.welcomes);
                self.net.dedicated_teleport = None;
                lan.command(1, "speed-limit?");
                lan.command(1, "tp-policy?");
            }
        }
        self.gfx
            .sim_view
            .lan
            .capture_freetex(self.player.as_ref(), &self.args.root);
        let duty = self
            .session
            .duty
            .as_ref()
            .map(|d| &d.trips[d.trip_index])
            .map(|t| (t.line.as_str(), t.terminus.as_str()));
        let driver = self.player.as_ref().and_then(|p| p.driver.as_ref());
        let frame = lan::LanInput {
            listener: self.camera.as_ref().map(|c| c.position),
            muffled: self.cam.in_cab || self.net.inside_remote.is_some(),
            riders: self
                .session
                .humans
                .as_ref()
                .map(|h| h.riding())
                .unwrap_or(0),
            clock: Some(&self.clock),
            tour: self
                .session
                .duty
                .as_ref()
                .map(|d| format!("{}/{}", d.line, d.tour)),
            walker,
            inside_of: self.net.inside_remote,
            radio_keyed,
            collisions: self.settings.player_collisions && !self.paused,
            waving: driver.is_some_and(|d| d.waving()),
            // (the character they chose from the first moment on, not the map's driver who sits
            // there while it is read)
            figure: self.told_figure(),
            drawn: self.world.is_some() && self.renderer.is_some() && self.scene.is_some(),
            struggling: self.gfx.sim_view.lan.struggling(),
        };
        let config = self.args.lan_config();
        if lan.role == omsi_net::Role::Host {
            // (#1464) the buses this session drives: a player who drives another is sent away
            // and told the list, as a dedicated server does with its server.cfg's `vehicles`
            if self.net.session_buses.is_none() {
                self.net.session_buses = Some(self.args.session_bus_list());
            }
            let list = self.net.session_buses.as_deref().unwrap_or_default();
            if !list.is_empty() {
                let mut changed = false;
                for p in lan.peers() {
                    if p.has_info
                        && !p.pose.bus.is_empty()
                        && self
                            .net
                            .session_buses_checked
                            .get(&p.pose.id)
                            .map(|s| s.as_str())
                            != Some(&p.pose.bus)
                    {
                        changed = true;
                        break;
                    }
                }
                if changed {
                    self.net
                        .session_buses_checked
                        .retain(|id, _| lan.peers().any(|p| p.pose.id == *id));
                    omsi_lan::server_cfg::enforce_vehicles_with(lan, list);
                    for p in lan.peers() {
                        if p.has_info && !p.pose.bus.is_empty() {
                            self.net
                                .session_buses_checked
                                .insert(p.pose.id, p.pose.bus.clone());
                        }
                    }
                }
            }
            if let Some(t) = self.session.traffic.as_mut() {
                // (the sounds of a car go by its id in the traffic table, as the clients know it)
                for c in &mut t.sim.cars {
                    if let Some(id) = t.table.id_of(c.id) {
                        self.net.remotes.publish_vehicle_sounds(
                            lan,
                            &mut c.vehicle,
                            id.raw() as u64,
                            &config,
                        );
                    }
                }
            }
        }
        super::accident::exchange(lan, self.session.traffic.as_mut(), dt);
        let setup_ms = lan_tick_started.elapsed().as_secs_f64() * 1000.0;
        let phase = std::time::Instant::now();
        let sent = {
            let traffic = self.session.traffic.as_ref();
            let cars = || {
                traffic
                    .map(|t| {
                        t.cars
                            .iter()
                            .map(|c| lan::car_footprint(&c.vehicle))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            lan::tick_send(
                lan,
                &mut self.net.remotes,
                dt,
                &config,
                self.player.as_mut().map(|p| &mut p.vehicle),
                &cars,
                duty,
                &frame,
            )
        };
        let send_ms = phase.elapsed().as_secs_f64() * 1000.0;
        let phase = std::time::Instant::now();
        self.net.lan_world.tick(
            lan,
            dt,
            &config,
            self.world.as_deref(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
            self.session.traffic.as_mut(),
            self.session.humans.as_mut(),
            &mut self.gfx.sim_view,
            self.player.as_ref().map(|p| p.vehicle.position),
        );
        if let Some(w) = self.world.as_deref() {
            w.scenery_sync(&mut self.session.scenery);
        }
        self.net.lan_world.points.step(
            lan,
            &mut self.session.scenery,
            self.player.as_ref().map(|p| p.vehicle.position),
            dt,
        );
        let world_ms = phase.elapsed().as_secs_f64() * 1000.0;
        let phase = std::time::Instant::now();
        if let Some(t) = self.session.traffic.as_mut().filter(|t| t.sim.mirror) {
            let ready: Vec<_> = t
                .sim
                .cars
                .iter()
                .filter(|c| t.has_sound_set(c.id))
                .map(|c| c.id)
                .collect();
            for c in &mut t.sim.cars {
                if ready.contains(&c.id) {
                    self.net
                        .remotes
                        .apply_ai_sounds(&mut c.vehicle, c.id, &config.root);
                }
            }
        }
        let receive_started = std::time::Instant::now();
        let mirror_audio_ms = phase.elapsed().as_secs_f64() * 1000.0;
        let host = AppLanHost {
            args: &self.args,
            world: self.world.as_deref(),
        };
        let updates = lan::tick_receive(
            lan,
            &mut self.net.remotes,
            sent,
            dt,
            &config,
            &host,
            self.player.as_mut().map(|p| &mut p.vehicle),
            self.session.traffic.as_ref().map(|t| &t.net),
            &frame,
        );
        let receive_ms = receive_started.elapsed().as_secs_f64() * 1000.0;
        let phase = std::time::Instant::now();
        if let (Some(w), Some(r), Some(scene)) = (
            self.world.as_deref(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
        ) {
            self.gfx.sim_view.lan.fps = self.perf.fps;
            self.gfx.sim_view.lan.others_detail = self.settings.others_detail;
            crate::view_sync::apply_lan(
                &mut self.net.remotes,
                &mut self.gfx.sim_view.lan,
                w,
                r,
                scene,
                self.sound.audio.as_ref(),
                &frame,
                dt,
            );
            self.gfx
                .sim_view
                .lan
                .sync_freetex(lan, &self.net.remotes, r, scene, &self.args.root);
        }
        for u in updates {
            self.apply_world_update(u);
        }
        if let (Some(lan), Some(h), Some(s)) = (
            self.net.lan.as_ref(),
            self.session.humans.as_mut(),
            self.session.schedule.as_mut(),
        ) {
            omsi_lan::duties::progress(lan, &mut h.sim, &mut s.sim);
        }
        let apply_ms = phase.elapsed().as_secs_f64() * 1000.0;
        let phase = std::time::Instant::now();
        let cmds = self
            .net
            .lan
            .as_mut()
            .map(|l| l.take_commands())
            .unwrap_or_default();
        for (from, text) in cmds {
            self.lan_command(from, &text);
        }
        let players = |l: &omsi_net::LanSession| l.peers().any(|p| !omsi_net::is_parked(p.pose.id));
        if self.net.remotes.collisions.take_began() && self.net.lan.as_ref().is_some_and(players) {
            self.service_msg = Some(("Collisions with other players are on".into(), 4.0));
        }
        crate::admin_panel::tick(self);
        crate::player_list::tick(self);
        self.tick_voice(dt);
        let tail_ms = phase.elapsed().as_secs_f64() * 1000.0;
        self.lan_profile([
            setup_ms,
            send_ms,
            world_ms,
            mirror_audio_ms,
            receive_ms,
            apply_ms,
            tail_ms,
        ]);
        // Log only pathological stalls: per-frame logging would amplify overload.
        if lan_tick_started.elapsed() >= std::time::Duration::from_secs(1) {
            log::warn!(
                "LAN: slow tick {:.0} ms (setup {:.0}, send {:.0}, shared_world {:.0}, mirror_audio {:.0}, receive {:.0}, apply {:.0}, admin_voice {:.0})",
                lan_tick_started.elapsed().as_secs_f64() * 1000.0,
                setup_ms,
                send_ms,
                world_ms,
                mirror_audio_ms,
                receive_ms,
                apply_ms,
                tail_ms
            );
        }
    }

    /// The parts of the `lan` stage (ms: setup, send, shared world, mirror audio, receive,
    /// apply, admin and voice), for OMSI_PROFILE and the benchmark (`lan.*`).
    /// The figure the others see this player as: the chosen one, else the driver at the wheel,
    /// else the one walking.
    fn told_figure(&self) -> Option<std::path::PathBuf> {
        let driver = self.player.as_ref().and_then(|p| p.driver.as_ref());
        let walking = || self.session.on_foot.as_ref()?.figure.as_ref();
        crate::driver::character::told()
            .or_else(|| driver.map(|d| d.human_type().def.path.clone()))
            .or_else(|| walking().map(|f| f.def.path.clone()))
    }

    fn lan_profile(&mut self, ms: [f64; 7]) {
        use crate::profile_keys::ProfKey as K;
        let keys = [
            K::LanSetup,
            K::LanSend,
            K::LanWorld,
            K::LanAudio,
            K::LanReceive,
            K::LanApply,
            K::LanTail,
        ];
        for (key, ms) in keys.into_iter().zip(ms) {
            self.perf.profile.add(key, ms / 1000.0);
        }
    }

    fn enforce_host_session_bus(&mut self) {
        if !self
            .net
            .lan
            .as_ref()
            .is_some_and(|l| l.role == omsi_net::Role::Host)
        {
            return;
        }
        if self.net.session_buses.is_none() {
            self.net.session_buses = Some(self.args.session_bus_list());
        }
        let list = self.net.session_buses.as_deref().unwrap_or_default();
        if list.is_empty() {
            return;
        }
        let current = self
            .player
            .as_ref()
            .map(|p| p.vehicle.ty.def.path.as_path())
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| self.args.bus.as_deref().map(std::path::Path::new))
            .filter(|p| !p.as_os_str().is_empty());
        if self
            .net
            .host_bus_checked
            .as_ref()
            .is_some_and(|c| c.path.as_deref() == current)
        {
            return;
        }
        let Some(path) = current else {
            self.net.host_bus_checked = Some(HostBusCheck { path: None });
            return;
        };
        let bus = path.to_string_lossy();
        if omsi_lan::server_cfg::allows(list, &bus) {
            self.net.host_bus_checked = Some(HostBusCheck {
                path: Some(path.to_path_buf()),
            });
            return;
        }
        log::warn!("session: host bus {bus} is not in session_buses list: removed");
        let names: Vec<&str> = list
            .iter()
            .map(|v| v.rsplit('/').next().unwrap_or(v))
            .collect();
        let reason = omsi_ui::i18n::tr_fill(
            "only these buses can be driven here ({list})",
            &[("{list}", &names.join(", "))],
        );
        self.net.host_bus_checked = Some(HostBusCheck {
            path: Some(path.to_path_buf()),
        });
        self.args.bus = None;
        if self.player.is_some() {
            self.remove_driven_vehicle();
        }
        self.service_msg = Some((reason, 4.0));
    }

    /// What we allow as host, told to everyone aboard the session.
    pub(crate) fn tell_teleport_policy(&mut self) {
        let text = if self.settings.lan_player_teleport {
            "tp-policy 1"
        } else {
            "tp-policy 0"
        };
        if let Some(lan) = self
            .net
            .lan
            .as_mut()
            .filter(|l| l.role == omsi_net::Role::Host)
        {
            let peers: Vec<u32> = lan.peers().map(|p| p.pose.id).collect();
            for id in peers {
                lan.command(id, text);
            }
        }
    }

    /// A command another player's game sent ours (`LanSession::command`): read by the session
    /// (`omsi_lan::commands::Command`), carried out here.
    pub(crate) fn lan_command(&mut self, from: u32, text: &str) {
        use omsi_lan::commands::Command;
        if let Some(request) = text.strip_prefix("pax_request ") {
            if let (Some(lan), Some(h)) = (self.net.lan.as_ref(), self.session.humans.as_mut()) {
                let table = self.session.traffic.as_ref().map(|t| &t.table);
                omsi_lan::door_requests::receive(lan, h, table, from, request);
            }
            return;
        }
        // A player-hosted session has no roles: the host's setting alone lets others move.
        if let Some(arg) = text.strip_prefix("tp-request ") {
            let allowed = self.settings.lan_player_teleport;
            if let Some(l) = self
                .net
                .lan
                .as_mut()
                .filter(|l| l.role == omsi_net::Role::Host)
            {
                if l.peers().any(|p| p.pose.id == from && p.has_info) {
                    l.command(from, &teleport_answer(arg, allowed));
                }
            }
            return;
        }
        // (no answer while it is off, as hosts have always done)
        if text == "tp-policy?" {
            if self.settings.lan_player_teleport {
                self.tell_teleport_policy();
            }
            return;
        }
        if from == 1 && self.parked_answer(text) {
            return;
        }
        if from == 1 {
            if let Some(policy) = text.strip_prefix("tp-policy ") {
                self.net.dedicated_teleport = match policy.trim() {
                    "0" => Some(false),
                    "1" => Some(true),
                    _ => None,
                };
                return;
            }
        }
        if lan::collisions::on_command(
            &mut self.net.remotes,
            self.player.as_mut().map(|p| &mut p.vehicle),
            from,
            text,
        ) {
            return;
        }
        // a plugin's message to the same plugin here (`lan.send`)
        if self.plugin_lan_message(from, text) {
            return;
        }
        if super::accident::on_command(
            self.net.lan.as_mut(),
            self.session.traffic.as_mut(),
            from,
            text,
        ) {
            return;
        }
        let Some(command) = Command::parse(from, text) else {
            log::info!("LAN: command '{text}' from player {from} not taken");
            return;
        };
        match command {
            // a switch worked by a passenger of ours: only by one who is in our bus
            Command::Trigger(ev) => {
                let may = self.net.lan.as_ref().is_some_and(|l| {
                    let bus = self.player.as_ref().map(|p| &p.vehicle);
                    omsi_lan::passenger::may_work(l, from, bus, &ev)
                        || self.net.crew.may_serve_switch(
                            from,
                            omsi_lan::passenger::aboard_inside(l, from, bus),
                            &ev,
                        )
                });
                match self.player.as_mut().filter(|_| may) {
                    Some(p) => {
                        log::info!("LAN: player {from} works {ev} in our bus");
                        p.vehicle.trigger(&ev);
                    }
                    None => log::info!(
                        "LAN: player {from} asked for switch {ev} of our bus from outside it, or for one only the driver works: ignored"
                    ),
                }
            }
            // who serves another player's bus: its driver tells the session (#2859)
            Command::Crew(conductor) => match conductor {
                Some(id) => {
                    log::info!("LAN: player {id} is the conductor of player {from}'s bus");
                    self.net.conductors.insert(from, id);
                    if self.net.lan.as_ref().is_some_and(|l| l.my_id == id) {
                        self.service_msg = Some((
                            format!(
                                "You are the conductor of player {from}'s bus: its cash desk is yours"
                            ),
                            5.0,
                        ));
                    }
                }
                None => {
                    if self.net.conductors.remove(&from).is_some() {
                        log::info!("LAN: player {from}'s bus has no conductor now");
                    }
                }
            },
            // what the session allows of voice chat: asked of the host, told by it
            Command::SpeedLimitAsked => {
                if let Some(l) = self
                    .net
                    .lan
                    .as_mut()
                    .filter(|l| l.role == omsi_net::Role::Host)
                {
                    l.command(
                        from,
                        &format!(
                            "speed-limit {}",
                            omsi_lan::server_cfg::server_speed_limit_kmh()
                        ),
                    );
                }
            }
            Command::SpeedLimit(limit) => {
                omsi_lan::commands::set_speed_limit_kmh(limit);
                log::info!("LAN: server RP speed limit: {limit} km/h (0 = off)");
            }
            Command::VoiceAsked => {
                let range = self.settings.voice_range;
                if let Some(l) = self
                    .net
                    .lan
                    .as_mut()
                    .filter(|l| l.role == omsi_net::Role::Host)
                {
                    let policy = l.voice_policy().with_range(range);
                    l.set_voice_policy(policy);
                    l.set_voice_listener(from);
                    l.command(from, &policy.command());
                }
            }
            Command::Voice(policy) => {
                if let Some(v) = self.sound.voice.as_mut() {
                    v.set_policy(policy);
                }
            }
            // an administrator silenced our voice chat, or allowed it again
            Command::VoiceMuted(muted) => {
                if let Some(v) = self.sound.voice.as_mut() {
                    v.server_muted = muted;
                }
            }
            command => crate::admin::carry_out(self, from, command),
        }
    }

    /// The host's world as LAN play asks for it: its clock (set or caught up with) and its
    /// weather, for everything that keeps a clock of its own.
    pub(crate) fn apply_world_update(&mut self, u: lan::WorldUpdate) {
        match u {
            lan::WorldUpdate::Clock {
                year,
                day_of_year,
                time,
            } => {
                self.clock.year = year;
                self.clock.day_of_year = day_of_year;
                self.clock.time = time;
                if let Some(t) = self.session.traffic.as_mut() {
                    t.day_time = time;
                }
            }
            lan::WorldUpdate::Slew(s) => {
                self.clock.time = (self.clock.time + s).clamp(0.0, 86399.999);
                if let Some(t) = self.session.traffic.as_mut() {
                    t.day_time += s;
                }
            }
            lan::WorldUpdate::Weather(w, secs) => {
                log::info!(
                    "LAN: the host's weather: {}",
                    w.as_deref().unwrap_or("the map's default")
                );
                // (coming over to it as the host does and in the same time: the same sky and
                // sunlight for everybody)
                self.change_weather(w, false, secs);
            }
            lan::WorldUpdate::Tours(tours) => {
                if let Some(s) = self.session.schedule.as_mut() {
                    s.set_lan_tours(tours);
                }
            }
        }
        if let Some(p) = self.player.as_mut() {
            p.vehicle.host.clock = self.clock.clone();
        }
    }
}

/// A key as LAN play's chat line takes it (see `lan::ChatKey`).
pub(crate) fn chat_key_of(code: winit::keyboard::KeyCode) -> lan::ChatKey {
    use std::hash::{Hash, Hasher};
    use winit::keyboard::KeyCode;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    code.hash(&mut h);
    let role = match code {
        KeyCode::Enter | KeyCode::NumpadEnter => lan::ChatRole::Send,
        KeyCode::Escape => lan::ChatRole::Cancel,
        KeyCode::Backspace => lan::ChatRole::Erase,
        _ => lan::ChatRole::Other,
    };
    lan::ChatKey {
        id: h.finish(),
        role,
    }
}

impl crate::Args {
    /// What LAN play takes from the command line (see `omsi_lan::config::LanConfig`).
    pub(crate) fn lan_config(&self) -> omsi_lan::config::LanConfig {
        omsi_lan::config::LanConfig {
            root: self.root.clone(),
            map: self.map.clone(),
            weather: self.weather.clone(),
            season: self.season.clone(),
            date: self.date.clone(),
            day_of_year: self.day_of_year,
            time: self.time.clone(),
            bus: self.bus.clone(),
            paint: self.paint.clone(),
            driver: self.driver.clone(),
            lan_name: self.lan_name.clone(),
            lan_host: self.lan_host,
            hide_address: false,
            lan_join: self.lan_join.clone(),
            lan_ws_fallback: self.lan_ws_fallback.clone(),
            allow_server_fleet: self.allow_server_fleet,
            take_host_mods: self.take_host_mods,
            server: false,
            mod_fetch_error: None,
            entry: self.entry,
            spawn: self.spawn.clone(),
            hof: self.hof.clone(),
            line: self.line.clone(),
            tour: self.tour.clone(),
            trip: self.trip.clone(),
        }
    }

    /// Take back what LAN play changed (a joining player's map, date, time and weather, and
    /// the spawn choices a new map drops).
    pub(crate) fn take_lan_config(&mut self, c: &omsi_lan::config::LanConfig) {
        self.map = c.map.clone();
        self.weather = c.weather.clone();
        self.season = c.season.clone();
        self.date = c.date.clone();
        self.day_of_year = c.day_of_year;
        self.time = c.time.clone();
        self.entry = c.entry;
        self.spawn = c.spawn.clone();
        self.hof = c.hof.clone();
        self.line = c.line.clone();
        self.tour = c.tour.clone();
        self.trip = c.trip.clone();
    }
}

/// What LAN play asks of the game (see `omsi_lan::host::LanHost`): its arguments as they
/// are now and the world, when one is loaded.
pub(crate) struct AppLanHost<'a> {
    pub(crate) args: &'a crate::Args,
    pub(crate) world: Option<&'a crate::scene::World>,
}

impl omsi_lan::host::LanHost for AppLanHost<'_> {
    fn world(&self) -> Option<std::sync::Arc<omsi_sim::world_data::WorldData>> {
        self.world.map(|w| w.data())
    }

    fn world_lanes(&self) -> Vec<omsi_sim::traffic::Lane> {
        self.world
            .map(|w| {
                w.traffic_inbox
                    .peek(omsi_sim::world_data::TrafficArrivals::lanes_of)
            })
            .unwrap_or_default()
    }

    fn remote_vehicle(
        &self,
        args: &omsi_lan::config::LanConfig,
        ty: std::sync::Arc<omsi_sim::VehicleType>,
        scheme: Option<usize>,
        clock: omsi_sim::SimClock,
        fonts: Option<omsi_lan::mods::vehicles::SharedFonts>,
    ) -> (
        omsi_sim::VehicleInstance,
        Option<std::sync::Arc<omsi_vehicle::Hof>>,
    ) {
        let world = self
            .world
            .expect("another player's vehicle is made with a world loaded");
        let mut host = omsi_sim::VehicleHost::new(clock);
        let fonts = fonts.unwrap_or_else(|| world.fonts.clone());
        host.font_lib = Some(fonts.clone());
        let hof = self.depot_of(args, &ty);
        host.hof = hof.clone();
        host.paint_scheme = Some(scheme);
        host.remote_script_textures = true;
        host.remote_sound_triggers = true;
        let mut vehicle = omsi_sim::VehicleInstance::new(ty.clone(), host);
        vehicle.ground = None;
        if !ty.model.text_textures.is_empty() {
            vehicle.init_text_textures(&mut fonts.lock(), &|p| {
                omsi_texture::decode_file(p)
                    .ok()
                    .map(|i| (i.width, i.height, i.rgba))
            });
        }
        vehicle.apply_paint_vars(scheme);
        // the coupled sections of an articulated bus (drawn by the view as they are attached)
        let mut lead = ty.clone();
        let mut lead_rev = false;
        let mut seen = vec![lead.def.path.clone()];
        for _ in 0..crate::spawn::MAX_COUPLED_PARTS {
            let Some((path, rev)) = crate::spawn::next_coupled(&lead.def, lead_rev, true) else {
                break;
            };
            if crate::spawn::chain_has_part(&seen, &path) {
                break;
            }
            match omsi_sim::VehicleType::load(&args.root, &path) {
                Ok(t) => {
                    let t = std::sync::Arc::new(t);
                    vehicle.attach_trailer_ex(t.clone(), rev);
                    seen.push(path);
                    lead = t;
                    lead_rev = rev;
                }
                Err(e) => {
                    log::warn!("LAN: rear section {}: {e}", path.display());
                    break;
                }
            }
        }
        crate::traffic::load_part_fonts(&fonts, &mut vehicle);
        (vehicle, hof)
    }

    fn set_destination(
        &self,
        v: &mut omsi_sim::VehicleInstance,
        hof: Option<&omsi_vehicle::Hof>,
        line: &str,
        destination: &str,
    ) {
        crate::schedule::set_ai_destination(v, hof, line, destination, &[]);
    }

    fn version(&self) -> String {
        omsi_platform::VERSION.into()
    }

    fn publish_vehicles(&self, only: Vec<String>) {
        crate::lan::publish_vehicles(self.args.root.clone(), only);
    }

    fn season_folders(
        &self,
        cfg: &omsi_lan::config::LanConfig,
    ) -> Option<(Option<String>, Option<String>)> {
        let world = self.world?;
        let mut theirs = self.args.clone();
        theirs.take_lan_config(cfg);
        Some((
            crate::season_folder(&theirs, &world.global).1,
            omsi_texture::season_folder(),
        ))
    }

    fn weather_without_file(&self, w: &str) -> bool {
        crate::weather_model::is_natural(Some(w))
            || w == "cycle"
            || crate::weather_setup::custom_weather(Some(w)).is_some()
    }

    fn weather_report(&self, w: &str) -> Option<bool> {
        w.starts_with(crate::weather_setup::REPORT)
            .then(|| crate::weather_setup::from_report(w).is_some())
    }

    fn depot_of(
        &self,
        cfg: &omsi_lan::config::LanConfig,
        ty: &omsi_sim::VehicleType,
    ) -> Option<std::sync::Arc<omsi_vehicle::Hof>> {
        crate::find_hof_named(cfg.hof.as_deref(), self.world?, ty)
    }
}

#[cfg(test)]
#[path = "lan_tick_tests.rs"]
mod tests;

fn teleport_answer(arg: &str, allowed: bool) -> String {
    if !allowed {
        return "admin-result 0 rejected In a LAN session only the host moves vehicles on the map"
            .into();
    }
    match omsi_lan::admin::parse_self_teleport(arg) {
        Some((p, h)) => format!("teleport {:.3} {:.3} {:.3} {h:.3}", p.x, p.y, p.z),
        None => "admin-result 0 rejected Invalid teleport destination".into(),
    }
}

#[cfg(test)]
mod teleport_tests {
    use super::teleport_answer;

    #[test]
    fn a_host_moves_others_only_when_it_says_so() {
        assert!(teleport_answer("1 2 3 90", false).starts_with("admin-result 0 rejected"));
        assert_eq!(
            teleport_answer("1 2 3 90", true),
            "teleport 1.000 2.000 3.000 90.000"
        );
        assert!(teleport_answer("1 2 3", true).starts_with("admin-result 0 rejected"));
    }
}
