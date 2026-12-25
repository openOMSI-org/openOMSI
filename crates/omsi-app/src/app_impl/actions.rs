//! OMSI's global actions (`[game]` of keyboard.cfg) and the toggles they work.

use super::*;

impl App {
    /// Shift+N: the navigator, the navigator with the schedule, off (with a plugin's panel in
    /// its whole frame, which has no lower part: on, off). True in VR (where the key is used
    /// up).
    pub(crate) fn cycle_navigator(&mut self) -> bool {
        if self.vr_active() {
            if !self.vr_nav_profile().enabled {
                self.vr_nav_adjust("enabled", 1.0);
            } else if self.menus.navigator.as_ref().is_some_and(|n| n.schedule) {
                if let Some(n) = self.menus.navigator.as_mut() {
                    n.schedule = false;
                }
                self.vr_nav_adjust("enabled", 1.0);
            } else if let Some(n) = self.menus.navigator.as_mut() {
                n.schedule = true;
            }
            return true;
        }
        if let Some(n) = self.menus.navigator.as_mut() {
            match (n.enabled, n.schedule) {
                (true, _) if n.frame_panel.is_some() => {
                    n.enabled = false;
                    n.schedule = false;
                }
                (true, false) => n.schedule = true,
                (true, true) => {
                    n.enabled = false;
                    n.schedule = false;
                }
                _ => n.enabled = true,
            }
        }
        false
    }

    /// The window's `CursorMoved`: only the cursor is taken; the switch under it is named
    /// once a frame (`RedrawRequested`). A gaming mouse sends 500-8000 moves a second, and a
    /// ray through every cockpit mesh for each of them kept the event queue from ever
    /// draining - no frame was drawn while the mouse moved.
    /// The indicator lever: 1 left, 2 right, 3 the hazard lights - each a toggle, as the
    /// Z / C / X keys and the phone's buttons work it.
    pub(crate) fn blinker(&mut self, want: u8) {
        if let Some(player) = self.player.as_mut() {
            player.toggle_indicator(want);
        }
    }

    /// The duty gives up the stop it is due at and goes on with the one after it (the game
    /// menu's "Skip the next stop", Ctrl+Shift+H): the IBIS moves on with it, as it does
    /// when a bus page sets the next stop.
    pub(crate) fn skip_next_stop(&mut self) {
        let Some(d) = self.session.duty.as_mut() else {
            return;
        };
        let Some(name) = d.skip_next() else {
            self.service_msg = Some(("The trip is over: no stop to skip".into(), 3.0));
            return;
        };
        log::info!("duty: stop '{name}' skipped, next stop {}", d.next_stop);
        if let Some(p) = self.player.as_mut() {
            let (trip, k) = d.trip_for_ibis();
            p.ibis_to_stop(trip, k);
        }
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill("Stop skipped: {name}", &[("{name}", &name)]),
            3.0,
        ));
    }

    /// The IBIS one stop back (`-1`) or on (`1`), as its own stop keys move it, both ways
    /// (#4529: the phone's buttons, where the IBIS is hard to tap while driving). The duty
    /// keeps its own next stop; the announcements follow the IBIS.
    pub(crate) fn ibis_step(&mut self, by: i32) {
        let Some(p) = self.player.as_mut() else {
            return;
        };
        let mut moved = None;
        for var in ["IBIS_busstop", "ibox_busstop"] {
            if let Some(now) = p.vehicle.var(var).filter(|v| v.is_finite()) {
                let to = (now.round() as i32 + by).max(0) as f32;
                p.vehicle.set_var(var, to);
                moved = Some(to);
            }
        }
        let msg = match moved {
            Some(_) if by < 0 => "IBIS: previous stop",
            Some(_) => "IBIS: next stop",
            None => "This bus has no IBIS stop to change",
        };
        self.service_msg = Some((omsi_ui::tr(msg).into_owned(), 2.0));
    }

    #[cfg(windows)]
    fn vr_action(&mut self, name: &str) -> bool {
        if name == "vr_toggle_mode" {
            self.xr.vr_zoom_active = false;
            if !self.settings.vr_requested() {
                return false;
            }
            if self.xr.vr.is_some() {
                self.xr.vr = None;
                self.service_msg = Some(("Desktop mode".into(), 2.0));
            } else if let Some(renderer) = self.renderer.as_mut() {
                let image_scale = renderer.start_xr(self.settings.vr_scale);
                match crate::openxr::Vr::new(renderer, image_scale, self.settings.vr_desktop_mirror)
                {
                    Ok(vr) => {
                        self.xr.vr = Some(vr);
                        self.service_msg = Some(("VR mode".into(), 2.0));
                    }
                    Err(e) => {
                        log::error!("OpenXR could not restart: {e:#}");
                        self.service_msg = Some((
                            omsi_ui::i18n::tr_fill_words(
                                "Could not start VR ({e})",
                                &[("{e}", &e)],
                            ),
                            5.0,
                        ));
                    }
                }
            }
            self.menus.hover_key = None;
            if matches!(
                self.menus.list_kind,
                Some(crate::game_lists::ListKind::Options(_))
            ) {
                self.refresh_list();
            }
            return true;
        }
        if self.xr.vr.is_none() {
            return false;
        }
        match name {
            "vr_recenter" => {
                self.xr.vr.as_mut().unwrap().recenter();
                self.cam.look = (0.0, 0.0);
                self.service_msg = Some(("VR view recentered".into(), 2.0));
            }
            "vr_toggle_desktop_mirror" => {
                let visible = self.xr.vr.as_mut().unwrap().toggle_desktop_mirror();
                self.settings.vr_desktop_mirror = visible;
                self.service_msg = Some((
                    if visible {
                        "Desktop VR mirror on"
                    } else {
                        "Desktop VR mirror off"
                    }
                    .into(),
                    2.0,
                ));
            }
            "vr_toggle_navigator" => self.vr_nav_adjust("enabled", 1.0),
            "vr_position_navigator" => self.start_vr_nav_edit(),
            _ => return false,
        }
        true
    }

    /// The flashlight on or off (Alt+F): it lights what the view looks at, in every view.
    pub(crate) fn toggle_flashlight(&mut self) {
        self.cam.flashlight = !self.cam.flashlight;
        let text = if self.cam.flashlight {
            "Flashlight on"
        } else {
            "Flashlight off"
        };
        self.service_msg = Some((text.into(), 1.5));
    }

    /// `change_switch` (J): the points ahead of the train's leading end set to their next branch
    /// (see `rail_drive::change_switch`), and what it did on the screen.
    fn change_switch(&mut self) {
        let msg = match (
            self.player.as_ref(),
            self.session.traffic.as_ref(),
            self.world.clone(),
        ) {
            (Some(p), Some(t), Some(w)) if p.rail_bound => {
                crate::rail_drive::change_switch(p, &t.net, &w, &mut self.session.scenery)
            }
            _ => omsi_ui::tr("There are no points to set from here").into_owned(),
        };
        self.service_msg = Some((msg, 3.0));
    }

    /// The bus's timetable camera (`[view_schedule]`), or its ticket desk camera
    /// (`[view_ticketselling]`): the driver's view switches to it, and back when it is on it
    /// already. The timetable window is not touched (`view_set_schedule` does that, #3115).
    /// False when there is no bus, or it has no such camera.
    pub(crate) fn special_camera(&mut self, schedule: bool) -> bool {
        let Some(p) = self.player.as_mut() else {
            return false;
        };
        let def = &p.vehicle.ty.def;
        let cam = if schedule {
            def.view_schedule
        } else {
            def.view_ticketselling
        };
        let n = def.cameras_driver.len().max(1);
        let all = p.driver_camera_count().max(1);
        // (the choice counts from the standard camera, over the coupled parts'
        // cameras as well: `Player::driver_camera_slot`)
        if let Some(c) = cam
            .filter(|c| *c < def.cameras_driver.len())
            .map(|c| (c + all - def.camera_std % n) % all)
        {
            let back = p.cam_before_special.take();
            if self.view == "driver" && p.cam_choice.0 == c {
                p.cam_choice.0 = back.unwrap_or(0);
            } else {
                p.cam_before_special = Some(p.cam_choice.0);
                p.cam_choice.0 = c;
                self.view = "driver".into();
            }
            self.sync_view_look();
            return true;
        } else if !schedule {
            self.service_msg = Some(("This bus has no ticket desk camera".into(), 3.0));
        }
        false
    }

    /// One of OMSI's global key actions; false when it is not one this game does.
    pub(crate) fn game_action(&mut self, name: &str) -> bool {
        #[cfg(windows)]
        if self.vr_action(name) {
            return true;
        }
        match name {
            "sim_pause" => self.toggle_pause(),
            "pax_door_request" => self.request_passenger_door(),
            // the menu Esc opens (a controller has no Esc): pressed again, it closes the menu
            // and whatever list it had open, as leaving them with Esc does
            "open_menu" => self.toggle_game_menu(),
            "screenshot" => self.take_screenshot(),
            "flashlight" => self.toggle_flashlight(),
            "wave" => self.wave_to_drivers(),
            "cabin_temperature" => self.shortcut_services(None, true, false, false, false),
            "timetable" => self.menus.timetable = !self.menus.timetable,
            "timetable_camera" => {
                if !self.special_camera(true) {
                    self.service_msg = Some((
                        omsi_ui::tr("This bus has no timetable camera").into_owned(),
                        3.0,
                    ));
                }
            }
            "headlight_flash" => self.tap_headlight_flash(),
            "cruise_control" => self.toggle_cruise(),
            "autopilot" => self.toggle_autopilot(),
            "clean_screen" => self.toggle_clean_screen(),
            "get_up" => self.get_up_or_out(),
            "photo_mode" => self.enter_photo(),
            "quicksave" => self.quick_save(),
            "view_set_ego" => {
                // on foot from where the camera is (beside the bus in the driver's view)
                if let (Some(cam), Some(p)) = (self.camera.as_mut(), self.player.as_ref()) {
                    if self.view != "free" {
                        let h = (p.vehicle.heading as f32 - 90.0).to_radians();
                        cam.position = p.vehicle.position
                            + glam::DVec3::new(h.sin() as f64, h.cos() as f64, 0.0) * 2.5;
                        cam.yaw = p.vehicle.heading as f32;
                        cam.pitch = 0.0;
                    }
                }
                self.view = "free".into();
                self.cam.ego = true;
                self.service_msg = Some(("On foot: W A S D walk, Shift runs, right mouse button looks (F1 back to the bus)".into(), 5.0));
            }
            // (without `set`: what the game's own button list gave until 0.3.64)
            "view_set_driver" | "view_set_passenger" | "view_set_outside" | "view_driver"
            | "view_passenger" | "view_outside" => {
                self.cam.cinema = None;
                self.view = match name {
                    "view_set_driver" | "view_driver" => "driver",
                    "view_set_passenger" | "view_passenger" => "pax",
                    _ => "outside",
                }
                .into();
            }
            "view_cinema" => {
                self.cam.cinema = match self.cam.cinema {
                    Some(_) => None,
                    None => Some(crate::cinematic::Director::new()),
                };
                self.view = "outside".into();
            }
            // the cabin (the driver's or the passenger's) and the outside, one press apart:
            // what a single button on a controller wants. `view_toggle_viewpoint` is the
            // four-mode cycle, with the map in it, and stays where it is.
            "view_toggle_interior" => {
                if !self.cam.ego {
                    self.view = if self.view == "outside" {
                        "driver".into()
                    } else {
                        "outside".into()
                    };
                }
            }
            "view_set_map" => {
                self.cam.cinema = None;
                // OMSI's map view (F4) is a camera flown over the map; the city map of the
                // navigator stays on Shift+M
                if self.view != "free" {
                    if let (Some(cam), Some(p)) = (self.camera.as_mut(), self.player.as_ref()) {
                        let h = (p.vehicle.heading as f32).to_radians();
                        cam.position = p.vehicle.position
                            + glam::DVec3::new(
                                -(h.sin() as f64) * 25.0,
                                -(h.cos() as f64) * 25.0,
                                30.0,
                            );
                        cam.yaw = p.vehicle.heading as f32;
                        cam.pitch = -45.0;
                    }
                }
                self.view = "free".into();
                self.cam.ego = false;
            }
            // the timetable and the ticket desk each have a camera of their own in the bus
            // (`[view_schedule]`, `[view_ticketselling]`): the key switches the driver's view
            // to it and back
            "view_set_schedule" | "view_set_ticketselling" => {
                let schedule = name == "view_set_schedule";
                if schedule {
                    self.menus.timetable = !self.menus.timetable;
                }
                let _ = self.special_camera(schedule);
            }
            "view_toggle_informationdisplay" => self.set_info_bar(!self.menus.info_bar),
            "view_toggle_route_arrows" => self.toggle_route_arrows(),
            // (Omsi.exe's camera reset, 0x7edde4, puts back the field of view with the
            // direction: the zoom goes as well, #244)
            "view_reset_direction" => {
                // (a Tobii tracker's middle: where the head is now)
                if let Some(h) = self.input.headtrack.as_ref() {
                    h.recenter();
                }
                // F1 eases home (look + zoom glide) from the values in place:
                // zeroing them first would flash a frame of the destination.
                if self.view == "driver"
                    && self.settings.driverview_smooth
                    && (self.cam.look != (0.0, 0.0) || self.cam.view_zoom.contains_key(&self.view))
                {
                    let zoom = self.cam.view_zoom.get(&self.view).copied().unwrap_or(1.0);
                    let key = self.look_key();
                    self.cam.f1_reset = Some((self.cam.look, zoom, 0.0, key));
                } else {
                    self.cam.f1_reset = None;
                    self.cam.look = (0.0, 0.0);
                    self.cam.view_zoom.remove(&self.view);
                }
                #[cfg(windows)]
                if let Some(vr) = self.xr.vr.as_mut() {
                    vr.recenter();
                }
            }
            // (Space in Inputs/keyboard.cfg: every view looks ahead again, and back to the
            // standard camera - "center")
            "view_reset_all_directions" => {
                // F1 eases home (look + zoom glide) from the values in place:
                // zeroing them first would flash a frame of the destination.
                // Everything else snaps. The glide belongs to the standard
                // camera (cam reset first), so a mid-glide switch finalizes it.
                let zoom = self.cam.view_zoom.get(&self.view).copied().unwrap_or(1.0);
                let eyed = self.view == "driver"
                    && self.settings.driverview_smooth
                    && (self.cam.look != (0.0, 0.0) || self.cam.view_zoom.contains_key(&self.view));
                if let Some(p) = self.player.as_mut() {
                    p.cam_choice = (0, 0);
                    if let Some(k) = p.vehicle.active_cab {
                        crate::on_foot::seat_in_cab(p, Some(k));
                    }
                }
                self.cam.orbit = None;
                if eyed {
                    self.cam.view_looks.clear();
                    self.cam.view_zoom.retain(|k, _| k == "driver");
                    let key = self.look_key();
                    self.cam.f1_reset = Some((self.cam.look, zoom, 0.0, key));
                    // the bookkeeping follows the camera change at once: left
                    // stale, the next swap would write the old look straight
                    // back into the previous camera's slot.
                    self.cam.look_view = self.look_key();
                } else {
                    self.cam.f1_reset = None;
                    self.cam.look = (0.0, 0.0);
                    self.cam.view_looks.clear();
                    self.cam.view_zoom.clear();
                }
            }
            // the next (or the previous) view mode, driver - passenger - outside - map and
            // round again; nothing on foot (Omsi.exe 0x706278 @0x70634a: (mode + 1) and 3,
            // @0x706392 the inverse)
            "view_toggle_viewpoint" | "view_toggle_viewpoint_inverse" => {
                if self.cam.ego {
                    return true;
                }
                let mode = match self.view.as_str() {
                    "driver" => 0,
                    "pax" => 1,
                    "outside" => 2,
                    _ => 3,
                };
                let next = if name == "view_toggle_viewpoint" {
                    (mode + 1) % 4
                } else {
                    (mode + 3) % 4
                };
                return self.game_action(
                    [
                        "view_set_driver",
                        "view_set_passenger",
                        "view_set_outside",
                        "view_set_map",
                    ][next],
                );
            }
            // a manual gearbox (Ctrl+Up / Ctrl+Down unless moved; a controller's button)
            "gear_up" | "gear_down" => {
                self.shift_gear(name == "gear_up");
            }
            "change_switch" => self.change_switch(),
            "view_interiorcam_plus" | "view_interiorcam_minus" => {
                self.step_interior_camera(name == "view_interiorcam_minus")
            }
            // OMSI's quick menu from a key that is no Shift, Ctrl or Alt (a tap of one of
            // those is `alt_tap`'s, #2392)
            "open_menue" => self.quick_menu_key(),
            // the radio's own keys, for a keyboard, a wheel's or a pad's buttons (#1293, #1462)
            "radio_power" => {
                let msg = self
                    .sound
                    .radio
                    .toggle_power(self.player.as_ref().map(|p| &p.vehicle));
                self.service_msg = Some((msg, 3.0));
            }
            "radio_next" | "radio_previous" | "radio_volume_up" | "radio_volume_down" => {
                let msg = match name {
                    "radio_next" => self.sound.radio.next_station(),
                    "radio_previous" => self.sound.radio.previous_station(),
                    _ => self.sound.radio.step_volume(name == "radio_volume_up"),
                };
                self.service_msg = Some((msg, 3.0));
            }
            // the free camera's keys handed to the bus and back (#1779)
            "view_camera_keys_toggle" => {
                self.input.camera_keys_off = !self.input.camera_keys_off;
                let msg = if self.input.camera_keys_off {
                    "Camera keys off: in the free view the keys work the bus, the mouse turns the camera"
                } else {
                    "Camera keys on: W, A, S, D, Q, E and the arrows fly the free camera"
                };
                self.service_msg = Some((msg.into(), 4.0));
            }
            // the zoom and look keys work while held: the frame reads them (`view_keys`)
            "view_zoom_in" | "view_zoom_out" | "view_zoom_hold" | "view_look_left"
            | "view_look_right" | "view_look_up" | "view_look_down" => {}
            "toggel_mouse_ctrl" => {
                self.set_mouse_drive(!self.input.mouse_drive);
                let msg = if self.input.mouse_drive {
                    "Mouse steering on: across steers, up is the throttle, down the brake (O turns it off)"
                } else {
                    "Mouse steering off"
                };
                self.service_msg = Some((msg.into(), 4.0));
            }
            "toggel_ctrler" => {
                if let Some(c) = self.input.controllers.as_mut() {
                    c.enabled = !c.enabled;
                    let msg = if !c.any() {
                        "No game controller found"
                    } else if c.enabled {
                        "Game controller on"
                    } else {
                        "Game controller off"
                    };
                    self.service_msg = Some((msg.into(), 3.0));
                }
            }
            "head_tracking_recenter" => {
                let msg = match self.input.headtrack.as_ref() {
                    _ if !self.settings.head_tracking => "Head tracking is off",
                    Some(h) => {
                        h.recenter_every_source();
                        self.input.headtrack_scale_bias = [0.0; 6];
                        "Head position reset"
                    }
                    None => "No head tracker found",
                };
                self.service_msg = Some((msg.into(), 2.5));
            }
            _ => return false,
        }
        true
    }

    /// The next interior camera, or the previous one (`back`); outside, the driving end.
    fn step_interior_camera(&mut self, back: bool) {
        let Some(p) = self.player.as_mut() else {
            return;
        };
        if self.view == "outside" {
            if let Some(msg) = crate::on_foot::change_driving_end(p, back) {
                self.service_msg = Some((msg, 2.5));
                self.sync_view_look();
            }
            return;
        }
        // (the interior cameras only cycle in the interior: from outside the keys
        // would change an invisible camera)
        if !matches!(self.view.as_str(), "driver" | "pax") {
            return;
        }
        let (count, pax) = if self.view == "pax" {
            (p.pax_camera_count(), true)
        } else {
            (p.driver_camera_count(), false)
        };
        if count > 1 {
            let c = if pax {
                &mut p.cam_choice.1
            } else {
                &mut p.cam_choice.0
            };
            *c = if back {
                (*c + count - 1) % count
            } else {
                (*c + 1) % count
            };
            let n = *c + 1;
            // (the camera left keeps its look, the one taken finds its own again)
            self.sync_view_look();
            let message = format!(
                "{} camera {n} of {count}",
                if pax { "Passenger" } else { "Driver" }
            );
            self.service_msg = Some((omsi_ui::tr(&message).into_owned(), 2.0));
        }
    }

    /// A plugin or VR binding has no held state: tap the flash unless a key already
    /// holds it (#2184).
    fn tap_headlight_flash(&mut self) {
        if !self.input.headlight_flash_active {
            self.game_action_pressed("headlight_flash", true);
            self.game_action_pressed("headlight_flash", false);
        }
    }

    /// From the seat into the bus, from the bus onto the street.
    fn get_up_or_out(&mut self) {
        let foot = self.session.on_foot.as_ref();
        if foot.is_some_and(|f| f.inside.is_some()) {
            self.step_out();
        } else if foot.is_none() && self.player.is_some() {
            self.get_up();
        }
    }

    /// A global action with a held state: the momentary full-beam flash (#2184). The bus's
    /// own momentary handling defers a tapped release until the frame has seen the press.
    /// A one-shot `game_action` call is turned into a press and release above; physical
    /// devices call this with their held state.
    pub(crate) fn game_action_pressed(&mut self, name: &str, pressed: bool) -> bool {
        if name.eq_ignore_ascii_case("headlight_flash") {
            if pressed {
                if self.input.headlight_flash_active {
                    return true;
                }
                if let Some(p) = self.player.as_mut() {
                    self.input.headlight_flash_active = true;
                    p.high_beam_flash(true);
                }
            } else if self.input.headlight_flash_active {
                self.input.headlight_flash_active = false;
                if let Some(p) = self.player.as_mut() {
                    p.high_beam_flash(false);
                }
            }
            return true;
        }
        pressed && self.game_action(name)
    }

    pub(crate) fn shift_gear(&mut self, up: bool) -> bool {
        let names: &[&str] = if up {
            &[
                "kw_s_plus",
                "upshift",
                "gear_up",
                "gearup",
                "shift_up",
                "gang_hoch",
                "schalten_hoch",
                "manual_up",
            ]
        } else {
            &[
                "kw_s_minus",
                "downshift",
                "gear_down",
                "geardown",
                "shift_down",
                "gang_runter",
                "schalten_runter",
                "manual_down",
            ]
        };
        let Some(p) = self.player.as_mut() else {
            return false;
        };
        // a gear lever with a trigger per gate (`kw_s_1`..`kw_s_10`, `kw_s_N`, `kw_s_R`: the
        // LiAZ MKPP - its `kw_s_plus` never fires, the script's condition is broken): the
        // next gate from the gear engaged, with the clutch down as the gates want it
        if p.vehicle.ty.program.trigger("kw_s_1").is_some() {
            let Some(cur) = p.gate_gear() else {
                return false;
            };
            let to = if up { cur + 1 } else { cur - 1 };
            if !p.shift_gate_to(to) {
                return false;
            }
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill(
                    "Gear {gear}",
                    &[(
                        "{gear}",
                        &match to {
                            0 => "N".to_string(),
                            -1 => "R".to_string(),
                            n => n.to_string(),
                        },
                    )],
                ),
                1.5,
            ));
            return true;
        }
        let Some(n) = names
            .iter()
            .find(|n| p.vehicle.ty.program.trigger(n).is_some())
        else {
            if p.vehicle.ty.program.trigger("automatic_D").is_some() {
                let at = selector_place(
                    p.vehicle.var("antrieb_getr_gangvorwahl"),
                    self.input.touch.gear,
                );
                let to = SELECTOR[if up {
                    (at + 1).min(2)
                } else {
                    at.saturating_sub(1)
                }];
                let answers = p.vehicle.var("antrieb_getr_gangvorwahl").is_some();
                self.vehicle_action(&format!("automatic_{to}"), true);
                self.vehicle_action(&format!("automatic_{to}"), false);
                if answers {
                    self.input.gear_asked = Some(0.1);
                } else {
                    self.tell_gear(to);
                }
                return true;
            }
            self.service_msg = Some(("This vehicle has no manual gearbox to shift".into(), 2.0));
            return false;
        };
        p.vehicle.trigger(n);
        p.vehicle.trigger(&format!("{n}_off"));
        true
    }

    /// Switch the mouse steering on or off, and remember it for the next game. Switched off,
    /// the wheel stays where the mouse left it; switched on, it eases from where it is to
    /// the cursor for the first second.
    pub(crate) fn set_mouse_drive(&mut self, on: bool) {
        self.input.mouse_drive = on;
        if on {
            // O can be pressed while the pointer is anywhere in the window. Start mouse
            // steering from the neutral cursor position instead of applying that offset
            // to the wheel on the first frame.
            self.input.center_cursor = true;
        }
        // (the mouse steers from the middle afresh; switched off, the cursor is let go)
        self.input.mouse_grab.at = None;
        self.sync_mouse_grab();
        if !on {
            crate::player::keep_wheel(self.player.as_mut());
            // the brake the mouse held stays on, as the brake key leaves it (OMSI has one
            // brake for both): the bus rolled off when the mouse let go of it (#517, #760)
            if let Some(p) = self.player.as_mut() {
                p.axes.brake = p.axes.brake.max(self.input.mouse_pedals.1);
            }
            #[cfg(windows)]
            self.reset_vr_pointer();
        }
        self.input.mouse_steer = (
            self.player
                .as_ref()
                .map(|p| p.vehicle.physics.controls.steering)
                .unwrap_or(0.0),
            1.0,
        );
        self.input.mouse_pedals = self
            .player
            .as_ref()
            .map(|p| {
                (
                    p.vehicle.physics.controls.throttle,
                    p.vehicle.physics.controls.brake,
                )
            })
            .unwrap_or((0.0, 0.0));
        if self.settings.mouse_steering != on {
            self.settings.mouse_steering = on;
            crate::game_lists::remember_setting("mouse_steering", if on { "1" } else { "0" });
        }
    }

    /// The information bar on or off, and kept so for the next session (#1164).
    pub(crate) fn set_info_bar(&mut self, on: bool) {
        self.menus.info_bar = on;
        if self.settings.info_bar != on {
            self.settings.info_bar = on;
            crate::game_lists::remember_setting("info_bar", if on { "1" } else { "0" });
        }
    }

    /// The Alt quick menu's arrows tile, and its key (#3118): the dynamic and the map-placed arrows
    /// together.
    pub(crate) fn toggle_route_arrows(&mut self) {
        let shown = self.settings.route_arrows_shown();
        for (id, on) in [
            ("nav_dynamic_arrows", self.settings.nav_dynamic_arrows),
            ("nav_map_arrows", self.settings.nav_map_arrows),
        ] {
            if on == shown {
                crate::game_lists::option_do(self, id, "", crate::game_lists::Move::Next);
            }
        }
    }

    pub(crate) fn toggle_cruise(&mut self) {
        if let Some(p) = self.player.as_mut() {
            self.service_msg = Some((p.toggle_cruise(), 2.5));
        }
    }

    pub(crate) fn toggle_clean_screen(&mut self) {
        self.menus.clean_screen = !self.menus.clean_screen;
    }

    pub(crate) fn menu_or_map_open(&self) -> bool {
        self.menus.game_menu.is_some()
            || self.menus.chooser.is_some()
            || self.menus.navigator.as_ref().is_some_and(|n| n.map_open())
    }

    pub(crate) fn clean_screen_shown(&self) -> bool {
        self.menus.clean_screen
            && !self.menu_or_map_open()
            && !self.has_process_permission_prompt()
            && self.net.remotes.chat.typing.is_none()
            && !self.menus.game_panels.any()
            && !self.gfx.mirror_hud.editing()
            && self.menus.editor.is_none()
    }

    pub(crate) fn toggle_pause(&mut self) {
        // (a LAN session goes on for the others: it cannot be paused)
        if self.net.lan.is_some() {
            self.service_msg = Some(("A LAN session cannot be paused".into(), 3.0));
            return;
        }
        // (the world stands still behind the game menu, and closing it gives back the state
        // it was opened in: P set the traffic going behind the open menu, #5027)
        if self.menus.game_menu.is_some() {
            return;
        }
        self.paused = !self.paused;
    }

    /// OMSI's `screenshot`: the picture into the content folder's `Screenshots`, named by the
    /// date and time.
    pub(crate) fn take_screenshot(&mut self) {
        let dir = crate::startup::content_dir()
            .unwrap_or_else(|| self.args.root.clone())
            .join("Screenshots");
        let _ = std::fs::create_dir_all(&dir);
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = dir.join(format!("omsi_{secs}.png"));
        if !cfg!(target_os = "android") {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill(
                    "Screenshot: {path}",
                    &[("{path}", &path.display().to_string())],
                ),
                4.0,
            ));
        }
        self.perf.shot = Some((path, false));
    }
}

/// The variable a gear lever's gate triggers keep the gear in: `antrieb_getr_aktugang` (the
/// LiAZ, whose gates only move the lever and leave the gear to its frame), else
/// `antrieb_getr_gang` (the stock cars' antrieb.osc), else one named for the gear that both
/// `kw_s_1` and `kw_s_2` set.
pub(crate) fn gate_gear_var(program: &omsi_script::Program) -> Option<String> {
    for known in ["antrieb_getr_aktugang", "antrieb_getr_gang"] {
        if program.var(known).is_some() {
            return Some(known.to_string());
        }
    }
    let mut names: Vec<String> = program
        .var_names()
        .into_iter()
        .filter(|n| n.contains("gang") || n.contains("gear"))
        .filter(|n| {
            let by = program.triggers_setting(n);
            by.iter().any(|t| t == "kw_s_1") && by.iter().any(|t| t == "kw_s_2")
        })
        .collect();
    names.sort_by_key(|n| (n.len(), n.clone()));
    names.into_iter().next()
}

#[cfg(test)]
mod gear_lever_tests {
    /// The stock cars' gates keep the gear in `antrieb_getr_gang` (#866).
    #[test]
    fn the_gear_is_read_where_the_gates_store_it() {
        let program = |vars: &str, osc: &str| {
            let dir = std::env::temp_dir().join(format!(
                "omsi_gates_{}_{}",
                std::process::id(),
                vars.len()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let (vl, sc) = (dir.join("varlist.txt"), dir.join("antrieb.osc"));
            std::fs::write(&vl, vars).unwrap();
            std::fs::write(&sc, osc).unwrap();
            let p = omsi_script::compile(&omsi_script::CompileInput {
                varlists: vec![vl],
                scripts: vec![sc],
                ..Default::default()
            });
            let _ = std::fs::remove_dir_all(&dir);
            p
        };
        let stock = program(
            "antrieb_getr_gang\n",
            "{trigger:kw_s_1_fest}\n{trigger:kw_s_1}\n1 (S.L.antrieb_getr_gang)\n{end}\n{end}\n{trigger:kw_s_2}\n2 (S.L.antrieb_getr_gang)\n{end}\n",
        );
        assert_eq!(
            super::gate_gear_var(&stock).as_deref(),
            Some("antrieb_getr_gang")
        );
        // a lever moved by every gate is not the gear
        let own = program(
            "lever_moved\nmy_gear\n",
            "{trigger:kw_s_1}\n1 (S.L.lever_moved)\n1 (S.L.my_gear)\n{end}\n{trigger:kw_s_2}\n1 (S.L.lever_moved)\n2 (S.L.my_gear)\n{end}\n",
        );
        assert_eq!(super::gate_gear_var(&own).as_deref(), Some("my_gear"));
    }
}

#[cfg(test)]
mod camera_notice_tests {
    #[test]
    fn camera_switch_notices_are_translated_with_their_numbers() {
        crate::with_test_language("ZHT", || {
            for (source, expected) in [
                ("Driver camera 10 of 10", "駕駛員視角 10／10"),
                ("Passenger camera 2 of 4", "乘客視角 2／4"),
            ] {
                assert_eq!(omsi_ui::tr(source), expected);
            }
        });
    }
}

#[cfg(test)]
mod flash_action_tests {
    #[test]
    fn a_game_action_taps_the_flash_and_leaves_no_held_high_beam() {
        let mut app = crate::assemble_app(
            <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
            Default::default(),
        );
        let vehicle = crate::schedule::tests::script_test_vehicle(
            "{trigger:kw_fernlicht_toggle}\n1 (S.L.beam)\n{end}\n\
             {trigger:kw_fernlicht_toggle_off}\n0 (S.L.beam)\n{end}\n",
            "beam\n",
            "",
        );
        app.player = Some(crate::spawn::test_player(vehicle, vec![]));

        assert!(app.game_action("headlight_flash"));
        assert!(
            !app.input.headlight_flash_active,
            "a one-shot action must not leave the flash held"
        );
        let player = app.player.as_ref().unwrap();
        assert_eq!(player.vehicle.var("beam"), Some(1.0));
        assert_eq!(
            player.queued_trigger_releases.len(),
            1,
            "the release waits for the next real frame"
        );

        app.player
            .as_mut()
            .unwrap()
            .tick(1.0 / 60.0, None, true, false, 0.0, true);
        assert_eq!(app.player.as_ref().unwrap().vehicle.var("beam"), Some(0.0));
    }
}

impl App {
    fn tell_gear(&mut self, gear: &'static str) {
        self.input.touch.gear = Some(gear);
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill("Gear {gear}", &[("{gear}", &gear)]),
            1.5,
        ));
    }

    /// The gear the bus took after `shift_gear`: some refuse R and D without the brake, and a
    /// script may need a step to answer.
    pub(crate) fn gear_answer(&mut self, dt: f32) {
        let Some(left) = self.input.gear_asked.map(|t| t - dt) else {
            return;
        };
        self.input.gear_asked = (left > 0.0).then_some(left);
        if left > 0.0 {
            return;
        }
        let p = self.player.as_ref();
        if let Some(at) = p.and_then(|p| p.vehicle.var("antrieb_getr_gangvorwahl")) {
            self.tell_gear(SELECTOR[selector_place(Some(at), None)]);
        }
    }
}

/// An automatic's selector, as its three triggers (`automatic_R` ...) name it.
const SELECTOR: [&str; 3] = ["R", "N", "D"];

/// Where the selector stands: `antrieb_getr_gangvorwahl` (0 R, 1 N, then the forward gears and D),
/// else the place chosen last, else N.
fn selector_place(script: Option<f32>, chosen: Option<&str>) -> usize {
    match script {
        Some(v) => (v.round().max(0.0) as usize).min(2),
        None => SELECTOR
            .iter()
            .position(|s| Some(*s) == chosen)
            .unwrap_or(1),
    }
}

#[cfg(test)]
mod selector_tests {
    #[test]
    fn the_shoulder_buttons_move_an_automatics_selector() {
        let mut app = crate::assemble_app(
            <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
            Default::default(),
        );
        let vehicle = crate::schedule::tests::script_test_vehicle(
            "{trigger:automatic_R}\n0 (S.L.antrieb_getr_gangvorwahl)\n{end}\n\
             {trigger:automatic_N}\n1 (S.L.antrieb_getr_gangvorwahl)\n{end}\n\
             {trigger:automatic_D}\n4 (S.L.antrieb_getr_gangvorwahl)\n{end}\n",
            "antrieb_getr_gangvorwahl\n",
            "",
        );
        app.player = Some(crate::spawn::test_player(vehicle, vec![]));
        let mut shift = |up| {
            assert!(app.shift_gear(up));
            let p = app.player.as_ref().unwrap();
            p.vehicle.var("antrieb_getr_gangvorwahl").unwrap()
        };
        let went = [false, true, true, true, false].map(&mut shift);
        assert_eq!(went, [0.0, 1.0, 4.0, 4.0, 1.0]);
        assert_eq!(super::selector_place(None, Some("D")), 2);
    }

    #[test]
    fn the_gear_shown_is_the_one_the_bus_took() {
        let mut app = crate::assemble_app(
            <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
            Default::default(),
        );
        let vehicle = crate::schedule::tests::script_test_vehicle(
            "{trigger:automatic_D}\n(L.L.Brake) 0.05 >\n{if}\n2 (S.L.antrieb_getr_gangvorwahl)\n{endif}\n{end}\n",
            "antrieb_getr_gangvorwahl\nBrake\n",
            "",
        );
        app.player = Some(crate::spawn::test_player(vehicle, vec![]));
        for (brake, shown) in [(0.0, "N"), (0.5, "D")] {
            let v = &mut app.player.as_mut().unwrap().vehicle;
            v.set_var("antrieb_getr_gangvorwahl", 1.0);
            v.set_var("Brake", brake);
            app.service_msg = None;
            assert!(app.shift_gear(true));
            app.gear_answer(0.05);
            assert!(
                app.service_msg.is_none(),
                "not before the script had its step"
            );
            app.gear_answer(0.06);
            assert_eq!(app.input.touch.gear, Some(shown));
            assert!(app.service_msg.take().unwrap().0.contains(shown));
            app.gear_answer(1.0);
            assert!(app.service_msg.is_none(), "told once");
        }
    }
}
