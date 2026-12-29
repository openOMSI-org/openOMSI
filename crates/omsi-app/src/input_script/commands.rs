//! The longer commands of an `OMSI_INPUT` script (see `run_input_script`).

use super::*;

impl App {
    pub(super) fn script_behind(&mut self, back: f64) {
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
                crate::admin::teleport(self, glam::DVec3::new(at.x, at.y, o.z0.max(0.0)), heading);
            }
            None => log::info!("input script: behind - no moving AI car within 400 m"),
        }
    }

    pub(super) fn script_wheel(&mut self, n: f32) {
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

    pub(super) fn script_click(
        &mut self,
        event_loop: &ActiveEventLoop,
        press: bool,
        release: bool,
    ) {
        if self.game_panels_mouse() && !self.trip_report_shown() {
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

    pub(super) fn script_both_buttons(&mut self, down: bool) {
        if down {
            self.input.buttons_held = (true, true);
            let started = self.start_both_drag();
            log::info!("input script: both buttons: zoom drag {started}");
        } else {
            self.input.buttons_held = (false, false);
            self.input.both_drag = None;
            log::info!(
                "input script: both buttons up: zoom {:?}, orbit {:.1}",
                self.cam.view_zoom.get(&self.view),
                self.cam.orbit_dist(self.player.as_ref())
            );
        }
    }

    pub(super) fn script_menu(&mut self, event_loop: &ActiveEventLoop, arg: &str) {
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
                        h.people_in(crate::humans::BusId::Ai(crate::humans::placed_bus_id(
                            q.uid,
                        )))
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

    pub(super) fn log_clock(&self) {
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

    pub(super) fn log_pose(&self) {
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

    pub(super) fn log_mouse(&self) {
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

    pub(super) fn log_variable(&self, arg: &str) {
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
}
