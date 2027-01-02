//! The interface over the picture in the window's frame: the notes, the navigator, the
//! plugins' panels, the menus and the rest of the HUD.

use super::*;

impl App {
    pub(crate) fn graphics_popup_click(&mut self) {
        let hit = self
            .ui
            .as_ref()
            .and_then(|u| crate::ui::popup_choice_at(&u.popup_rects, self.input.cursor));
        match hit {
            Some(Some(apply)) => crate::game_lists::graphics_popup_choice(self, apply),
            Some(None) => crate::game_lists::dismiss_graphics_popup(self),
            None => {}
        }
    }
    fn frame_name_tags(&self, hud: [f32; 4]) -> Vec<crate::ui::NameTag> {
        let Some(s) = self.gfx.surface.as_ref() else {
            return Vec::new();
        };
        let h = hud[3];
        let mut tags = if self.settings.name_tags {
            let voice = self.sound.voice.as_ref();
            let speaks = |_name: &str, id: u32| voice.is_some_and(|v| v.speaks(id).is_some());
            let on_radio = |_name: &str, id: u32| {
                voice.is_some_and(|v| v.speaks(id) == Some(omsi_voice::Channel::Radio))
            };
            let rig = (self.settings.triple.enabled && !self.settings.vr_requested()).then(|| {
                self.settings.triple.zoomed(
                    s.config.width,
                    s.config.height,
                    self.cam.view_zoom.get(&self.view).copied().unwrap_or(1.0)
                        * self.cam.zoom_hold.factor,
                )
            });
            self.camera
                .as_ref()
                .map(|c| {
                    lan::name_tags(
                        &self.net.remotes,
                        self.net.lan.as_ref(),
                        c,
                        s.config.width as f32,
                        h,
                        rig.as_ref(),
                        &speaks,
                        &on_radio,
                    )
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        for (pos, _, _, _, _) in &mut tags {
            pos.0 -= hud[0];
        }
        tags
    }

    /// Where the notifications stand: over the navigator, or under it in a top corner;
    /// the MileZero card comes between them and it.
    fn frame_notice_anchor(rect: Option<[f32; 4]>, h: f32, mz_gap: f32) -> Option<[f32; 4]> {
        rect.map(|mut a| {
            if a[1] > h * 0.5 {
                a[1] -= mz_gap
            } else {
                a[3] += mz_gap
            }
            a
        })
    }

    /// The interface over the picture. The VR navigator's display (for the headset's
    /// picture).
    pub(super) fn frame_ui(&mut self, dt: f32) -> Option<crate::vr_navigator::Display> {
        // (the game menu's lines, for the interface below)
        let menu_lines = if self.menus.game_menu.is_some() {
            self.game_menu_items()
        } else {
            Vec::new()
        };
        // (the mirror editor's keys and the panel under the cursor, while it is on)
        let mirror_help = match (self.player.as_ref(), self.mirror_hud_size()) {
            (Some(p), Some(size)) => self.gfx.mirror_hud.help_lines(p, self.hud_cursor(), size),
            _ => Vec::new(),
        };
        let vr_nav_display = self.vr_nav_display();
        let vr_active = self.vr_active();
        // the interface over the picture
        // (the pages of an open settings window)
        let menu_tabs = match self.menus.list_kind.as_ref() {
            Some(k) if self.menus.chooser.is_some() => {
                crate::game_lists::page_titles(self, k).map(|(titles, selected)| {
                    (
                        titles
                            .into_iter()
                            .map(|title| omsi_ui::tr(&title).into_owned())
                            .collect(),
                        selected,
                    )
                })
            }
            _ => None,
        };
        if !(self.world.is_some() && self.renderer.is_some() && self.scene.is_some()) {
            return vr_nav_display;
        }
        // the photo mode: the photo and its panel, none of the game's interface
        if self.photo.is_some() {
            self.menus.game_panels.put_offer_away();
            if let (Some(scene), Some(r)) = (self.scene.as_mut(), self.renderer.as_ref()) {
                scene.overlays.clear();
                if let Some(ui) = self.ui.as_mut() {
                    ui.only_headset_pointer(r, scene, vr_active);
                }
            }
            self.frame_navigator(dt, [0.0, 0.0, 1.0, 1.0], vr_active, true, vr_nav_display);
            return vr_nav_display;
        }
        let (notes, ticket_notes, tooltip) = self.frame_notes(dt, mirror_help);
        let __t = Instant::now();
        // (the frame's overlays start empty; the notes are the interface's, in
        // Inter - OMSI's bitmap font HUD is the start menu's and the offscreen
        // pictures' only)
        if let Some(scene) = self.scene.as_mut() {
            scene.overlays.clear();
        }
        let hud = self
            .gfx
            .surface
            .as_ref()
            .map(|s| self.hud_viewport((s.config.width, s.config.height)))
            .unwrap_or([0.0, 0.0, 1.0, 1.0]);
        // (not under the open game menu: the pause menu's rail covers the left
        // edge, and the navigator's panel stood out from under it)
        let clean = self.clean_screen_shown();
        let nav_hidden =
            (!vr_active && self.menus.game_menu.is_some()) || self.trip_report_shown() || clean;
        // (a plugin's panel for the navigator's board, as tall as it was laid out last: the
        // navigator makes room for it and says where it goes - under its map, or the whole
        // frame for one that fills it, its map where the panel has it)
        if let Some(n) = self.menus.navigator.as_mut() {
            let docked = self.integrations.plugin_panels.docked;
            n.dock = docked.filter(|d| !d.frame).map(|d| d.height);
            n.frame_panel = docked.filter(|d| d.frame).map(|d| navigator::FramePanel {
                height: d.height,
                map: d.map.map(|m| navigator::FrameMap {
                    rect: m.rect,
                    cards: m.cards,
                }),
                background: d.background,
            });
        }
        self.frame_navigator(dt, hud, vr_active, nav_hidden, vr_nav_display);
        // the Lua plugins' panels (`omsi.ui`): over the picture and the navigator,
        // under the game's own interface; not under its menus
        let plugin_focus = crate::plugin_ui::focused(&self.integrations.plugins);
        self.frame_plugin_panels(dt, hud);
        // the game's own panels (the quick menu, the forms, ...: `game_panels`)
        self.step_exercises(dt);
        self.step_directions(dt);
        self.step_events();
        self.step_departure_check(dt);
        self.step_breakdown(dt);
        self.step_company_shifts(dt);
        self.step_barriers();
        self.frame_game_panels(dt, hud);
        // the mirror panels (Ctrl+M): over the picture and the navigator, under the notes
        // and the menus - drawn after them, they covered the pause menu (#1880)
        if self.cam.in_cab && !vr_active {
            if let (Some(r), Some(scene), Some(w)) = (
                self.renderer.as_ref(),
                self.scene.as_mut(),
                self.world.as_ref(),
            ) {
                self.gfx.mirror_hud.ensure_frame(r, scene);
                steps::push_mirror_hud(
                    &self.gfx.mirror_hud,
                    scene,
                    w,
                    hud,
                    (self.input.cursor.0 - hud[0], self.input.cursor.1),
                );
                (self.gfx.mirror_hud.parking).push(scene, hud, &self.settings.navigator_corner);
            }
        }
        self.frame_ui_draw(
            dt,
            hud,
            vr_active,
            plugin_focus,
            &notes,
            &ticket_notes,
            tooltip,
            menu_lines,
            menu_tabs,
        );
        if clean {
            if let Some(scene) = self.scene.as_mut() {
                scene.overlays.clear();
            }
        }
        // the pause menu, drawn with the launcher's toolkit over all of it
        self.frame_shell(dt);
        self.perf.profile.add(
            crate::profile_keys::ProfKey::Hud,
            __t.elapsed().as_secs_f64(),
        );
        vr_nav_display
    }

    /// What the game tells the driver (why the bus is not moving, the trip's end, the
    /// messages, the LAN and the passengers), turned into notifications when it starts
    /// (`ui::NoteWatch`); the editors' keys, for the top left corner while one is on; the
    /// ticket note for the right panel (when asked for); and the tooltip under the cursor.
    fn frame_notes(
        &mut self,
        dt: f32,
        mirror_help: Vec<String>,
    ) -> (
        Vec<String>,
        Vec<(String, crate::ui::NoticeKind)>,
        Option<String>,
    ) {
        use crate::ui::{NoticeKind, note_key};
        use omsi_hud::notes;
        // (key, text, kind): the key names the condition, whose text may carry a value
        let mut said: Vec<(String, String, NoticeKind)> = Vec::new();
        let mut say = |key: String, text: String, kind: NoticeKind| said.push((key, text, kind));
        // why the bus is not moving, whenever the throttle is pressed and nothing
        // happens: the things a driver checks first
        if let Some(p) = self.player.as_ref().filter(|_| self.settings.notes_driving) {
            for t in standing_reasons(&p.vehicle, &|a| {
                crate::diagnostics::rebound_key(&p.bindings, a)
            }) {
                say(note_key(&t), t, NoticeKind::Action);
            }
        }
        // the latest `$msg` of the player's bus scripts, which OMSI writes on the screen: a
        // note while the script keeps saying it and for a few seconds after (AI vehicles'
        // messages are not shown)
        let script_says = self
            .player
            .as_ref()
            .filter(|_| self.settings.notes_script)
            .and_then(|p| p.vehicle.host.fresh_message(SCRIPT_MESSAGE_SECS));
        // (one note whose text follows the script: a value it prints changes every frame)
        if let Some(text) = script_says {
            say(
                "bus script message".to_string(),
                text.to_string(),
                NoticeKind::Info,
            );
        }
        // what is under the cursor, in the player's language (the scripts only
        // know internal, mostly German names)
        let names = describe::names(&self.args.root, &self.settings.language);
        // next to the cursor (`ui`), when the setting asks for it
        let tooltip = self.menus.hover.as_ref().map(|h| names.control(h));
        // the editors' keys while one is on: help to look up, not news - they stay in the
        // corner as long as the editor does
        let mut lines: Vec<String> = mirror_help;
        if self.xr.vr_nav_edit.is_some() {
            lines.extend(crate::vr_navigator::EDIT_HELP.map(String::from));
        }
        if self.menus.editor.is_some() {
            lines.push("Object editor: click picks | drag moves | wheel turns (Shift lifts) | Del | C copy | V variant | Backspace undo | Ctrl+S save | Esc".into());
        }
        if let Some(d) = self
            .session
            .duty
            .as_ref()
            .filter(|d| d.trip_done() && self.settings.notes_trip)
        {
            let text = match d.trips.get(d.trip_index + 1) {
                Some(next) => format!(
                    "End of the trip. Next: {} to {}, from {} at {} (it starts by itself a minute before)",
                    if next.line.trim().is_empty() {
                        omsi_ui::tr("service trip").into_owned()
                    } else {
                        omsi_ui::tr("line {}").replacen("{}", &next.line, 1)
                    },
                    next.terminus
                        .strip_prefix(&format!("{} ", next.line))
                        .unwrap_or(&next.terminus),
                    next.stops.first().map(|s| s.name.trim()).unwrap_or("?"),
                    crate::schedule::hhmm(next.departure)
                ),
                None => "End of the duty: the tour's last trip is done".into(),
            };
            say(
                format!("trip end {}", d.trip_index),
                text,
                NoticeKind::Success,
            );
        }
        // the IBIS codes of the trip under way while the driver types it by hand (no Shift+U),
        // as the launcher showed them before the start (#3443)
        if let (Some(d), Some(p)) = (
            self.session
                .duty
                .as_ref()
                .filter(|_| self.settings.notes_trip),
            self.player.as_mut().filter(|p| !p.duty_typed),
        ) {
            if let Some((line, route)) = d.trips.get(d.trip_index).and_then(|t| p.ibis_hint(t)) {
                let text = omsi_ui::tr("IBIS: line {line}, route {route}")
                    .replacen("{line}", line, 1)
                    .replacen("{route}", route, 1);
                say(
                    format!("ibis codes {}", d.trip_index),
                    text,
                    NoticeKind::Info,
                );
            }
        }
        // the game's messages (a setting saved, a key to press, the bus not loaded): one
        // card each, while the message stands
        if let Some((msg, left)) = self.service_msg.as_mut() {
            *left -= dt;
            if *left > 0.0 {
                let english = omsi_ui::i18n::english(msg);
                let kind = notes::message_kind(&english);
                if self.settings.tells(notes::topic(&english, kind)) {
                    say(format!("message {msg}"), msg.clone(), kind);
                }
            }
        }
        self.service_msg = self.service_msg.take().filter(|(_, l)| *l > 0.0);
        let online = self.settings.tells(notes::Topic::Online);
        if let Some(lan) = self.net.lan.as_ref().filter(|_| online) {
            for t in lan::hud_lines(lan) {
                say(t.clone(), t, NoticeKind::Info);
            }
            if let Some(v) = self.sound.voice.as_ref() {
                for t in v.notices() {
                    say(t.clone(), t, NoticeKind::Info);
                }
                // our own key: what we are transmitting on, and who is talking to us
                let tr = |s: &str| omsi_ui::tr(s).into_owned();
                match v.transmitting() {
                    Some(omsi_voice::Channel::Radio) => say(
                        "voice transmit".into(),
                        tr("Voice: you are talking on the radio"),
                        NoticeKind::Action,
                    ),
                    Some(omsi_voice::Channel::Nearby) => say(
                        "voice transmit".into(),
                        tr("Voice: you are talking to the players nearby"),
                        NoticeKind::Action,
                    ),
                    None => {}
                }
                if self.settings.voice_talker_list {
                    for (id, name, channel) in &v.talking {
                        let how = match channel {
                            omsi_voice::Channel::Radio => tr("on the radio"),
                            omsi_voice::Channel::Nearby => tr("nearby"),
                        };
                        let name = if name.is_empty() {
                            format!("#{id}")
                        } else {
                            name.clone()
                        };
                        say(
                            format!("voice talker {id}"),
                            format!("{name} - {how}"),
                            NoticeKind::Info,
                        );
                    }
                }
            }
        }
        // (on the right the ticket note stays put for a head-tracked driver, instead of
        // becoming a notice that comes and goes on the left)
        let mut ticket_notes: Vec<(String, crate::ui::NoticeKind)> = Vec::new();
        if let Some(h) = self
            .session
            .humans
            .as_ref()
            .filter(|_| self.settings.notes_tickets)
        {
            let lines = ticket_note_lines(
                h.hint().as_deref(),
                h.request
                    .as_ref()
                    .map(|(name, value)| (name.as_str(), *value)),
                h.paid,
                h.change_due,
                self.settings.notes_change,
            );
            if self.settings.notes_tickets_right {
                ticket_notes.extend(lines);
            } else {
                for (text, kind) in lines {
                    say(text.clone(), text, kind);
                }
            }
        }
        // (the cursor no longer works the cab: how to have it back)
        if self.settings.tells(notes::Topic::HowTo)
            && crate::plugin_ui::focused(&self.integrations.plugins)
        {
            say(
                "plugin focus".into(),
                crate::plugin_ui::FOCUS_NOTE.into(),
                NoticeKind::Action,
            );
        }
        // (switched off, `Settings::notes`: the game keeps its hints to itself; the
        // server's, the plugins' and the update check's notifications still come)
        if !self.settings.notes {
            said.clear();
            ticket_notes.clear();
        }
        self.menus
            .note_watch
            .frame(dt, &said, &mut self.menus.notices);
        self.integrations.update_watch.tick(&mut self.menus.notices);
        let about = self.settings.note_topics;
        if let Some((before, text, left)) =
            omsi_lan::mods::upload::notice().filter(|_| about[notes::Topic::Online as usize])
        {
            self.menus.notices.retain(|n| n.text != before);
            crate::ui::push_notice(
                &mut self.menus.notices,
                crate::ui::Notice {
                    kind: crate::ui::NoticeKind::Info,
                    text,
                    left,
                    total: left,
                },
            );
        }
        for (player, bus) in self.net.remotes.another_bus.notes.drain(..) {
            let text = omsi_ui::i18n::tr_fill(
                "{player} drives {bus}, which you do not have: another bus is shown in its place",
                &[("{player}", &player), ("{bus}", &bus)],
            );
            crate::ui::push_notice(
                &mut self.menus.notices,
                crate::ui::Notice {
                    kind: crate::ui::NoticeKind::Info,
                    text,
                    left: 10.0,
                    total: 10.0,
                },
            );
        }
        for n in self.menus.notices.iter_mut() {
            n.left -= dt;
        }
        self.menus.notices.retain(|n| n.left > 0.0);
        (lines, ticket_notes, tooltip)
    }

    /// The navigator and OMSI 2's dynamic route arrows.
    fn frame_navigator(
        &mut self,
        dt: f32,
        hud: [f32; 4],
        vr_active: bool,
        nav_hidden: bool,
        vr_nav_display: Option<crate::vr_navigator::Display>,
    ) {
        let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) else {
            return;
        };
        // (on foot with no bus of one's own the navigator and the city map go on as well:
        // a walker who had deleted the bus could not open the map, #2118)
        let p = self.player.as_ref();
        let walking = self.session.on_foot.is_some();
        if let (Some(nav), Some(_), true) = (
            self.menus.navigator.as_mut(),
            self.gfx.surface.as_ref(),
            p.is_some() || walking,
        ) {
            let old_enabled = nav.enabled;
            let old_opacity = nav.opacity;
            // (the city map lies with the other panels, not on the cockpit's display)
            let cockpit = vr_active && !nav.map_open();
            nav.cockpit_display = cockpit;
            let flat = !vr_active && !crate::platform::touch_controls();
            nav.glass = self.settings.hud_look.on_screen(flat).glass;
            nav.hovered = nav.over_panel(self.input.cursor.0, self.input.cursor.1);
            if vr_active {
                nav.enabled = vr_nav_display.is_some_and(|d| d.placement.enabled);
                nav.opacity = vr_nav_display.map(|d| d.placement.opacity).unwrap_or(0.95);
            }
            if nav_hidden {
                nav.enabled = false;
            }
            nav.set_screen(p.and_then(|p| navigator::Screen::of_vehicle(&p.vehicle, &p.render)));
            if let Some(w) = self.world.as_ref() {
                nav.start_map(w.clone());
            }
            // stops beyond the loaded tiles: their places from the navigator's map
            if let (Some(places), Some(d)) = (nav.places(), self.session.duty.as_mut()) {
                if !self.session.duty_places {
                    self.session.duty_places = true;
                    d.learn_places(places);
                }
            }
            let (line, terminus, stops, trip) = navigator::duty_parts(self.session.duty.as_ref());
            if nav.screen_wants_history() {
                nav.set_completed_stops(self.session.duty.as_ref());
            }
            match (
                trip,
                self.session.schedule.as_ref(),
                self.session.traffic.as_ref(),
                self.world.as_ref(),
            ) {
                (Some((key, name)), Some(sch), _, _) if nav.map_net().is_some() => {
                    if nav.wants_route(&key, 0) {
                        let lanes = sch.trip_route_in(nav.map_net().unwrap(), &name);
                        let g = nav.global_version + (1 << 40);
                        nav.set_route(&key, lanes, true, g);
                    }
                }
                (Some((key, name)), Some(sch), Some(t), Some(w)) => {
                    if nav.wants_route(&key, t.lanes_generation) {
                        let (lanes, complete) = sch.trip_route(w, t, &name);
                        nav.set_route(&key, lanes, complete, t.lanes_generation);
                    }
                }
                _ => nav.clear_route(),
            }
            if let Some(sch) = self.session.schedule.as_ref() {
                if nav.map_net().is_some() && !nav.stop_names_learnt() {
                    nav.learn_stop_names(&sch.stop_names());
                }
            }
            // the timetable's vehicles the traffic does not drive, where the timetable has them
            // (the city map's; none at all with `nav_ai_all` off, #3082)
            if let (Some(sch), true) = (
                self.session.schedule.as_ref(),
                nav.show_ai && nav.show_ai_all && (nav.enabled || nav.map_open()),
            ) {
                let cars: Vec<(DVec3, String)> =
                    match self.session.traffic.as_ref().filter(|_| nav.live_due(dt)) {
                        Some(t) => t
                            .cars
                            .iter()
                            .filter(|c| !c.gone && c.bus.is_some())
                            .map(|c| (c.vehicle.position, c.vehicle.host.tt_line.clone()))
                            .collect(),
                        None => Vec::new(),
                    };
                let ground = self.world.as_ref().map(|w| w.data());
                nav.update_live(sch, self.clock.time, dt, &cars, &|p| {
                    ground.as_ref().is_some_and(|d| d.has_ground(p.x, p.y))
                });
            }
            // (a walker with no duty is what the map follows, no bus: the arrow)
            nav.badge = p
                .filter(|_| self.settings.nav_badge && (!walking || self.session.duty.is_some()))
                .map(|p| super::map_badge(p, line.as_deref()));
            let (outside_temp, inside_temp) = match p {
                Some(p) => vehicle_temperatures(p),
                None => {
                    let t = omsi_sim::host::ambient_weather().map_or(15.0, |w| w.0);
                    (t, t)
                }
            };
            // (on foot the map follows the walker, not the bus left standing - but on a duty it
            // stays the bus's: the route and the stops are the bus's, and walking round the bus
            // standing at a stop recalculated the route and moved the stops on, #2426)
            let (at, heading) = match (self.session.on_foot.as_ref(), p) {
                (Some(_), Some(p)) if self.session.duty.is_some() => {
                    (p.vehicle.position, p.vehicle.heading)
                }
                (Some(f), _) => (f.pos, f.heading),
                (None, Some(p)) => (p.vehicle.position, p.vehicle.heading),
                (None, None) => return,
            };
            let frame = navigator::NavFrame {
                traffic: self.session.traffic.as_deref(),
                touch: crate::platform::touch_controls(),
                players: self
                    .net
                    .lan
                    .as_ref()
                    .map(|l| crate::lan::nav_players(&self.net.remotes, l))
                    .unwrap_or_default(),
                bus: at,
                heading,
                speed_kmh: p.map_or(0.0, |p| p.vehicle.physics.velocity_kmh()),
                outside_temp,
                inside_temp,
                line,
                terminus,
                stops,
                delay: self
                    .session
                    .duty
                    .as_ref()
                    .zip(p)
                    .map(|(_, p)| p.vehicle.host.tt_delay as f64),
                passengers: self.session.humans.as_ref().map(|h| h.riding()),
                stop_requested: p.is_some_and(|p| p.vehicle.stop_requested()),
                time: self.clock.time,
                weekday: self.clock.weekday(),
                date: self.clock.date_code(),
                language: &self.settings.language,
                screen: if cockpit {
                    (1440.0, 1440.0)
                } else {
                    (hud[2], hud[3])
                },
                ui_scale: if cockpit { 1.0 } else { self.settings.ui_scale },
                follow_window: if cockpit {
                    true
                } else {
                    self.settings.ui_scale_window
                },
                dt,
                paused: self.paused,
                info_rect: self
                    .ui
                    .as_ref()
                    .and_then(|u| u.info_rect)
                    .filter(|_| !vr_active && self.settings.hud_look.places[0].is_none()),
                touch_gap: self
                    .input
                    .touch
                    .top_gap
                    .filter(|_| self.input.touch.enabled && !vr_active)
                    .map(|[l, r, b]| [l - hud[0], r - hud[0], b]),
            };
            nav.set_live_prediction(self.settings.live_timetable_prediction);
            nav.set_live_prediction_max_speed_kmh(self.settings.live_prediction_max_speed_kmh);
            let __tn = Instant::now();
            nav.frame_at(r, scene, &frame, hud[0]);
            nav.enabled = old_enabled;
            nav.opacity = old_opacity;
            self.perf.profile.add(
                crate::profile_keys::ProfKey::HudNavigator,
                __tn.elapsed().as_secs_f64(),
            );
            // OMSI 2's dynamic route arrows over the junctions ahead
            if nav.arrows && self.photo.is_none() {
                if let Some(w) = self.world.as_ref() {
                    let spots = nav.arrow_spots(
                        self.session.traffic.as_ref().map(|t| &t.net),
                        350.0,
                        &|id| w.data.peek().objects.get(&id).map(|p| (p.0, p.1[0])),
                    );
                    self.gfx.route_arrows.tick(dt, w, r, scene, &spots);
                }
            } else if self.gfx.route_arrows.any() {
                // (switched off in the menu or out of the photo: the ones standing go too)
                if let Some(w) = self.world.as_ref() {
                    self.gfx.route_arrows.clear(w, r, scene);
                }
            }
        }
        crate::game_lists::refresh_streets_when_read(self);
    }

    /// The Lua plugins' panels (`omsi.ui`).
    fn frame_plugin_panels(&mut self, dt: f32, hud: [f32; 4]) {
        let vr_active = self.vr_active();
        let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) else {
            return;
        };
        if let Some(plugin_ui) = self.integrations.plugins.as_ref().map(|p| p.ui.clone()) {
            let dpi = self
                .window
                .as_ref()
                .map_or(1.0, |w| w.scale_factor() as f32);
            let settings = &self.settings;
            let size = ui::size_factor(hud[3], dpi, settings.ui_scale, settings.ui_scale_window);
            let map_open = self.menus.navigator.as_ref().is_some_and(|n| n.map_open());
            let frame = crate::plugin_ui::PanelsFrame {
                hud,
                room: self.input.touch.free_room(hud),
                scale: dpi * size,
                hidden: self.menus.game_menu.is_some() || self.menus.chooser.is_some() || map_open,
                cursor: self.input.cursor,
                dt,
                backdrop: ui::backdrop(settings.ui_opacity),
                palette: crate::themes::palette(settings.is_light_theme()),
                navigator: self
                    .menus
                    .navigator
                    .as_ref()
                    .filter(|_| !vr_active)
                    .and_then(|n| n.screen_rect()),
                dock: self.menus.navigator.as_ref().and_then(|n| n.dock_slot).map(
                    |(r, scale, placed, frame)| crate::plugin_ui::Dock {
                        width: r[2],
                        room: r[3],
                        scale,
                        at: placed.then(|| glam::Vec2::new(r[0], r[1])),
                        frame,
                    },
                ),
            };
            let mut state = plugin_ui.borrow_mut();
            self.integrations
                .plugin_panels
                .frame(r, scene, &mut state, &frame);
        }
    }

    /// The cursor over the panels; far off them while a headset's pointer is on the cab.
    fn panel_cursor(&self) -> (f32, f32) {
        if self.vr_active() && !self.vr_panels_mouse() {
            (-1e4, -1e4)
        } else {
            self.input.cursor
        }
    }

    /// The game's own interface: the menus, the chat, the name tags, the notes, the
    /// timetable, the info bar, the tutorial.
    #[allow(clippy::too_many_arguments)]
    fn frame_ui_draw(
        &mut self,
        dt: f32,
        hud: [f32; 4],
        vr_active: bool,
        plugin_focus: bool,
        notes: &[String],
        ticket_notes: &[(String, crate::ui::NoticeKind)],
        tooltip: Option<String>,
        menu_lines: Vec<crate::app_impl::MenuLine>,
        menu_tabs: Option<(Vec<String>, usize)>,
    ) {
        let menu_lines: Vec<(&str, &str)> = menu_lines
            .iter()
            .map(|(id, label, _)| (*id, label.as_ref()))
            .collect();
        // (the steering cross and the notice anchor: before the renderer and the scene are borrowed)
        let steer_cross = self.steer_cross_point();
        let notice_rect = self
            .menus
            .navigator
            .as_ref()
            .filter(|_| !vr_active)
            .and_then(|n| n.screen_rect());
        let cursor = self.panel_cursor();
        self.refresh_perf_overlay();
        // (the pause menu is the launcher toolkit's, `frame_shell`, unless a headset shows it)
        let shell_menu = self.shell_takes_mouse();
        let covered = self.panels_covered();
        let tags = if self.renderer.is_some()
            && self.scene.is_some()
            && self.ui.is_some()
            && self.gfx.surface.is_some()
            // (placed for the window's camera, not for an eye)
            && !vr_active
        {
            self.frame_name_tags(hud)
        } else {
            Vec::new()
        };
        let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) else {
            return;
        };
        if let (Some(ui), Some(s)) = (self.ui.as_mut(), self.gfx.surface.as_ref()) {
            let scale = self
                .window
                .as_ref()
                .map(|w| w.scale_factor() as f32)
                .unwrap_or(1.0);
            let (w, h) = (hud[2], hud[3]);
            self.net.remotes.chat.disabled = !self.settings.chat;
            // The pause menu owns this area; a hovered chat field must not show through it.
            let chat = (self.net.lan.is_some() && self.settings.chat && !shell_menu).then(|| {
                ui::ChatView {
                    lines: &self.net.remotes.chat.lines,
                    typing: self.net.remotes.chat.typing.as_deref(),
                    error: self.net.remotes.chat.error(),
                    open_key: self
                        .input
                        .game_keys
                        .iter()
                        .find(|b| b.action.eq_ignore_ascii_case("chat_open"))
                        .map(|b| {
                            (b.scan_code != 0).then(|| {
                                crate::keys::key_name(b.scan_code as i64, b.modifier as i64)
                            })
                        })
                        .unwrap_or_else(|| Some("/".into())),
                }
            });
            ui.chat.hidden = self.net.remotes.chat.hidden;
            // the vehicle chooser shows its vehicles in the menu's place (the menu
            // scrolls a long list)
            // the name of the cab's switch under the cursor, unless the interface
            // covers the cab there (it read like a line of the menu over it)
            let (cx, cy) = cursor;
            let map_open = self.menus.navigator.as_ref().is_some_and(|n| n.map_open());
            let covered = self.menus.game_menu.is_some()
                || plugin_focus
                || self.xr.vr_nav_edit.is_some()
                || self.menus.chooser.is_some()
                || ui.chat.hovered
                || map_open
                || (!vr_active
                    && self
                        .menus
                        .navigator
                        .as_ref()
                        .is_some_and(|n| n.over_panel(cx, cy)));
            let dropdown = self
                .menus
                .dropdown
                .as_ref()
                .filter(|_| self.menus.chooser.is_some())
                .map(|d| ui::DropdownView {
                    row: d.row,
                    items: d.items.iter().map(|x| x.0.as_str()).collect(),
                    sel: d.sel,
                    top: d.top,
                    current: d.current,
                });
            let chooser_list = self
                .menus
                .admin_list
                .as_ref()
                .unwrap_or(&self.menus.vehicle_list);
            let (chooser_items, chooser_sel): (Vec<(&str, &str)>, Option<usize>) =
                match self.menus.chooser {
                    Some(sel) => {
                        let items = chooser_list
                            .iter()
                            .map(|(name, path)| (path.as_str(), name.as_str()))
                            .collect();
                        (items, Some(sel))
                    }
                    None => (Vec::new(), None),
                };
            // (the game menu's greyed-out lines: the timetable needs an active route)
            let menu_disabled: &[&str] = &[];
            let (menu_kind, menu_head, menu_preview) = crate::game_lists::menu_extras(
                self.menus.list_kind.as_ref(),
                self.menus.admin_list.as_deref(),
                chooser_sel,
                self.session
                    .schedule
                    .as_ref()
                    .or(self.session.timetable_book.as_ref()),
                self.clock.time,
            );
            crate::telemetry::publish(
                self.player.as_ref(),
                self.session.duty.as_ref(),
                self.session.humans.as_ref(),
                self.paused,
                self.session.schedule.as_ref(),
                self.session.traffic.as_ref(),
            );
            let mz_view = (self.settings.milezero && self.menus.game_menu.is_none()).then(|| {
                let m = &self.sound.milezero;
                let song = m.song().unwrap_or_default();
                let (cx, cy) = cursor;
                let over = ui
                    .mz
                    .rect
                    .is_some_and(|q| cx >= q[0] && cx < q[2] && cy >= q[1] && cy < q[3]);
                ui::MzView {
                    title: song.title,
                    artist: song.artist,
                    dj: song.dj,
                    sender: self
                        .session
                        .career
                        .driver
                        .as_ref()
                        .map(|d| d.name.trim().to_string())
                        .filter(|n| !n.is_empty() && !m.anonymous),
                    duration: song.duration,
                    light: self.settings.is_light_theme(),
                    art: song.cover,
                    elapsed: m.elapsed(),
                    playing: m.is_playing(),
                    loading: m.loading(),
                    quality: m.quality(),
                    volume: self.settings.milezero_volume,
                    typing: m.typing.clone(),
                    status: m.request_status(),
                    hover: over || m.typing.is_some() || m.dragging,
                }
            });
            let mz_gap = if mz_view.is_some() { ui.mz.extent } else { 0.0 };
            let nav_shown = self.menus.navigator.as_ref().filter(|n| n.enabled);
            let flat = !vr_active && !crate::platform::touch_controls();
            let look = self.settings.hud_look.on_screen(flat);
            let arrange = self.menus.hud_arrange && self.menus.game_menu.is_none();
            let frame = ui::Frame {
                scale,
                ui_scale: ui::size_factor(
                    h,
                    scale,
                    self.settings.ui_scale,
                    self.settings.ui_scale_window,
                ),
                opacity: ui::backdrop(self.settings.ui_opacity),
                light: self.settings.is_light_theme(),
                glass: look.glass,
                delay_box: look.delay_box,
                speed: self.player.as_ref().map_or(0.0, speed_kmh),
                stop_distance: nav_shown.and_then(|n| n.next_stop_distance()),
                sizes: self.settings.hud_sizes,
                places: look.places,
                arrange,
                width: w,
                height: h,
                cursor: (cursor.0 - hud[0], cursor.1),
                steer_cross: steer_cross.map(|(x, y)| (x - hud[0], y)),
                vr: vr_active,
                // (with the fingers: only while one holds a switch - the cursor stays where the
                // last finger was, and a switch there kept its name up in a corner)
                tooltip: tooltip.filter(|_| {
                    self.settings.tooltips
                        && !self.input.dragging
                        && !covered
                        && self.menus.game_menu.is_none()
                        && (!self.input.touch.enabled || self.input.touch.on_switch())
                }),
                tooltip_above: self.input.touch.enabled,
                // (the editors' keys; not over the city map, whose header they covered
                // once they stood on the timetable's line)
                notes: if !map_open && self.menus.game_menu.is_none() {
                    notes
                } else {
                    &[]
                },
                ticket_notes: if !map_open && self.menus.game_menu.is_none() {
                    ticket_notes
                } else {
                    &[]
                },
                fps: {
                    let rate = self.settings.show_fps || arrange;
                    let counted = rate || (look.developer && self.settings.perf_overlay_on());
                    let rate = counted.then(|| {
                        omsi_ui::performance::corner(
                            self.perf.fps,
                            Some(self.perf.generated.1),
                            r.upscaler_in_use(s.config.width, s.config.height),
                        )
                    });
                    let tag = look.developer.then(crate::devtools::version_tag);
                    match (rate, tag) {
                        (Some(rate), Some(tag)) => Some(format!("{rate} · {tag}")),
                        (rate, tag) => rate.or(tag),
                    }
                    .filter(|_| !covered)
                },
                developer: look.developer,
                perf: (self.settings.perf_overlay_on() && !covered).then_some(&self.perf.overlay),
                perf_detailed: self.settings.perf_overlay == "detailed",
                perf_touch: self
                    .input
                    .touch
                    .enabled
                    .then(|| self.input.touch.top_gap.map(|g| g[2])),
                touch_right: self.input.touch.right_side(),
                paused: self.paused,
                menu: match chooser_sel {
                    _ if shell_menu => None,
                    Some(k) => Some((k, &chooser_items[..])),
                    None => self.menus.game_menu.map(|k| (k, &menu_lines[..])),
                },
                menu_disabled,
                menu_kind,
                menu_head,
                menu_preview,
                pane_first: self
                    .menus
                    .pane_scroll
                    .filter(|p| Some(p.0) == chooser_sel)
                    .map(|p| p.1),
                menu_tabs,
                dropdown,
                // (the shell draws the popup itself; the old interface - a headset - here)
                graphics_popup: (!shell_menu).then_some(self.menus.graphics_popup).flatten(),
                menu_kbd: self.menus.menu_kbd,
                menu_top: self.menus.menu_top,
                // (a seat or view slider held: the view behind is seen changing, #2359)
                menu_peek: self.menus.menu_drag.filter(|k| {
                    chooser_items
                        .get(*k)
                        .is_some_and(|(id, _)| id.starts_with("seat") || *id == "fov")
                }),
                // (not over the city map, which has the stops and their times: it
                // covered the map's zoom and close buttons)
                timetable: ((self.menus.timetable || arrange) && !map_open && !covered)
                    .then(|| {
                        timetable_rows(
                            self.session.duty.as_ref(),
                            self.player.as_ref().map(|p| p.vehicle.host.tt_delay as f64),
                            self.menus
                                .navigator
                                .as_ref()
                                .and_then(|n| n.predicted_stop_times()),
                        )
                    })
                    .flatten(),
                info: ((self.menus.info_bar || arrange) && !covered).then(|| {
                    info_line(
                        &self.clock,
                        self.player.as_ref(),
                        self.session.duty.as_ref(),
                        self.session.humans.as_ref().map(|h| h.riding()),
                        self.session.career.metres,
                        nav_shown.and_then(|n| n.speed_limit),
                        InfoLook {
                            hud: look,
                            navigator_texts: nav_shown.is_some_and(|n| n.shows_texts()),
                        },
                    )
                }),
                info_room: self
                    .input
                    .touch
                    .info_room
                    .filter(|_| self.input.touch.enabled),
                notice_room: self.input.touch.notice_room(),
                tutorial: self
                    .menus
                    .tutorial
                    .as_ref()
                    .filter(|t| !t.hidden || crate::platform::touch_controls())
                    .filter(|_| self.menus.game_menu.is_none())
                    .and_then(|t| {
                        t.page().map(|p| {
                            (
                                p.title.as_str(),
                                p.text.as_str(),
                                p.image.as_deref(),
                                t.at,
                                t.pages.len(),
                            )
                        })
                    }),
                tutorial_folded: self.menus.tutorial.as_ref().is_some_and(|t| t.hidden),
                chat,
                chat_size: self.settings.chat_size,
                tags,
                notices: &self.menus.notices,
                // (with the on-screen controls in the corners: the top middle, over nothing)
                notice_anchor: Self::frame_notice_anchor(notice_rect, h, mz_gap)
                    .filter(|_| !crate::platform::touch_controls()),
                milezero: mz_view.as_ref(),
                nav_rect: notice_rect,
            };
            ui.draw_at(r, scene, &frame, dt, hud[0]);
        }
    }
}

fn speed_kmh(p: &crate::player::Player) -> f32 {
    p.vehicle.physics.velocity_kmh().abs()
}

/// The passenger's ticket information, in the order it is asked for, paid and owed. A hint
/// stands in for the request: OMSI shows one or the other at the cash desk.
fn ticket_note_lines(
    hint: Option<&str>,
    request: Option<(&str, f32)>,
    paid: Option<(f32, f32)>,
    change_due: Option<f32>,
    work_out: bool,
) -> Vec<(String, crate::ui::NoticeKind)> {
    use crate::ui::NoticeKind;
    let mut lines = Vec::new();
    if let Some(hint) = hint {
        lines.push((hint.to_string(), NoticeKind::Action));
    } else if let Some((name, value)) = request {
        let t = omsi_ui::tr("Passenger wants: {name}  {value:.2}")
            .replace("{name}", name)
            .replace("{value:.2}", &format!("{value:.2}"));
        lines.push((t, NoticeKind::Action));
    }
    if let Some((paid, value)) = paid {
        let line = if work_out {
            format!("paid: {paid:.2}  (change {:.2})", (paid - value).max(0.0))
        } else {
            format!("paid: {paid:.2}")
        };
        lines.push((line, NoticeKind::Info));
    }
    if let Some(owed) = change_due.filter(|_| work_out) {
        let t = omsi_ui::tr("Change due: {owed:.2}").replace("{owed:.2}", &format!("{owed:.2}"));
        lines.push((t, NoticeKind::Action));
    }
    lines
}

/// How long (seconds of play) a `$msg` of the player's bus scripts stays a note after the
/// script last said it.
const SCRIPT_MESSAGE_SECS: f64 = 4.0;

#[cfg(test)]
mod tests {
    #[test]
    fn the_ticket_note_keeps_the_request_and_the_change() {
        use crate::ui::NoticeKind::*;
        let lines = super::ticket_note_lines(
            None,
            Some(("Single", 2.5)),
            Some((5.0, 2.5)),
            Some(2.5),
            true,
        );
        assert_eq!(lines.len(), 3);
        assert!(lines[0].0.contains("Single") && lines[0].0.contains("2.50"));
        assert_eq!(lines[0].1, Action);
        assert_eq!(lines[1].0, "paid: 5.00  (change 2.50)");
        assert_eq!(lines[1].1, Info);
        assert!(lines[2].0.contains("2.50"));
        assert_eq!(lines[2].1, Action);
        // a hint takes the place of the request, but the money still goes on the panel
        // switched off: what was paid stays, what to give back is not said (#3111)
        let own = super::ticket_note_lines(None, None, Some((5.0, 2.5)), Some(2.5), false);
        assert_eq!(own, vec![("paid: 5.00".to_string(), Info)]);
        let hinted = super::ticket_note_lines(Some("Scan the ticket"), None, None, None, true);
        assert_eq!(hinted, vec![("Scan the ticket".to_string(), Action)]);
        assert!(super::ticket_note_lines(None, None, None, None, true).is_empty());
    }
}
