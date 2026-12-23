//! `OMSI_INPUT`: scripted keyboard, mouse and camera input for window runs, and its key names.

use super::*;

// (moved to `app_impl` with the methods they serve; kept reachable at their old path)
pub(crate) use crate::app_impl::{
    cab_look_yaw, chase_orbit_step, ease_look, gate_gear_var, look_key_is, look_key_of, on_server,
    reset_blend, swap_view_look,
};

// (the game's own action names live with the controllers: `omsi-input`)
pub(crate) use omsi_input::actions::is_game_action;

/// How far (m) a click reaches a scenery object with a `[mouseevent]`.
pub(crate) const SCENERY_OBJECT_REACH: f32 = 50.0;

impl App {
    pub(crate) fn passenger_request_key(
        &self,
        code: KeyCode,
        shift: bool,
        ctrl: bool,
        alt: bool,
    ) -> bool {
        let modifier = omsi_content::input::chord(shift, ctrl, alt) & !keys::own_modifier_bit(code);
        keys::dik_code(code).is_some_and(|scan| {
            self.input.game_keys.iter().any(|binding| {
                binding.action == "pax_door_request"
                    && binding_is_key(binding, code, scan, modifier)
            })
        })
    }

    /// The key or button held for the momentary high-beam flash was let go (#2184), whether
    /// that came through the key path, a mouse side button or a general release of inputs.
    fn release_headlight_flash(&mut self) {
        self.input.headlight_flash_scan = None;
        self.game_action_pressed("headlight_flash", false);
    }

    /// Whether a key press is the chord now bound to one of our own shortcuts (#930).
    /// Is this key keyboard.cfg's `view_set_schedule` (with these modifiers)? It did the
    /// timetable already then (`game_action`).
    fn schedule_key(&self, code: KeyCode, shift: bool, ctrl: bool, alt: bool) -> bool {
        let Some(scan) = keys::dik_code(code) else {
            return false;
        };
        let chord = omsi_content::input::chord(shift, ctrl, alt);
        self.input.game_keys.iter().any(|b| {
            b.action.eq_ignore_ascii_case("view_set_schedule")
                && b.scan_code == scan
                && b.chord() == chord
        })
    }

    pub(crate) fn shortcut_hit(
        &self,
        id: &str,
        code: KeyCode,
        shift: bool,
        ctrl: bool,
        alt: bool,
    ) -> bool {
        if keys::is_modifier(code) {
            return false;
        }
        keys::dik_code(code).is_some_and(|scan| {
            self.settings
                .shortcuts
                .matches(id, scan, omsi_content::input::chord(shift, ctrl, alt))
        })
    }

    /// A key of the window, or of an `OMSI_INPUT` script.
    pub(crate) fn on_key(
        &mut self,
        event_loop: &ActiveEventLoop,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
    ) {
        if self.has_process_permission_prompt() {
            if pressed && !repeat && code == KeyCode::Escape {
                if let Some(prompt) = self.process_permission_prompt() {
                    self.answer_process_permission(
                        prompt.id,
                        omsi_plugin::api::process::ProcessDecision::Deny,
                    );
                }
            }
            return;
        }
        // (Alt tapped alone opens OMSI 2's quick menu: `game_panels`)
        self.alt_tap(code, pressed, repeat);
        // the photo mode has all the keys
        if self.photo_on() {
            self.photo_key(code, pressed, repeat);
            return;
        }
        if self.xr.vr_nav_edit.is_some() {
            self.vr_nav_edit_key(code, pressed, repeat);
            return;
        }
        // the developer tools: Ctrl+Shift+D, and their text fields' keys
        if self.replay_key(code, pressed, repeat) || self.devtools_key(code, pressed, repeat) {
            return;
        }
        // The mirror panels (see mirror_hud.rs): Ctrl+M shows or hides them, Ctrl+Shift+M
        // starts and ends their editor; in the editor Insert, Delete, C and Esc are its keys.
        if self.mirror_hud_key(code, pressed, repeat) {
            return;
        }
        // Escape closes the city map first (it would end the session)
        if pressed && code == KeyCode::Escape {
            if let Some(n) = self.menus.navigator.as_mut().filter(|n| n.map_open()) {
                n.toggle_map();
                return;
            }
            // and gives the mouse back to the bus when the plugins' panels have it
            if self.integrations.release_plugin_focus() {
                return;
            }
            // and closes the game's panel on top (the quick menu, a form, the editor)
            if self.close_game_panel() {
                return;
            }
        }
        let event_key = PhysicalKey::Code(code);
        if self.start_menu_key(event_loop, event_key, pressed) {
            return;
        }
        if let PhysicalKey::Code(code) = event_key {
            let pressed = pressed;
            // LAN chat: its keys (`chat_open`, '/' or '`', and `chat_toggle`, V, in keyboard.cfg's
            // [game]: the player can move them, #130) open the line and show or hide the
            // chat, and while the line is open the keys are its own
            if self.lan_chat_key(code, pressed, repeat) {
                return;
            }
            if pressed && !repeat {
                self.input.keys.insert(code);
            } else if !pressed {
                self.input.keys.remove(&code);
            }
            // Full screen on and off (Alt+Enter until the player moves it); the numpad's
            // Enter is the same key as the main one for this shortcut.
            let held = |a: KeyCode, b: KeyCode| {
                self.input.keys.contains(&a) || self.input.keys.contains(&b)
            };
            let shift_now = held(KeyCode::ShiftLeft, KeyCode::ShiftRight);
            let ctrl_now = held(KeyCode::ControlLeft, KeyCode::ControlRight);
            let alt_now = held(KeyCode::AltLeft, KeyCode::AltRight);
            let fullscreen = self.shortcut_hit("fullscreen", code, shift_now, ctrl_now, alt_now)
                || (code == KeyCode::NumpadEnter
                    && self.shortcut_hit(
                        "fullscreen",
                        KeyCode::Enter,
                        shift_now,
                        ctrl_now,
                        alt_now,
                    ));
            if pressed && !repeat && fullscreen {
                if self.gfx.spanned {
                    log::info!(
                        "triple screen: the window spans three monitors, Alt+Enter is left alone"
                    );
                } else if let Some(win) = self.window.as_ref() {
                    win.set_fullscreen(if win.fullscreen().is_some() {
                        None
                    } else {
                        Some(winit::window::Fullscreen::Borderless(None))
                    });
                }
                return;
            }
            #[cfg(windows)]
            if pressed && !repeat && (self.xr.vr.is_some() || self.settings.vr_requested()) {
                let modifier = omsi_content::input::chord(
                    self.input.keys.contains(&KeyCode::ShiftLeft)
                        || self.input.keys.contains(&KeyCode::ShiftRight),
                    self.input.keys.contains(&KeyCode::ControlLeft)
                        || self.input.keys.contains(&KeyCode::ControlRight),
                    self.input.keys.contains(&KeyCode::AltLeft)
                        || self.input.keys.contains(&KeyCode::AltRight),
                );
                let action = keys::dik_code(code).and_then(|scan| {
                    self.input
                        .game_keys
                        .iter()
                        .find(|b| {
                            b.scan_code == scan
                                && b.matches(modifier)
                                && b.action.starts_with("vr_")
                        })
                        .map(|b| b.action.clone())
                });
                if let Some(action) = action {
                    if self.game_action(&action) {
                        return;
                    }
                }
            }
            // Shift+number works a door the way a key bound to its trigger in
            // `Inputs/keyboard.cfg` does in OMSI: `<trigger>` when it goes down and
            // `<trigger>_off` when it comes up. The door buttons of automatic-door buses
            // are push buttons held between the two (the MAN Lion's City A21's
            // `cockpit_tuertaster1`); never let go, the button stayed pressed and, once
            // the door release was on, the front door opened and closed for ever.
            if !pressed {
                let released: Vec<Vec<String>> =
                    if matches!(code, KeyCode::ShiftLeft | KeyCode::ShiftRight) {
                        self.input
                            .door_key_triggers
                            .drain()
                            .map(|(_, g)| g)
                            .collect()
                    } else {
                        self.input
                            .door_key_triggers
                            .remove(&code)
                            .into_iter()
                            .collect()
                    };
                if let Some(p) = self.player.as_mut() {
                    for fired in &released {
                        p.door_key_off(fired);
                    }
                }
            }
            if !pressed
                && self.input.headlight_flash_scan.is_some_and(|scan| {
                    keys::dik_code(code) == Some(scan)
                        || keys::both_code(code).is_some_and(|both| both == scan)
                })
            {
                self.release_headlight_flash();
            }
            if self.overlay_key(event_loop, code, pressed, repeat) {
                return;
            }
            let ctrl = self.input.keys.contains(&KeyCode::ControlLeft)
                || self.input.keys.contains(&KeyCode::ControlRight);
            let alt = self.input.keys.contains(&KeyCode::AltLeft)
                || self.input.keys.contains(&KeyCode::AltRight);
            let shift_now = self.input.keys.contains(&KeyCode::ShiftLeft)
                || self.input.keys.contains(&KeyCode::ShiftRight);
            // This editable action must reach the walker before its keys consume
            // S (or any key the player assigned), including bindings without modifiers.
            if pressed && !repeat && self.passenger_request_key(code, shift_now, ctrl, alt) {
                self.request_passenger_door();
                return;
            }
            // A remapped get-up key also steps out on foot, before the walker takes
            // G, Space, F1 or a movement key (and before driving-layout fallbacks).
            if pressed && !repeat && get_up_key(&self.input.game_keys, code, shift_now, ctrl, alt) {
                self.game_action("get_up");
                return;
            }
            // on foot, the walker's keys
            if self.foot_key(code, pressed, repeat, ctrl, shift_now) {
                return;
            }
            // OMSI's global actions as `Inputs/keyboard.cfg` binds them ([game]); a key our
            // driving layout uses keeps that meaning (with the OMSI layout, every binding
            // counts)
            self.dispatch_driving_key(
                Some(event_loop),
                code,
                pressed,
                repeat,
                ctrl,
                alt,
                shift_now,
            );
        }
    }

    pub(crate) fn dispatch_driving_key(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
        ctrl: bool,
        alt: bool,
        shift_now: bool,
    ) {
        if self.game_binding_key(event_loop, code, pressed, repeat, ctrl, alt, shift_now) {
            return;
        }
        if self.shortcut_key(code, pressed, repeat, ctrl, alt, shift_now) {
            return;
        }
        if self.layout_extra_key(code, pressed, repeat) {
            return;
        }
        self.drive_key(code, pressed, repeat);
    }

    /// `on_key` while the VR navigator is being placed: its keys are the only ones.
    fn vr_nav_edit_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) {
        if !pressed {
            self.input.keys.remove(&code);
        }
        if matches!(
            code,
            KeyCode::ControlLeft | KeyCode::ControlRight | KeyCode::ShiftLeft | KeyCode::ShiftRight
        ) && pressed
        {
            self.input.keys.insert(code);
        }
        if pressed && !repeat {
            match code {
                KeyCode::Escape | KeyCode::Enter => self.finish_vr_nav_edit(),
                KeyCode::KeyR => self.vr_nav_adjust("reset", 1.0),
                _ => {}
            }
        }
    }

    /// `on_key` for the mirror panels in the cab; true when the key was theirs.
    fn mirror_hud_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) -> bool {
        if self.cam.in_cab && self.menus.game_menu.is_none() && self.player.is_some() {
            let ctrl = self.input.keys.contains(&KeyCode::ControlLeft)
                || self.input.keys.contains(&KeyCode::ControlRight);
            let shift = self.input.keys.contains(&KeyCode::ShiftLeft)
                || self.input.keys.contains(&KeyCode::ShiftRight);
            let alt = self.input.keys.contains(&KeyCode::AltLeft)
                || self.input.keys.contains(&KeyCode::AltRight);
            let toggle = self.shortcut_hit("mirror_toggle", code, shift, ctrl, alt);
            let edit = self.shortcut_hit("mirror_edit", code, shift, ctrl, alt);
            if pressed && !repeat && (toggle || edit) && !self.chord_bound(code, shift, ctrl, alt) {
                if let Some(p) = self.player.as_ref() {
                    let msg = if edit {
                        self.gfx.mirror_hud.toggle_edit(p)
                    } else {
                        self.gfx.mirror_hud.toggle(p)
                    };
                    self.service_msg = Some((msg, if edit { 6.0 } else { 3.0 }));
                }
                return true;
            }
            // (in the editor the arrows aim the mirror under the cursor; see the frame)
            if matches!(
                code,
                KeyCode::ArrowLeft
                    | KeyCode::ArrowRight
                    | KeyCode::ArrowUp
                    | KeyCode::ArrowDown
                    | KeyCode::PageUp
                    | KeyCode::PageDown
                    | KeyCode::Minus
                    | KeyCode::Equal
                    | KeyCode::NumpadAdd
                    | KeyCode::NumpadSubtract
            ) && self.gfx.mirror_hud.arrow(code, pressed)
            {
                return true;
            }
            // R puts the mirror under the cursor back as the bus has it, Shift+R every mirror
            if self.gfx.mirror_hud.editing() && code == KeyCode::KeyR {
                if pressed && !repeat {
                    let size = self.hud_size();
                    let which = self.gfx.mirror_hud.cam_under(self.hud_cursor(), size);
                    let msg = match self.player.as_mut() {
                        Some(p) if shift => {
                            let n = p.vehicle.ty.def.cameras_reflexion.len();
                            p.mirror_offsets = vec![[0.0; 2]; n];
                            p.mirror_shifts = vec![[0.0; 3]; n];
                            p.mirror_fovs = vec![0.0; n];
                            p.mirrors_dirty = true;
                            "Every mirror is back as the bus has it".to_string()
                        }
                        Some(p) if which.is_some() => {
                            let i = which.unwrap_or(0);
                            if let Some(o) = p.mirror_offsets.get_mut(i) {
                                *o = [0.0; 2];
                            }
                            if let Some(s) = p.mirror_shifts.get_mut(i) {
                                *s = [0.0; 3];
                            }
                            if let Some(f) = p.mirror_fovs.get_mut(i) {
                                *f = 0.0;
                            }
                            p.mirrors_dirty = true;
                            format!(
                                "Mirror {} is back as the bus has it (Shift+R: every mirror)",
                                i + 1
                            )
                        }
                        _ => "R: put the cursor on a mirror panel (Shift+R: every mirror)"
                            .to_string(),
                    };
                    self.service_msg = Some((msg, 3.0));
                }
                return true;
            }
            if self.gfx.mirror_hud.editing()
                && matches!(
                    code,
                    KeyCode::BracketLeft
                        | KeyCode::BracketRight
                        | KeyCode::Semicolon
                        | KeyCode::Quote
                )
            {
                if pressed {
                    let size = self.hud_size();
                    self.gfx.mirror_hud.size_key(code, self.hud_cursor(), size);
                }
                return true;
            }
            if self.gfx.mirror_hud.editing()
                && matches!(
                    code,
                    KeyCode::Insert
                        | KeyCode::Delete
                        | KeyCode::Backspace
                        | KeyCode::KeyC
                        | KeyCode::Escape
                )
            {
                if pressed && !repeat {
                    let size = self.hud_size();
                    if let Some(p) = self.player.as_ref() {
                        if let Some(msg) = self.gfx.mirror_hud.key(code, p, self.hud_cursor(), size)
                        {
                            self.service_msg = Some((msg, 4.0));
                        }
                    }
                }
                return true;
            }
        }
        false
    }

    /// `on_key` while the start menu is shown (it takes every key); true when it was.
    fn start_menu_key(
        &mut self,
        event_loop: &ActiveEventLoop,
        event_key: PhysicalKey,
        pressed: bool,
    ) -> bool {
        if let (Some(m), PhysicalKey::Code(code)) = (self.menus.menu.as_mut(), event_key) {
            if pressed {
                if code == KeyCode::Escape {
                    crate::platform::exit(event_loop);
                }
                m.key(code);
                if m.start {
                    self.args.map = m
                        .maps
                        .get(m.map)
                        .map(|x| x.1.clone())
                        .unwrap_or(self.args.map.clone());
                    self.args.bus = m.vehicles.get(m.vehicle).map(|x| x.1.clone());
                    self.args.time = format!("{:02}:00", m.hour);
                    self.args.traffic = m.traffic;
                    self.args.passengers = m.passengers;
                    self.args.schedule = m.schedule;
                    self.args.day_of_year = Some(m.day);
                    if m.weather > 0 {
                        self.args.weather = m.weathers.get(m.weather).map(|w| w.1.clone());
                    }
                    if m.situation > 0 {
                        self.args.situation = m.situations.get(m.situation).map(|s| s.1.clone());
                        if let Err(e) = apply_situation(&mut self.args) {
                            log::error!("{e:#}");
                        }
                    }
                    self.menus.menu = None;
                    self.menus.hud = None;
                    self.load_world_now(event_loop);
                }
            }
            return true;
        }
        false
    }

    /// `on_key` for the LAN chat; true when the key was the chat's.
    fn lan_chat_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) -> bool {
        if let Some(l) = self.net.lan.as_mut() {
            let held = |a: KeyCode, b: KeyCode| {
                self.input.keys.contains(&a) || self.input.keys.contains(&b)
            };
            let chord = omsi_content::input::chord(
                held(KeyCode::ShiftLeft, KeyCode::ShiftRight),
                held(KeyCode::ControlLeft, KeyCode::ControlRight),
                held(KeyCode::AltLeft, KeyCode::AltRight),
            );
            let bound = if held(KeyCode::SuperLeft, KeyCode::SuperRight) {
                None
            } else {
                keys::dik_code(code).and_then(|scan| {
                    self.input
                        .game_keys
                        .iter()
                        .find(|b| {
                            b.scan_code == scan
                                && b.matches(chord)
                                && b.action.to_ascii_lowercase().starts_with("chat_")
                        })
                        .map(|b| b.action.clone())
                })
            };
            if lan::chat_key(
                l,
                &mut self.net.remotes,
                crate::app_impl::lan_tick::chat_key_of(code),
                pressed,
                repeat,
                bound.as_deref(),
            ) {
                return true;
            }
        }
        false
    }

    /// `on_key` for what lies over the driving: placing a vehicle, the game menu, the object
    /// editor, Escape, a tutorial's pages. True when the key was theirs.
    fn overlay_key(
        &mut self,
        event_loop: &ActiveEventLoop,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
    ) -> bool {
        // placing a vehicle with the mouse: its keys first (Escape takes it away)
        if self.menus.game_menu.is_none() && self.placing_key(code, pressed) {
            return true;
        }
        // the game menu: Escape opens it (and pauses, except in a LAN session, which
        // goes on for the others), and while it is open the keys are its own
        if self.menus.game_menu.is_some() {
            if pressed && !repeat {
                self.menu_key(event_loop, code);
            }
            return true;
        }
        // the object editor takes its keys first (Escape leaves it)
        if pressed && self.menus.editor.is_some() && self.editor_key(code) {
            return true;
        }
        if pressed && !repeat && code == KeyCode::Escape {
            self.open_game_menu();
            return true;
        }
        // a tutorial's pages: Enter / Page Down on, Page Up back, Ctrl+T hides them
        if pressed {
            let held = |a: KeyCode, b: KeyCode| {
                self.input.keys.contains(&a) || self.input.keys.contains(&b)
            };
            let hide = self.shortcut_hit(
                "tutorial_hide",
                code,
                held(KeyCode::ShiftLeft, KeyCode::ShiftRight),
                held(KeyCode::ControlLeft, KeyCode::ControlRight),
                held(KeyCode::AltLeft, KeyCode::AltRight),
            );
            if let Some(t) = self.menus.tutorial.as_mut() {
                match code {
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::PageDown
                        if !t.hidden && self.net.lan.is_none() =>
                    {
                        t.next();
                        return true;
                    }
                    KeyCode::PageUp if !t.hidden => {
                        t.back();
                        return true;
                    }
                    _ if hide => {
                        t.hidden = !t.hidden;
                        return true;
                    }
                    _ => {}
                }
            }
        }
        false
    }

    /// `on_key` for the [game] keys of keyboard.cfg; true when the key was used up.
    #[allow(clippy::too_many_arguments)]
    fn game_binding_key(
        &mut self,
        event_loop: Option<&ActiveEventLoop>,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
        ctrl: bool,
        alt: bool,
        shift_now: bool,
    ) -> bool {
        if pressed && !repeat {
            // (a modifier key pressed is a key of its own, not its own modifier: Shift
            // bound to gear_up in keyboard.cfg came as Shift+Shift and matched nothing,
            // #1477; OMSI fires it)
            let m = omsi_content::input::chord(
                shift_now && !matches!(code, KeyCode::ShiftLeft | KeyCode::ShiftRight),
                ctrl && !matches!(code, KeyCode::ControlLeft | KeyCode::ControlRight),
                alt && !matches!(code, KeyCode::AltLeft | KeyCode::AltRight),
            );
            let own = keys::dik_code(code).is_some_and(|s| self.input.own_keys.contains(&s));
            let ours = self.args.drive_keys != "omsi"
                && m == 0
                && !own
                && (fallback_action(code, &self.args.drive_keys).is_some()
                    || matches!(
                        code,
                        KeyCode::KeyZ
                            | KeyCode::KeyX
                            | KeyCode::KeyC
                            | KeyCode::KeyI
                            | KeyCode::KeyL
                    ));
            // plain Left/Right are OMSI's view_interiorcam_minus/plus, except when a wheel
            // steers: then the arrows glance (held, the head turns) and only Ctrl+Left/Right
            // switch the interior camera, below. (Where the arrows drive, `ours` skips this.)
            // (unless the settings ask for the cameras on them all the same, #1345)
            let plain_arrow = matches!(code, KeyCode::ArrowLeft | KeyCode::ArrowRight)
                && !ctrl
                && !self.settings.arrows_switch_cams
                && self
                    .input
                    .controllers
                    .as_ref()
                    .is_some_and(|c| c.wheel_steering());
            // (the keys that fly the camera are the camera's, unmodified: S, OMSI's
            // view_toggle_viewpoint, threw the free camera back to the driver's view,
            // and with no bus of one's own every view flies - #868; a chord such as
            // Ctrl+S, OMSI's quicksave, stays a [game] key)
            let flying = m == 0
                && flies_free_camera(code)
                && !(self.input.camera_keys_off && self.player.is_some())
                && (self.view == "free"
                    || (self.player.is_none() && self.session.on_foot.is_none()));
            // (Ctrl+Alt+arrows turn the mirror looked at: not Ctrl+arrow's gear or camera)
            let mirror_aim = ctrl
                && alt
                && matches!(
                    code,
                    KeyCode::ArrowLeft
                        | KeyCode::ArrowRight
                        | KeyCode::ArrowUp
                        | KeyCode::ArrowDown
                );
            if let Some(scan) = keys::dik_code(code).filter(|_| !ours && !flying && !mirror_aim) {
                // (a Shift, Ctrl or Alt key is also OMSI's "both sides" code: the stock file has
                // the quick menu on "Alt (both)"; a tap of one opens it, see `alt_tap`, #2392)
                // (every [game] action the key has, as all of a bus key's do: two on one key
                // did only the first, #1686)
                let actions =
                    omsi_input::actions::key_actions(self.input.game_keys.iter().filter(|b| {
                        binding_is_key(b, code, scan, m)
                            && !b.action.starts_with("vr_")
                            && !(keys::both_code(code).is_some()
                                && b.action.eq_ignore_ascii_case("open_menue"))
                            && !(plain_arrow && b.action.starts_with("view_interiorcam_"))
                    }));
                // (a key bound in [game] and in [vehicles] does both, as in Omsi.exe: the
                // parking brake put on Space, the stock view_reset_all_directions key,
                // reset the view and never reached the bus - #745)
                let vehicle_too = self
                    .player
                    .as_ref()
                    .is_some_and(|p| p.bindings.iter().any(|b| binding_is_key(b, code, scan, m)));
                log::debug!(
                    "key {code:?} (DIK {scan}, chord {m}): [game] {actions:?}, a key of the bus too: {vehicle_too}; [game] keys on it: {:?}",
                    self.input
                        .game_keys
                        .iter()
                        .filter(|b| b.scan_code == scan)
                        .collect::<Vec<_>>()
                );
                // OMSI's `exit` (Ctrl+Q, or what the player put it on): the game ends as
                // the menu's Quit ends it. It was no action here at all, so the key did
                // nothing (#817)
                if actions.iter().any(|a| a == "exit") {
                    self.finish_vr_nav_edit();
                    self.menus.game_menu = None;
                    self.finish_session();
                    if let Some(el) = event_loop {
                        crate::platform::exit(el);
                    }
                    return true;
                }
                let mut used = false;
                for a in &actions {
                    if a.eq_ignore_ascii_case("headlight_flash") {
                        self.input.headlight_flash_scan = Some(scan);
                    }
                    used |= self.game_action_pressed(a, true);
                }
                if used && !vehicle_too {
                    return true;
                }
            }
        }
        false
    }

    /// `on_key` for the built-in shortcuts (mouse steering, screenshot, pause, quicksave...);
    /// their chords now come from the Controls page, with the old ones as defaults (#930).
    fn shortcut_key(
        &mut self,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
        ctrl: bool,
        alt: bool,
        shift_now: bool,
    ) -> bool {
        if pressed && !repeat {
            macro_rules! bound {
                ($id:expr) => {
                    self.shortcut_hit($id, code, shift_now, ctrl, alt)
                };
            }
            match code {
                // OMSI's `toggel_mouse_ctrl` (O by default): steering and pedals with the mouse
                _ if bound!("mouse_steering")
                    && self.input.key_left_free(code, "toggel_mouse_ctrl") =>
                {
                    self.game_action("toggel_mouse_ctrl");
                    return true;
                }
                // (J is free in OMSI 2's keyboard.cfg)
                _ if bound!("change_switch")
                    && self.player.as_ref().is_some_and(|p| p.rail_bound)
                    && self.input.key_left_free(code, "change_switch") =>
                {
                    self.game_action("change_switch");
                    return true;
                }
                // (a manual gearbox's Ctrl+Up / Ctrl+Down are the [game] keys `gear_up` and
                // `gear_down` now, which can be moved: see `with_game_defaults`, #907)
                // the interior cameras: Ctrl+Left/Right by default (the arrows drive) - unless
                // the player gave that combination to something else (#907)
                _ if (bound!("camera_prev") || bound!("camera_next"))
                    && !self.chord_bound(code, shift_now, ctrl, alt) =>
                {
                    self.game_action(if bound!("camera_prev") {
                        "view_interiorcam_minus"
                    } else {
                        "view_interiorcam_plus"
                    });
                    return true;
                }
                // OMSI's `screenshot` (Ctrl+Shift+P: 25 / 6), and F12 as most games have it
                _ if bound!("screenshot") => {
                    self.take_screenshot();
                    return true;
                }
                // the photo mode: Ctrl+F12 by default
                _ if bound!("photo") => {
                    self.enter_photo();
                    return true;
                }
                // F12 alone only where the bus has no key of its own on it: in OMSI's
                // keyboard.cfg it is the pram/wheelchair button, which it took away
                _ if bound!("screenshot_alt")
                    && keys::dik_code(code).map_or(true, |scan| {
                        !self.player.as_ref().is_some_and(|p| {
                            p.bindings.iter().any(|b| {
                                b.scan_code == scan
                                    && b.chord() == 0
                                    && p.vehicle.ty.program.trigger(&b.action).is_some()
                            })
                        })
                    }) =>
                {
                    self.take_screenshot();
                    return true;
                }
                // the duty's next stop given up (#1015), as the game menu's line ("H" for
                // Haltestelle: Ctrl+Shift+N is the VR navigator's)
                _ if bound!("skip_stop")
                    && self.session.duty.is_some()
                    && !self.chord_bound(code, shift_now, ctrl, alt) =>
                {
                    self.skip_next_stop();
                    return true;
                }
                // Ctrl+R by default, not Ctrl+R's pair (OMSI's change_give)
                _ if bound!("trolley")
                    && self
                        .player
                        .as_ref()
                        .is_some_and(|p| p.vehicle.trolley.is_some())
                    && !self.chord_bound(code, shift_now, ctrl, alt) =>
                {
                    let msg = self
                        .player
                        .as_mut()
                        .map_or("", |p| p.vehicle.trolley_toggle());
                    self.service_msg = Some((msg.into(), 2.5));
                    return true;
                }
                // the object editor (`crate::editor`)
                _ if bound!("editor") && !self.chord_bound(code, shift_now, ctrl, alt) => {
                    self.toggle_editor();
                    return true;
                }
                // OMSI's `sim_pause`: fallback P only when keyboard.cfg has no `sim_pause` entry
                _ if bound!("pause")
                    && omsi_input::actions::is_pause_fallback(
                        &self.input.game_keys,
                        code,
                        &self.input.own_keys,
                    ) =>
                {
                    self.toggle_pause();
                    return true;
                }
                // our own second quick save key, beside OMSI's `quicksave` (Ctrl+S in
                // keyboard.cfg)
                _ if bound!("quicksave") => {
                    self.quick_save();
                    return true;
                }
                // cruise control (#3976) on its shortcut (Num0 by default), unless the player
                // gave the action its own key in keyboard.cfg's [game] (#4344) or the game's
                // keys or this bus use the same key
                _ if bound!("cruise")
                    && self.player.is_some()
                    && !self.chord_bound(code, shift_now, ctrl, alt)
                    && !self.input.game_keys.iter().any(|b| {
                        b.action.eq_ignore_ascii_case("cruise_control") && b.scan_code != 0
                    }) =>
                {
                    self.game_action("cruise_control");
                    return true;
                }
                // the flashlight (F alone is the bus's high beam by default)
                _ if bound!("flashlight") && !self.chord_bound(code, shift_now, ctrl, alt) => {
                    self.toggle_flashlight();
                    return true;
                }
                // OMSI's `view_toggle_informationdisplay` (Shift+Y: 21 / 2)
                _ if bound!("info_bar") => {
                    self.set_info_bar(!self.menus.info_bar);
                    return true;
                }
                // OMSI's `view_set_schedule` (Insert: 210 / 1, the key's state every frame),
                // only where keyboard.cfg has no entry for it on this key: an entry is the
                // player's binding, handled above (the window and the bus's timetable camera),
                // and one with scan code 0 is unbound - Insert opened the timetable all the
                // same (#1245). On a key of its own the window alone, the camera stays (#3115).
                _ if bound!("timetable") && !self.schedule_key(code, shift_now, ctrl, alt) => {
                    self.menus.timetable = !self.menus.timetable;
                    return true;
                }
                // (#3115) the bus's timetable camera alone, the window as it is
                _ if bound!("timetable_camera") => {
                    if !self.special_camera(true) {
                        self.service_msg = Some((
                            omsi_ui::tr("This bus has no timetable camera").into_owned(),
                            3.0,
                        ));
                    }
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// `on_key` for the extra keys of the ready-made layouts and the camera / debug F-keys;
    /// true when the key was used up.
    fn layout_extra_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) -> bool {
        let held =
            |a: KeyCode, b: KeyCode| self.input.keys.contains(&a) || self.input.keys.contains(&b);
        let shift = held(KeyCode::ShiftLeft, KeyCode::ShiftRight);
        let ctrl = held(KeyCode::ControlLeft, KeyCode::ControlRight);
        let alt = held(KeyCode::AltLeft, KeyCode::AltRight);
        // The defaults of the ready-made layouts stay as they were; a shortcut the player
        // has set on the Controls page works in every layout and with its own modifiers.
        let extras = self.args.drive_keys != "omsi"
            && !keys::dik_code(code).is_some_and(|s| self.input.own_keys.contains(&s))
            && !shift
            && !ctrl
            && !alt;
        if pressed && !repeat {
            macro_rules! bound {
                ($id:expr) => {
                    self.shortcut_hit($id, code, shift, ctrl, alt)
                };
            }
            macro_rules! free {
                () => {
                    !self.chord_bound(code, shift, ctrl, alt)
                };
            }
            // Z / X / C by default: indicator left / hazard / right, where the hand rests
            // (OMSI's own layout wants Shift and the numpad for them). Each is a
            // toggle: pressing the same key again turns it back off, tracked in
            // `blinker_key_state` since the scripts expose separate "set"/"off"
            // triggers for left/right rather than a toggle (hazard already has a
            // dedicated toggle trigger, `blinker_warn_toggle`).
            if self.view != "free" {
                for (id, want) in [
                    ("indicator_left", 1u8),
                    ("indicator_hazard", 3u8),
                    ("indicator_right", 2u8),
                ] {
                    if bound!(id) && (extras || self.settings.shortcuts.changed(id)) {
                        self.blinker(want);
                        break;
                    }
                }
            }
            // Shift + 1..9 by default: open or close that physical door, front to back
            // (see `door_trigger_groups`); plain digits are left alone (some buses put
            // gears or numbered presets on them, `kw_s_1`/`automatic_1`).
            if self.view != "free"
                && free!()
                && !keys::dik_code(code).is_some_and(|s| self.input.own_shift.contains(&s))
            {
                for n in 1..=9 {
                    let id = format!("door_{n}");
                    if bound!(&id) {
                        if let Some(p) = self.player.as_mut() {
                            let fire = p.door_key(n);
                            if !fire.is_empty() {
                                self.input.door_key_triggers.insert(code, fire);
                            }
                        }
                        break;
                    }
                }
            }
            // (#3719) a coin or note by its value, in the map's money
            let change = (omsi_input::shortcuts::SHORTCUTS.iter())
                .filter(|s| s.id.starts_with("give_change_"))
                .find(|s| bound!(s.id))
                .and_then(|s| omsi_input::shortcuts::change_value(s.id));
            let (cabin, wave) = (bound!("cabin_temperature"), bound!("wave"));
            self.shortcut_services(change, cabin, wave, bound!("replay"));
            // I by default: every saloon light circuit of the bus at once (OMSI has a
            // key for each: 7, 8, 9 - see Player::toggle_saloon_lights).
            if self.view != "free"
                && bound!("saloon_lights")
                && (extras || self.settings.shortcuts.changed("saloon_lights"))
            {
                if let Some(p) = self.player.as_mut() {
                    let msg = p.toggle_saloon_lights();
                    self.service_msg = Some((msg, 3.0));
                }
            }
            // (F1-F4 where keyboard.cfg has no view keys; a key the player gave to
            // something else, or a view key moved elsewhere, leaves them alone, #701)
            match code {
                _ if bound!("view_driver") && self.input.key_left_free(code, "view_set_driver") => {
                    self.view = "driver".into()
                }
                _ if bound!("view_passenger")
                    && self.input.key_left_free(code, "view_set_passenger") =>
                {
                    self.view = "pax".into()
                }
                _ if bound!("view_outside")
                    && self.input.key_left_free(code, "view_set_outside") =>
                {
                    self.game_action("view_set_outside");
                }
                _ if bound!("view_cinematic") && free!() => drop(self.game_action("view_cinema")),
                _ if bound!("view_free") && self.input.key_left_free(code, "view_set_map") => {
                    // the free camera starts where the current view is looking
                    self.view = "free".into();
                    self.cam.ego = false;
                }
                _ if bound!("service") && free!() => {
                    // Shift+U: toggle a bus's service state by itself (start a shut
                    // bus, shut down a running one), and set its IBIS to the current
                    // duty as the driver would do while putting it into service.
                    if let Some(p) = self.player.as_mut() {
                        let mut msg = p.start_up();
                        if let Some(d) = self.session.duty.as_ref() {
                            let (trip, stop) = d.trip_for_ibis();
                            p.set_duty_destination(trip, stop);
                            // (a plugin leaves the IBIS to the driver: said, so that an
                            // empty IBIS does not look broken)
                            if !p.ibis_auto() && p.putting_into_service() {
                                msg = "Putting the vehicle into service ... A plugin leaves the IBIS for you to type.".to_string();
                            }
                        }
                        self.service_msg = Some((msg, 6.0));
                    }
                }

                _ if bound!("pantograph") && free!() => {
                    // Shift+P: a rail vehicle's pantograph up or down (the key a tram
                    // whose pantograph is a bus script's "door" has no other key for)
                    if let Some(p) = self.player.as_mut() {
                        let msg = match p.vehicle.toggle_pantograph() {
                            Some(true) => "Raising the pantograph ...",
                            Some(false) => "Lowering the pantograph ...",
                            None => "This vehicle has no pantograph switch",
                        };
                        self.service_msg = Some((omsi_ui::i18n::tr(msg).into_owned(), 4.0));
                    }
                }
                _ if bound!("radio_next") && free!() => {
                    // Shift+R: the next internet radio station (see radio.rs)
                    let msg = self.sound.radio.next_station();
                    self.service_msg = Some((msg, 4.0));
                }
                _ if bound!("map") && free!() => {
                    // Shift+M: the city map (M alone is the starter)
                    if let Some(n) = self.menus.navigator.as_mut() {
                        n.toggle_map();
                    }
                }
                _ if bound!("navigator_cycle") && free!() => {
                    // Shift+N: navigator → navigator with the schedule → off (N alone is
                    // the gearbox's neutral)
                    if self.cycle_navigator() {
                        return true;
                    }
                }
                _ if bound!("where_am_i") => {
                    // (Ctrl+F11; F11 alone is OMSI's pedestrian view)
                    // where am I: so a place that looks wrong can be named
                    if let Some(cam) = self.camera.as_ref() {
                        let ts = omsi_map::tile_size();
                        let (tx, ty) = (
                            (cam.position.x / ts).floor() as i32,
                            (cam.position.y / ts).floor() as i32,
                        );
                        let line = format!(
                            "Position {:.0}, {:.0}, {:.1}   tile {tx}_{ty}   heading {:.0} deg",
                            cam.position.x, cam.position.y, cam.position.z, cam.yaw
                        );
                        log::info!(
                            "{line}  (--cam {:.0},{:.0},{:.0},{:.0},{:.0})",
                            cam.position.x,
                            cam.position.y,
                            cam.position.z,
                            cam.yaw,
                            cam.pitch
                        );
                        self.service_msg = Some((line, 12.0));
                    }
                }
                _ if bound!("career_summary") => {
                    // write the run into the driver's personnel file
                    let line = self.session.career.summary();
                    if self.session.career.path.is_some() {
                        if let Err(e) = self.session.career.save() {
                            log::warn!("writing the personnel file: {e}");
                        }
                    } else {
                        log::info!("this run: {line}");
                    }
                    self.service_msg = Some((line, 8.0));
                }
                // F5-F8 are the destination sign and roller blind keys of OMSI's
                // keyboard.cfg (bus_linie_minus/plus, bus_ziel_minus/plus,
                // bus_rollband_setL1..T): they go to the bus below and nowhere else. The
                // depot services are in the game menu (Esc), as in OMSI's menu.
                _ => {}
            }
        }
        false
    }

    /// `on_key` for the driving keys and the vehicle's own keys of keyboard.cfg.
    fn drive_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) {
        // the arrow keys drive when a bus is being driven (the free camera keeps them)
        // (a key the player bound to something else is theirs, not the preset's)
        let own = keys::dik_code(code).is_some_and(|s| self.input.own_keys.contains(&s));
        let wheel = self
            .input
            .controllers
            .as_ref()
            .is_some_and(|c| c.wheel_steering());
        let wasd = if own {
            "omsi"
        } else if wheel {
            // (with a wheel steering, the arrow keys are OMSI's: they look around)
            match self.args.drive_keys.as_str() {
                "arrows" | "omsi" => "omsi",
                _ => "wasd",
            }
        } else {
            self.args.drive_keys.as_str()
        };
        let shift_held = self.input.keys.contains(&KeyCode::ShiftLeft)
            || self.input.keys.contains(&KeyCode::ShiftRight);
        if let Some(p) = self.player.as_mut() {
            let ctrl_alt_held = (self.input.keys.contains(&KeyCode::ControlLeft)
                || self.input.keys.contains(&KeyCode::ControlRight))
                && (self.input.keys.contains(&KeyCode::AltLeft)
                    || self.input.keys.contains(&KeyCode::AltRight));
            // (in the free view too while its keys are handed to the bus, #1779)
            let bus_keys = self.view != "free" || self.input.camera_keys_off;
            if bus_keys && !repeat && !shift_held && !(ctrl_alt_held && pressed) {
                if let Some(a) = fallback_action(code, wasd) {
                    p.engine_key(a, pressed);
                }
            } else if !pressed {
                // a driving key let go always lets go: released while Shift was held (or
                // in the free view) it stayed "pressed", and the wheel went on turning to
                // full lock until that key was pressed again (#1040, #1050, #1053)
                if let Some(a) = fallback_action(code, wasd) {
                    p.engine_key(a, false);
                }
            }
        }
        // A driving key held with shift is the vehicle key it covers: Shift+W is
        // OMSI's wiper key, Shift+D selects the automatic's D, Shift+S the
        // viewpoint - otherwise a bus driven with WASD could never be put in gear.
        let shift = self.input.keys.contains(&KeyCode::ShiftLeft)
            || self.input.keys.contains(&KeyCode::ShiftRight);
        let covers_vehicle_key = fallback_action(code, wasd).is_some()
            && (self.view != "free" || self.input.camera_keys_off);
        let driving_key = covers_vehicle_key && !shift;
        // (the keys that fly the free camera are the camera's: W switched the wipers on
        // while flying)
        let fly_key = self.view == "free" && flies_free_camera(code) && !self.input.camera_keys_off;
        if let (Some(p), Some(scan)) = (
            self.player.as_mut(),
            keys::dik_code(code).filter(|_| !driving_key && !fly_key),
        ) {
            if !repeat {
                let m = if covers_vehicle_key {
                    0
                } else {
                    // (a modifier key is a key of its own here, not its own modifier, #1477)
                    omsi_content::input::chord(
                        shift && !matches!(code, KeyCode::ShiftLeft | KeyCode::ShiftRight),
                        (self.input.keys.contains(&KeyCode::ControlLeft)
                            || self.input.keys.contains(&KeyCode::ControlRight))
                            && !matches!(code, KeyCode::ControlLeft | KeyCode::ControlRight),
                        (self.input.keys.contains(&KeyCode::AltLeft)
                            || self.input.keys.contains(&KeyCode::AltRight))
                            && !matches!(code, KeyCode::AltLeft | KeyCode::AltRight),
                    )
                };
                // (a Shift, Ctrl or Alt key: also OMSI's code for both sides, and a binding of
                // one written with its own modifier bit counts, #2003)
                let ob = keys::own_modifier_bit(code);
                for sc in std::iter::once(scan).chain(keys::both_code(code)) {
                    let plain =
                        ob == 0 || p.bindings.iter().any(|b| b.scan_code == sc && b.matches(m));
                    p.key(sc, if plain { m } else { m | ob }, pressed);
                }
            }
        }
    }

    /// A side button of the mouse (`keys::MOUSE_4` / `MOUSE_5`) pressed or let go: what
    /// keyboard.cfg binds to it, in [game] and for the bus, as a key's (#2281). Not while a
    /// menu or the photo mode has the mouse.
    pub(crate) fn mouse_side_button(&mut self, scan: i32, pressed: bool) {
        let held =
            |a: KeyCode, b: KeyCode| self.input.keys.contains(&a) || self.input.keys.contains(&b);
        let m = omsi_content::input::chord(
            held(KeyCode::ShiftLeft, KeyCode::ShiftRight),
            held(KeyCode::ControlLeft, KeyCode::ControlRight),
            held(KeyCode::AltLeft, KeyCode::AltRight),
        );
        // (a key being set in the game's controls list takes the button)
        if self.menus.key_capture.is_some() {
            if pressed {
                self.apply_key_capture(Some(scan), m);
            }
            return;
        }
        if self.menus.game_menu.is_some() || self.menus.chooser.is_some() || self.photo_on() {
            return;
        }
        log::debug!(
            "mouse button {scan} {}",
            if pressed { "down" } else { "up" }
        );
        if pressed {
            let actions = omsi_input::actions::key_actions(
                self.input
                    .game_keys
                    .iter()
                    .filter(|b| b.scan_code == scan && b.matches(m)),
            );
            for a in &actions {
                if a.eq_ignore_ascii_case("headlight_flash") {
                    self.input.headlight_flash_scan = Some(scan);
                }
                self.game_action_pressed(a, true);
            }
        } else if self.input.headlight_flash_scan == Some(scan) {
            self.release_headlight_flash();
        }
        if let Some(p) = self.player.as_mut() {
            p.key(scan, m, pressed);
        }
    }

    /// A key of the input script by name: a letter, a digit, F1..F12, or one of the named keys.
    pub(crate) fn script_key(name: &str) -> Option<KeyCode> {
        use KeyCode::*;
        pub(crate) const LETTERS: [KeyCode; 26] = [
            KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN,
            KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
        ];
        pub(crate) const DIGITS: [KeyCode; 10] = [
            Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        ];
        pub(crate) const FKEYS: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
        let b = name.as_bytes();
        if b.len() == 1 && b[0].is_ascii_alphabetic() {
            return Some(LETTERS[(b[0].to_ascii_uppercase() - b'A') as usize]);
        }
        if b.len() == 1 && b[0].is_ascii_digit() {
            return Some(DIGITS[(b[0] - b'0') as usize]);
        }
        if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<usize>().ok()) {
            return FKEYS.get(n.wrapping_sub(1)).copied();
        }
        Some(match name {
            "Shift" => ShiftLeft,
            "Ctrl" => ControlLeft,
            "Alt" => AltLeft,
            "." => Period,
            "," => Comma,
            "Up" => ArrowUp,
            "Down" => ArrowDown,
            "Left" => ArrowLeft,
            "Right" => ArrowRight,
            "Enter" => Enter,
            "Escape" => Escape,
            "Backspace" => Backspace,
            "Space" => Space,
            "PageUp" => PageUp,
            "PageDown" => PageDown,
            "Insert" => Insert,
            "Home" => Home,
            "End" => End,
            "Delete" => Delete,
            "[" => BracketLeft,
            "]" => BracketRight,
            "Num+" => NumpadAdd,
            "Num-" => NumpadSubtract,
            "RShift" => ShiftRight,
            "RCtrl" => ControlRight,
            "RAlt" => AltRight,
            _ => return None,
        })
    }

    /// `OMSI_INPUT`: scripted window input, so the very same handlers the mouse and keyboard
    /// reach can be driven from the command line and checked without a hand on the mouse:
    /// `t=3 move 1045,826; t=3.2 press; t=3.5 drag 0,-80; t=4 release; t=4.5 log bremse_feststell;
    /// t=5 key F3` - coordinates in logical pixels, `drag` relative, `key` a winit key name;
    /// also `look yaw,pitch` (turn the head to), `turn dx,dy` (turn the view by degrees, as a
    /// right-button drag does, the free and outside cameras too), `set name=value` (a script
    /// variable), `trigger name`, `log name` (with what the HUD says about the cursor),
    /// `dumptex <folder>` (the display pictures), `shot <file>` (the window's picture as a
    /// PNG), `notify <id> <seconds> <kind> <text>` (a notification card) and `type <text>` (into the LAN chat line that `key V` opened; `key Enter`
    /// sends it).
    pub(crate) fn run_input_script(&mut self, event_loop: &ActiveEventLoop) {
        if self.perf.input_script.is_empty() {
            return;
        }
        let t = self.started.elapsed().as_secs_f32();
        let scale = self
            .window
            .as_ref()
            .map(|w| w.scale_factor() as f32)
            .unwrap_or(1.0);
        while let Some((at, cmd)) = self.perf.input_script.first().cloned() {
            if t < at {
                break;
            }
            self.perf.input_script.remove(0);
            let mut parts = cmd.split_whitespace();
            let verb = parts.next().unwrap_or("");
            let arg = parts.next().unwrap_or("");
            let xy = || -> (f32, f32) {
                let mut it = arg.split(',').filter_map(|v| v.trim().parse::<f32>().ok());
                (it.next().unwrap_or(0.0), it.next().unwrap_or(0.0))
            };
            log::info!("input script t={t:.1}: {cmd}");
            match verb {
                "move" => {
                    let (x, y) = xy();
                    self.on_cursor(x * scale, y * scale);
                }
                // `cruise <km/h>`: the bus driven at that speed along its heading until it
                // crashes (no engine, air or brakes needed: a collision test)
                "cruise" => {
                    let kmh: f32 = arg.parse().unwrap_or(0.0);
                    self.input.cruise = self
                        .player
                        .as_ref()
                        .filter(|_| kmh != 0.0)
                        .map(|p| (kmh / 3.6, p.vehicle.crashes));
                }
                // `behind [m]`: the bus put that far (25 m) behind the nearest moving AI car
                // within 400 m, on its heading; negative: ahead of it, facing it (a collision
                // test, with `cruise`)
                "behind" => {
                    let back: f64 = arg.parse().unwrap_or(25.0);
                    let near = self.player.as_ref().map(|p| p.vehicle.position);
                    let car = near.zip(self.session.traffic.as_ref()).and_then(|(at, t)| {
                        t.boxes(at, 400.0)
                            .into_iter()
                            .filter(|o| o.mass > 0.0 && o.velocity.length() > 3.0)
                            .min_by(|a, b| {
                                (a.center - at.truncate())
                                    .length()
                                    .total_cmp(&(b.center - at.truncate()).length())
                            })
                    });
                    match car {
                        Some(o) => {
                            // (negative: that far ahead of it, facing it - head on)
                            let dir = o.velocity.normalize();
                            let at = o.center - dir * back;
                            let face = if back < 0.0 { -dir } else { dir };
                            let heading = face.x.atan2(face.y).to_degrees().rem_euclid(360.0);
                            log::info!(
                                "input script: behind the car at ({:.1}, {:.1}) going {:.1} km/h, heading {heading:.1}",
                                o.center.x,
                                o.center.y,
                                o.velocity.length() * 3.6
                            );
                            crate::admin::teleport(
                                self,
                                glam::DVec3::new(at.x, at.y, (o.z0 + 0.0).max(0.0)),
                                heading,
                            );
                        }
                        None => log::info!("input script: behind - no moving AI car within 400 m"),
                    }
                }
                // `photo`: into the photo mode (OMSI_PHOTO sets it up)
                "photo" => self.enter_photo(),
                // `weather`: the next weather, as the admin menu's "Next weather"
                "weather" => self.next_weather(),
                // `rawmouse dx[,dy]`: the mouse moved by (dx, dy) logical pixels as a locked
                // cursor's raw movement (past the window's edges too, as mouse steering
                // takes it)
                "rawmouse" => {
                    let (dx, dy) = xy();
                    self.steer_by(dx * scale, dy * scale);
                }
                "drag" => {
                    let (dx, dy) = xy();
                    let (x, y) = self.input.cursor;
                    self.on_cursor(x + dx * scale, y + dy * scale);
                }
                // `look yaw,pitch`: turn the head, as a right-drag does
                // `touch down|move|up x,y[,id]`: a finger (logical pixels), as the phone's
                // screen gives it to the on-screen controls (OMSI_TOUCH=1 shows them)
                "touch" => {
                    let rest = parts.next().unwrap_or("");
                    let mut it = rest.split(',').filter_map(|v| v.trim().parse::<f32>().ok());
                    let (x, y) = (it.next().unwrap_or(0.0), it.next().unwrap_or(0.0));
                    let id = it.next().unwrap_or(0.0) as u64;
                    self.script_touch(event_loop, arg, x * scale, y * scale, id);
                }
                "look" => self.cam.look = xy(),
                // `orbit <m>`: how far the outside camera stands off, as the mouse wheel sets it
                "orbit" => self.cam.orbit = xy().0.clamp(ORBIT_MIN, ORBIT_MAX),
                // `set name=value`: put a script variable somewhere (a switch half way)
                "set" => {
                    if let (Some((k, v)), Some(p)) = (arg.split_once('='), self.player.as_mut()) {
                        let ok = p.vehicle.set_var(k.trim(), v.trim().parse().unwrap_or(0.0));
                        log::info!("input script: set {k} -> {ok}");
                    }
                }
                "trigger" => {
                    if let Some(p) = self.player.as_mut() {
                        let ok = p.vehicle.trigger(arg);
                        log::info!("input script: trigger {arg} -> {ok}");
                    }
                }
                // `wheel <notches>`: the mouse wheel, where the placing and the menu take it
                "wheel" => {
                    let n = xy().0;
                    if self.menus.editor.is_some() && self.menus.game_menu.is_none() {
                        self.editor_wheel(n);
                    } else if self.menus.placing.is_some() && self.menus.game_menu.is_none() {
                        self.placing_wheel(n);
                    } else if self.menus.game_menu.is_some() {
                        self.menu_wheel(n);
                    } else {
                        self.wheel(n);
                    }
                    log::info!(
                        "input script: wheel {n}: menu line {:?}, chooser {:?}, placing heading {:?}",
                        self.menus.game_menu,
                        self.menus.chooser,
                        self.menus.placing.as_ref().map(|p| p.heading)
                    );
                }
                // `click`: a left click where the cursor is, through the window's own path;
                // `click down` / `click up` only press or let go (a drag in between)
                "click" => {
                    let (press, release) = (arg != "up", arg != "down");
                    if self.game_panels_mouse() {
                        // (on the game's panels as the window's button)
                        if press {
                            self.game_panel_click(true);
                        }
                        if release {
                            self.game_panel_click(false);
                        }
                    } else if self.menus.placing.is_some() && self.menus.game_menu.is_none() {
                        self.placing_click();
                    } else if self.menus.game_menu.is_some()
                        || self.shell_takes_mouse()
                        || (self.devtools.is_some() && self.shell.over_ui)
                    {
                        // (on the menu as the window's button: its lines, its arrows)
                        if press {
                            self.left_button(event_loop, true);
                        }
                        if release {
                            self.left_button(event_loop, false);
                        }
                    } else {
                        if press {
                            self.on_left(true);
                        }
                        if release {
                            self.on_left(false);
                        }
                    }
                    log::info!(
                        "input script: click: placing {:?}, placed at {:?}",
                        self.menus.placing.as_ref().map(|p| (p.at, p.blocked)),
                        self.session
                            .placed
                            .last()
                            .map(|q| (q.vehicle.position, q.vehicle.heading))
                    );
                }
                // `both down|up`: both mouse buttons held (OMSI's mouse zoom) or let go
                "both" => {
                    if arg == "down" {
                        self.input.buttons_held = (true, true);
                        let started = self.start_both_drag();
                        log::info!("input script: both buttons: zoom drag {started}");
                    } else {
                        self.input.buttons_held = (false, false);
                        self.input.both_drag = None;
                        log::info!(
                            "input script: both buttons up: zoom {:?}, orbit {:.1}",
                            self.cam.view_zoom.get(&self.view),
                            self.cam.orbit
                        );
                    }
                }
                // `right down|up`: the right mouse button, through the window's own path
                "right" => {
                    self.on_right(arg == "down");
                    log::info!(
                        "input script: right button {arg}: zoom drag {}, look {}, zoom {:?}, orbit {:.1}",
                        self.input.both_drag.is_some(),
                        self.input.mouse_look,
                        self.cam.view_zoom.get(&self.view),
                        self.cam.orbit
                    );
                }
                "press" => {
                    self.input.buttons_held.0 = true;
                    self.on_left(true);
                }
                "release" => {
                    self.input.buttons_held.0 = false;
                    self.on_left(false);
                }
                // `type <text>`: characters into the open LAN chat line (after `key V`)
                "type" => {
                    let text = cmd.split_once(' ').map(|x| x.1).unwrap_or("");
                    if lan::chat_open(&self.net.remotes) {
                        lan::chat_type(&mut self.net.remotes, text);
                    } else {
                        log::warn!("input script: the chat line is not open");
                    }
                }
                // `turn dx,dy`: turn the view by degrees, as a right-button drag does
                "turn" => {
                    let (dx, dy) = xy();
                    self.look_by(dx, dy);
                }
                // `focus 0|1`, `minimize`, `restore`: the window losing and getting back the
                // keyboard and the mouse, as the window's own events do it
                "focus" if arg == "0" => self.input_lost(),
                "focus" => self.input_back(),
                "minimize" => {
                    self.gfx.window_hidden = true;
                    self.input_lost();
                }
                "restore" => {
                    self.gfx.window_hidden = false;
                    self.input_back();
                }
                // `mouse4 down|up`, `mouse5 down|up`: the mouse's side buttons
                "mouse4" | "mouse5" => {
                    let scan = if verb == "mouse4" {
                        keys::MOUSE_4
                    } else {
                        keys::MOUSE_5
                    };
                    self.mouse_side_button(scan, arg == "down");
                }
                "key" | "keydown" | "keyup" => {
                    let Some(code) = Self::script_key(arg) else {
                        log::warn!("input script: unknown key {arg}");
                        continue;
                    };
                    if verb != "keyup" {
                        self.on_key(event_loop, code, true, false);
                    }
                    if verb != "keydown" {
                        self.on_key(event_loop, code, false, false);
                    }
                }
                // `log pose`: where the bus and the camera are, and whether the bus has ground
                "log" if arg == "clock" => {
                    let t = self.clock.time;
                    log::info!(
                        "input script: clock {:02}:{:02}:{:02} (day {}, sync {})",
                        (t / 3600.0) as u32,
                        (t / 60.0) as u32 % 60,
                        t as u32 % 60,
                        self.clock.day_of_year,
                        self.real_time_locked()
                    );
                }
                "log" if arg == "pose" => {
                    let bus = self.player.as_ref().map(|p| {
                        (
                            p.vehicle.position,
                            p.vehicle
                                .ground
                                .as_ref()
                                .and_then(|g| g(p.vehicle.position.x, p.vehicle.position.y)),
                        )
                    });
                    let tiles = self
                        .world
                        .as_ref()
                        .map(|w| w.loaded_tiles().len())
                        .unwrap_or(0);
                    log::info!(
                        "input script: bus at {:?} (ground {:?}), camera at {:?}, {tiles} tiles loaded",
                        bus.map(|b| b.0),
                        bus.and_then(|b| b.1),
                        self.camera.as_ref().map(|c| c.position)
                    );
                    // the camera in the bus's own frame (x right, y forward, z up)
                    if let (Some(p), Some(c)) = (self.player.as_ref(), self.camera.as_ref()) {
                        let d = c.position - p.vehicle.position;
                        let h = p.vehicle.heading.to_radians();
                        let (fwd, right) = (
                            glam::DVec2::new(h.sin(), h.cos()),
                            glam::DVec2::new(h.cos(), -h.sin()),
                        );
                        log::info!(
                            "input script: view {} camera in the bus ({:.2}, {:.2}, {:.2}), on foot {:?}",
                            self.view,
                            d.truncate().dot(right),
                            d.truncate().dot(fwd),
                            d.z,
                            self.session.on_foot.as_ref().map(|f| f.pos)
                        );
                    }
                }
                // `log mouse`: the mouse steering's state
                "log" if arg == "mouse" => {
                    log::info!(
                        "input script: mouse steering {} look {} menu {:?} paused {} focused {} steer {:.3} at {:?} pedals {:.3},{:.3} held {:?}",
                        self.input.mouse_drive,
                        self.input.mouse_look,
                        self.menus.game_menu,
                        self.paused,
                        self.input.window_focused,
                        self.input.mouse_steer.0,
                        self.input.mouse_grab.at,
                        self.input.mouse_pedals.0,
                        self.input.mouse_pedals.1,
                        self.input.mouse_grab.mode
                    );
                }
                "log" => {
                    let v = self
                        .player
                        .as_ref()
                        .map(|p| (p.vehicle.var(arg), p.vehicle.str_var(arg)));
                    let names = describe::names(&self.args.root, &self.settings.language);
                    let shown = self
                        .menus
                        .hover
                        .as_deref()
                        .map(|h| names.control(h))
                        .or_else(|| self.menus.hover_part.as_deref().map(|p| names.part(p)));
                    log::info!(
                        "input script: {arg} = {:?}  hover {:?} / {:?} shown as {:?}",
                        v,
                        self.menus.hover,
                        self.menus.hover_part,
                        shown
                    );
                }
                // `menu <what>`: a line of the game menu by its id (`menu remove`, `menu switch`),
                // `menu pick:<n>`: line n of the list open
                "menu" => {
                    if let Some(n) = arg
                        .strip_prefix("pick:")
                        .and_then(|n| n.parse::<usize>().ok())
                    {
                        self.chooser_pick(n);
                    } else {
                        if self.menus.game_menu.is_none() {
                            self.open_game_menu();
                        }
                        // (a line of the vehicle or world pages is done directly)
                        match self.game_menu_items().iter().position(|m| m.0 == arg) {
                            Some(k) => self.menu_choose(event_loop, k),
                            None => {
                                if !self.page_action(arg) {
                                    log::warn!("input script: no menu line {arg}");
                                }
                            }
                        }
                    }
                    let riders = self.session.humans.as_ref().map(|h| {
                        (
                            h.people_in(crate::humans::BusId::Player),
                            self.session
                                .placed
                                .iter()
                                .map(|q| {
                                    h.people_in(crate::humans::BusId::Ai(
                                        crate::humans::placed_bus_id(q.uid),
                                    ))
                                })
                                .collect::<Vec<_>>(),
                        )
                    });
                    log::info!(
                        "input script: menu {arg}: player {:?}, on foot {:?}, placed {}, people in the bus / the placed ones {:?}",
                        self.player.as_ref().map(|p| p.vehicle.position),
                        self.session.on_foot.as_ref().map(|f| f.pos),
                        self.session.placed.len(),
                        riders
                    );
                }
                // `devtools <command>`: the developer tools (see `App::devtools_command`)
                "devtools" => {
                    self.devtools_command(cmd.split_once(' ').map(|x| x.1.trim()).unwrap_or(""))
                }
                // `shot <file>`: the window's own view into a PNG, drawn from the scene the
                // window is showing (the only way to see what the window path renders)
                "shot" => {
                    // (a phone's relative path, as OMSI_PROFILE_JSON's: in the content folder)
                    let file = match std::env::var_os("OMSI_CONTENT") {
                        Some(c) if crate::platform::MOBILE => std::path::Path::new(&c).join(arg),
                        _ => PathBuf::from(arg),
                    };
                    self.perf.shot = Some((file, true))
                }
                // `notify <id> <seconds> <kind> <text>`: a notification, as the server's
                // `notify` sends one (to look at the cards)
                "notify" => match cmd
                    .split_once(' ')
                    .and_then(|(_, rest)| crate::ui::Notice::parse(rest))
                {
                    Some((_, n)) => crate::ui::push_notice(&mut self.menus.notices, n),
                    None => log::warn!(
                        "input script: notify <id> <seconds> <info|warn|alert|action|success> <text>"
                    ),
                },
                // `dumptex <folder>`: the player's display pictures as the window has them
                "dumptex" => {
                    if let Some(p) = self.player.as_ref() {
                        dump_display_textures(&p.vehicle, Path::new(arg));
                    }
                }
                _ => log::warn!("input script: unknown command {cmd}"),
            }
        }
    }

    /// Let go of every key the vehicle holds: the keyboard's driving keys and pedals, the
    /// vehicle keys of `Inputs/keyboard.cfg` (their `<trigger>_off` fires) and the
    /// Shift+number door buttons.
    pub(crate) fn release_vehicle_keys(&mut self) {
        self.release_headlight_flash();
        if let Some(p) = self.player.as_mut() {
            let held: Vec<_> = p.held_keys.keys().copied().collect();
            for scan in held {
                p.key(scan, 0, false);
            }
            p.release_engine_keys();
            for fired in self
                .input
                .door_key_triggers
                .drain()
                .map(|(_, g)| g)
                .collect::<Vec<_>>()
            {
                p.door_key_off(&fired);
            }
        }
        self.input.door_key_triggers.clear();
    }

    /// The window lost the keyboard and the mouse (focus gone to another window, minimised,
    /// hidden, a phone sending the app to the background): no key-up or button-up comes for
    /// what is held now, so all of it is let go here - the vehicle's keys, a switch held
    /// with the mouse, looking round, the mouse's zoom - and the mouse steering holds the
    /// wheel and the brake where they are with its throttle off. Until the window has the
    /// focus again the mouse and the keyboard work nothing (see `input_away`). A game
    /// controller's axes stay theirs.
    pub(crate) fn input_lost(&mut self) {
        self.input.input_away = true;
        self.release_vehicle_keys();
        self.input.keys.clear();
        let precise_release = self.vr_active();
        if let Some(p) = self.player.as_mut() {
            if precise_release {
                p.release_precise();
            } else {
                p.release();
            }
        }
        self.input.dragging = false;
        self.milezero_drag_end();
        self.input.drag_delta = (0.0, 0.0);
        self.input.buttons_held = (false, false);
        self.input.both_drag = None;
        self.menus.hud_resize = None;
        self.input.mouse_look = false;
        self.input.steer_cursor = None;
        self.input.mouse_pedals.0 = 0.0;
        if let Some(ph) = self.photo.as_mut() {
            ph.looking = false;
        }
        // (the cursor held for looking round and for the mouse steering goes back to the system)
        self.sync_look_hold();
        self.sync_mouse_grab();
    }

    /// The window has the focus again: the mouse steering eases from where the wheel stands
    /// to the cursor (as when it is switched on) instead of jumping there. A key still held
    /// from before counts only once it is pressed again.
    pub(crate) fn input_back(&mut self) {
        if !self.input.input_away {
            return;
        }
        self.input.input_away = false;
        self.input.mouse_steer = (
            self.player
                .as_ref()
                .map(|p| p.vehicle.physics.controls.steering)
                .unwrap_or(0.0),
            1.0,
        );
    }

    /// OMSI's `sim_pause`: the simulation stands still, the camera and the picture go on.
    /// Shift a manual gearbox up or down: the first of the usual trigger names the bus's
    /// scripts have (pressed and let go). False when it has none.
    /// Whether `code` with these modifiers is one of the keyboard file's keys, of the game's
    /// or of the bus's: then a built-in shortcut on it stands back.
    pub(crate) fn chord_bound(&self, code: KeyCode, shift: bool, ctrl: bool, alt: bool) -> bool {
        let m = omsi_content::input::chord(shift, ctrl, alt);
        let Some(scan) = keys::dik_code(code) else {
            return false;
        };
        // (a vehicle key counts where this bus has a use for it, see `bus_uses_action`, #2577)
        let uses = |p: &crate::player::Player, a: &str| {
            omsi_sim::input::engine_action(a).is_some()
                || omsi_input::actions::bus_uses_action(
                    &p.vehicle.ty.program,
                    a,
                    crate::player::ACTION_ALIASES,
                )
        };
        omsi_input::actions::game_chord_bound(&self.input.game_keys, scan, m, self.vr_active())
            || self.player.as_ref().is_some_and(|p| {
                p.bindings
                    .iter()
                    .any(|b| b.scan_code == scan && b.matches(m) && uses(p, &b.action))
            })
    }
}

/// Write a vehicle's `[scripttexture]` images and `[texttexture]` pictures (with the text
/// they show in the log) into `dir`, to check destination displays and the IBIS.
pub(crate) fn dump_display_textures(vehicle: &omsi_sim::VehicleInstance, dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    for (i, st) in vehicle.host.script_textures.iter().enumerate() {
        let _ = image::save_buffer(
            dir.join(format!("scripttex_{i}.png")),
            &st.rgba,
            st.width,
            st.height,
            image::ColorType::Rgba8,
        );
    }
    for (i, tt) in vehicle.text_textures.iter().enumerate() {
        let text = tt.last_text.clone().unwrap_or_default();
        log::info!(
            "text texture {i} ({} in \"{}\"): {text:?}",
            tt.def.variable,
            tt.def.font
        );
        let (w, h) = (tt.def.width.max(1) as u32, tt.def.height.max(1) as u32);
        if tt.atlas.is_some() {
            let _ = image::save_buffer(
                dir.join(format!("texttex_{i}.png")),
                &tt.image(&text),
                w,
                h,
                image::ColorType::Rgba8,
            );
        }
    }
}

/// `OMSI_INPUT="t=3 move 1045,826; t=3.2 press; ..."` → (time, command) pairs.
pub(crate) fn parse_input_script() -> Vec<(f32, String)> {
    let Some(v) = omsi_cfg::flags::OMSI_INPUT.var() else {
        return Vec::new();
    };
    let mut out: Vec<(f32, String)> = v
        .split(';')
        .filter_map(|item| {
            let item = item.trim();
            let rest = item.strip_prefix("t=")?;
            let (t, cmd) = rest.split_once(' ')?;
            Some((t.trim().parse::<f32>().ok()?, cmd.trim().to_string()))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The keys that fly the free camera (and, with no bus of one's own, the view).
pub(crate) fn flies_free_camera(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::KeyW
            | KeyCode::KeyA
            | KeyCode::KeyS
            | KeyCode::KeyD
            | KeyCode::KeyQ
            | KeyCode::KeyE
            | KeyCode::Space
            | KeyCode::ShiftLeft
            | KeyCode::ArrowLeft
            | KeyCode::ArrowRight
            | KeyCode::ArrowUp
            | KeyCode::ArrowDown
    )
}

/// Whether the binding `b` is the key `code` (scan code `scan`) pressed with the other
/// modifiers `m`: its own scan code or, for a Shift, Ctrl or Alt key, OMSI's code for either
/// side ("Alt (both)"), and a modifier key's binding written with its own bit counts too
/// (OMSI's files have "Shift (both)" with the Shift flag; #2003, #2392).
pub(crate) fn binding_is_key(
    b: &omsi_content::KeyBinding,
    code: KeyCode,
    scan: i32,
    m: i32,
) -> bool {
    let ob = keys::own_modifier_bit(code);
    (b.scan_code == scan || keys::both_code(code) == Some(b.scan_code))
        && (b.matches(m) || ob != 0 && b.matches(m | ob))
}

fn get_up_key(
    game: &[omsi_content::KeyBinding],
    code: KeyCode,
    shift: bool,
    ctrl: bool,
    alt: bool,
) -> bool {
    let modifier = omsi_content::input::chord(shift, ctrl, alt) & !keys::own_modifier_bit(code);
    keys::dik_code(code).is_some_and(|scan| {
        game.iter().any(|b| {
            b.action.eq_ignore_ascii_case("get_up") && binding_is_key(b, code, scan, modifier)
        })
    })
}

#[cfg(test)]
mod get_up_key_tests {
    use super::*;
    use omsi_content::{
        KeyBinding,
        input::{KEY_ALT, KEY_CTRL, KEY_SHIFT},
    };

    #[test]
    fn remapped_get_up_keys_reach_the_action_before_walking_or_driving() {
        let bound = |code, modifier| {
            vec![KeyBinding {
                action: "get_up".into(),
                scan_code: keys::dik_code(code).unwrap(),
                modifier,
            }]
        };
        for code in [KeyCode::KeyG, KeyCode::KeyW, KeyCode::Space, KeyCode::F1] {
            assert!(get_up_key(&bound(code, 0), code, false, false, false));
        }
        assert!(get_up_key(
            &bound(KeyCode::KeyG, KEY_ALT),
            KeyCode::KeyG,
            false,
            false,
            true
        ));
        assert!(!get_up_key(
            &bound(KeyCode::KeyG, KEY_ALT),
            KeyCode::KeyG,
            false,
            false,
            false
        ));
        let default = bound(KeyCode::KeyG, KEY_CTRL | KEY_SHIFT);
        assert!(get_up_key(&default, KeyCode::KeyG, true, true, false));
        assert!(
            !get_up_key(&default, KeyCode::KeyG, true, false, false),
            "Shift+G stays the seat key"
        );
        assert!(
            !get_up_key(&[], KeyCode::KeyG, false, false, false),
            "unbound G stays the seat key"
        );
        assert!(!get_up_key(
            &bound(KeyCode::KeyW, 0),
            KeyCode::KeyG,
            false,
            false,
            false
        ));
        assert!(!get_up_key(
            &[KeyBinding {
                action: "get_up".into(),
                ..Default::default()
            }],
            KeyCode::KeyG,
            false,
            false,
            false
        ));
    }
}

/// `App::key_left_free` for a key's scan code.
pub(crate) fn key_left_free(
    scan: Option<i32>,
    action: &str,
    own: &std::collections::HashSet<i32>,
    game: &[omsi_content::KeyBinding],
) -> bool {
    !scan.is_some_and(|s| own.contains(&s))
        && !game
            .iter()
            .any(|b| b.scan_code != 0 && b.action.eq_ignore_ascii_case(action))
}

pub(crate) use omsi_input::keys::is_modifier;

/// OS shortcuts can consume modifier key-ups without taking window focus. Winit then
/// reports the released modifiers through `ModifiersChanged` (on macOS, also before
/// the next ordinary key event). Remove those stale keys and return them so their
/// normal release handlers run, including vehicle keys and Shift+number door buttons.
pub(crate) fn release_inactive_modifiers(
    keys: &mut hashbrown::HashSet<KeyCode>,
    modifiers: winit::keyboard::ModifiersState,
) -> Vec<KeyCode> {
    use winit::keyboard::ModifiersState as M;
    let mut released = Vec::new();
    for (flag, left, right) in [
        (M::SHIFT, KeyCode::ShiftLeft, KeyCode::ShiftRight),
        (M::CONTROL, KeyCode::ControlLeft, KeyCode::ControlRight),
        (M::ALT, KeyCode::AltLeft, KeyCode::AltRight),
        (M::SUPER, KeyCode::SuperLeft, KeyCode::SuperRight),
    ] {
        if !modifiers.contains(flag) {
            for code in [left, right] {
                if keys.remove(&code) {
                    released.push(code);
                }
            }
        }
    }
    released
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use winit::keyboard::ModifiersState as M;

    #[test]
    fn screenshot_modifier_release_without_focus_loss_restores_wasd() {
        // Captured on macOS: Shift down, Cmd down, screenshot, ModifiersChanged(empty),
        // W down. There was no Focused(false) or modifier KeyboardInput release.
        let mut keys: hashbrown::HashSet<KeyCode> = [KeyCode::ShiftLeft, KeyCode::SuperLeft].into();
        assert!(keys.contains(&KeyCode::ShiftLeft)); // W would reach the wipers.
        let released = release_inactive_modifiers(&mut keys, M::empty());
        assert_eq!(released, [KeyCode::ShiftLeft, KeyCode::SuperLeft]);
        keys.insert(KeyCode::KeyW);
        assert!(!shift_held_now(&keys));
        assert_eq!(
            fallback_action(KeyCode::KeyW, "wasd"),
            Some(omsi_sim::input::EngineAction::Throttle)
        );
        assert!(release_inactive_modifiers(&mut keys, M::empty()).is_empty());
        assert!(keys.contains(&KeyCode::KeyW));
    }

    #[test]
    fn modifier_state_preserves_held_chords_and_releases_both_sides() {
        let mut keys = [
            KeyCode::ShiftLeft,
            KeyCode::ShiftRight,
            KeyCode::ControlRight,
            KeyCode::AltRight,
            KeyCode::SuperRight,
            KeyCode::KeyW,
        ]
        .into();
        assert_eq!(
            release_inactive_modifiers(&mut keys, M::SHIFT | M::CONTROL),
            [KeyCode::AltRight, KeyCode::SuperRight]
        );
        assert!(shift_held_now(&keys));
        assert!(keys.contains(&KeyCode::ControlRight));
        assert_eq!(
            release_inactive_modifiers(&mut keys, M::empty()),
            [
                KeyCode::ShiftLeft,
                KeyCode::ShiftRight,
                KeyCode::ControlRight
            ]
        );
        assert_eq!(keys, [KeyCode::KeyW].into());
        // A modifier held while focus returns must not fabricate a new key press.
        keys.clear();
        assert!(release_inactive_modifiers(&mut keys, M::SHIFT).is_empty());
        assert!(keys.is_empty());
    }

    /// A lone Shift, Ctrl or Alt bound in keyboard.cfg: its own code with no modifier (#1477),
    /// OMSI's "both sides" code, and with its own bit as OMSI's files write it (#2003, #2392).
    #[test]
    fn a_modifier_key_is_a_key_of_its_own() {
        use omsi_content::KeyBinding;
        let kb = |k: i32, m: i32| KeyBinding {
            action: "a".into(),
            scan_code: k,
            modifier: m,
        };
        assert!(binding_is_key(&kb(42, 0), KeyCode::ShiftLeft, 42, 0));
        assert!(binding_is_key(&kb(90, 0), KeyCode::ShiftRight, 54, 0));
        assert!(binding_is_key(&kb(90, 3), KeyCode::ShiftLeft, 42, 0));
        assert!(binding_is_key(&kb(92, 0), KeyCode::AltRight, 184, 0));
        assert!(!binding_is_key(&kb(92, 0), KeyCode::ControlLeft, 29, 0));
        assert!(!binding_is_key(&kb(56, 0), KeyCode::AltRight, 184, 0));
        // Ctrl held with a lone Shift binding: not that binding
        assert!(!binding_is_key(
            &kb(42, 0),
            KeyCode::ShiftLeft,
            42,
            omsi_content::input::KEY_CTRL
        ));
        // an ordinary key: only its own code, only its chord
        assert!(binding_is_key(&kb(22, 6), KeyCode::KeyU, 22, 6));
        assert!(!binding_is_key(&kb(22, 6), KeyCode::KeyU, 22, 2));
        assert!(!binding_is_key(&kb(22, 2), KeyCode::KeyU, 22, 6));
    }

    /// F1 given to a door and the driver's view moved to 1 (#701): F1 is not the view any more.
    #[test]
    fn a_built_in_view_key_steps_aside_for_the_players_own() {
        use omsi_content::KeyBinding;
        let kb = |a: &str, k: i32| KeyBinding {
            action: a.into(),
            scan_code: k,
            modifier: 0,
        };
        let none = std::collections::HashSet::new();
        assert!(super::key_left_free(
            Some(59),
            "view_set_driver",
            &none,
            &[]
        ));
        let own: std::collections::HashSet<i32> = [59].into();
        assert!(!super::key_left_free(
            Some(59),
            "view_set_driver",
            &own,
            &[]
        ));
        assert!(!super::key_left_free(
            Some(59),
            "view_set_driver",
            &none,
            &[kb("view_set_driver", 2)]
        ));
        assert!(super::key_left_free(
            Some(59),
            "view_set_driver",
            &none,
            &[kb("view_set_passenger", 60)]
        ));
    }

    #[test]
    fn shared_pause_and_vehicle_binding_triggers_both_once_without_double_toggle() {
        let mut app = crate::assemble_app(
            <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
            Default::default(),
        );
        let (p_scan, f6_scan) = (
            keys::dik_code(KeyCode::KeyP).unwrap(),
            keys::dik_code(KeyCode::F6).unwrap(),
        );
        let vehicle = crate::schedule::tests::script_test_vehicle(
            "{trigger:test_honk}\n(L.L.hits) 1 + (S.L.hits)\n{end}\n",
            "hits\n",
            "",
        );
        app.player = Some(crate::spawn::test_player(
            vehicle,
            vec![omsi_content::KeyBinding {
                action: "test_honk".into(),
                scan_code: p_scan,
                modifier: 0,
            }],
        ));
        app.input.own_keys.insert(p_scan);
        app.input
            .game_keys
            .retain(|b| !b.action.eq_ignore_ascii_case("sim_pause"));
        app.input.game_keys.push(omsi_content::KeyBinding {
            action: "sim_pause".into(),
            scan_code: p_scan,
            modifier: 0,
        });
        app.dispatch_driving_key(None, KeyCode::KeyP, true, false, false, false, false);
        assert!(app.paused && app.player.as_ref().unwrap().vehicle.var("hits") == Some(1.0));
        for scan in [f6_scan, 0] {
            app.paused = false;
            app.input
                .game_keys
                .iter_mut()
                .filter(|b| b.action.eq_ignore_ascii_case("sim_pause"))
                .for_each(|b| b.scan_code = scan);
            app.dispatch_driving_key(None, KeyCode::KeyP, true, false, false, false, false);
            assert!(!app.paused);
        }
        assert_eq!(app.player.as_ref().unwrap().vehicle.var("hits"), Some(3.0));
        app.dispatch_driving_key(None, KeyCode::F6, true, false, false, false, false);
        assert!(!app.paused);
        app.input
            .game_keys
            .iter_mut()
            .filter(|b| b.action.eq_ignore_ascii_case("sim_pause"))
            .for_each(|b| b.scan_code = f6_scan);
        app.dispatch_driving_key(None, KeyCode::F6, true, false, false, false, false);
        assert!(app.paused);
    }
}

impl InputState {
    /// Whether a key the game gives `action` by itself (F1 the driver's view, O the mouse
    /// steering) is still free for it: neither bound by the player to something of their
    /// own nor `action` bound to another key in keyboard.cfg.
    pub(crate) fn key_left_free(&self, code: KeyCode, action: &str) -> bool {
        key_left_free(
            keys::dik_code(code),
            action,
            &self.own_keys,
            &self.game_keys,
        )
    }
}
