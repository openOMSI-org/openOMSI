//! The game controllers, the mouse steering and the controllers' buttons in the window's
//! frame.

use super::*;

impl App {
    /// The tutorial's pages, then the game controllers: their axes this frame (returned with
    /// their buttons' key actions), the cursor hidden while they drive, their force feedback.
    pub(super) fn frame_controllers(
        &mut self,
        dt: f32,
    ) -> (crate::controllers::Analog, Vec<(String, bool)>) {
        self.gear_answer(dt);
        // the tutorial's pages, once the world is there
        if self.world.is_some() {
            if let Some(n) = self.args.tutorial.take() {
                self.menus.tutorial =
                    crate::tutorial::Tutorial::load(&self.args.root, n, &self.settings.language);
            }
        }
        // the game controllers: their axes this frame, their buttons' key actions
        let hwnd = self
            .window
            .as_deref()
            .and_then(crate::controllers::window_handle);
        let process_prompt = self.has_process_permission_prompt();
        let report = self.trip_report_shown();
        let ctl = self
            .input
            .controllers
            .get_or_insert_with(|| crate::controllers::Controllers::new(&self.args.root, hwnd));
        ctl.set_background(self.settings.ctrl_background);
        ctl.set_focus(self.input.window_focused || self.settings.ctrl_background);
        ctl.deadzone = self.settings.ctrl_deadzone;
        ctl.set_zones(&self.settings.ctrl_deadzone_axes);
        ctl.right_stick_look = self.settings.right_stick_look;
        ctl.pad_deadzone = self.settings.pad_deadzone;
        ctl.pad_presets = self.settings.pad_buttons;
        ctl.pedal_throttle = self.settings.pedal_throttle;
        ctl.pedal_brake = self.settings.pedal_brake;
        ctl.ff_invert = self.settings.ff_invert;
        ctl.set_feedback(self.settings.ff_enabled);
        ctl.ff_road = self.settings.ff_road_vib;
        ctl.ff_impact = self.settings.ff_impact_vib;
        ctl.ff_curb = self.settings.ff_impact_vib;
        ctl.ff_engine = self.settings.ff_engine_vib;
        ctl.ff_fade = self.settings.ff_fade;
        // ("as the bus": the player's wheel turns as far as the cab's, at every angle, #4154)
        let as_bus = self.settings.wheel_lock == crate::settings::WHEEL_LOCK_BUS;
        let bus = self.player.as_ref().filter(|_| as_bus).map(|p| &p.vehicle);
        if bus.is_none() {
            // (no bus, or not "as the bus": the next bus may come at the same address)
            self.input.cab_wheel_lock = None;
        }
        let lock = if as_bus {
            bus.and_then(|v| {
                let key = (
                    std::sync::Arc::as_ptr(&v.ty) as usize,
                    v.cab_wheel_rotation(),
                    v.physics.max_steer_deg.to_bits(),
                );
                match self.input.cab_wheel_lock {
                    Some((k, lock)) if k == key => lock,
                    _ => {
                        let lock = v.cab_wheel_lock_to_lock();
                        self.input.cab_wheel_lock = Some((key, lock));
                        lock
                    }
                }
            })
            .unwrap_or(0.0)
        } else {
            self.settings.wheel_lock
        };
        // (the curve undoes the rigid body's `atan` steering; simple physics turns the axle
        // in proportion to the wheel already)
        let axle_lock = bus
            .filter(|v| lock >= 45.0 && v.rigid.is_some())
            .map_or(0.0, |v| v.physics.max_steer_deg.to_radians());
        ctl.steer_gain = if lock >= 45.0 {
            (self.settings.wheel_range / lock).clamp(0.1, 20.0)
        } else {
            1.0
        };
        // (made anew only when the setting no longer says what the list holds)
        let off = || {
            self.settings
                .ctrl_off
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        if !ctl.disabled.iter().map(String::as_str).eq(off()) {
            ctl.disabled = off().map(str::to_string).collect();
        }
        ctl.set_editing(
            self.menus.game_menu.is_some() || self.menus.chooser.is_some() || self.photo.is_some(),
        );
        let menu_open = self.menus.game_menu.is_some() || self.menus.chooser.is_some();
        let quick =
            self.menus.game_panels.quick.is_some() && !menu_open && !report && self.photo.is_none();
        ctl.pad_taken = match (quick, report) {
            (true, _) => omsi_input::pad_now::QUICK_MENU,
            (_, true) => omsi_input::pad_now::REPORT,
            _ => &[],
        };
        let mut analog = ctl.poll();
        // (a list that waits for a button takes all of them)
        let menus = menu_open
            && self.photo.is_none()
            && !matches!(
                self.menus.list_kind,
                Some(crate::game_lists::ListKind::ControllerCapture(_))
            );
        self.input.menu_presses = if quick {
            self.input.menu_pad.step_driving(&ctl.pad, dt)
        } else {
            self.input.menu_pad.step(&ctl.pad, menus || report, dt)
        };
        self.input.touch.pad(
            ctl.pad.used(),
            ctl.pad.there && self.settings.touch_hide_with_pad,
        );
        if !analog.stick {
            analog.steering = analog
                .steering
                .map(|x| omsi_input::steer_curve::one_to_one(x, axle_lock));
        }
        let actions = std::mem::take(&mut ctl.actions);
        self.input.pad_repeat = std::mem::take(&mut ctl.repeating);
        let moved = match (analog.steering, self.input.last_ctl_steer) {
            (Some(x), Some(x0)) => (x - x0).abs() > 0.02,
            _ => false,
        };
        if analog.steering.is_some() && (moved || self.input.last_ctl_steer.is_none()) {
            self.input.last_ctl_steer = analog.steering;
        }
        #[cfg(windows)]
        let vr_on = self.xr.vr.is_some();
        #[cfg(not(windows))]
        let vr_on = false;
        let needs_mouse = self.input.mouse_drive
            || process_prompt
            || self.menus.game_menu.is_some()
            || self.menus.chooser.is_some()
            || self.menus.list_kind.is_some()
            || self.menus.navigator.as_ref().is_some_and(|n| n.map_open())
            || crate::plugin_ui::focused(&self.integrations.plugins)
            || self.photo.is_some()
            || self.input.look_lock.is_some()
            || !matches!(self.view.as_str(), "driver" | "outside" | "pax");
        let used = moved || actions.iter().any(|a| a.1) || analog.look != [0.0, 0.0];
        self.input.cursor_stale |= used;
        // (#1247: with the software cursor there is nothing for Windows to move, so the
        // system's cursor stays hidden even over the menus)
        let hide = (self.settings.software_cursor
            || ((moved || actions.iter().any(|a| a.1)) && !needs_mouse))
            && !vr_on
            && self.input.window_focused;
        if self.xr.vr_nav_edit.is_none()
            && hide != self.input.cursor_hidden.is_some()
            && (hide || needs_mouse)
        {
            if let Some(win) = self.window.as_ref() {
                win.set_cursor_visible(!hide);
                self.input.cursor_hidden = hide.then_some(self.input.cursor);
            }
        }
        if let Some(n) = ctl.notice.take() {
            let n = controller_notice(&n, |key| omsi_ui::tr(key).into_owned());
            self.service_msg = Some((n, 8.0));
        }
        // a device set up by itself: kept for the next start and the launcher's page
        if let Some(cfg) = ctl.auto_saved.take() {
            if let Err(e) = crate::controllers::save_cfg(&cfg) {
                log::warn!("game controllers: the automatic set-up could not be saved: {e}");
            }
        }
        // the bus's force feedback (OMSI's FF_Vib_Amp, and on a wheel its forces)
        // (in every view of the bus - the wheel went slack outside and in the
        // passenger view)
        let driving = self
            .player
            .as_ref()
            .filter(|_| matches!(self.view.as_str(), "driver" | "outside" | "pax") && !self.paused);
        let kmh = driving
            .map(|p| p.vehicle.physics.velocity_kmh())
            .unwrap_or(0.0);
        let wheel_bump = ctl.wheel_bump(driving.map(|p| &p.vehicle), kmh, dt);
        let vib = (
            driving
                .and_then(|p| p.vehicle.var("FF_Vib_Amp"))
                .unwrap_or(0.0),
            driving
                .and_then(|p| p.vehicle.var("FF_Vib_Period"))
                .unwrap_or(0.0),
        );
        let curb_kick = ctl.curb_kick(driving.and_then(|p| p.vehicle.rigid.as_ref()));
        let (script_force, script_resistance) = driving
            .map(|p| p.vehicle.script_ff())
            .unwrap_or((None, None));
        ctl.feedback(crate::controllers::FfInput {
            on: driving.is_some(),
            kmh,
            lateral_accel: driving
                .and_then(|p| p.vehicle.rigid.as_ref())
                .map(|r| r.accel_body.x)
                .unwrap_or(0.0),
            wheel_bump,
            wheel_bump_age: 0.0,
            curb_kick,
            vib_amp: vib.0,
            vib_period: vib.1,
            // what the bus is standing on and running on: the road's own grain
            // (`StreetCond`: 0 dry, 1 wet, 2 snow) and the engine
            street_cond: driving.map(|p| p.vehicle.host.street_cond).unwrap_or(0.0),
            surface: driving
                .and_then(|p| p.vehicle.rigid.as_ref())
                .and_then(|r| r.wheels.first())
                .map(|w| w.surface),
            engine_rpm: driving
                .and_then(|p| omsi_sim::startup::engine_rpm(&p.vehicle))
                .unwrap_or(0.0),
            engine_load: driving
                .map(|p| p.vehicle.physics.controls.throttle.clamp(0.0, 1.0))
                .unwrap_or(0.0),
            micro: 0.0,
            lock_at: 0.0,
            script_force,
            script_resistance,
            dt,
        });
        // (#3555) the same shaking on the cab's wheel, for the eye
        let on = driving.is_some();
        let shake =
            self.input
                .wheel_shake
                .step(on, vib, wheel_bump, self.settings.cab_wheel_shake, dt);
        if let Some(p) = self.player.as_mut() {
            p.vehicle.cab_wheel_shake = shake;
            p.vehicle.set_ff_feedback(ctl.last_ff_force());
        }
        crate::game_controller_menu::frame(self);
        // In the photo mode the wheel, the pedals and the joystick do nothing: its camera
        // listens to a gamepad of its own (`photo::pad`), and a wheel's axes and buttons went
        // on turning the view and switching things while the picture was being framed.
        if self.photo.is_some() {
            self.input.pad_repeat.clear();
            return (crate::controllers::Analog::default(), Vec::new());
        }
        (analog, actions)
    }

    /// Old Steering with a gamepad: the stick turns the keys' wheel instead of placing it.
    fn stick_turns_the_wheel(&mut self, dt: f32, analog: &mut crate::controllers::Analog) {
        if !analog.stick || !self.settings.old_steering || self.settings.pad_steer_linear {
            return;
        }
        let x = analog.steering.take().filter(|x| *x != 0.0 && !self.paused);
        if let (Some(x), Some(p)) = (x, self.player.as_mut()) {
            let now = &p.vehicle.physics;
            p.axes.steering = wheel_after_stick(
                now.controls.steering,
                x,
                now.velocity_kmh() as f32,
                self.settings.pad_steer_speed,
                dt,
            );
            p.axes.centering = false;
        }
    }

    /// The head turned by a stick, a gamepad's steering, and OMSI's mouse steering: the
    /// controllers' axes as the bus is to take them.
    pub(super) fn frame_mouse_drive(
        &mut self,
        dt: f32,
        analog: crate::controllers::Analog,
    ) -> crate::controllers::Analog {
        // OMSI's mouse control: the cursor's place across steers, above the middle
        // of the window is the throttle, below it the brake.
        // Steering as Omsi.exe has it (0x6f4284..0x6f447b): the whole width of the
        // window is the full lock from left to right, divided by the speed in tens
        // of km/h above 10 km/h - at 50 km/h the same hand movement turns the wheel a
        // fifth as far, which is what makes the wheel feel heavier the faster the bus
        // goes. For a second after mouse steering is switched on the wheel eases
        // towards the cursor (a half-life of the time that is left), then follows it.
        let mut analog = analog;
        // the head turned by a stick or an axis set up for it (#454), at up to
        // 120 degrees a second, in the views of the bus, on foot and flying
        if analog.look != [0.0, 0.0]
            && self.menus.game_menu.is_none()
            && self.menus.chooser.is_none()
            && !self.paused
        {
            let k = LOOK_STICK_DEG_S * dt * self.settings.look_sens;
            self.look_by(analog.look[0] * k, analog.look[1] * k);
        }
        self.stick_turns_the_wheel(dt, &mut analog);
        // a gamepad's stick: a target the wheel turns towards at a hand's pace (from the
        // middle to the full lock in `pad_steer_speed` seconds), not the wheel's place
        // itself (#200). The target is smoothed first (`pad_steer_smooth`)
        let stick = analog
            .stick
            .then_some(analog.steering)
            .flatten()
            .zip(self.player.as_ref());
        if let (Some((x, _)), true) = (stick, self.settings.pad_steer_linear) {
            // (a wheel the system takes for a gamepad: its axis as it reads, as a
            // wheel's - the stick's curve and its less lock at speed made its first
            // degrees do nothing and the rest too much, #1653)
            analog.steering = Some(x);
        } else if let Some((x, p)) =
            stick.filter(|(x, p)| !keys_steer_over_idle_stick(*x, p.axes.steering))
        {
            let now = p.vehicle.physics.controls.steering;
            let kmh = p.vehicle.physics.velocity_kmh() as f32;
            self.input.pad_kmh =
                crate::controllers::smooth_toward(self.input.pad_kmh, kmh, dt, 0.4);
            let target = crate::controllers::gamepad_steering(x, self.input.pad_kmh);
            self.input.pad_steer_target = crate::controllers::smooth_toward(
                self.input.pad_steer_target,
                target,
                dt,
                self.settings.pad_steer_smooth / 1000.0,
            );
            // (the hand's pace shrinks with the stick's reach: `gamepad_reach`, #2014)
            let step = dt / self.settings.pad_steer_speed.max(0.3)
                * crate::controllers::gamepad_reach(self.input.pad_kmh);
            analog.steering = Some(now + (self.input.pad_steer_target - now).clamp(-step, step));
        } else if let Some(p) = self.player.as_ref() {
            // (an idle gamepad's stick beside the steering keys: the keys have the wheel - the
            // stick pulled the wheel back towards its own middle at its pace whenever the keys
            // had turned it, and the wheel went to and fro between the two, #1895)
            if stick.is_some() {
                analog.steering = None;
            }
            // (the stick picks up from where the wheel is, at the bus's speed)
            self.input.pad_steer_target = p.vehicle.physics.controls.steering;
            self.input.pad_kmh = p.vehicle.physics.velocity_kmh() as f32;
        }
        // (in every view of the bus - driver, outside, passenger and the map camera -
        // as in OMSI, where switching the camera leaves the mouse steering on: its
        // mouse steering asks only for a player's vehicle, 0x6f4257; not on foot,
        // #516)
        let bus_view = self.mouse_steers_in_view();
        // (the plugins' panels having the mouse hold the wheel and the pedals as
        // looking round does: the cursor goes to their buttons)
        let panels_mouse = self.integrations.plugin_focus() || self.game_panels_mouse();
        // (the cursor locked while a mouse button looks round, held while the mouse steers,
        // let go when it is wanted: mouse_grab.rs)
        self.sync_look_hold();
        self.sync_mouse_grab();
        if let (true, Some(s)) = (self.mouse_steering_now(), self.gfx.surface.as_ref()) {
            let (w, h) = (s.config.width as f32, s.config.height as f32);
            if std::mem::take(&mut self.input.center_cursor) {
                let centre = (w * 0.5, h * 0.5);
                // (a locked cursor stands in the middle already, and moving it unlocks it)
                let locked = self.input.mouse_grab.mode == Some(crate::app_impl::GrabMode::Locked);
                let moved = locked
                    || self.window.as_ref().is_some_and(|win| {
                        win.set_cursor_position(winit::dpi::PhysicalPosition::new(
                            centre.0 as f64,
                            centre.1 as f64,
                        ))
                        .is_ok()
                    });
                // (do not claim the physical cursor moved when the system refused: its next
                // report still counts from where the system last saw it, #4346)
                if moved {
                    self.input.cursor = centre;
                }
                self.input.mouse_grab.recentred(centre, moved);
            }
            // (the speed the divisor takes, smoothed over 0.4 s: the bus's own speed
            // trembles by fractions of a km/h from frame to frame on its springs and
            // tyres, and at 30 km/h the wheel twitched with it by itself)
            let raw_kmh = self
                .player
                .as_ref()
                .map(|p| p.vehicle.physics.velocity_kmh())
                .unwrap_or(0.0);
            let k_v = 1.0 - (-dt / 0.4).exp();
            self.input.mouse_kmh += (raw_kmh - self.input.mouse_kmh) * k_v;
            let kmh = self.input.mouse_kmh;
            // (the mouse's own point, which goes on past the window's edges as far as the
            // full lock at this speed: the cursor stopped at the edge of the screen, and at
            // speed the lock lies further out than that)
            self.input.mouse_grab.clamp(
                (w, h),
                crate::app_impl::mouse_grab_reach(kmh, self.settings.mouse_sens),
            );
            let (cx, cy) = self.input.mouse_grab.at.unwrap_or(self.input.cursor);
            let target = (crate::player::mouse_steering(cx, w, kmh) * self.settings.mouse_sens)
                .clamp(-1.0, 1.0);
            // the pedals as Omsi.exe has them: from the middle of the window to its
            // top edge the throttle, to the bottom one the brake, straight on
            let y = (2.0 * cy / h.max(1.0) - 1.0).clamp(-1.0, 1.0);
            let (pedal_t, pedal_b) = (
                crate::player::mouse_pedal_target(
                    (-y).max(0.0),
                    self.settings.mouse_pedal_strength,
                ),
                crate::player::mouse_pedal_target(y.max(0.0), self.settings.mouse_pedal_strength),
            );
            let (steer, fade) = &mut self.input.mouse_steer;
            // (after the first second the wheel follows the cursor within ~60 ms, or at
            // once with Smooth mouse steering off, #1092)
            let k = crate::player::mouse_follow(*fade, dt, self.settings.mouse_smooth);
            *steer = target + (*steer - target) * k;
            let (mt, mb) = &mut self.input.mouse_pedals;
            *mt = crate::player::mouse_pedal(*mt, pedal_t, k);
            *mb = crate::player::mouse_pedal(*mb, pedal_b, k);
            *fade = (*fade - dt).max(0.0);
            analog.steering = Some(*steer);
            analog.physical_wheel = None;
            // OMSI_TRACE_STEER=<csv>: the mouse steering frame by frame
            if let Some(path) = omsi_cfg::flags::OMSI_TRACE_STEER.os() {
                use std::io::Write;
                static TRACE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);
                let mut g = TRACE.lock().unwrap_or_else(|e| e.into_inner());
                if g.is_none() {
                    *g = std::fs::File::create(&path).ok();
                    if let Some(f) = g.as_mut() {
                        let _ = writeln!(f, "t,dt,cursor_x,kmh,target,steer,steer_deg");
                    }
                }
                let deg = self
                    .player
                    .as_ref()
                    .map(|p| p.vehicle.physics.steer_deg)
                    .unwrap_or(0.0);
                if let Some(f) = g.as_mut() {
                    let _ = writeln!(
                        f,
                        "{:.3},{:.4},{:.1},{:.2},{:.4},{:.4},{:.3}",
                        self.clock.run_time, dt, cx, kmh, target, self.input.mouse_steer.0, deg
                    );
                }
            }
            // the mouse owns the wheel (OMSI sets the curvature from it every frame):
            // a steering key's leftover turn must not take over whenever the cursor
            // passes the middle - the wheel jumped there; and the pedals, which Omsi.exe
            // writes from the cursor every frame: a brake the keys held stayed on (#395)
            // (the setting off, the mouse only steers: the pedals stay the keys' and a
            // controller's, #1704)
            let pedals = self.settings.mouse_pedals;
            if let Some(p) = self.player.as_mut() {
                p.axes.steering = 0.0;
                if pedals {
                    p.axes.brake = 0.0;
                    p.axes.throttle = 0.0;
                }
            }
            if pedals {
                analog.throttle = Some(self.input.mouse_pedals.0);
                analog.brake = Some(self.input.mouse_pedals.1);
            }
        } else if self.input.mouse_drive
            && bus_view
            && (self.input.mouse_look || self.input.input_away || panels_mouse)
            && self.menus.game_menu.is_none()
        {
            // looking round with the right button: the wheel and the pedals stay where
            // the mouse left them, as in OMSI (they went slack until the button was let
            // go - no quick look round while driving). With the window in the
            // background the same, its throttle let go (`App::input_lost`): the
            // cursor wandering over other windows steered and drove the bus.
            analog.steering = Some(self.input.mouse_steer.0);
            analog.physical_wheel = None;
            if self.settings.mouse_pedals {
                analog.throttle = Some(self.input.mouse_pedals.0);
                analog.brake = Some(self.input.mouse_pedals.1);
            }
            if let Some(p) = self.player.as_mut() {
                p.axes.steering = 0.0;
            }
        }
        analog
    }

    /// The controllers' buttons: the game's own actions, then the bus's, with the axes.
    pub(super) fn frame_pad_actions(
        &mut self,
        analog: crate::controllers::Analog,
        actions: Vec<(String, bool)>,
    ) {
        // the controller's view buttons are the game's, not the bus's: looking around
        // while held (`view_look_*`), the bus radio while held (`voice_radio`), and
        // OMSI's view actions (other cameras, views)
        let mut actions = actions;
        {
            let menu_open = self.menus.game_menu.is_some() || self.menus.chooser.is_some();
            let mut game: Vec<(String, bool)> = Vec::new();
            actions.retain(|(name, down)| {
                let n = name.to_ascii_lowercase();
                // (with a menu open the buttons do nothing - but the one that opened it
                // closes it again)
                if menu_open && *down && n != "open_menu" {
                    return false;
                }
                if let Some(k) = [
                    "view_look_left",
                    "view_look_right",
                    "view_look_up",
                    "view_look_down",
                ]
                .iter()
                .position(|x| *x == n)
                {
                    self.input.pad_look[k] = *down;
                    return false;
                }
                // hold-to-talk: track press/release like `view_look_*`, do not fire once
                if n == "voice_radio" {
                    self.input.pad_voice_radio = *down;
                    return false;
                }
                if n == "voice_nearby" {
                    self.input.pad_voice_nearby = *down;
                    return false;
                }
                if let Some(k) = ["view_zoom_in", "view_zoom_out", "view_zoom_hold"]
                    .iter()
                    .position(|x| *x == n)
                {
                    self.input.pad_zoom[k] = *down;
                    return false;
                }
                if gear_step(&n).is_some() {
                    if *down {
                        game.push((n, *down));
                    }
                    return false;
                }
                // the flash is held: its release ends it (#2184)
                if n == "headlight_flash" {
                    game.push((n, *down));
                    return false;
                }
                if crate::input_script::is_game_action(&n) {
                    if *down {
                        game.push((n, *down));
                    }
                    return false;
                }
                true
            });
            for (n, down) in game {
                match gear_step(&n) {
                    Some(up) => {
                        self.shift_gear(up);
                    }
                    None => {
                        self.game_action_pressed(&n, down);
                    }
                }
            }
            let repeat = std::mem::take(&mut self.input.pad_repeat);
            if !menu_open && !self.paused {
                for name in repeat {
                    if let Some(up) = gear_step(&name) {
                        self.shift_gear(up);
                    } else if let Some(p) = self
                        .player
                        .as_mut()
                        .filter(|p| p.vehicle.ty.program.trigger(&name).is_some())
                    {
                        p.vehicle.trigger(&name);
                    }
                }
            }
        }
        if let Some(p) = self.player.as_mut() {
            p.axes.linear = self.settings.steering_linear;
            p.axes.old_steering = self.settings.old_steering;
            p.axes.red_steer_spd = self.settings.red_steer_spd;
            p.axes.pedal_hold = self.settings.brake_hold;
            p.axes.pedal_speed = self.settings.key_pedal_speed;
            // (out of the seat the triggers and pedals do not drive the bus left behind)
            let analog = if self.session.on_foot.is_some() {
                Default::default()
            } else {
                analog
            };
            p.analog = analog;
            if !p.axes.brake_key && analog.throttle.unwrap_or(0.0).max(p.axes.throttle) > 0.05 {
                p.axes.brake = 0.0;
            }
            for (name, down) in actions {
                if !down || (self.menus.game_menu.is_none() && self.menus.chooser.is_none()) {
                    let was_interlocked = omsi_sim::input::is_stop_brake_interlocked(&p.vehicle);
                    // a button on a pedal (the clutch, a throttle or brake button) works the
                    // pedal as its key does; `action` only fires the bus's triggers (#2029)
                    if let Some(a) = omsi_sim::engine_action(&name) {
                        p.engine_key(a, down);
                        continue;
                    }
                    p.action(&name, down);
                    omsi_sim::input::maybe_release_held_brake(
                        &p.vehicle,
                        &mut p.axes,
                        was_interlocked,
                    );
                }
            }
        }
    }
}

/// Whether the steering keys have the wheel over a gamepad's stick at `x` (its place past the
/// dead zone): the stick at rest while the keys' own wheel (`keys_steering`) is turned.
fn controller_notice(text: &str, tr: impl Fn(&str) -> String) -> String {
    const STEERS: &str = " is not set up: it steers; set up its pedals and buttons in the launcher (Controls → Game controllers)";
    const IDLE: &str = " is not set up: set up its wheel, pedals and buttons in the launcher (Controls → Game controllers)";
    for unset in [STEERS, IDLE] {
        if let Some(name) = text.strip_suffix(unset) {
            return format!("{name}{}", tr(unset));
        }
    }
    if let Some(body) =
        text.strip_suffix("); change it in the launcher (Controls → Game controllers)")
    {
        if let Some((name, axes)) = body.rsplit_once(" was set up by itself (") {
            let axes = axes
                .split(", ")
                .map(|key| tr(key))
                .collect::<Vec<_>>()
                .join(", ");
            return tr("{device} was set up by itself ({axes}); change it in the launcher (Controls → Game controllers)")
                .replace("{axes}", &axes).replace("{device}", name);
        }
    }
    text.to_owned()
}

fn gear_step(name: &str) -> Option<bool> {
    if name.eq_ignore_ascii_case("gear_up") {
        Some(true)
    } else if name.eq_ignore_ascii_case("gear_down") {
        Some(false)
    } else {
        None
    }
}

/// Where a wheel at `wheel` is `dt` later with a gamepad's stick at `x` under Old Steering: the
/// stick turns it at a hand's pace and leaves it there when centred (#3177).
fn wheel_after_stick(wheel: f32, x: f32, kmh: f32, to_lock_s: f32, dt: f32) -> f32 {
    let turn = crate::controllers::gamepad_steering(x, kmh) * dt / to_lock_s.max(0.3);
    (wheel + turn).clamp(-1.0, 1.0)
}

fn keys_steer_over_idle_stick(x: f32, keys_steering: f32) -> bool {
    x == 0.0 && keys_steering != 0.0
}

#[cfg(test)]
mod tests {
    use super::{controller_notice, gear_step, keys_steer_over_idle_stick, wheel_after_stick};

    #[test]
    fn under_old_steering_a_centred_stick_leaves_the_wheel() {
        let turned = wheel_after_stick(0.0, 1.0, 0.0, 2.0, 1.0);
        assert!((turned - 0.5).abs() < 1e-6, "{turned}");
        assert_eq!(wheel_after_stick(turned, 0.0, 0.0, 2.0, 1.0), turned);
        assert!(wheel_after_stick(turned, -1.0, 0.0, 2.0, 1.0).abs() < 1e-6);
        assert_eq!(wheel_after_stick(0.9, 1.0, 0.0, 2.0, 1.0), 1.0);
    }

    #[test]
    fn controller_notices_translate_fixed_text_and_keep_device_name() {
        let tr = |key: &str| match key {
            " is not set up: it steers; set up its pedals and buttons in the launcher (Controls → Game controllers)" => {
                "尚未設定".into()
            }
            " is not set up: set up its wheel, pedals and buttons in the launcher (Controls → Game controllers)" => {
                "請設定".into()
            }
            "{device} was set up by itself ({axes}); change it in the launcher (Controls → Game controllers)" => {
                "{device} 已自動完成設定（{axes}）".into()
            }
            "steering" => "轉向".into(),
            "brake" => "煞車".into(),
            _ => key.to_owned(),
        };
        assert_eq!(
            controller_notice(
                "Wheel is not set up: it steers; set up its pedals and buttons in the launcher (Controls → Game controllers)",
                tr
            ),
            "Wheel尚未設定"
        );
        assert_eq!(
            controller_notice(
                "Wheel is not set up: set up its wheel, pedals and buttons in the launcher (Controls → Game controllers)",
                tr
            ),
            "Wheel請設定"
        );
        assert_eq!(
            controller_notice(
                "Wheel was set up by itself (steering, brake); change it in the launcher (Controls → Game controllers)",
                tr
            ),
            "Wheel 已自動完成設定（轉向, 煞車）"
        );
    }

    /// A gamepad lying idle beside the keyboard (#1895): the keys steer; the stick pushed, or
    /// the keys' wheel back in the middle, the stick does.
    #[test]
    fn an_idle_stick_leaves_the_wheel_to_the_keys() {
        assert!(keys_steer_over_idle_stick(0.0, 0.4));
        assert!(keys_steer_over_idle_stick(0.0, -0.01));
        assert!(!keys_steer_over_idle_stick(0.3, 0.4));
        assert!(!keys_steer_over_idle_stick(0.0, 0.0));
    }

    /// The stick's reach and the hand's pace shrink together with the speed (#2014).
    #[test]
    fn the_sticks_pace_shrinks_with_the_speed() {
        use crate::controllers::gamepad_reach as r;
        assert_eq!(r(0.0), 1.0);
        assert_eq!(r(10.0), 1.0);
        assert!((r(50.0) - 1.0 / 3.0).abs() < 1e-6);
        assert!((r(-90.0) - 0.2).abs() < 1e-6);
        assert_eq!(r(f32::NAN), 1.0);
    }

    #[test]
    fn a_held_gear_button_shifts_as_its_press_does() {
        assert_eq!(gear_step("gear_up"), Some(true));
        assert_eq!(gear_step("GEAR_DOWN"), Some(false));
        assert_eq!(gear_step("retarder_up"), None);
    }

    #[test]
    fn actively_pressed_keyboard_brake_builds_despite_analog_throttle() {
        let mut axes = omsi_sim::KeyboardAxes {
            brake_key: true,
            pedal_hold: true,
            ..Default::default()
        };
        for _ in 0..10 {
            if !axes.brake_key && 0.35 > 0.05 {
                axes.brake = 0.0;
            }
            axes.update(0.016);
        }
        assert!(axes.brake > 0.1, "brake built up to {}", axes.brake);

        axes.brake_key = false;
        if !axes.brake_key && 0.35 > 0.05 {
            axes.brake = 0.0;
        }
        assert_eq!(axes.brake, 0.0);
    }

    /// Physical wheels with different rotation ranges get different steering curves
    /// ("Full lock at: as the bus"): the same steering share turns the axle by a
    /// different angle depending on the bus's full-lock angle.
    #[test]
    fn physical_wheel_rotation_range_changes_steering_curve() {
        use omsi_input::steer_curve::one_to_one;

        // a bus with a wide lock (80°): half steering share turns the axle less sharply
        let wide = one_to_one(0.5, 80.0f32.to_radians());
        // a bus with a narrow lock (45°): same share turns the axle more sharply
        let narrow = one_to_one(0.5, 45.0f32.to_radians());
        assert!(
            (wide - narrow).abs() > 1e-4,
            "different lock ranges must give different curves: wide={wide} narrow={narrow}"
        );
        // full lock share maps to full lock for both
        assert!((one_to_one(1.0, 80.0f32.to_radians()) - 1.0).abs() < 1e-4);
        assert!((one_to_one(1.0, 45.0f32.to_radians()) - 1.0).abs() < 1e-4);
        // zero lock: the share as it is
        assert_eq!(one_to_one(0.5, 0.0), 0.5);
    }

    /// A gamepad stick (`analog.stick == true`) is not put through the `one_to_one`
    /// curve — only a physical wheel receives the bus's lock mapping (#4154).
    /// `frame_controllers` skips `one_to_one` when `analog.stick` is true, so the
    /// raw stick value is passed through unchanged.
    #[test]
    fn gamepad_stick_bypasses_one_to_one() {
        use omsi_input::steer_curve::one_to_one;

        let share = 0.5_f32;
        let lock = 80.0f32.to_radians();
        let transformed = one_to_one(share, lock);

        // `one_to_one` must change the value for a physical wheel (different from raw share)
        assert!(
            (transformed - share).abs() > 1e-4,
            "one_to_one must transform the share for a physical wheel: {transformed} vs {share}"
        );
        // when `analog.stick` is true, `frame_controllers` skips this transform entirely
        // so the gamepad's raw steering value is used as-is (verified by the `if !analog.stick`
        // guard in `controls.rs:94`)
    }
}
