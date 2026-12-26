//! The window's events: winit's `ApplicationHandler` for `App`.

mod timetable;
use timetable::timetable_rows;

/// Mirror pictures drawn per second at most, all mirrors together (see the redraw).
const MIRROR_RATE: f32 = 75.0;
/// The least a mirror is redrawn a second (see the mirrors in `window_event`).
const MIRROR_MIN_HZ: f32 = 8.0;
/// The most a mirror in the picture is redrawn a second, with the real-time reflections
/// economical (`mirror_refresh=eco`) and full (the default).
const MIRROR_MAX_HZ_ECO: f32 = 15.0;
const MIRROR_MAX_HZ_FULL: f32 = 30.0;
/// With no real-time reflections (`mirror_refresh=off`) a bus's mirrors are drawn once when
/// it is taken over and once more this many seconds later.
const MIRROR_FREEZE_REDRAW: f32 = 2.0;

/// Consume the VR redraw budget without updating a mirror twice in one frame.
/// Negative rates request every mirror each frame; zero freezes immediately.
fn vr_mirror_updates(budget: &mut f32, dt: f32, rate: f32, mirrors: usize) -> usize {
    if mirrors == 0 || rate == 0.0 {
        *budget = 0.0;
        return 0;
    }
    if rate < 0.0 {
        *budget = 0.0;
        return mirrors;
    }
    // Keep only a frame's worth of work after a stall, with the fractional
    // credit carried forward for rates below the game's frame rate.
    *budget = (*budget + dt.clamp(0.0, 0.1) * rate).min(mirrors as f32 + 0.5);
    let updates = (budget.floor() as usize).min(mirrors);
    *budget -= updates as f32;
    updates
}

/// The window's mirror redraws this frame, `rate` pictures a second (at least `min_rate`)
/// and at most `most` a frame: a steady count. With the credit spent as it came, frames
/// drew 0, 1 or 2 mirrors (each a few milliseconds) as the frame times wobbled, and two
/// after a slow frame. Now the count follows the frame time averaged over half a second:
/// as many a frame as the rate asks for (rounded down, every frame alike), or with fewer than
/// one a frame due, one every so many frames, the fraction carried on and never two at
/// once. `avg_dt`: the average kept between frames (0 at first).
fn mirror_updates(
    budget: &mut f32,
    avg_dt: &mut f32,
    dt: f32,
    rate: f32,
    min_rate: f32,
    most: usize,
) -> usize {
    let dt = dt.clamp(0.0, 0.1);
    *avg_dt = if *avg_dt <= 0.0 {
        dt
    } else {
        *avg_dt + (dt - *avg_dt) * (dt / 0.5).min(1.0)
    };
    let per_frame = rate.max(0.0) * *avg_dt;
    if most == 0 || per_frame <= 0.0 {
        *budget = 0.0;
        return 0;
    }
    if per_frame >= 1.0 {
        *budget = 0.0;
        let least = (min_rate.min(rate) * *avg_dt - 0.05).ceil().max(1.0) as usize;
        // (rounded down: rounded up, a slow frame drew a second mirror and got slower still, #5151)
        // (the margin holds a count due exactly, two mirrors on Full at 30 fps)
        return ((per_frame + 0.1) as usize).max(least).clamp(1, most);
    }
    *budget = (*budget + per_frame).min(1.0 + per_frame);
    if *budget >= 1.0 {
        *budget -= 1.0;
        1
    } else {
        0
    }
}

/// `aim`: a phone's frame rate to hold (its limit, at most 60). A phone's wait for its GPU
/// hides in the driver's calls, not in the wait measured here (an iPhone in Low Power Mode:
/// 3 % at 49 fps, and 59 fps at 55 % of the size), so a phone goes by its frame rate alone.
fn render_scale_step(fps: f32, slow_frame_wait_share: f32, aim: Option<f32>) -> f32 {
    if let Some(aim) = aim {
        return if fps < aim * 0.95 {
            -0.15
        } else if fps > aim * 0.985 {
            // one level: 0.15 took light mode from 35 % to 55 %, and a Redmi Note 15 from 30 to 16 fps
            0.1
        } else {
            0.0
        };
    }
    // (three levels, far apart, and a wide band between going down and up again: every
    // step makes the picture's targets anew - hundreds of MB with MSAA and HDR - and a
    // scale that went up and down by 5 % every two seconds stuttered at each change and
    // filled the card's memory with the old ones until the driver gave up)
    if fps < 40.0 && slow_frame_wait_share >= 0.4 {
        -0.15
    } else if fps > 58.0 || slow_frame_wait_share < 0.2 {
        0.15
    } else {
        0.0
    }
}

use super::*;

mod frame;
mod window_input;
#[cfg(test)]
pub(crate) use frame::stages::{FRAME_AFTER, FRAME_BEFORE, FRAME_TICK, WindowStage};
pub(crate) use frame::{eyes::EyeBlend, stages::WINDOW_FRAME, steady::SteadySteps, steps};

/// How fast a stick turns the head, fully pushed (degrees a second, see `Analog::look`).
const LOOK_STICK_DEG_S: f32 = 120.0;

fn plugin_key_event(
    code: KeyCode,
    pressed: bool,
    held: &hashbrown::HashSet<KeyCode>,
) -> omsi_plugin::KeyEvent {
    omsi_plugin::KeyEvent {
        key: format!("{code:?}"),
        down: pressed,
        ctrl: held.contains(&KeyCode::ControlLeft) || held.contains(&KeyCode::ControlRight),
        shift: held.contains(&KeyCode::ShiftLeft) || held.contains(&KeyCode::ShiftRight),
        alt: held.contains(&KeyCode::AltLeft) || held.contains(&KeyCode::AltRight),
    }
}

fn window_event_during_graphics_apply(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::RedrawRequested
            | WindowEvent::CloseRequested
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Focused(_)
            | WindowEvent::Occluded(_)
            | WindowEvent::Destroyed
    )
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.resumed_impl(event_loop);
    }

    /// A phone put the app into the background: its window's surface goes (made again on
    /// `resumed`), the fingers and the held keys are let go.
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.gfx.surface = None;
        omsi_audio::mixer::set_away(true);
        self.gfx.loading.release_native();
        self.gfx.loading.reset_presenter();
        self.input.touch.drop_gpu();
        // (iOS sends no loss of focus: a trigger let go of meanwhile stayed down)
        if let Some(ctl) = self.input.controllers.as_mut() {
            ctl.window_focus(false, self.settings.ctrl_background);
        }
        self.input_lost();
        self.wait_in_menu();
        self.save_last_situation();
        self.save_career();
        self.save_session();
        omsi_cfg::writes_done();
        omsi_platform::diagnostics::save(crate::support_bundle::diagnostics(self));
        // (a phone's app in the background is often ended without `exiting`)
        omsi_render::pipeline_cache::save();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if self.process_permission_event(event_loop, &event) {
            return;
        }
        if (self.menus.graphics_apply.is_some() || self.gfx.session_build.is_some())
            && !window_event_during_graphics_apply(&event)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                self.finish_vr_nav_edit();
                self.finish_session();
                crate::platform::exit(event_loop);
            }
            WindowEvent::Resized(size) => {
                self.window_resized(size);
            }
            // (minimised or covered entirely, macOS and Wayland: the focus goes with it, and a
            // window merely covered by another may still be the one the player drives with)
            WindowEvent::Occluded(hidden) => self.gfx.window_hidden = hidden,
            WindowEvent::CursorLeft { .. } => self.milezero_drag_end(),
            WindowEvent::Focused(true) => {
                self.input.window_focused = true;
                if let Some(ctl) = self.input.controllers.as_mut() {
                    ctl.window_focus(true, self.settings.ctrl_background);
                }
                self.input_back();
            }
            WindowEvent::Focused(false) => {
                self.focus_lost();
            }
            // nothing the keyboard or the mouse does reaches the game while the window is
            // in the background (a wheel turned over a window behind another one zoomed;
            // the keys a system sends again for what is still held when the focus comes
            // back count only when pressed anew)
            WindowEvent::KeyboardInput {
                is_synthetic,
                ref event,
                ..
            } if self.input.input_away
                || (is_synthetic && event.state == ElementState::Pressed) => {}
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }
                if self.input.input_away => {}
            // a background test window driven by an input script takes no real mouse (the
            // person at the computer moving theirs over it clicked through the test)
            WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. }
                if scripted_window() => {}
            WindowEvent::ModifiersChanged(modifiers) => {
                for code in input_script::release_inactive_modifiers(
                    &mut self.input.keys,
                    modifiers.state(),
                ) {
                    self.on_key(event_loop, code, false, false);
                }
            }
            // (a modifier's key-up that `ModifiersChanged` let go of already: Windows tells
            // the new modifier state before the key-up itself, and the release ran twice)
            WindowEvent::KeyboardInput { ref event, .. }
                if event.state == ElementState::Released
                    && matches!(event.physical_key, PhysicalKey::Code(c) if input_script::is_modifier(c) && !self.input.keys.contains(&c)) =>
                {}
            WindowEvent::KeyboardInput { event, .. } => {
                self.key_event(event_loop, event);
            }
            WindowEvent::MouseInput {
                state,
                button: winit::event::MouseButton::Right,
                ..
            } => {
                self.right_mouse_button(state == ElementState::Pressed);
            }
            // the mouse's side buttons (Mouse 4 and 5): keys of their own for keyboard.cfg (#2281)
            WindowEvent::MouseInput {
                state,
                button:
                    button @ (winit::event::MouseButton::Back | winit::event::MouseButton::Forward),
                ..
            } => {
                let scan = if button == winit::event::MouseButton::Back {
                    crate::keys::MOUSE_4
                } else {
                    crate::keys::MOUSE_5
                };
                self.mouse_side_button(scan, state == ElementState::Pressed);
            }
            WindowEvent::MouseInput {
                state,
                button: winit::event::MouseButton::Middle,
                ..
            } => {
                self.middle_mouse_button(state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.wheel(amount);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_moved(position.x as f32, position.y as f32);
            }
            WindowEvent::MouseInput {
                state,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                self.left_mouse_button(event_loop, state == ElementState::Pressed);
            }
            // a finger (a phone; see touch.rs)
            WindowEvent::Touch(t) => self.on_touch(event_loop, t),
            // (while the renderer is still being built, the window's start goes on instead)
            WindowEvent::RedrawRequested => {
                if !self.drive_window_start(event_loop)
                    && !self.drive_map_opening(event_loop)
                    && !self.drive_session_setup(event_loop)
                    && !crate::game_lists::drive_graphics_apply(self, event_loop)
                {
                    self.frame(event_loop);
                }
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if matches!(&event, DeviceEvent::Added | DeviceEvent::Removed) {
            if let Some(controllers) = self.input.controllers.as_ref() {
                controllers.refresh_devices();
            }
        }
        if let DeviceEvent::MouseMotion { delta } = event {
            if scripted_window() {
                return;
            }
            if self.xr.vr_nav_edit.is_some() {
                if self.input.window_focused {
                    self.vr_nav_drag(delta.0 as f32, delta.1 as f32);
                }
                return;
            }
            // (the cursor locked for looking round: the mouse's own movement turns the view
            // of the bus and the photo camera, in points on macOS - logical pixels)
            if self.input.window_focused && self.look_raw(delta.0 as f32, delta.1 as f32) {
                return;
            }
            // (in a view of the bus the cursor's own way turns it: move_cursor)
            if self.input.mouse_look {
                if !self.cursor_looks() {
                    if self.view == "outside" {
                        // F3 chase orbits at its own gain, not the head's.
                        self.sync_view_look();
                        let (y, p) = crate::input_script::chase_orbit_step(
                            self.cam.look.0,
                            self.cam.look.1,
                            delta.0 as f32,
                            delta.1 as f32,
                        );
                        self.cam.look.0 = y;
                        self.cam.look.1 = p;
                    } else {
                        let k = 0.15 * self.settings.look_sens;
                        self.look_by(delta.0 as f32 * k, delta.1 as f32 * k);
                    }
                }
            } else if self.input.mouse_grab.mode == Some(crate::app_impl::GrabMode::Locked) {
                // (the locked cursor's raw movement, in points on macOS: window pixels)
                let s = self
                    .window
                    .as_ref()
                    .map(|w| w.scale_factor() as f32)
                    .unwrap_or(1.0);
                self.steer_by(delta.0 as f32 * s, delta.1 as f32 * s);
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // the server sent us away (kick, ban): the game ends, the launcher says why
        if self
            .net
            .lan
            .as_ref()
            .and_then(crate::lan::turned_away)
            .is_some()
        {
            self.finish_session();
            crate::platform::exit(event_loop);
            return;
        }
        crate::game_lists::flush_settings(false);
        if let Some(next) = self.gfx.loading.next_frame() {
            let now = Instant::now();
            if next > now {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(next));
                return;
            }
        }
        let loading = self.gfx.loading.next_frame().is_some();
        let flow = if loading {
            winit::event_loop::ControlFlow::WaitUntil(Instant::now() + omsi_loading::FRAME_INTERVAL)
        } else {
            winit::event_loop::ControlFlow::Wait
        };
        event_loop.set_control_flow(flow);
        // The window hidden until its first picture goes on from here: Windows sends no paint
        // message to a hidden window, so a redraw asked for never came and it was never shown.
        if self.starts_hidden() {
            self.drive_window_start(event_loop);
            event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                Instant::now() + omsi_loading::FRAME_INTERVAL,
            ));
            return;
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// The only user event: a quit signal arrived (see quit.rs).
    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: ()) {
        if let Some(sig) = quit::requested() {
            log::info!("{} received: ending the session", quit::signal_name(sig));
            self.finish_session();
            crate::platform::exit(event_loop);
        }
    }

    /// Every way out ends here (Escape, the window's close button, Cmd+Q, --exit-after, a
    /// quit signal): the session is written and the LAN peers hear that we left, before
    /// anything else is torn down (Cmd+Q ends the process without returning from the loop).
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // (OMSI_PROFILE: the summary when the player closes the game, not only after --exit-after)
        self.finish_reports();
        crate::game_lists::flush_settings(true);
        omsi_cfg::writes_done();
        self.abort_optimiser();
        self.finish_session();
        // (with the pipelines made since the start: puddles, Enhanced+)
        omsi_render::pipeline_cache::save();
        // ("playing now" ends with the game)
        self.integrations.presence = None;
        if let Some(lan) = self.net.lan.take() {
            // dropping the session says goodbye (BYE) to the host or the players
            drop(lan);
            log::info!("LAN: left the session");
        }
        // the tunnel's cloudflared and the WebSocket gateway go with the game (kept in a
        // static, which Rust never drops: cloudflared outlived every session, holding the
        // port and a public tunnel open)
        crate::lan::close_public_gateway();
        // and the launcher's LAN status file goes (Cmd+Q never returns to main's guard)
        drop(lan::StatusFileGuard);
        omsi_platform::diagnostics::ended("clean", Some(crate::support_bundle::diagnostics(self)));
        log::info!("game ends");
    }
}

impl App {
    /// The window's size in pixels, while the mirror panels can be worked (in the cab, no menu).
    pub(crate) fn mirror_hud_size(&self) -> Option<(f32, f32)> {
        mirror_hud_size(&self.settings, &self.cam, &self.menus, &self.gfx)
    }

    /// The mouse wheel (or a pinch of two fingers): `amount` notches, up positive.
    pub(crate) fn wheel(&mut self, amount: f32) {
        if self.has_process_permission_prompt() {
            self.shell.wheel(amount);
            return;
        }
        let sim = self.player_to_drawn_pose();
        self.wheel_now(amount);
        self.player_back_to_sim_pose(sim);
    }

    fn wheel_now(&mut self, amount: f32) {
        // the photo mode: the lens zooms, or its panel scrolls under the mouse
        if self.photo_on() {
            if self.shell.over_ui {
                self.shell.wheel(amount);
            } else if let Some(ph) = self.photo.as_mut() {
                ph.zoom(amount);
            }
            return;
        }
        if self.trip_report_shown() {
            self.shell.wheel(amount);
            return;
        }
        if self.xr.vr_nav_edit.is_some() {
            self.vr_nav_scroll(amount);
            return;
        }
        if self.devtools_wheel(amount) {
            return;
        }
        // over a mirror panel the wheel resizes it (Shift: wider or narrower)
        if let Some(size) = self.mirror_hud_size() {
            let shift = self.input.keys.contains(&KeyCode::ShiftLeft)
                || self.input.keys.contains(&KeyCode::ShiftRight);
            if self
                .gfx
                .mirror_hud
                .wheel(amount, shift, self.hud_cursor(), size)
            {
                return;
            }
        }
        // the object editor: the wheel turns (Shift: lifts) the object
        if self.menus.game_menu.is_none() && self.editor_wheel(amount) {
            return;
        }
        // placing a vehicle: the wheel turns it
        if self.menus.placing.is_some() && self.menus.game_menu.is_none() {
            self.placing_wheel(amount);
            return;
        }
        // the game menu and its lists scroll with the wheel
        if self.menus.game_menu.is_some() {
            self.menu_wheel(amount);
            return;
        }
        // the city map takes the wheel while it is open
        if let Some(n) = self.menus.navigator.as_mut().filter(|n| n.map_open()) {
            n.map_wheel(amount, self.input.cursor.0, self.input.cursor.1);
            return;
        }
        // the wheel over the chat (or while typing) scrolls its history
        if let Some(ui) = self.ui.as_mut() {
            if self.net.lan.is_some() && (ui.chat.hovered || lan::chat_open(&self.net.remotes)) {
                // Ctrl + the wheel makes the chat larger or smaller (kept for the next game)
                if self.input.keys.contains(&KeyCode::ControlLeft)
                    || self.input.keys.contains(&KeyCode::ControlRight)
                {
                    let to =
                        ((self.settings.chat_size + amount.signum() * 0.1) * 10.0).round() / 10.0;
                    self.settings.chat_size = to.clamp(0.5, 3.0);
                    crate::game_lists::remember_setting(
                        "chat_size",
                        &self.settings.chat_size.to_string(),
                    );
                    return;
                }
                ui.chat.wheel(self.net.remotes.chat.lines.len(), amount);
                return;
            }
        }
        // The wheel over a cockpit switch turns it: the same <event>_drag the
        // original fires while the mouse is dragged, with the notch as the
        // movement. Knobs, the sun blind and the ignition key are far easier to
        // set that way than by holding the button down and moving the mouse.
        // (not while the wheel is zooming: the zoom moved the switches under the cursor, and
        // the wheel's next notch turned one instead of zooming on, #1224)
        let zooming = wheel_goes_on(self.input.wheel_zoomed_at, std::time::Instant::now());
        // The headset pointer can move with the head without a CursorMoved event.
        // Pick its current ray directly; a stale hover label or desktop zoom
        // cooldown must not swallow the wheel over a VR cockpit control.
        let vr_cockpit = self.vr_active()
            && !self.input.mouse_drive
            && matches!(self.view.as_str(), "driver" | "pax");
        if self.view != "free" && ((self.menus.hover.is_some() && !zooming) || vr_cockpit) {
            let ray = self
                .camera
                .as_ref()
                .zip(self.gfx.surface.as_ref())
                .map(|(cam, s)| self.cockpit_cursor_ray(cam, (s.config.width, s.config.height)));
            if let (Some(p), Some((o, d, spread))) = (self.player.as_mut(), ray) {
                p.occlude_controls = self.view == "outside";
                p.drawn_outside = !self.cam.in_cab;
                if p.pick(o, d, spread).is_some() {
                    // a notch is worth a good push of the mouse: the scripts divide
                    // the movement by 10 (the ignition key), 200 (the parking brake)
                    // or 500 (the driver's window), so a few pixels would do nothing
                    if vr_cockpit {
                        p.wheel_precise(o, d, spread, -amount * 40.0);
                    } else {
                        p.wheel(o, d, spread, -amount * 40.0);
                    }
                    return;
                }
            }
            if let (Some(w), Some((o, d, spread))) = (self.world.as_ref(), self.cursor_ray_now()) {
                let blocked = self.player.as_ref().and_then(|p| p.opaque_body_hit(o, d));
                if let Some(hit) = w
                    .scenery_object_hit(o, d, crate::input_script::SCENERY_OBJECT_REACH, spread)
                    .filter(|h| blocked.map_or(true, |t| t >= h.t))
                {
                    w.scenery_object_wheel(
                        &mut self.session.scenery,
                        hit.map_id,
                        &hit.event,
                        -amount * 40.0,
                    );
                    return;
                }
            }
        }
        let ctrl = self.input.keys.contains(&KeyCode::ControlLeft)
            || self.input.keys.contains(&KeyCode::ControlRight);
        if matches!(self.view.as_str(), "driver" | "pax") && self.player.is_some() {
            self.input.wheel_zoomed_at = Some(std::time::Instant::now());
        }
        if self.view == "outside" && self.player.is_some() && ctrl {
            // Ctrl+wheel: the outside camera stays where it is and narrows its field of view
            // (a telephoto; OMSI's own zoom there only moves the camera, as the wheel does)
            self.zoom_by(amount);
        } else if self.view == "outside" && self.player.is_some() {
            let orbit = self.cam.orbit_dist(self.player.as_ref());
            self.cam.orbit = Some((orbit - amount * 1.5).clamp(ORBIT_MIN, ORBIT_MAX));
        } else if matches!(self.view.as_str(), "driver" | "pax") && self.player.is_some() {
            // inside the bus the wheel zooms, as in OMSI (the camera itself stays in the seat)
            self.zoom_by(amount);
        } else if matches!(self.view.as_str(), "free" | "foot") && !ctrl {
            // the free camera and on foot: the wheel zooms too (Ctrl+wheel moves the free
            // camera on, as the wheel alone did)
            self.zoom_by(amount);
        } else if let Some(cam) = self.camera.as_mut() {
            let f = cam.forward();
            cam.position += (f * amount * 4.0).as_dvec3();
        }
    }
    /// The left mouse button (or a finger's tap) where the cursor is.
    pub(crate) fn left_button(&mut self, event_loop: &ActiveEventLoop, pressed: bool) {
        if self.has_process_permission_prompt() {
            self.shell.button(pressed);
            return;
        }
        if let Some(edit) = self.xr.vr_nav_edit.as_mut() {
            edit.moving = pressed;
            return;
        }
        // the pause menu (and the photo mode) of the launcher's toolkit take the clicks
        if self.shell_takes_mouse() {
            if pressed {
                self.menus.menu_kbd = false;
            }
            self.shell.button(pressed);
            // (the left button dragged over the photo turns the photo camera)
            let over = self.shell.over_ui;
            let size = self
                .gfx
                .surface
                .as_ref()
                .map(|s| (s.config.width as f32, s.config.height as f32))
                .unwrap_or((1.0, 1.0));
            let at = (
                self.input.cursor.0 / size.0.max(1.0),
                self.input.cursor.1 / size.1.max(1.0),
            );
            let mut focus = None;
            if let Some(ph) = self.photo.as_mut() {
                ph.looking = pressed && !over;
                // (a click on the picture that does not turn the view focuses there)
                if pressed && !over {
                    ph.press = Some(at);
                    ph.dragged = 0.0;
                } else if !pressed {
                    if let Some(p) = ph.press.take() {
                        if ph.dragged < 0.3 {
                            focus = Some(p);
                        }
                    }
                }
            }
            if let Some((x, y)) = focus {
                self.photo_request(crate::photo::Request::FocusAt(x, y));
            }
            self.sync_look_hold();
            return;
        }
        // the developer tools' panel takes the clicks on it
        if self.devtools_click(pressed) {
            return;
        }
        // a mirror panel is dragged with the left button (a release always ends a drag)
        if let Some(size) = self
            .mirror_hud_size()
            .or_else(|| (!pressed).then(|| self.hud_size()))
        {
            if self.gfx.mirror_hud.press(pressed, self.hud_cursor(), size) {
                return;
            }
        }
        let state = if pressed {
            ElementState::Pressed
        } else {
            ElementState::Released
        };
        // placing a vehicle: a click sets it down
        if self.menus.placing.is_some() && self.menus.game_menu.is_none() {
            if state == ElementState::Pressed {
                self.placing_click();
            }
            return;
        }
        // the game menu takes the clicks while it is open
        if self.menus.game_menu.is_some() {
            if state == ElementState::Pressed {
                // (a tap or a click: only what is under the finger or the mouse is lit)
                self.menus.menu_kbd = false;
            }
            // Releasing the mouse button finishes scrollbar dragging.
            if state == ElementState::Released {
                self.menus.menu_drag = None;
                self.menus.dd_scroll_drag = None;
                self.menus.pane_scroll_drag = None;
                if self.menus.menu_scroll_drag {
                    self.menus.menu_scroll_drag = false;
                    self.menus.menu_top = self.menus.menu_top.map(f32::round);
                }
                return;
            }
            if self.menus.graphics_popup.is_some() {
                self.graphics_popup_click();
                return;
            }
            // an open drop-down takes the click: an entry is chosen, anywhere else closes it
            if self.menus.dropdown.is_some() {
                let inside = |r: &[f32; 4]| {
                    self.input.cursor.0 >= r[0]
                        && self.input.cursor.0 <= r[2]
                        && self.input.cursor.1 >= r[1]
                        && self.input.cursor.1 <= r[3]
                };
                let hit = self.ui.as_ref().and_then(|u| {
                    u.dd_rects
                        .iter()
                        .position(|r| inside(r))
                        .map(|i| i + u.dd_top)
                });
                // its scroll bar is dragged (a press on the track beside the thumb takes the
                // thumb there by its middle); before, the press closed the list (#794)
                if let Some((track, thumb)) = self
                    .ui
                    .as_ref()
                    .and_then(|u| u.dd_scroll)
                    .filter(|_| hit.is_none())
                {
                    let bar = [thumb[0], track[1], thumb[2], track[3]];
                    if inside(&bar) {
                        let grab = if inside(&thumb) {
                            self.input.cursor.1 - thumb[1]
                        } else {
                            (thumb[3] - thumb[1]) * 0.5
                        };
                        self.menus.dd_scroll_drag = Some(grab);
                        self.drag_dropdown(self.input.cursor.1);
                        return;
                    }
                }
                match hit {
                    Some(i) => self.dropdown_pick(i),
                    None => self.menus.dropdown = None,
                }
                return;
            }

            // Pressing the mouse button on the scrollbar thumb starts dragging.
            if state == ElementState::Pressed {
                if let Some(thumb) = self.ui.as_ref().and_then(|u| u.menu_scroll_thumb) {
                    if self.input.cursor.0 >= thumb[0]
                        && self.input.cursor.0 <= thumb[2]
                        && self.input.cursor.1 >= thumb[1]
                        && self.input.cursor.1 <= thumb[3]
                    {
                        self.menus.menu_scroll_drag = true;
                        return;
                    }
                }

                // The sidebar of a settings window: a page, or the way back.
                if self.menus.chooser.is_some() {
                    let side = self.ui.as_ref().and_then(|u| {
                        u.menu_side.iter().position(|r| {
                            self.input.cursor.0 >= r[0]
                                && self.input.cursor.0 <= r[2]
                                && self.input.cursor.1 >= r[1]
                                && self.input.cursor.1 <= r[3]
                        })
                    });
                    if let Some(i) = side {
                        self.settings_side_click(i);
                        return;
                    }
                }

                // The timetable beside a line's tours: a stop to start from, or the button.
                if self.menus.chooser.is_some() {
                    // its scroll bar is dragged (a press on the track beside the thumb takes
                    // the thumb there by its middle)
                    if let Some((track, thumb, _, _)) =
                        self.ui.as_ref().and_then(|u| u.menu_pane_scroll)
                    {
                        let inside = |r: &[f32; 4]| {
                            self.input.cursor.0 >= r[0]
                                && self.input.cursor.0 <= r[2]
                                && self.input.cursor.1 >= r[1]
                                && self.input.cursor.1 <= r[3]
                        };
                        if inside(&[thumb[0], track[1], thumb[2], track[3]]) {
                            let grab = if inside(&thumb) {
                                self.input.cursor.1 - thumb[1]
                            } else {
                                (thumb[3] - thumb[1]) * 0.5
                            };
                            self.menus.pane_scroll_drag = Some(grab);
                            self.drag_pane(self.input.cursor.1);
                            return;
                        }
                    }
                    let pane = self.ui.as_ref().and_then(|u| {
                        let inside = |r: &[f32; 4]| {
                            self.input.cursor.0 >= r[0]
                                && self.input.cursor.0 <= r[2]
                                && self.input.cursor.1 >= r[1]
                                && self.input.cursor.1 <= r[3]
                        };
                        if u.menu_pane_go.as_ref().is_some_and(inside) {
                            return Some(usize::MAX);
                        }
                        if let Some(j) = u.menu_time.iter().position(inside) {
                            return Some(usize::MAX - 1 - j);
                        }
                        u.menu_pane
                            .iter()
                            .position(inside)
                            .map(|i| i + u.menu_pane_start)
                    });
                    if let Some(i) = pane {
                        self.tour_pane_click(i);
                        return;
                    }
                }

                // Otherwise check whether a menu row was clicked.
                let hit = self.ui.as_ref().and_then(|u| {
                    u.menu_rects.iter().position(|r| {
                        self.input.cursor.0 >= r[0]
                            && self.input.cursor.0 <= r[2]
                            && self.input.cursor.1 >= r[1]
                            && self.input.cursor.1 <= r[3]
                    })
                });

                if let Some(row) = hit {
                    // (a click on a slider or a stepper sets the value there)
                    let k = row + self.ui.as_ref().map(|u| u.menu_start).unwrap_or(0);
                    let ctl = self
                        .ui
                        .as_ref()
                        .and_then(|u| u.menu_ctl.get(row).copied().flatten());

                    // (a greyed-out line cannot be clicked)
                    if self.menu_item_off(k) {
                        return;
                    }

                    if let Some(c) = ctl {
                        if self.menus.chooser.is_some()
                            && self.input.cursor.0 >= c[0]
                            && self.input.cursor.0 <= c[2]
                        {
                            let fx = ((self.input.cursor.0 - c[0]) / (c[2] - c[0]).max(1.0))
                                .clamp(0.0, 1.0);
                            self.menus.chooser = Some(k);
                            // (a slider is held: it follows the cursor till the button is let go)
                            if self.list_click(k, fx) {
                                self.menus.menu_drag = Some(k);
                            }
                            return;
                        }
                    }

                    if self.menus.chooser.is_none() {
                        self.menus.game_menu = Some(k);
                    }

                    // (a click on a tour shows its stops: the trip starts with the button)
                    if matches!(
                        self.menus.list_kind,
                        Some(crate::game_lists::ListKind::Tours(..))
                    ) && crate::game_lists::tour_at(self, k).is_some()
                    {
                        self.menus.chooser = Some(k);
                        if let Some(crate::game_lists::ListKind::Tours(line, _)) =
                            self.menus.list_kind.clone()
                        {
                            self.menus.list_kind =
                                Some(crate::game_lists::ListKind::Tours(line, None));
                        }
                        return;
                    }

                    // on the arrows round a line's value: one step down or up; elsewhere on
                    // the line as Enter
                    let arrows = self
                        .ui
                        .as_ref()
                        .and_then(|u| u.menu_arrows.get(row).copied().flatten());
                    match arrows {
                        Some([from, to, _])
                            if self.input.cursor.0 >= from && self.input.cursor.0 < to =>
                        {
                            self.chooser_adjust(k, "-")
                        }
                        Some([_, _, plus]) if self.input.cursor.0 >= plus => {
                            self.chooser_adjust(k, "+")
                        }
                        _ => self.menu_choose(event_loop, k),
                    }
                }
            }

            return;
        }
        self.on_left(state == ElementState::Pressed)
    }
}

/// The outside air from the weather and the cabin air the vehicle scripts/engine maintain.
/// OMSI exposes both to every bus as Weather_Temperature and Cabinair_Temp.
pub(crate) fn vehicle_temperatures(p: &Player) -> (f32, f32) {
    let outside = p.vehicle.host.temperature;
    let inside = p
        .vehicle
        .var("Cabinair_Temp")
        .filter(|v| v.is_finite())
        .unwrap_or_else(|| outside.clamp(18.0, 25.0));
    (outside, inside)
}

#[derive(Default)]
struct InfoLineData {
    time: String,
    speed: Option<String>,
    speed_limit: Option<String>,
    stop_requested: bool,
    route: Option<(String, String)>,
    next_stop: Option<String>,
    delay: Option<String>,
    distance: Option<String>,
    odometer: Option<String>,
    temperatures: Option<(String, String)>,
    passengers: Option<(&'static str, String)>,
    fuel: Option<f32>,
}

/// How the information bar is shown: the settings `hud_style` and `info_bar_detail`, and whether
/// the navigator is on the screen beside it.
#[derive(Clone, Copy)]
struct InfoLook {
    glass: bool,
    detailed: bool,
    navigator: bool,
}

fn info_bar(data: InfoLineData) -> crate::ui::InfoBar {
    use crate::ui::InfoItemStyle;
    let item = crate::ui::InfoItem::new;
    let mut info = crate::ui::InfoBar {
        primary: vec![item("Time", data.time, InfoItemStyle::Clock)],
        secondary: Vec::new(),
    };
    if let Some((line, terminus)) = data.route {
        let mut route = item("Route", terminus, InfoItemStyle::Route);
        route.badge = Some(line).filter(|l| !l.is_empty());
        info.primary.insert(0, route);
    }
    if let Some(value) = data.speed {
        info.primary
            .push(item("Speed", value, InfoItemStyle::Speed));
    }
    if let Some(value) = data.speed_limit {
        info.primary
            .push(item("Speed limit", value, InfoItemStyle::SpeedLimit));
    }
    if data.stop_requested {
        info.primary
            .push(item("Stop requested", String::new(), InfoItemStyle::Status));
    }
    if let Some(value) = data.next_stop {
        info.primary
            .push(item("Next stop", value, InfoItemStyle::NextStop));
    }
    if let Some(value) = data.delay {
        info.primary
            .push(item("Delay", value, InfoItemStyle::Delay));
    }
    if let Some(value) = data.distance {
        info.secondary
            .push(item("Distance", value, InfoItemStyle::Detail));
    }
    if let Some(value) = data.odometer {
        info.secondary
            .push(item("Odometer", value, InfoItemStyle::Detail));
    }
    if let Some((outside, cabin)) = data.temperatures {
        info.secondary.push(item(
            "Outside / cabin",
            format!("{outside} / {cabin}"),
            InfoItemStyle::Detail,
        ));
    }
    if let Some((label, value)) = data.passengers {
        info.secondary
            .push(item(label, value, InfoItemStyle::Detail));
    }
    if let Some(progress) = data.fuel {
        let mut fuel = item(
            "Fuel",
            format!("{:.0}%", progress * 100.0),
            InfoItemStyle::Fuel,
        );
        fuel.progress = Some(progress);
        info.secondary.push(fuel);
    }
    info
}

/// The bar of the thin glass look: no labels, and nothing the navigator already shows.
fn thin_info_bar(data: InfoLineData, navigator: bool) -> crate::ui::InfoBar {
    use crate::ui::InfoItemStyle::*;
    let words = |text: &str, value: String| omsi_ui::tr(text).replace("{value}", &value);
    let mut kept = InfoLineData {
        next_stop: None,
        distance: None,
        odometer: None,
        temperatures: None,
        passengers: None,
        fuel: None,
        ..data
    };
    if navigator {
        kept.speed = None;
        kept.speed_limit = None;
    }
    let mut info = info_bar(kept);
    info.secondary = [
        data.passengers
            .map(|(_, n)| words("{value} passengers", n)),
        data.fuel
            .map(|fuel| words("{value} fuel", format!("{:.0} %", fuel * 100.0))),
        data.temperatures.map(|(outside, cabin)| {
            [
                words("{value} outside", outside),
                words("{value} on board", cabin),
            ]
            .join(", ")
        }),
        data.distance,
    ]
    .into_iter()
    .flatten()
    .map(|value| crate::ui::InfoItem::new("", value, Detail))
    .collect();
    info
}

/// The information bar's driving details and vehicle data, kept as translated labels and live values.
fn info_line(
    clock: &omsi_sim::SimClock,
    player: Option<&Player>,
    duty: Option<&crate::schedule::PlayerDuty>,
    passengers: Option<usize>,
    metres: f64,
    speed_limit: Option<f32>,
    look: InfoLook,
) -> crate::ui::InfoBar {
    let t = clock.time;
    let mut data = InfoLineData {
        time: crate::units::ClockFormat::now().time(t, true),
        ..Default::default()
    };
    if let Some(p) = player {
        data.speed =
            Some(crate::units::Units::now().speed_text(p.vehicle.physics.velocity_kmh().abs()));
        // the road's speed limit, as the navigator's top bar has it (#2476: its sign there is small)
        data.speed_limit = speed_limit.map(|v| {
            let u = crate::units::Units::now();
            format!("{:.0}", u.speed_limit(v))
        });
        // a stop asked for, as OMSI's Shift+Z overlay says (#1767: seen from outside too)
        data.stop_requested = p.vehicle.stop_requested();
        data.distance = Some(distance_driven(metres));
        // the bus's whole mileage, as OMSI's Shift+Z overlay reads it ("Mileometer", the
        // `kmcounter_*` the cockpit shows, whole kilometres and the metres of the fraction)
        data.odometer = p
            .vehicle
            .var("kmcounter_km")
            .filter(|v| v.is_finite())
            .map(|km| {
                odometer_value(
                    km as f64 + p.vehicle.var("kmcounter_m").unwrap_or(0.0) as f64 / 1000.0,
                )
            });
        let (outside, inside) = vehicle_temperatures(p);
        let u = crate::units::Units::now();
        data.temperatures = Some((u.temperature(outside), u.temperature(inside)));
        // how many are aboard right now, out of the bus's places (None: the passengers are
        // switched off for this drive, so there is nothing to count)
        data.passengers = passengers.map(|n| {
            (
                if n == 1 { "Passenger" } else { "Passengers" },
                passenger_count(n, passenger_capacity(&p.vehicle)),
            )
        });
        // the tank as the bus's script says it (OMSI's RL_TankContent: tank_percent)
        data.fuel = p
            .vehicle
            .var("tank_percent")
            .filter(|v| v.is_finite())
            .map(|tank| tank.clamp(0.0, 1.0));
        if let Some(d) = duty {
            if let Some(trip) = d.trips.get(d.trip_index) {
                data.route = Some((trip.line.trim().to_string(), route_end(trip).to_string()));
                let next = omsi_sim::timetable_run::next_calling_stop(&trip.stops, d.next_stop);
                data.next_stop = trip.stops.get(next).map(|s| s.name.trim().to_string());
                let delay = p.vehicle.host.tt_delay;
                data.delay = Some(format!(
                    "{}{}:{:02}",
                    if delay < 0.0 { "-" } else { "+" },
                    (delay.abs() / 60.0) as i64,
                    (delay.abs() % 60.0) as i64
                ));
            }
        }
    }
    let mut info = if look.glass {
        thin_info_bar(data, look.navigator)
    } else {
        info_bar(data)
    };
    if !look.detailed {
        info.secondary.clear();
    }
    info
}

/// Where the trip goes: its last stop's name. `terminus` is only what the depot file calls the
/// destination, any code the map's author chose (#5123).
fn route_end(trip: &crate::schedule::PlannedTrip) -> &str {
    let last = trip.stops.iter().rfind(|s| s.stops);
    last.map(|s| s.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(trip.terminus.trim())
}

/// The kilometres driven this session (`Career::metres`), to a hundred metres.
fn distance_driven(metres: f64) -> String {
    crate::units::Units::now().long_distance(metres.max(0.0) / 1000.0, 1)
}

/// The passenger places (`[passpos]`) in the player's bus and any coupled sections: nobody
/// boards once they are all taken (None: no passenger cabin to count).
fn passenger_capacity(vehicle: &omsi_sim::VehicleInstance) -> Option<usize> {
    let sections =
        std::iter::once(&vehicle.ty).chain(vehicle.trailers.iter().map(|trailer| &trailer.ty));
    let mut capacity = 0;
    let mut found_cabin = false;
    for ty in sections {
        if let Some(cabin) = crate::driver::cabin_of(&ty.def) {
            capacity += cabin.pass_positions.len();
            found_cabin = true;
        }
    }
    found_cabin.then_some(capacity)
}

fn odometer_value(km: f64) -> String {
    crate::units::Units::now().long_distance(km.max(0.0), 1)
}

fn passenger_count(n: usize, capacity: Option<usize>) -> String {
    capacity.map_or_else(|| n.to_string(), |capacity| format!("{n}/{capacity}"))
}

#[cfg(test)]
mod governor_tests {
    use super::render_scale_step;

    #[test]
    fn cpu_stutters_do_not_reduce_picture_quality() {
        assert!(render_scale_step(35.0, 0.1, None) > 0.0);
        assert!(render_scale_step(35.0, 0.6, None) < 0.0);
        assert!(render_scale_step(60.0, 0.6, None) > 0.0);
    }

    #[test]
    fn a_phone_holds_its_frame_limit() {
        assert!(render_scale_step(49.0, 0.03, Some(60.0)) < 0.0);
        assert_eq!(render_scale_step(59.0, 0.03, Some(60.0)), 0.0);
        assert!(render_scale_step(59.9, 0.03, Some(60.0)) > 0.0);
    }
}

#[cfg(test)]
mod info_tests {
    use super::{distance_driven, odometer_value, passenger_count};

    #[test]
    fn the_distance_driven_is_written_in_kilometres() {
        // the unit is translated: in English under the lock of the tests that switch language
        crate::with_test_language("ENG", || {
            assert_eq!(distance_driven(0.0), "0.0 km");
            assert_eq!(distance_driven(12_345.0), "12.3 km");
        });
    }

    #[test]
    fn the_odometer_reads_kilometres_and_tenths() {
        crate::with_test_language("ENG", || {
            assert_eq!(odometer_value(75_556.639), "75556.6 km")
        });
    }

    #[test]
    fn passenger_count_stays_separate_from_its_localized_label() {
        assert_eq!(passenger_count(0, None), "0");
        assert_eq!(passenger_count(1, None), "1");
        assert_eq!(passenger_count(23, None), "23");
    }

    #[test]
    fn passenger_count_includes_the_bus_capacity() {
        assert_eq!(passenger_count(4, Some(65)), "4/65");
    }

    #[test]
    fn the_route_ends_at_the_last_stop_served_not_at_the_depot_files_name() {
        let stop = |name: &str, stops: bool| omsi_sim::timetable_run::PlannedStop {
            object_id: 0,
            name: name.into(),
            arr: 0.0,
            dep: 0.0,
            position: None,
            dir: Default::default(),
            stops,
            closed: None,
        };
        let mut trip = crate::schedule::PlannedTrip {
            name: String::new(),
            line: "100".into(),
            terminus: "Arriva 100 Porto".into(),
            departure: 0.0,
            end: 0.0,
            stops: vec![
                stop("Market", true),
                stop("Porto ", true),
                stop("Depot", false),
            ],
        };
        assert_eq!(super::route_end(&trip), "Porto");
        trip.stops.clear();
        assert_eq!(super::route_end(&trip), "Arriva 100 Porto");
    }

    #[test]
    fn the_thin_bar_leaves_the_speed_to_the_navigator() {
        let data = || super::InfoLineData {
            time: "09:00".into(),
            speed: Some("48 km/h".into()),
            speed_limit: Some("50".into()),
            stop_requested: true,
            route: Some(("76".into(), "Central".into())),
            next_stop: Some("Market".into()),
            delay: Some("+2:14".into()),
            distance: Some("12.3 km".into()),
            temperatures: Some(("15 °C".into(), "20 °C".into())),
            passengers: Some(("Passengers", "4/65".into())),
            fuel: Some(0.8),
            ..Default::default()
        };
        crate::with_test_language("ENG", || {
            let labels = |navigator| {
                let info = super::thin_info_bar(data(), navigator);
                info.primary.iter().map(|i| i.label).collect::<Vec<_>>()
            };
            assert_eq!(labels(true), ["Route", "Time", "Stop requested", "Delay"]);
            assert!(labels(false).contains(&"Speed limit"));
            let info = super::thin_info_bar(data(), true);
            let details: Vec<_> = info.secondary.iter().map(|i| i.value.as_str()).collect();
            assert_eq!(
                details,
                [
                    "4/65 passengers",
                    "80 % fuel",
                    "15 °C outside, 20 °C on board",
                    "12.3 km",
                ]
            );
        });
    }

    #[test]
    fn the_information_bar_separates_driving_details_from_vehicle_data() {
        let info = super::info_bar(super::InfoLineData {
            time: "09:00:00".into(),
            speed: Some("48 km/h".into()),
            speed_limit: Some("50".into()),
            stop_requested: true,
            route: Some(("76".into(), "Central".into())),
            next_stop: Some("Market".into()),
            delay: Some("+2:14".into()),
            distance: Some("12.3 km".into()),
            odometer: Some("75556.6 km".into()),
            temperatures: Some(("15 °C".into(), "20 °C".into())),
            passengers: Some(("Passengers", "4/65".into())),
            fuel: Some(0.8),
            ..Default::default()
        });
        assert_eq!(
            info.primary
                .iter()
                .map(|item| (item.label, item.value.as_str()))
                .collect::<Vec<_>>(),
            [
                ("Route", "Central"),
                ("Time", "09:00:00"),
                ("Speed", "48 km/h"),
                ("Speed limit", "50"),
                ("Stop requested", ""),
                ("Next stop", "Market"),
                ("Delay", "+2:14"),
            ]
        );
        assert_eq!(
            info.secondary
                .iter()
                .map(|item| (item.label, item.value.as_str()))
                .collect::<Vec<_>>(),
            [
                ("Distance", "12.3 km"),
                ("Odometer", "75556.6 km"),
                ("Outside / cabin", "15 °C / 20 °C"),
                ("Passengers", "4/65"),
                ("Fuel", "80%"),
            ]
        );
        assert_eq!(
            info.primary
                .iter()
                .map(|item| item.style)
                .collect::<Vec<_>>(),
            [
                crate::ui::InfoItemStyle::Route,
                crate::ui::InfoItemStyle::Clock,
                crate::ui::InfoItemStyle::Speed,
                crate::ui::InfoItemStyle::SpeedLimit,
                crate::ui::InfoItemStyle::Status,
                crate::ui::InfoItemStyle::NextStop,
                crate::ui::InfoItemStyle::Delay,
            ]
        );
        assert!(
            info.secondary
                .iter()
                .take(4)
                .all(|item| item.style == crate::ui::InfoItemStyle::Detail)
        );
        assert_eq!(info.secondary[4].style, crate::ui::InfoItemStyle::Fuel);
        assert_eq!(info.primary[0].badge.as_deref(), Some("76"));
        assert_eq!(info.secondary[4].progress, Some(0.8));

        let bare = super::info_bar(super::InfoLineData {
            time: "09:00:00".into(),
            ..Default::default()
        });
        assert_eq!(
            bare.primary
                .iter()
                .map(|item| item.label)
                .collect::<Vec<_>>(),
            ["Time"]
        );
        assert!(bare.secondary.is_empty());

        let depot = super::info_bar(super::InfoLineData {
            route: Some((String::new(), "Depot".into())),
            ..Default::default()
        });
        assert_eq!(depot.primary[0].badge, None);
    }
}

#[cfg(test)]
mod vr_mirror_tests {
    use super::{mirror_updates, vr_mirror_updates};

    /// The window's mirrors: the same count every frame once the frame time has settled,
    /// never two after a slow frame below one a frame, and the rate kept.
    #[test]
    fn window_mirrors_take_a_steady_count() {
        for (fps, rate, want) in [
            (140.0f32, 75.0f32, None),
            (60.0, 75.0, Some(1)),
            (30.0, 75.0, Some(2)),
            (240.0, 75.0, None),
        ] {
            let (mut budget, mut avg) = (1.0, 0.0);
            let mut total = 0;
            for n in 0..(fps as usize * 4) {
                // (frame times wobbling by a tenth)
                let dt = (1.0 + if n % 3 == 0 { 0.1 } else { -0.05 }) / fps;
                let k = mirror_updates(&mut budget, &mut avg, dt, rate, 40.0, 2);
                assert!(k <= 1 || want == Some(2), "fps {fps}: {k}");
                if let Some(w) = want.filter(|_| n > fps as usize) {
                    assert_eq!(k, w, "fps {fps} frame {n}");
                }
                total += k;
            }
            let per_s = total as f32 / 4.0;
            assert!(
                per_s >= 40.0 && per_s <= rate.max(fps) + 1.0,
                "fps {fps}: {per_s} a second"
            );
            if fps > rate {
                assert!((per_s - rate).abs() < 2.0, "fps {fps}: {per_s} a second");
            }
        }
        // three mirrors, 15 pictures a second of each asked for and 8 at least (#5151)
        for (fps, want) in [(40.0, 1), (28.0, 1), (24.0, 1), (18.0, 2), (12.0, 2)] {
            let k = mirror_updates(&mut 0.0, &mut 0.0, 1.0 / fps, 45.0, 24.0, 2);
            assert_eq!(k, want, "{fps} fps");
        }
        // a slow frame below one a frame: one mirror, not a burst
        let (mut budget, mut avg) = (0.0, 1.0 / 140.0);
        assert!(mirror_updates(&mut budget, &mut avg, 0.1, 75.0, 40.0, 2) <= 2);
        // two mirrors on Full at a 30 fps limit: exactly two are due, whatever the wobble
        let (mut budget, mut avg) = (0.0, 0.0);
        for frame in 0..600 {
            let dt = (1.0 + 0.02 * (frame as f32 * 1.7).sin()) / 30.0;
            let k = mirror_updates(&mut budget, &mut avg, dt, 60.0, 16.0, 2);
            assert_eq!(k, 2, "frame {frame}");
        }
        assert_eq!(mirror_updates(&mut budget, &mut avg, 0.0, 0.0, 40.0, 2), 0);
    }

    #[test]
    fn every_frame_updates_all_mirrors_even_at_low_game_fps() {
        let mut budget = 0.75;
        for dt in [1.0 / 90.0, 1.0 / 30.0, 0.5] {
            assert_eq!(vr_mirror_updates(&mut budget, dt, -1.0, 8), 8);
            assert_eq!(budget, 0.0);
        }
    }

    #[test]
    fn a_high_budget_is_not_limited_to_two_mirrors_per_frame() {
        let mut budget = 0.0;
        assert_eq!(vr_mirror_updates(&mut budget, 1.0 / 60.0, 240.0, 4), 4);
        assert_eq!(vr_mirror_updates(&mut budget, 0.5, 360.0, 4), 4);
        assert!(budget <= 0.5);
    }

    #[test]
    fn fractional_credit_preserves_the_selected_total_rate() {
        for fps in [30, 60, 90] {
            let mut budget = 0.0;
            let updates: usize = (0..fps * 10)
                .map(|_| vr_mirror_updates(&mut budget, 1.0 / fps as f32, 16.0, 4))
                .sum();
            assert!((159..=160).contains(&updates), "fps={fps}: {updates}");
        }
    }

    #[test]
    fn off_and_no_mirrors_discard_old_credit() {
        let mut budget = 2.5;
        assert_eq!(vr_mirror_updates(&mut budget, 0.1, 0.0, 4), 0);
        assert_eq!(budget, 0.0);
        assert_eq!(vr_mirror_updates(&mut budget, 0.1, -1.0, 0), 0);
        assert_eq!(vr_mirror_updates(&mut budget, 0.1, 360.0, 0), 0);
        assert_eq!(budget, 0.0);
    }
}

/// How long after a notch of the mouse wheel that zoomed the next one still counts as the same
/// turn of the wheel (a turn sends its notches some 20-100 ms apart).
const WHEEL_TURN: std::time::Duration = std::time::Duration::from_millis(350);

/// Whether a notch of the wheel at `now` goes on zooming, the last one having zoomed at
/// `zoomed` (#1224).
fn wheel_goes_on(zoomed: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    zoomed.is_some_and(|t| now.saturating_duration_since(t) < WHEEL_TURN)
}

#[cfg(test)]
mod wheel_turn_tests {
    /// A turn of the wheel that zooms goes on zooming over a switch; a notch a while later
    /// over the switch turns the switch (#1224).
    #[test]
    fn a_turn_of_the_wheel_zooms_on() {
        let t = std::time::Instant::now();
        let ms = std::time::Duration::from_millis;
        assert!(!super::wheel_goes_on(None, t));
        assert!(super::wheel_goes_on(Some(t), t + ms(80)));
        assert!(!super::wheel_goes_on(Some(t), t + ms(600)));
    }
}

/// A test window in the background driven by an input script (`OMSI_BACKGROUND` with
/// `OMSI_INPUT`): its mouse is the script's alone.
fn scripted_window() -> bool {
    omsi_cfg::flags::OMSI_BACKGROUND.is_set() && omsi_cfg::flags::OMSI_INPUT.var().is_some()
}

/// [`App::mirror_hud_size`] on the parts it reads.
pub(crate) fn mirror_hud_size(
    settings: &settings::Settings,
    cam: &ViewState,
    menus: &MenuState,
    gfx: &GfxState,
) -> Option<(f32, f32)> {
    if !cam.in_cab || menus.game_menu.is_some() || !gfx.mirror_hud.editing() {
        return None;
    }
    Some(crate::app_impl::hud_size(settings, gfx))
}
