//! The picture in the window's frame: its lighting, the mirrors, the headset, the window's
//! picture and its presentation, the frame rate's limit and the session's statistics.

use super::*;

crate::app::stage_ctx!(
    /// The lighting stage's part of the game.
    LightingCx {
        reads: [net, world, clock, view],
        writes: [weather, player]
    }
);

/// The lighting the frame is drawn with.
pub(super) fn lighting(
    cx: LightingCx,
    dt: f32,
    daylight: omsi_sim::Daylight,
) -> omsi_render::Lighting {
    if let Some(w) = cx.weather.weather.as_ref() {
        // (on the game's clock: still while paused, faster with the time sped up)
        let secs = if *cx.clock.paused {
            0.0
        } else {
            dt * crate::app_impl::time_speed(cx.common.settings, cx.net) as f32
        };
        let rate = precip_of(w).1;
        // the snow cover that thawed since the last frame leaves its water on the road: the
        // cover `Rain::tick` advanced, so the road's water matches the snow that is drawn
        let melt = cx.weather.rain.take_melted();
        let air = DryingAir::of(w, daylight.altitude_deg);
        *cx.weather.wetness = road_wetness(rate, secs as f64, *cx.weather.wetness, &air, melt);
        // (once every ten seconds of the game's time)
        static LOGGED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);
        let tens = (cx.clock.clock.time / 10.0).floor() as i64;
        if omsi_cfg::flags::OMSI_DEBUG_RAIN.is_set()
            && LOGGED.swap(tens, std::sync::atomic::Ordering::Relaxed) != tens
        {
            log::info!(
                "road wetness {:.3} (rain {rate:.2}, melt {melt:.4}; dries in {:.0} s: {:.1} °C, {:.1} g/m³, wind {:.1} m/s, sun {:.2})",
                *cx.weather.wetness,
                1.0 / air.drying_rate().max(1e-9),
                air.temp,
                air.abs_hum,
                air.wind,
                air.sun
            );
        }
    }
    let inside = match cx
        .net
        .inside_remote
        .and_then(|id| cx.net.remotes.remotes.get(&id))
    {
        // (in another player's bus: its box is the one the camera is in)
        Some(rv) => Some(rv.vehicle()),
        None => cx.player.player.as_ref().map(|p| &p.vehicle),
    };
    steps::picture_lighting(
        &daylight,
        cx.weather.weather.as_ref(),
        *cx.weather.cloud_drift,
        *cx.weather.wetness,
        cx.weather.rain.snow_cover(),
        cx.world.world.as_deref(),
        inside,
        cx.player.player.as_ref().map(|p| &p.vehicle),
        &cx.weather.cabin_air,
        cx.common.settings,
        cx.clock.clock.run_time as f32,
        &*cx.weather.sky,
    )
}

impl App {
    /// The frame drawn and shown (or, with the window hidden, the simulation kept at a
    /// display's pace), the frame rate limited, the session's statistics.
    pub(super) fn frame_render(
        &mut self,
        event_loop: &ActiveEventLoop,
        time: &FrameTime,
        lighting: &omsi_render::Lighting,
        vr_nav_display: Option<crate::vr_navigator::Display>,
    ) {
        let mut finish = false;
        let mut reconfigure = false;
        crate::themes::sync(&self.settings.ui_theme_pack, self.settings.is_light_theme());
        if let (Some(s), Some(r)) = (self.gfx.surface.as_mut(), self.renderer.as_mut()) {
            s.set_glass(r, omsi_ui::theme::th().glass.is_some());
            // A Mac's frame generation (MetalFX), asked every frame: off for this drive once the
            // frame rate check found it too slow, `frame_time`; switched off and on in the menu,
            // it is tried again. (Windows' comes with the window's swap chain:
            // `game_lists::graphics::switch_frame_generation`.)
            #[cfg(target_os = "macos")]
            {
                let asked = self.settings.frame_generation();
                if !asked {
                    self.perf.generation_too_slow = 0;
                }
                let generation = s.set_frame_generation(
                    r,
                    asked && self.perf.generation_too_slow < GENERATION_SLOW_READINGS,
                );
                r.set_frame_generation(generation);
                let making = r.frames_generated().is_some_and(|n| n > 0);
                self.perf.generation_since = if making {
                    self.perf.generation_since.or_else(|| Some(Instant::now()))
                } else {
                    None
                };
            }
        }
        let shot = self.perf.shot.take();
        // (#1247: with the software cursor the game draws the arrow itself and the system's
        // cursor is never moved, which is what keeps G-SYNC running under WGC)
        let soft =
            if self.settings.software_cursor && !self.vr_active() && self.input.window_focused {
                let (x, y) = self.input.cursor;
                Some((
                    self.input.cursor_kind,
                    glam::Vec2::new(x, y),
                    self.settings.ui_scale,
                ))
            } else {
                None
            };
        self.software_cursor(soft);
        if let Some(s) = self.gfx.surface.as_ref() {
            let (w, h) = (s.config.width, s.config.height);
            self.touch_prepare(w, h);
        }
        if self.gfx.surface.is_some()
            && self.renderer.is_some()
            && self.scene.is_some()
            && self.camera.is_some()
            && self.window.is_some()
        {
            if let Some(shot) = shot {
                let file = shot.0.to_string_lossy().into_owned();
                self.frame_shot(shot, lighting);
                if self
                    .integrations
                    .plugins
                    .as_ref()
                    .is_some_and(|p| !p.is_empty())
                {
                    crate::plugins::queue_event(
                        &mut self.integrations.plugin_events,
                        "screenshot",
                        vec![omsi_plugin::InfoValue::Text(file)],
                    );
                }
            }
            // the photo mode's pictures (the window shows the developed photo)
            if self.photo.is_some() {
                self.photo_render_own_size(lighting);
            }
            // Driving motion blur follows the player bus's own speed, not the weather's.
            // Set after the photo and screenshot renders, so those stay unchanged.
            let blur_amount = if self.settings.driving_motion_blur
                && self.photo.is_none()
                && !self.paused
                && matches!(self.view.as_str(), "driver" | "pax" | "outside")
            {
                self.player
                    .as_ref()
                    .map(|p| {
                        (p.vehicle.physics.speed.abs() / 30.0).clamp(0.0, 1.0)
                            * self.settings.driving_motion_blur_intensity
                    })
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            if let Some(r) = self.renderer.as_mut() {
                r.set_driving_motion_blur(blur_amount);
            }
            let limit = self.frame_limit();
            let period = self.present_period(limit);
            // The mirrors only draw to their own textures. When the GPU
            // falls behind, submit them before waiting for the window so
            // their CPU work overlaps the previous frame's GPU work.
            let early = period.is_some()
                && self.perf.short_on_time()
                && self.photo.is_none()
                && self
                    .perf
                    .frame_deadline
                    .is_some_and(|(_, p)| Some(p) == period);
            if early {
                self.frame_mirrors(time.raw_dt, lighting);
            }
            let (frame, view, shown_nothing) = self.frame_acquire(&mut reconfigure);
            let presented = frame.is_some();
            match view {
                Some(view) => self.frame_draw(
                    (!early).then_some(time.raw_dt),
                    lighting,
                    vr_nav_display,
                    frame,
                    view,
                    period.filter(|_| presented),
                ),
                None => {
                    self.perf.present_at = None;
                    self.frame_hidden(time.now);
                }
            }
            self.frame_pace(time.now, shown_nothing, presented, limit);
            // (what the sim thread stepped meanwhile is back before the frame is counted or
            // the session finished, see `sim_thread`)
            self.join_sim_thread();
            finish = self.frame_count(event_loop);
            if let Some(win) = self.window.as_ref() {
                win.request_redraw();
            }
        }
        if reconfigure {
            // the drawable went away under us (display change, lost surface)
            if let (Some(s), Some(r), Some(win)) = (
                self.gfx.surface.as_mut(),
                self.renderer.as_ref(),
                self.window.as_ref(),
            ) {
                let size = crate::platform::surface_size(win);
                s.resize(r, size.width, size.height);
            }
        }
        if finish {
            self.finish_session();
        }
    }

    /// `shot <file>` from the input script.
    fn frame_shot(&mut self, shot: (PathBuf, bool), lighting: &omsi_render::Lighting) {
        let (Some(s), Some(r), Some(scene), Some(cam)) = (
            self.gfx.surface.as_ref(),
            self.renderer.as_mut(),
            self.scene.as_mut(),
            self.camera.as_ref(),
        ) else {
            return;
        };
        // `shot <file>` from the input script: the scene the window is showing,
        // from its camera and lighting, into a PNG - the only way to look at
        // what an automated window run draws (also when the window is hidden,
        // so it does not depend on a frame being acquired)
        let (path, include_touch) = shot;
        // the photo mode: its developed photo (stretched to the window) under its panel
        let developed = self
            .photo
            .as_ref()
            .filter(|ph| ph.render.showing_photo())
            .and_then(|ph| ph.shown())
            .map(|(w, h, px)| crate::photo::stretch(w, h, px, s.config.width, s.config.height));
        // a player's screenshot is the world without the interface over it, as OMSI's
        // (#1265); the input script's pictures keep it for the visual tests
        let hud = (!include_touch).then(|| std::mem::take(&mut scene.overlays));
        let upscaled = (!include_touch)
            .then(|| r.temporal_picture(s.config.width, s.config.height))
            .flatten();
        let picture = developed.map(Ok).or(upscaled).unwrap_or_else(|| {
            r.render_to_image(scene, s.config.width, s.config.height, cam, lighting)
        });
        if let Some(hud) = hud {
            scene.overlays = hud;
        }
        match picture {
            Ok(mut px) => match {
                // (with the on-screen controls, when there are)
                if let Some(over) = self
                    .shell
                    .picture_for_shot(r, s.config.width, s.config.height)
                {
                    crate::touch::composite(&mut px, &over);
                }
                if include_touch {
                    if let Some(over) = self.input.touch.picture(r, s.config.width, s.config.height)
                    {
                        crate::touch::composite(&mut px, &over);
                    }
                }
                image::save_buffer(
                    &path,
                    &px,
                    s.config.width,
                    s.config.height,
                    image::ColorType::Rgba8,
                )
            } {
                Ok(()) => {
                    log::info!("input script: window picture written to {}", path.display());
                    if !include_touch {
                        crate::platform::to_gallery(&path);
                        if cfg!(target_os = "android") {
                            self.service_msg = Some((
                                omsi_ui::tr("Screenshot saved to the gallery").into_owned(),
                                4.0,
                            ));
                        }
                    }
                }
                Err(e) => log::warn!("input script: {} could not be written: {e}", path.display()),
            },
            Err(e) => log::warn!("input script: the window picture could not be rendered: {e}"),
        }
    }

    /// The window's picture to draw into (none: the window is hidden; `reconfigure`: the
    /// drawable went away), and whether nothing is shown this frame.
    fn frame_acquire(
        &mut self,
        reconfigure: &mut bool,
    ) -> (
        Option<omsi_render::WindowFrame>,
        Option<wgpu::TextureView>,
        bool,
    ) {
        let (Some(s), Some(r)) = (self.gfx.surface.as_ref(), self.renderer.as_ref()) else {
            return (None, None, true);
        };
        // A window that is hidden (another app covers it, another Space) gets
        // no frames on macOS. OMSI_RENDER_OCCLUDED=1 draws them into a texture
        // of the window's size anyway and waits for the GPU as a present would,
        // so frame times can be measured with the window out of sight.
        let __t = Instant::now();
        // OMSI_HIDE_WINDOW=from,to: treat the window as hidden between these
        // seconds of the session (the frame is acquired and dropped unshown), to
        // check the hidden-window path without covering the window by hand
        let hide_test = omsi_cfg::flags::OMSI_HIDE_WINDOW.var().and_then(|v| {
            let mut it = v.split(',').filter_map(|x| x.trim().parse::<f32>().ok());
            Some((it.next()?, it.next()?))
        });
        let hidden_now = hide_test
            .map(|(a, b)| (a..b).contains(&self.started.elapsed().as_secs_f32()))
            .unwrap_or(false);
        let acquired = match s.acquire() {
            omsi_render::Acquired::Success(_) | omsi_render::Acquired::Suboptimal(_)
                if hidden_now =>
            {
                omsi_render::Acquired::Occluded
            }
            other => other,
        };
        let (frame, stand_in) = match acquired {
            omsi_render::Acquired::Success(frame) | omsi_render::Acquired::Suboptimal(frame) => {
                (Some(frame), None)
            }
            omsi_render::Acquired::Occluded
                if omsi_cfg::flags::OMSI_RENDER_OCCLUDED.is_set()
                    || omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set() =>
            {
                let (w, h) = (s.config.width, s.config.height);
                if self
                    .gfx
                    .stand_in
                    .as_ref()
                    .map(|t| (t.width(), t.height()) != (w, h))
                    .unwrap_or(true)
                {
                    self.gfx.stand_in = Some(r.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("hidden window"),
                        size: wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: r.format(),
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    }));
                }
                (
                    None,
                    self.gfx
                        .stand_in
                        .as_ref()
                        .map(|t| t.create_view(&Default::default())),
                )
            }
            omsi_render::Acquired::Outdated | omsi_render::Acquired::Lost => {
                *reconfigure = true;
                (None, None)
            }
            _ => (None, None),
        };
        self.perf.profile.add(
            crate::profile_keys::ProfKey::Acquire,
            __t.elapsed().as_secs_f64(),
        );
        if frame.is_none() {
            self.gfx.hidden_frames += 1;
        }
        let shown_nothing = frame.is_none() && stand_in.is_none();
        let view = frame.as_ref().map(|f| s.view(&r.device, f)).or(stand_in);
        (frame, view, shown_nothing)
    }

    fn present_period(&self, limit: u32) -> Option<std::time::Duration> {
        let s = self.gfx.surface.as_ref()?;
        let r = self.renderer.as_ref()?;
        (cfg!(windows)
            && !self.vr_active()
            && !self.settings.vsync
            && (1..1000).contains(&limit)
            && s.frame_generation_kind().is_none()
            && matches!(
                s.config.present_mode,
                wgpu::PresentMode::AutoNoVsync
                    | wgpu::PresentMode::Immediate
                    | wgpu::PresentMode::Mailbox
            )
            && r.device.adapter_info().backend == wgpu::Backend::Vulkan)
            .then(|| std::time::Duration::from_secs_f64(1.0 / limit as f64))
    }

    /// The mirrors, the headset's picture, the mirror panels, the window's picture and the
    /// on-screen controls, and the picture shown.
    fn frame_draw(
        &mut self,
        mirror_dt: Option<f32>,
        lighting: &omsi_render::Lighting,
        vr_nav_display: Option<crate::vr_navigator::Display>,
        frame: Option<omsi_render::WindowFrame>,
        view: wgpu::TextureView,
        period: Option<std::time::Duration>,
    ) {
        #[cfg(not(windows))]
        let _ = vr_nav_display;
        // (the photo mode draws the live picture while its camera moves, the photo once it
        // stands - as its panel decided when it was drawn this frame: asked again here, after
        // the photo's pictures were taken, the photo had become ready meanwhile, the scene was
        // left out and the panel had no photo in it - the window flashed black)
        let photo = self.photo.is_some() && self.shell.opaque;
        let clean = self.clean_screen_shown();
        if let Some(dt) = mirror_dt.filter(|_| !photo) {
            self.frame_mirrors(dt, lighting);
        }
        let (Some(s), Some(r), Some(scene), Some(cam), Some(win)) = (
            self.gfx.surface.as_ref(),
            self.renderer.as_mut(),
            self.scene.as_mut(),
            self.camera.as_ref(),
            self.window.as_ref(),
        ) else {
            return;
        };
        let __t = Instant::now();
        #[cfg(windows)]
        let mut mirrored = false;
        #[cfg(not(windows))]
        let mirrored = false;
        #[cfg(windows)]
        if let Some(vr) = self.xr.vr.as_mut() {
            let menu_range = self
                .ui
                .as_ref()
                .map(|u| u.menu_overlay_range.clone())
                .unwrap_or(0..0);
            let cursor_overlay = self
                .ui
                .as_ref()
                .and_then(|u| u.vr_cursor_overlay)
                .filter(|_| self.xr.vr_nav_edit.is_none());
            let tooltip_overlay = self
                .ui
                .as_ref()
                .and_then(|u| u.vr_tooltip_overlay)
                .filter(|_| self.xr.vr_nav_edit.is_none());
            match vr.render(
                r,
                scene,
                cam,
                &lighting,
                &view,
                (s.config.width, s.config.height),
                menu_range,
                cursor_overlay,
                tooltip_overlay,
                self.input.cursor,
                self.player
                    .as_ref()
                    .map(|p| (p.vehicle.position, p.vehicle.body_rotation())),
                vr_nav_display
                    .filter(|d| d.placement.enabled)
                    .and_then(|d| {
                        self.menus
                            .navigator
                            .as_ref()
                            .and_then(|n| n.panel_overlay)
                            .map(|index| (index, d))
                    }),
                self.player.as_ref().map(|p| p.uid),
                self.settings.vr_head_smoothing_ms,
                !self.input.mouse_drive,
                self.xr.vr_zoom_active,
            ) {
                Ok(visible) => mirrored = visible,
                Err(e) => {
                    log::error!("OpenXR rendering stopped: {e:#}");
                    self.xr.vr = None;
                }
            }
        }
        // The separate glow belongs to the window's own picture only. The mirrors, the headset
        // and any pictures taken this frame were drawn with the frame's `main_view` flag off.
        r.set_nightmap_glow(self.settings.nightmap_glow);
        if photo {
            // (the developed photo covers the window: the screens draw it)
        } else if !mirrored && self.settings.triple.enabled && !self.settings.vr_requested() {
            let rig = self.settings.triple.zoomed(
                s.config.width,
                s.config.height,
                self.cam.view_zoom.get(&self.view).copied().unwrap_or(1.0)
                    * self.cam.zoom_hold.factor,
            );
            r.render_triple(
                scene,
                &view,
                s.config.width,
                s.config.height,
                cam,
                lighting,
                &rig,
            );
        } else if !mirrored {
            r.render_window(scene, &view, s.config.width, s.config.height, cam, lighting);
        }
        // a glass theme's pause menu: the picture under it, as the scene left it, blurred on the
        // graphics card for its panels (where the window's picture can be copied)
        match omsi_ui::theme::th()
            .glass
            .filter(|_| self.menus.game_menu.is_some() && !photo && !mirrored)
        {
            Some(glass) if self.shell.glass_due(self.paused) => {
                if let Some(picture) = frame.as_ref().and_then(|f| s.picture(f)) {
                    self.shell
                        .capture_backdrop(r, &picture, glass.blur * self.shell.scale);
                }
            }
            Some(_) => {}
            None => self.shell.glass_closed(),
        }
        // the pause menu and the photo mode's panel
        self.shell.render(r, &view, s.config.width, s.config.height);
        // the on-screen controls over the picture (a phone)
        if !clean {
            self.input
                .touch
                .render(r, &view, s.config.width, s.config.height);
        }
        self.perf.profile.add(
            crate::profile_keys::ProfKey::Render,
            __t.elapsed().as_secs_f64(),
        );
        if omsi_cfg::flags::OMSI_PROFILE_GPU.is_set() {
            // wait for the GPU here, so that its time shows as a stage of its own
            let __t = Instant::now();
            let _ = omsi_render::wait_gpu(&r.device, None);
            self.perf.profile.add(
                crate::profile_keys::ProfKey::Gpu,
                __t.elapsed().as_secs_f64(),
            );
        }
        // Even frame starts can still give a long/short pair on screen (a
        // mirror draw, then none). Space the finished pictures using the
        // limiter's idle time. Leave synced and generated frames alone.
        let previous = self.perf.present_at.take();
        if let Some(period) = period {
            let submitted = Instant::now();
            let at = present_target(
                previous.filter(|_| !self.perf.short_on_time()),
                self.perf.frame_deadline,
                submitted,
                period,
                |timeout| {
                    let start = Instant::now();
                    let ready = gpu_ready_by(&r.device, submitted + timeout);
                    let end = Instant::now();
                    self.perf.profile.add(
                        crate::profile_keys::ProfKey::Gpu,
                        (end - start).as_secs_f64(),
                    );
                    ready
                },
            );
            self.perf.present_at = Some(at);
            let ready = Instant::now();
            if at > ready {
                wait_until(at);
                self.perf.profile.add(
                    crate::profile_keys::ProfKey::Limiter,
                    ready.elapsed().as_secs_f64(),
                );
            }
        }
        let __t = Instant::now();
        match frame {
            Some(frame) => {
                // (without V-sync max_fps paces the frames: waiting for the compositor's frame callback cost a missed refresh each slow frame)
                if self.settings.vsync {
                    win.pre_present_notify();
                }
                s.present_with_renderer(r, frame);
            }
            None => {
                let _ = omsi_render::wait_gpu(&r.device, None);
            }
        }
        self.perf.profile.add(
            crate::profile_keys::ProfKey::Present,
            __t.elapsed().as_secs_f64(),
        );
    }

    /// How fast the mirrors may be redrawn in turns: uncapped in VR and in
    /// `every` mode (and whenever the every-frame HUD panels are up), off when
    /// no mirrors are shown, else the refresh setting's rate.
    fn mirror_hz(
        vr_active: bool,
        mirrors_shown: bool,
        refresh: &str,
        hud_every: bool,
    ) -> Option<f32> {
        if vr_active {
            None
        } else if !mirrors_shown {
            Some(0.0)
        } else if refresh == "every" || hud_every {
            None
        } else if refresh == "full" {
            Some(MIRROR_MAX_HZ_FULL)
        } else {
            Some(MIRROR_MAX_HZ_ECO)
        }
    }

    /// The bus's mirrors redrawn, in turn, within their budget.
    fn frame_mirrors(&mut self, raw_dt: f32, lighting: &omsi_render::Lighting) {
        // the performance line counts this frame's mirror pictures, panel draws
        // included; every redraw path below adds to it
        self.gfx.mirrors_drawn = 0;
        let (Some(s), Some(r), Some(scene), Some(cam)) = (
            self.gfx.surface.as_ref(),
            self.renderer.as_mut(),
            self.scene.as_mut(),
            self.camera.as_ref(),
        ) else {
            return;
        };
        let __t = Instant::now();
        // One mirror a turn, in turn, at most MIRROR_RATE pictures a second in
        // all: a mirror costs half the main picture's CPU time, and at 140 fps
        // five mirrors were each redrawn 28 times a second, a small picture
        // that nobody can tell from 15.
        // Every mirror at least MIRROR_MIN_HZ, though: with eight of them (the
        // Procity) at 25 fps each was redrawn three times a second, and the
        // street jerked past in them - up to two a frame then (each costs a
        // few milliseconds of the frame).
        if let (Some(p), Some(w)) = (self.player.as_ref(), self.world.as_ref()) {
            steps::mirror_hud_sync(
                &mut self.gfx.mirror_hud,
                w,
                p,
                self.settings.mirror_hud,
                self.settings.mirror_hud_blinkers,
            );
        }
        r.options.mirror_enhanced = self.settings.mirror_quality == "enhanced";
        #[cfg(windows)]
        let vr_active = self.xr.vr.is_some();
        #[cfg(not(windows))]
        let vr_active = false;
        let mirrors_shown = self.settings.mirror_size != 0
            && self.settings.mirror_refresh != "off"
            && (self.cam.in_cab
                || self
                    .player
                    .as_ref()
                    .is_some_and(|p| (p.vehicle.position - cam.position).length() < 12.0));
        self.gfx.sim_view.people.mirror_hz = Self::mirror_hz(
            vr_active,
            mirrors_shown,
            &self.settings.mirror_refresh,
            self.settings.mirror_hud_every_frame && self.gfx.mirror_hud.active(),
        );
        // With `mirror_hud_every_frame` the mirror panels in the cab (Ctrl+M) are drawn every
        // frame, whatever the refresh setting, seen in the glass or not: a driving aid on the
        // screen, not a small picture far off. The other mirrors take their turns below without
        // them. (In VR the panels are not drawn.)
        let mut panel_cams = std::mem::take(&mut self.gfx.mirror_panel_cams);
        if self.settings.mirror_size != 0
            && !vr_active
            && self.cam.in_cab
            && self.gfx.mirror_hud.active()
        {
            self.gfx.mirror_hud.cams_into(&mut panel_cams);
        } else {
            panel_cams.clear();
        }
        r.begin_mirror_visibility_frame(
            s.config.width,
            s.config.height,
            !vr_active && !self.settings.triple.enabled && self.settings.mirror_size != 0,
            lighting,
        );
        let every_frame = self.settings.mirror_hud_every_frame;
        let mut panel_px: Vec<(usize, f32)> = Vec::new();
        if !panel_cams.is_empty() {
            self.gfx.mirror_hud.sizes_into(
                s.config.width as f32,
                s.config.height.max(1) as f32,
                &mut panel_px,
            );
        }
        let (skip, on_screen): (&[usize], &[(usize, f32)]) = if every_frame {
            (&panel_cams, &[])
        } else {
            (&[], &panel_px)
        };
        if every_frame && !panel_cams.is_empty() {
            if let (Some(w), Some(p)) = (self.world.as_ref(), self.player.as_ref()) {
                let view = (
                    *cam,
                    s.config.width as f32 / s.config.height.max(1) as f32,
                    (s.config.width, s.config.height),
                );
                let panel_redraw = render_mirrors(
                    r,
                    scene,
                    w,
                    p,
                    lighting,
                    MirrorPick::Only(&panel_cams),
                    Some(view),
                    &panel_px,
                );
                self.gfx.mirrors_drawn += panel_redraw.drawn;
            }
        }
        if self.settings.mirror_size == 0 {
            self.gfx.mirror_budget = 0.0;
            self.gfx.mirrors_seen = 0;
            self.gfx.mirrors_drawn = 0;
        } else if self.settings.mirror_refresh == "every" && !vr_active {
            // every mirror in the picture every frame: the street goes by in them as smoothly
            // as through the windscreen (in turns, each picture was a step behind, and the
            // steps grew with the speed - the mirrors seemed to shake)
            self.gfx.mirror_budget = 0.0;
            let mirror_view = if self.settings.triple.enabled {
                None
            } else {
                Some((
                    *cam,
                    s.config.width as f32 / s.config.height.max(1) as f32,
                    (s.config.width, s.config.height),
                ))
            };
            let near = self
                .player
                .as_ref()
                .is_some_and(|p| (p.vehicle.position - cam.position).length() < 12.0);
            if let (Some(w), Some(p)) = (self.world.as_ref(), self.player.as_ref()) {
                if self.cam.in_cab || near {
                    let redraw = render_mirrors(
                        r,
                        scene,
                        w,
                        p,
                        lighting,
                        MirrorPick::All(skip),
                        mirror_view,
                        on_screen,
                    );
                    self.gfx.mirrors_seen = redraw.seen;
                    self.gfx.mirrors_planned = redraw.planned;
                    self.gfx.mirrors_drawn += redraw.drawn;
                }
            }
        } else if self.settings.mirror_refresh == "off" {
            self.gfx.mirror_budget = 0.0;
            if let (Some(w), Some(p)) = (self.world.as_ref(), self.player.as_ref()) {
                let since = match &self.gfx.frozen_mirrors {
                    Some(m) if m.bus == p.uid => m.since,
                    _ => -1.0,
                };
                let next = since.max(0.0) + raw_dt.min(0.1);
                // (and while the driver turns a mirror, so it can be aimed)
                if since < 0.0
                    || (since < MIRROR_FREEZE_REDRAW && next >= MIRROR_FREEZE_REDRAW)
                    || p.mirrors_dirty
                {
                    let redraw = render_mirrors(
                        r,
                        scene,
                        w,
                        p,
                        lighting,
                        MirrorPick::All(skip),
                        None,
                        on_screen,
                    );
                    self.gfx.mirrors_seen = redraw.seen;
                    self.gfx.mirrors_planned = redraw.planned;
                    self.gfx.mirrors_drawn += redraw.drawn;
                }
                self.gfx.frozen_mirrors = Some(FrozenMirrors {
                    bus: p.uid,
                    since: next,
                });
            }
        } else {
            let mirrors = self
                .player
                .as_ref()
                .map(|p| p.vehicle.ty.def.cameras_reflexion.len())
                .unwrap_or(0);
            let rate = {
                if vr_active {
                    // Preserve the user's total redraw budget. A negative
                    // value explicitly requests every mirror each frame.
                    omsi_cfg::flags::OMSI_OPENXR_MIRROR_RATE
                        .parse::<f32>()
                        .filter(|rate| rate.is_finite() && *rate >= -1.0)
                        .unwrap_or(self.settings.vr_mirror_rate)
                } else {
                    let max_hz = if self.settings.mirror_refresh == "full" {
                        MIRROR_MAX_HZ_FULL
                    } else {
                        MIRROR_MAX_HZ_ECO
                    };
                    crate::camera_util::mirror_pictures_rate(
                        self.gfx.mirrors_seen,
                        self.gfx.mirrors_planned,
                        MIRROR_RATE,
                        max_hz,
                    )
                }
            };
            // The desktop camera does not follow the headset. Culling by
            // its frustum can leave a mirror visible in VR uninitialised
            // (black). Refresh all bus mirrors in VR, still taking turns
            // within the configured budget; keep desktop visibility culling.
            // (Panels taking their turns keep their mirrors in the turns, in the picture or
            // not. Panels drawn every frame above are left out of the turns instead.)
            let mirror_view = if vr_active || self.settings.triple.enabled {
                None
            } else {
                Some((
                    *cam,
                    s.config.width as f32 / s.config.height.max(1) as f32,
                    (s.config.width, s.config.height),
                ))
            };
            // (in the cab, and from outside too while the bus is near: its
            // mirrors are seen from the pavement and stood frozen)
            let near = self
                .player
                .as_ref()
                .zip(self.camera.as_ref())
                .is_some_and(|(p, c)| (p.vehicle.position - c.position).length() < 12.0);
            let draw_limit = if vr_active {
                if self.cam.in_cab || near {
                    vr_mirror_updates(&mut self.gfx.mirror_budget, raw_dt, rate, mirrors)
                } else {
                    self.gfx.mirror_budget = 0.0;
                    0
                }
            } else {
                let min_rate = self.gfx.mirrors_seen.max(1) as f32 * MIRROR_MIN_HZ;
                mirror_updates(
                    &mut self.gfx.mirror_budget,
                    &mut self.gfx.mirror_dt,
                    raw_dt,
                    rate,
                    min_rate,
                    self.gfx.mirrors_seen.clamp(1, 2),
                )
            };
            if vr_active && rate < 0.0 && draw_limit > 0 {
                // Every frame is an explicit opt-out from the redraw budget.
                if let (Some(w), Some(p)) = (self.world.as_ref(), self.player.as_ref()) {
                    let redraw = render_mirrors(
                        r,
                        scene,
                        w,
                        p,
                        lighting,
                        MirrorPick::All(skip),
                        mirror_view,
                        on_screen,
                    );
                    self.gfx.mirrors_seen = redraw.seen;
                    self.gfx.mirrors_planned = redraw.planned;
                    self.gfx.mirrors_drawn += redraw.drawn;
                }
            } else if draw_limit > 0 && (self.cam.in_cab || near) {
                if let (Some(w), Some(p)) = (self.world.as_ref(), self.player.as_ref()) {
                    let redraw = render_mirrors(
                        r,
                        scene,
                        w,
                        p,
                        lighting,
                        MirrorPick::Turns {
                            budget: draw_limit,
                            skip,
                        },
                        mirror_view,
                        on_screen,
                    );
                    self.gfx.mirrors_seen = redraw.seen;
                    self.gfx.mirrors_planned = redraw.planned;
                    self.gfx.mirrors_drawn += redraw.drawn;
                }
            }
        }
        self.gfx.mirror_panel_cams = panel_cams;
        self.perf.profile.add(
            crate::profile_keys::ProfKey::Mirrors,
            __t.elapsed().as_secs_f64(),
        );
    }

    /// Nothing to draw into: what was uploaded let go, the simulation at a display's pace.
    fn frame_hidden(&mut self, now: Instant) {
        let Some(r) = self.renderer.as_ref() else {
            return;
        };
        // Nothing to draw into (a hidden window): the simulation goes on at
        // a display's pace instead of spinning a core a thousand times a
        // second. What it uploaded (traffic instances, streamed tiles,
        // people, the navigator) waits in wgpu's staging buffers until the
        // next submit, so submit the deferred commands alone to let them go: without it a hidden
        // window on Ahlheim grew by 100 MB a second (5.6 GB after 55 s).
        let __t = Instant::now();
        r.queue.submit(r.take_deferred_commands());
        let _ = r.device.poll(wgpu::PollType::Poll);
        self.perf.profile.add(
            crate::profile_keys::ProfKey::Present,
            __t.elapsed().as_secs_f64(),
        );
        if let Some(rest) = std::time::Duration::from_millis(16).checked_sub(now.elapsed()) {
            std::thread::sleep(rest);
        }
    }

    /// The frame rate's limit: the rest of the frame's time slept. `presented`: the frame
    /// went to the window's surface (with V-sync its present already waits for the screen).
    fn frame_pace(&mut self, now: Instant, shown_nothing: bool, presented: bool, max_fps: u32) {
        let asked = max_fps;
        // (a chip short of the limit: the screen at its fastest, a late frame shows one short
        // refresh later - an iPad at 15 ms a frame showed every 15th for 33 ms at 60 Hz)
        crate::platform::screen_rate(
            if asked >= 1000 { 0 } else { asked },
            self.perf.governor_low > 0 || self.perf.under_limit >= 2,
        );
        let mut screen_hz = None;
        // 0 = the screen's refresh rate: frames the screen never shows only heat the
        // machine (with V-sync off and no limit an M4 drew 300 frames a second in the
        // depot and ran hot); 1000 and more = no limit at all
        let max_fps = if max_fps == 0 {
            // (asked of the system once a second, not every frame: it is a round trip to
            // the window server, and a window only moves to another screen now and then)
            static RATE: parking_lot::Mutex<Option<(Instant, Option<f64>)>> =
                parking_lot::Mutex::new(None);
            let mut rate = RATE.lock();
            screen_hz = match *rate {
                Some((at, r)) if now.duration_since(at) < std::time::Duration::from_secs(1) => r,
                _ => {
                    let r = self
                        .window
                        .as_ref()
                        .and_then(|w| w.current_monitor())
                        .and_then(|m| m.refresh_rate_millihertz())
                        .map(|mhz| mhz as f64 / 1000.0)
                        .filter(|r| *r >= 29.5);
                    *rate = Some((now, r));
                    r
                }
            };
            screen_hz.map_or(120, |r| r.round() as u32)
        } else if max_fps >= 1000 {
            0
        } else {
            max_fps
        };
        // a frame not shown (the window minimised or out of sight): 30 frames a
        // second keep the simulation and the sound going; more is only heat
        // (OMSI_RENDER_OCCLUDED, which draws them anyway, keeps its pace)
        let max_fps = if shown_nothing {
            if max_fps == 0 { 30 } else { max_fps.min(30) }
        } else {
            max_fps
        };
        #[cfg(windows)]
        let vr_active = self.xr.vr.is_some();
        #[cfg(not(windows))]
        let vr_active = false;
        // With V-sync and no limit of the player's own (0 = the screen's rate) the present
        // already holds the frames to the screen's refresh. Sleeping a refresh from each
        // frame's start on top of it drifted against the screen's vblank: now and then a
        // frame slept past one and waited for the next, two refreshes for one frame.
        let vsync_paces = presented
            && asked == 0
            && self.gfx.surface.as_ref().is_some_and(|s| {
                matches!(
                    s.config.present_mode,
                    wgpu::PresentMode::Fifo
                        | wgpu::PresentMode::FifoRelaxed
                        | wgpu::PresentMode::AutoVsync
                )
            });
        self.perf.steady.refresh = screen_hz
            .filter(|_| vsync_paces && !vr_active)
            .map(|hz| 1.0 / hz);
        if max_fps > 0 && !vr_active && !vsync_paces {
            let __t = Instant::now();
            let period = std::time::Duration::from_secs_f64(1.0 / max_fps as f64);
            let deadline = on_screen_beat(
                next_deadline(self.perf.frame_deadline, now, __t, period),
                period,
            );
            let paced = self.perf.present_at.is_some()
                && self.perf.frame_deadline.is_some_and(|(_, p)| p == period);
            self.perf
                .record_slack(paced.then(|| deadline.saturating_duration_since(__t)));
            self.perf.frame_deadline = Some((deadline, period));
            wait_until(deadline);
            self.perf.profile.add(
                crate::profile_keys::ProfKey::Limiter,
                __t.elapsed().as_secs_f64(),
            );
        } else {
            self.perf.record_slack(None);
            self.perf.frame_deadline = None;
        }
    }

    /// The frames counted, `--exit-after` with its statistics (true: the session ends), and
    /// the window's title once a second.
    fn frame_count(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let (Some(_), Some(r), Some(cam), Some(win)) = (
            self.gfx.surface.as_ref(),
            self.renderer.as_mut(),
            self.camera.as_ref(),
            self.window.as_ref(),
        ) else {
            return false;
        };
        let mut finish = false;
        self.perf.frames += 1;
        // (this session started well, see omsi-guard; not `frames`, which starts again every
        // second and never gets there below 60 fps)
        if self.perf.total_frames == 60 {
            omsi_guard::healthy(omsi_guard::journal::Kind::Game);
        }
        let profiling = omsi_cfg::flags::OMSI_PROFILE.is_set();
        // (the warm-up: 15 s of play, not of the process - a big map's loading took most of
        // 15 s, and the summary then held the first heavy frames of play; marked whether or not
        // the CPU time can be read)
        let playing = *self.perf.play_started.get_or_insert_with(Instant::now);
        if profiling && self.perf.profile_mark.is_none() && playing.elapsed().as_secs_f32() > 15.0 {
            self.perf.cpu_mark =
                process_cpu_seconds().map(|c| (c, Instant::now(), self.perf.total_frames));
            self.perf.thread_cpu_mark = crate::startup::thread_cpu_seconds();
            self.perf.instructions_mark = crate::startup::process_instructions();
            self.perf.profile_mark =
                Some(crate::perf_report::ProfileMark::take(&self.perf.profile, r));
        }
        if let (Some(limit), false) = (self.args.exit_after, self.exiting) {
            if self.started.elapsed().as_secs_f32() > limit {
                self.exiting = true;
                log::info!(
                    "exit after {limit} s: {} frames total ({} with the window hidden{}), {:.1} fps average, {} frames over 50 ms, worst {:.0} ms",
                    self.perf.total_frames,
                    self.gfx.hidden_frames,
                    if omsi_cfg::flags::OMSI_RENDER_OCCLUDED.is_set()
                        || omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set()
                    {
                        ", drawn off-screen"
                    } else {
                        ", not drawn"
                    },
                    self.perf.total_frames as f32 / self.started.elapsed().as_secs_f32(),
                    self.perf.spikes,
                    self.perf.worst_ms
                );
                if let (Some(st), Some(w)) = (self.gfx.streamer.as_ref(), self.world.as_ref()) {
                    log::info!(
                        "tile streaming: {} tiles loaded now, {} loaded and {} unloaded in all, {:.1} s preparing on the worker, slowest upload {:.0} ms, streaming over 16 ms in {} frames (worst {:.0} ms); {} objects + {} trees, {} rows, {} attached ({} without parent), {} unresolved",
                        w.loaded_tiles().len(),
                        st.loaded_total,
                        st.unloaded_total,
                        st.prepare_secs,
                        st.worst_upload_ms,
                        st.slow_frames,
                        st.worst_frame_ms,
                        st.stats.objects,
                        st.stats.trees,
                        st.stats.rows,
                        st.stats.attached,
                        st.stats.unattached,
                        st.stats.failed_objects
                    );
                    st.stats.log_ground();
                }
                finish = true;
                crate::platform::exit(event_loop);
            }
        }
        self.perf.total_frames += 1;
        if self.perf.fps_t.elapsed().as_secs_f32() >= 1.0 {
            // (frame generation's count now, and the frames it made in this second)
            let made = r.frames_generated();
            self.perf.generated = (
                made.unwrap_or(0),
                made.map_or(0.0, |m| m.saturating_sub(self.perf.generated.0) as f32),
            );
            if omsi_cfg::flags::OMSI_PROFILE.is_set() {
                let secs = self.perf.fps_t.elapsed().as_secs_f32();
                let made = made
                    .map(|_| {
                        format!(
                            ", {:.1} more made by frame generation",
                            self.perf.generated.1 / secs
                        )
                    })
                    .unwrap_or_default();
                log::info!(
                    "profile interval: {:.1} fps over {secs:.2} s{made}",
                    self.perf.frames as f32 / secs
                );
            }
            let speed = self
                .player
                .as_ref()
                .map(|p| format!(" - {:.0} km/h", p.vehicle.physics.velocity_kmh()))
                .unwrap_or_default();
            self.perf.fps = self.perf.frames as f32;
            let title = format!(
                "openOMSI - {} fps{speed} - {:.0},{:.0},{:.0} yaw {:.0}",
                self.perf.frames,
                cam.position.x,
                cam.position.y,
                cam.position.z,
                cam.yaw.rem_euclid(360.0)
            );
            // (a new title is a synchronous round trip to the window server: only when it
            // says something new - standing still at a steady rate it does not)
            static SHOWN: parking_lot::Mutex<String> = parking_lot::Mutex::new(String::new());
            let mut shown = SHOWN.lock();
            if *shown != title {
                win.set_title(&title);
                *shown = title;
            }
            self.perf.frames = 0;
            self.perf.fps_t = Instant::now();
        }
        if finish {
            self.log_profile_summary();
        }
        finish
    }

    /// OMSI_PROFILE's summary of the session: the stages per frame, the GPU passes, counts and
    /// percentiles. Written once, by whichever way out comes first - `--exit-after`, or the
    /// player closing the game (`exiting`), so a tester can play as usual and quit instead of
    /// guessing a duration beforehand.
    pub(crate) fn log_profile_summary(&mut self) {
        if !omsi_cfg::flags::OMSI_PROFILE.is_set() || self.perf.profile_written {
            return;
        }
        let (Some(s), Some(r)) = (self.gfx.surface.as_ref(), self.renderer.as_ref()) else {
            return;
        };
        self.perf.profile_written = true;
        let n = self.perf.total_frames.max(1) as f64;
        for (k, v) in &self.perf.profile {
            log::info!("profile {k:10}: {:.1} ms/frame", v / n * 1000.0);
        }
        if let Some(h) = self.session.humans.as_ref() {
            log::info!(
                "profile people: {} ({})",
                h.people.len(),
                h.summary(&self.gfx.sim_view.people)
            );
        }
        for (k, v) in r.stats.borrow().iter() {
            log::info!("profile render.{k:10}: {:.2} ms/frame", v / n * 1000.0);
        }
        for (k, v) in r.counts.borrow().iter() {
            log::info!("profile count {k}: {:.0} a frame", v / n);
        }
        if let Some(memory) = r.allocator_summary() {
            log::info!("profile graphics memory: {memory}");
        }
        for (pass, ms, frames) in r.gpu_pass_times() {
            log::info!("profile gpu pass {pass:12}: {ms:.2} ms ({frames} frames measured)");
        }
        if let (Some((c0, t0, f0)), Some(c1)) = (self.perf.cpu_mark, process_cpu_seconds()) {
            let frames = self.perf.total_frames.saturating_sub(f0).max(1) as f64;
            let main = self
                .perf
                .thread_cpu_mark
                .zip(crate::startup::thread_cpu_seconds())
                .map(|(m0, m1)| {
                    format!(
                        ", {:.2} ms CPU of the frame's own thread",
                        (m1 - m0) / frames * 1000.0
                    )
                })
                .unwrap_or_default();
            log::info!(
                "profile: since 15 s {:.1} ms wall and {:.1} ms CPU (all threads) per frame{main}, {:.1} cores busy",
                t0.elapsed().as_secs_f64() / frames * 1000.0,
                (c1 - c0) / frames * 1000.0,
                (c1 - c0) / t0.elapsed().as_secs_f64().max(1e-3)
            );
        }
        let (sw, sh) = r.scene_size(s.config.width, s.config.height);
        log::info!(
            "profile: window {}x{}, scene drawn at {sw}x{sh}, {}x MSAA",
            s.config.width,
            s.config.height,
            r.options.msaa
        );
        let frames = crate::perf_report::frame_summary(&self.perf.frame_times);
        log::info!("{}", crate::perf_report::log_line(&frames));
        if let Some(path) = omsi_cfg::flags::OMSI_PROFILE_JSON.var() {
            // (a phone has no working directory to speak of: a relative path is in the content folder)
            let file = match std::env::var_os("OMSI_CONTENT") {
                Some(c) if crate::platform::MOBILE => std::path::Path::new(&c).join(path),
                _ => std::path::PathBuf::from(path),
            };
            let report = crate::perf_report::report(
                crate::perf_report::Run {
                    perf: &self.perf,
                    settings: &self.settings,
                    args: &self.args,
                    lan: self.net.lan.is_some(),
                },
                r,
                (s.config.width, s.config.height),
                (sw, sh),
                frames,
            );
            match serde_json::to_vec_pretty(&report)
                .map_err(anyhow::Error::from)
                .and_then(|b| Ok(std::fs::write(&file, b)?))
            {
                Ok(()) => log::info!("profile: the summary is in {}", file.display()),
                Err(e) => log::warn!(
                    "profile: the summary could not be written to {}: {e}",
                    file.display()
                ),
            }
        }
    }
}

/// A timed wgpu Wait can assert if another thread retires the last
/// submission between its fence read and its empty-queue check. Poll
/// without a wait index and sleep between checks while there's room.
fn gpu_ready_by(device: &wgpu::Device, deadline: Instant) -> Option<Instant> {
    let step = std::time::Duration::from_micros(400);
    while Instant::now() < deadline {
        if device.poll(wgpu::PollType::Poll).ok()?.is_queue_empty() {
            let now = Instant::now();
            return (now <= deadline).then_some(now);
        }
        if deadline.saturating_duration_since(Instant::now()) <= step {
            break;
        }
        std::thread::sleep(step);
    }
    None
}

/// On Vulkan a present can sit behind several milliseconds of GPU work.
/// Pacing the CPU submissions alone leaves that variation on screen. Within
/// the current frame's remaining time, see when the picture is ready, then
/// aim one period after the last one. Save 1 ms for present itself and
/// never hold a finished picture back more than 3 ms to match a slow one.
fn present_target(
    previous: Option<Instant>,
    boundary: Option<(Instant, std::time::Duration)>,
    submitted: Instant,
    period: std::time::Duration,
    finish: impl FnOnce(std::time::Duration) -> Option<Instant>,
) -> Instant {
    use std::time::Duration;
    let (Some(last), Some((start, old_period))) = (previous, boundary) else {
        return submitted;
    };
    if old_period != period {
        return submitted;
    }
    let latest = start + period.saturating_sub(Duration::from_millis(1));
    if submitted >= latest {
        return submitted;
    }
    // Don't wait a whole low-FPS period for a stalled device. On timeout
    // go straight to present and start afresh with the next picture.
    let budget = (latest - submitted).min(Duration::from_millis(16));
    let Some(ready) = finish(budget) else {
        return submitted;
    };
    (last + period)
        .min(latest)
        .min(ready + Duration::from_millis(3))
        .max(ready)
}

fn wait_until(deadline: Instant) {
    use std::time::Duration;
    static LATE_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_000_000);
    let late = LATE_NS.load(std::sync::atomic::Ordering::Relaxed);
    let margin = Duration::from_nanos(late.min(1_000_000));
    if let Some(rest) = deadline.checked_duration_since(Instant::now()) {
        if rest > margin {
            let wake = Instant::now() + (rest - margin);
            std::thread::sleep(rest - margin);
            let seen = Instant::now().saturating_duration_since(wake).as_nanos() as u64;
            LATE_NS.store(
                (seen * 3 / 2).max(late - late / 8),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
    }
    while Instant::now() < deadline {
        std::thread::yield_now();
    }
}

/// The deadline moved to the screen's nearest refresh, where the screen refreshes faster
/// than the limit (a 60 fps limit on a 120 Hz iPhone or iPad): deadlines off its beat
/// drifted against it and frames showed for 8, then 25 ms.
fn on_screen_beat(deadline: Instant, period: std::time::Duration) -> Instant {
    #[cfg(target_os = "ios")]
    if let Some((at, beat)) = crate::apple::screen_beat() {
        if beat * 3 / 2 < period {
            return snap_to_beat(deadline, at, beat);
        }
    }
    let _ = period;
    deadline
}

/// `deadline` moved to the nearest of the instants `at + k * beat`.
#[cfg(any(target_os = "ios", test))]
fn snap_to_beat(deadline: Instant, at: Instant, beat: std::time::Duration) -> Instant {
    if beat.is_zero() {
        return deadline;
    }
    let b = beat.as_nanos();
    if deadline >= at {
        let d = deadline.duration_since(at).as_nanos();
        let k = (d + b / 2) / b;
        at + std::time::Duration::from_nanos((k * b) as u64)
    } else {
        let d = at.duration_since(deadline).as_nanos();
        let k = (d + b / 2) / b;
        at - std::time::Duration::from_nanos((k * b) as u64)
    }
}

/// When the frame that started at `frame_start` (and ends `now`) gives way to the next, the
/// last deadline `last` (with its period). The deadlines lie a period apart on one clock
/// (`next += period`), not a period after each frame's start: a frame's own jitter then
/// does not shift all the frames after it, and the pace stays even. A little late - a
/// quarter period - is made up in the next frame; later than that a new count starts from
/// now: making up a whole frame's delay drew the next frame at once, two frames shown
/// close together. A new limit starts its count from the frame's start.
fn next_deadline(
    last: Option<(Instant, std::time::Duration)>,
    frame_start: Instant,
    now: Instant,
    period: std::time::Duration,
) -> Instant {
    match last {
        Some((at, p)) if p == period => {
            let at = at + period;
            if at + period / 4 < now { now } else { at }
        }
        _ => frame_start + period,
    }
}

#[cfg(test)]
mod pace_tests {
    use super::{next_deadline, present_target, snap_to_beat};
    use std::time::{Duration, Instant};

    #[test]
    fn alternating_render_times_keep_even_presents_and_frame_starts() {
        let ms = Duration::from_millis;
        let period = ms(16);
        let start = Instant::now();
        let mut boundary = None;
        let mut previous = None;
        for i in 0..12 {
            let frame = start + period * i;
            let submitted = frame + ms(5);
            let ready = frame + if i % 2 == 0 { ms(12) } else { ms(9) };
            let at = present_target(previous, boundary, submitted, period, |timeout| {
                assert_eq!(timeout, ms(10));
                Some(ready)
            });
            if i >= 2 {
                assert_eq!(at, frame + ms(12));
            }
            // The time spent waiting before present comes out of the same period.
            let next = next_deadline(boundary, frame, at + ms(1), period);
            assert_eq!(next, frame + period);
            previous = Some(at);
            boundary = Some((next, period));
        }
    }

    #[test]
    fn an_early_present_can_only_spend_spare_time() {
        let ms = Duration::from_millis;
        let t = Instant::now();
        let p = ms(16);
        let boundary = Some((t + p, p));
        let target = |last, ready| {
            present_target(Some(t + ms(last)), boundary, t + ms(18), p, |_| {
                Some(t + ms(ready))
            })
        };
        assert_eq!(target(9, 19), t + ms(22)); // at most 3 ms, even after a slow frame
        assert_eq!(target(16, 30), t + ms(31)); // leave time for present
        assert_eq!(target(16, 32), t + ms(32)); // no time left
        assert_eq!(target(5, 25), t + ms(25)); // already late
        let ready = t + ms(20);
        let skip = |_| panic!("no GPU wait due");
        assert_eq!(
            present_target(Some(t + ms(6)), boundary, ready, ms(20), skip),
            ready
        );
        assert_eq!(present_target(None, boundary, ready, p, skip), ready);
        assert_eq!(present_target(Some(t + ms(6)), None, ready, p, skip), ready);
        assert_eq!(
            present_target(Some(t), boundary, t + ms(31), p, skip),
            t + ms(31)
        );
        let timeout = present_target(Some(t), Some((t, ms(50))), ready, ms(50), |budget| {
            assert_eq!(budget, ms(16));
            None
        });
        assert_eq!(timeout, ready);
    }

    /// A deadline goes to the screen's nearest refresh, before or after the last one seen.
    #[test]
    fn deadlines_keep_to_the_screens_beat() {
        let us = |x: u64| Duration::from_micros(x);
        let at = Instant::now() + us(100_000);
        let beat = us(8_333);
        assert_eq!(snap_to_beat(at + us(16_000), at, beat), at + us(16_666));
        assert_eq!(snap_to_beat(at + us(13_000), at, beat), at + us(16_666));
        assert_eq!(snap_to_beat(at + us(11_000), at, beat), at + us(8_333));
        assert_eq!(snap_to_beat(at - us(9_000), at, beat), at - us(8_333));
        assert_eq!(snap_to_beat(at + us(5), at, Duration::ZERO), at + us(5));
    }

    /// Frames of uneven length keep to deadlines a period apart; a little late is made up,
    /// a long frame starts the count anew; a new limit starts from the frame's start.
    #[test]
    fn deadlines_keep_one_clock() {
        let ms = |x: u64| Duration::from_millis(x);
        let (t0, p) = (Instant::now(), ms(10));
        let d1 = next_deadline(None, t0, t0 + ms(3), p);
        assert_eq!(d1, t0 + ms(10));
        // a frame of 7 ms or of 2 ms: the next deadline is still 10 ms on
        assert_eq!(next_deadline(Some((d1, p)), d1, d1 + ms(7), p), t0 + ms(20));
        assert_eq!(next_deadline(Some((d1, p)), d1, d1 + ms(2), p), t0 + ms(20));
        // 2 ms late: kept (the next frame makes it up)
        assert_eq!(
            next_deadline(Some((d1, p)), d1, d1 + ms(12), p),
            t0 + ms(20)
        );
        // 5 ms late: a new count from now
        assert_eq!(
            next_deadline(Some((d1, p)), d1, d1 + ms(15), p),
            d1 + ms(15)
        );
        // another limit
        assert_eq!(
            next_deadline(Some((d1, p)), d1, d1 + ms(1), ms(20)),
            d1 + ms(20)
        );
    }
}
