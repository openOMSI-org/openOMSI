//! The frame's start: the session's housekeeping, the graphics device, the frame's time and
//! the frame rate governor; then the start menu and the map still loading.

use super::*;

impl App {
    /// The photo mode's pictures, at the size chosen in its panel: not supersampled as well.
    pub(crate) fn photo_render_own_size(&mut self, lighting: &omsi_render::Lighting) {
        let scale = (self.renderer.as_ref()).map(|r| (r.options.render_scale, r.dynamic_scale()));
        if let Some(r) = &mut self.renderer {
            r.options.render_scale = r.options.render_scale.min(1.0);
            // (a photo stands still: it need not hold a frame rate)
            r.set_dynamic_scale(1.0);
        }
        self.photo_render(lighting);
        if let (Some(r), Some((scale, dynamic))) = (&mut self.renderer, scale) {
            r.options.render_scale = scale;
            r.set_dynamic_scale(dynamic);
        }
    }

    /// The frame's time, or none when the session ends (the graphics device is gone).
    pub(super) fn frame_timing(&mut self, event_loop: &ActiveEventLoop) -> Option<FrameTime> {
        if self.xr.vr_nav_edit.is_some() && (!self.vr_active() || self.view != "driver") {
            self.finish_vr_nav_edit();
        }
        if (!self.vr_active() || self.player.is_none())
            && matches!(
                self.menus.list_kind,
                Some(crate::game_lists::ListKind::Options(_))
            )
            && self
                .menus
                .admin_list
                .as_ref()
                .is_some_and(|rows| rows.iter().any(|(_, action)| action.starts_with("vr_nav_")))
        {
            self.open_list(crate::game_lists::ListKind::Options(0));
        }
        #[cfg(windows)]
        self.poll_vr_cursor_position();
        self.autosave_when_due();
        // the time of day a script set last frame (the nearer way round the clock)
        // (not with the real-time sync on: the clock stays the device's)
        if let Some(t) = self
            .session
            .pending_time
            .take()
            .filter(|_| !self.real_time_locked())
        {
            let d = (t - self.clock.time + 43_200.0).rem_euclid(86_400.0) - 43_200.0;
            self.shift_clock(d);
        }
        // the graphics device is gone (a driver reset, an external card unplugged):
        // nothing can be drawn again - end the session the ordinary way, so that the
        // summary, the personnel file and the LAN goodbye are not lost
        // the card ran out of memory: fewer textures (the finest levels of the far
        // ones go), before the driver gives the device up
        if let (Some(r), Some(w)) = (self.renderer.as_mut(), self.world.as_ref()) {
            if crate::memory::react_to_out_of_memory(w, r, &mut self.perf.texture_cut_at) {
                r.trim_idle_render_targets();
            }
        }
        let lost = |r: &omsi_render::Renderer| Some((r.device_lost()?, r.device_lost_reason()));
        if let Some((why, reason)) = self.renderer.as_ref().and_then(lost) {
            crate::support_bundle::record(self);
            let mut record = crate::support_bundle::diagnostics(self);
            record["device_lost"] = reason.into();
            omsi_platform::diagnostics::ended("device_lost", Some(record));
            if self.restart_after_device_loss() {
                log::warn!("device lost ({why}): the game goes on in a new start");
            } else {
                log::error!("ending the session: the graphics device was lost ({why})");
            }
            crate::platform::exit(event_loop);
            return None;
        }
        let desktop_vsync =
            self.settings.vsync && !self.vr_active() && !self.optimiser_holds_frame_rate();
        if let (Some(surface), Some(renderer)) = (self.gfx.surface.as_mut(), self.renderer.as_ref())
        {
            surface.set_vsync(
                renderer,
                desktop_vsync,
                (1..1000).contains(&self.settings.max_fps) && !cfg!(target_os = "android"),
            );
        }
        // in the own bus's cab: at the wheel, a passenger's view, or sitting in a
        // seat of it after getting up (its inside is drawn and heard from inside)
        self.cam.in_cab = matches!(self.view.as_str(), "driver" | "pax")
            || (self.view == "foot" && self.foot_bus() == Some(crate::humans::BusId::Player));
        self.cam.heard_inside = self.cam.in_cab
            || (self.view == "foot"
                && matches!(self.foot_bus(), Some(crate::humans::BusId::Ai(_))));
        // standing or sitting in another player's bus: that bus is drawn and heard
        // from inside (its interior meshes, not the outside ones over them)
        self.net.inside_remote = match self.foot_bus() {
            Some(crate::humans::BusId::Ai(x)) if self.view == "foot" => {
                crate::humans::remote_bus_player(x)
            }
            _ => None,
        };
        let now = Instant::now();
        let raw_dt = (now - self.last).as_secs_f32();
        self.log_frame(raw_dt);
        let draws = self
            .renderer
            .as_mut()
            .map_or((0, 0), |r| std::mem::take(&mut r.frame_draws));
        if self.settings.perf_overlay_on() {
            self.perf.overlay.sample(
                raw_dt,
                self.perf
                    .profile
                    .iter()
                    .map(|(key, value)| (key.name(), value)),
                draws,
            );
        } else if self.perf.overlay.started() {
            self.perf.overlay.reset();
        }
        self.bench_frame(raw_dt);
        let profiling = omsi_cfg::flags::OMSI_PROFILE.is_set();
        if profiling
            && self.perf.profile_mark.is_some()
            && self.perf.frame_times.len() < crate::perf_report::MAX_FRAMES
        {
            self.perf.frame_times.push(raw_dt);
            if self.perf.frame_times.len() <= crate::perf_report::STAGE_FRAMES {
                let keys = crate::profile_keys::ProfKey::ALL;
                if self.perf.frame_stages.is_empty() {
                    self.perf
                        .frame_stages
                        .reserve_exact(crate::perf_report::STAGE_FRAMES * keys.len());
                }
                self.perf.frame_stages.extend(
                    keys.iter().map(|&k| {
                        (self.perf.profile.get(k) - self.perf.profile_prev.get(k)) as f32
                    }),
                );
            }
        }
        let waited: f64 = [
            crate::profile_keys::ProfKey::Acquire,
            crate::profile_keys::ProfKey::Present,
            crate::profile_keys::ProfKey::Gpu,
        ]
        .iter()
        .map(|&k| self.perf.profile.get(k))
        .sum();
        let wait_this_frame = (waited - self.perf.governor_wait_prev).max(0.0) as f32;
        self.perf.governor_wait_prev = waited;
        self.optimiser_frame(raw_dt, wait_this_frame);
        self.min_fps_frame(raw_dt, wait_this_frame);
        let cpu = crate::startup::thread_cpu_seconds();
        let worked = (cpu.zip(self.perf.frame_cpu)).map(|(now, before)| now - before);
        self.perf.frame_cpu = cpu;
        if self.perf.total_frames > 60 {
            if raw_dt > 0.05 {
                self.perf.spikes += 1;
                self.log_stutter(raw_dt, worked, profiling);
            }
            self.perf.worst_ms = self.perf.worst_ms.max(raw_dt * 1000.0);
            // Reduce resolution only when slow frames spend substantial time waiting
            // for presentation or the GPU. Traffic, scripts and tile work can drop
            // the frame rate too, but fewer pixels cannot make those stages faster.
            // Keep the player's chosen scale and explicit fixed-scale override.
            // A fast V-synced frame can wait for the next refresh without being
            // GPU-bound. Count presentation wait only on slow frames.
            if raw_dt > 0.02 {
                self.perf.governor.2 += wait_this_frame;
            }
            self.perf.governor.0 += raw_dt;
            self.perf.governor.1 += 1;
            self.perf.governor.3 = self.perf.governor.3.max(raw_dt);
            if self.in_background() {
                self.perf.governor = (0.0, 0, 0.0, 0.0);
            } else if self.perf.governor.0 >= 5.0 {
                self.governor_reading();
            }
        }
        // every frame: a stutter's stages are this frame's, with or without profiling
        self.perf.profile_prev.clone_from(&self.perf.profile);
        let dt = self.perf.steady.step(raw_dt.min(0.1) as f64) as f32;
        self.last = now;
        Some(FrameTime { now, raw_dt, dt })
    }

    fn log_stutter(&mut self, raw_dt: f32, worked: Option<f64>, profiling: bool) {
        // a player's log says where a slow frame went too, at most every 10 s
        let due = self
            .perf
            .stutter_logged
            .is_none_or(|t| t.elapsed().as_secs() >= 10);
        if profiling || due {
            self.perf.stutter_logged = Some(Instant::now());
            // where the slow frame went: the stages that took more than 2 ms,
            // and what no stage accounts for (waiting for the window, the
            // system, other processes)
            let mut parts: Vec<(&'static str, f64)> = self
                .perf
                .profile
                .iter()
                .map(|(k, v)| (k.name(), v - self.perf.profile_prev.get(k)))
                .collect();
            let staged: f64 = parts
                .iter()
                .filter(|(k, _)| !k.contains('.'))
                .map(|p| p.1)
                .sum();
            parts.retain(|p| p.1 > 0.002);
            parts.sort_by(|a, b| b.1.total_cmp(&a.1));
            let list: Vec<String> = parts
                .iter()
                .map(|(k, v)| format!("{k} {:.0}", v * 1000.0))
                .collect();
            log::info!(
                "stutter: frame {} took {:.0} ms ({}; outside the stages {:.0} ms; busy {}; view {})",
                self.perf.total_frames,
                raw_dt * 1000.0,
                list.join(", "),
                (raw_dt as f64 - staged).max(0.0) * 1000.0,
                worked.map_or("?".into(), |s| format!("{:.0}", s * 1000.0)),
                self.view
            );
        }
    }

    pub(super) fn frame_limit(&self) -> u32 {
        if self.optimiser_holds_frame_rate() {
            1000
        } else if self.in_background() {
            background_limit(self.settings.max_fps)
        } else {
            omsi_cfg::flags::OMSI_MAX_FPS
                .parse::<u32>()
                .unwrap_or_else(|| crate::platform::frame_limit(self.settings.max_fps))
        }
    }

    /// Another window has the focus and the player does not drive on behind it: the game
    /// leaves the machine to the other programs. (Its frame rate then says nothing about
    /// what the machine can do.)
    pub(crate) fn in_background(&self) -> bool {
        self.input.input_away
            && !crate::platform::MOBILE
            && !self.vr_active()
            && !self.settings.ctrl_background
            && !self.perf.optimiser.running()
            && omsi_cfg::flags::OMSI_MAX_FPS.var().is_none()
    }

    /// Five seconds of frames are in: the render scale, and what goes when it is not enough.
    fn governor_reading(&mut self) {
        let (secs, frames, waited, longest) = self.perf.governor;
        let fps = frames as f32 / secs;
        let wait_share = waited / secs;
        self.perf.governor = (0.0, 0, 0.0, 0.0);
        if crate::memory::short_of_memory() {
            crate::memory::system_short_of_memory(Some(self));
        } else if crate::memory::memory_is_back()
            && let Some(w) = &self.world
        {
            log::info!("the system has memory again: the graphics card's limit is the set one");
            w.set_video_memory_limit(crate::memory::video_memory_limit(&self.settings));
        }
        // (once two readings fall short of the limit, they stay so for the drive)
        if self.perf.under_limit < 2 {
            // (the limit `frame_pace` keeps to)
            let limit = self.frame_limit();
            let short = (1..1000).contains(&limit) && fps < limit as f32 * 0.95;
            self.perf.under_limit = if short { self.perf.under_limit + 1 } else { 0 };
        }
        // Frame generation under Apple's 30 drawn frames a second: its generated frames
        // cost the card more than they bring (an M2 at 2940x1846: 35 a second fell to 13
        // with it). Off for this drive, as SSAO below.
        let settled = self
            .perf
            .generation_since
            .is_some_and(|t| t.elapsed().as_secs_f32() >= GENERATION_SETTLE);
        if self.perf.generation_too_slow < GENERATION_SLOW_READINGS
            && settled
            && self.settings.auto_lighten
        {
            self.perf.generation_too_slow = if fps < 30.0 {
                self.perf.generation_too_slow + 1
            } else {
                0
            };
            if self.perf.generation_too_slow >= GENERATION_SLOW_READINGS {
                log::warn!(
                    "frame rate {fps:.0} fps with frame generation: frame generation off to keep up"
                );
                let what = "frame generation off";
                self.service_msg = Some((
                    format!("The graphics card cannot keep up: {what} for this drive"),
                    4.0,
                ));
            }
        }
        let free = self.settings.scene_render_scale() <= 0.0
            && (self.settings.light() || self.settings.max_fps == 0 || self.settings.max_fps >= 50)
            && !omsi_cfg::flags::OMSI_FIXED_SCALE.is_set()
            && !self.optimiser_holds_frame_rate();
        if let Some(r) = self
            .renderer
            .as_mut()
            .filter(|r| !free && r.dynamic_scale() < 1.0)
        {
            r.set_dynamic_scale(1.0);
            log::info!(
                "the 3D picture is drawn at the full size of the window again (render scale no longer automatic)"
            );
        }
        // (the minimum frame rate has SSAO among its steps; it does not run in VR)
        let lighten =
            self.settings.auto_lighten && (self.settings.min_fps == 0 || self.vr_active());
        if let (Some(r), true) = (self.renderer.as_mut(), free) {
            let s = r.dynamic_scale();
            let limit = crate::platform::frame_limit(self.settings.max_fps);
            let aim = crate::platform::MOBILE.then(|| match limit {
                1..=60 => limit as f32,
                _ => 60.0,
            });
            let fps = if crate::platform::MOBILE {
                fps_but_for_a_hitch(secs, frames, longest)
            } else {
                fps
            };
            let mut step = render_scale_step(fps, wait_share, aim);
            // (up only after two readings in a row ask for it, 10 s: a step down
            // takes the wait for the card away, and the next reading alone asked
            // to go up again - a step up and down every 10 s, each one new targets
            // and a full upload of the instances, a stutter every time)
            // A step up that the next reading takes back doubles the readings the next
            // step up waits for (up to two minutes); one that holds brings them back to
            // two. A card at its limit went 85-100-85 % every 10 s for minutes (#2295).
            use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
            static UP_READINGS: AtomicU8 = AtomicU8::new(0);
            static UP_NEEDED: AtomicU8 = AtomicU8::new(2);
            static WENT_UP: AtomicBool = AtomicBool::new(false);
            if WENT_UP.load(Relaxed) {
                UP_NEEDED.store(
                    if step < 0.0 && crate::platform::MOBILE {
                        24
                    } else if step < 0.0 {
                        UP_NEEDED.load(Relaxed).saturating_mul(2).min(24)
                    } else {
                        2
                    },
                    Relaxed,
                );
            }
            let ups = if step > 0.0 {
                UP_READINGS.load(Relaxed).saturating_add(1)
            } else {
                0
            };
            // (a hot phone's lower limit is there to cool it, not for a larger picture)
            let hot = limit != self.settings.max_fps;
            if step > 0.0 && (hot || ups < UP_NEEDED.load(Relaxed)) {
                step = 0.0;
            }
            UP_READINGS.store(if step > 0.0 { 0 } else { ups }, Relaxed);
            r.set_dynamic_scale(s + step);
            WENT_UP.store(r.dynamic_scale() > s + 1e-3, Relaxed);
            if (r.dynamic_scale() - s).abs() > 1e-3 {
                log::info!(
                    "frame rate {fps:.0} fps (presentation wait {:.0}%): the 3D picture is drawn at {:.0} % of the window now",
                    wait_share * 100.0,
                    r.dynamic_scale() * 100.0
                );
                self.perf.governor_low = 0;
            } else if step < 0.0 {
                // at the smallest scale and still waiting for the card: after
                // two such readings the picture gets lighter itself (a weak or
                // old graphics chip keeps a playable frame rate)
                // (not on a reading taken with frame generation on: it goes first, and
                // its slow frames once took SSAO and the shadows along with it)
                if self.perf.generation_since.is_none() {
                    self.perf.governor_low += 1;
                }
                static FOUND: AtomicBool = AtomicBool::new(false);
                if !FOUND.load(Relaxed)
                    && finds_slow(
                        crate::platform::MOBILE,
                        self.settings.light_auto_open(),
                        self.perf.governor_low,
                        fps,
                        aim.unwrap_or(60.0),
                    )
                {
                    // once a run; the drive keeps its look, the flag counts from the next start
                    FOUND.store(true, Relaxed);
                    log::warn!(
                        "frame rate {fps:.0} fps at the smallest render scale: light mode from the next start"
                    );
                    crate::settings::light::save_found();
                }
                if lightens(lighten, self.perf.governor_low, fps) {
                    self.perf.governor_low = 0;
                    // (SSAO, for this drive only; the sun's shadows stay as set:
                    // turned off here, every tree and object stopped casting one
                    // part-way through a drive, #4040)
                    let what = r.lighten();
                    if let Some(what) = what {
                        log::warn!(
                            "frame rate {fps:.0} fps at the smallest render scale: {what} to keep up"
                        );
                        self.service_msg = Some((
                            format!("The graphics card cannot keep up: {what} for this drive"),
                            4.0,
                        ));
                    }
                }
            }
        }
    }

    /// The start menu (drawn here, nothing else this frame) and the map's first area still
    /// loading: false when the frame ends here.
    pub(super) fn frame_menus(
        &mut self,
        event_loop: &ActiveEventLoop,
        dt: f32,
        raw_dt: f32,
    ) -> bool {
        self.tick_succession(raw_dt);
        self.tick_room_switch(raw_dt);
        if !self.tick_leaving(event_loop, raw_dt) {
            return false;
        }
        if self.net.room.loading() {
            self.gfx.loading.update(
                omsi_loading::Phase::Room,
                omsi_ui::tr("Loading room"),
                omsi_ui::tr("Opening the room's map and content"),
                omsi_loading::Progress::Indeterminate,
            );
            self.present_loading();
            return false;
        }
        // (the cursor over the game menu: a hand over what can be clicked)
        if self.menus.game_menu.is_some() {
            let kind = self.menu_cursor_kind();
            self.set_cursor_kind(kind);
        }
        self.run_input_script(event_loop);
        if let Some(m) = self.menus.menu.as_ref() {
            if let Some(limit) = self.args.exit_after {
                if self.started.elapsed().as_secs_f32() > limit {
                    log::info!("menu: {} maps, {} vehicles", m.maps.len(), m.vehicles.len());
                    crate::platform::exit(event_loop);
                }
            }
            let lines = m.lines();
            if let (Some(hud), Some(s), Some(r), Some(scene), Some(win)) = (
                self.menus.hud.as_mut(),
                self.gfx.surface.as_ref(),
                self.renderer.as_mut(),
                self.scene.as_mut(),
                self.window.as_ref(),
            ) {
                hud.update(r, scene, &lines);
                if let omsi_render::Acquired::Success(frame)
                | omsi_render::Acquired::Suboptimal(frame) = s.acquire()
                {
                    let view = s.view(&r.device, &frame);
                    let cam = Camera {
                        position: DVec3::ZERO,
                        yaw: 0.0,
                        pitch: 0.0,
                        roll: 0.0,
                        fov_deg: 60.0,
                        near: 0.5,
                        far: 100.0,
                    };
                    let lighting = omsi_render::Lighting {
                        sky_color: glam::Vec3::new(0.08, 0.10, 0.14),
                        ..Default::default()
                    };
                    r.render(
                        scene,
                        &view,
                        s.config.width,
                        s.config.height,
                        &cam,
                        &lighting,
                    );
                    win.pre_present_notify();
                    s.present_with_renderer(r, frame);
                }
            }
            return false;
        }
        if !self.drive_start(event_loop) {
            // the session goes on while the map loads: a big map's first area took
            // longer than the host waits for a silent player
            if let Some(l) = self.net.lan.as_mut() {
                let planned = omsi_net::Pose {
                    bus: self.args.bus.clone().unwrap_or_default().replace('\\', "/"),
                    ..Default::default()
                };
                l.keepalive(dt, &planned);
            }
            return false;
        }
        true
    }
}

/// The frame limit of a game nobody looks at (0, or 1000 and more: none asked for).
pub(super) fn background_limit(asked: u32) -> u32 {
    if asked == 0 { 30 } else { asked.min(30) }
}

/// Whether a slow card's picture is made lighter now (`Renderer::lighten`): two readings in a
/// row at the smallest render scale under 30 frames a second, unless the player keeps the
/// graphics as set (`auto_lighten` off, #4569).
pub(super) fn lightens(auto_lighten: bool, low_readings: u32, fps: f32) -> bool {
    auto_lighten && low_readings >= 2 && fps < 30.0
}

/// A phone short of four fifths of its frame limit (48 fps of 60) at the smallest scale.
pub(super) fn finds_slow(
    mobile: bool,
    auto_open: bool,
    low_readings: u32,
    fps: f32,
    aim: f32,
) -> bool {
    mobile && auto_open && low_readings >= 2 && fps < aim * 0.8
}

#[cfg(test)]
mod lighten_tests {
    #[test]
    fn a_game_in_the_background_draws_at_most_30_frames() {
        for asked in [0, 30, 60, 144, 1000] {
            assert_eq!(super::background_limit(asked), 30);
        }
        assert_eq!(super::background_limit(20), 20, "the player's own is lower");
    }

    #[test]
    fn a_slow_phone_is_found_once() {
        assert!(super::finds_slow(true, true, 2, 40.0, 60.0));
        assert!(!super::finds_slow(true, true, 1, 40.0, 60.0));
        assert!(!super::finds_slow(true, false, 2, 40.0, 60.0));
        assert!(!super::finds_slow(false, true, 2, 40.0, 60.0));
        assert!(!super::finds_slow(true, true, 2, 50.0, 60.0));
        assert!(!super::finds_slow(true, true, 2, 26.0, 30.0));
    }

    #[test]
    fn a_slow_card_keeps_the_players_graphics_when_asked() {
        assert!(super::lightens(true, 2, 20.0));
        assert!(
            !super::lightens(true, 1, 20.0),
            "one slow reading is not enough"
        );
        assert!(!super::lightens(true, 2, 45.0), "fast enough");
        assert!(
            !super::lightens(false, 5, 10.0),
            "the player keeps the graphics as set"
        );
    }
}
