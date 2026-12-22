//! The left mouse button in the game: who takes the click, in order - the interface, the city
//! map, the world, the bus.

use super::mouse::drag_heading;
use super::*;

impl App {
    pub(super) fn left_now(&mut self, pressed: bool) {
        if self.xr.vr_nav_edit.is_some() {
            return;
        }
        // the object editor: the mouse picks and drags
        if self.menus.game_menu.is_none() && self.editor_mouse(pressed) {
            return;
        }
        // the MileZero card's volume slider let go: the volume is kept for the next game
        if !pressed && self.sound.milezero.dragging {
            self.milezero_drag_end();
            return;
        }
        if pressed && self.settings.milezero && self.milezero_click() {
            return;
        }
        // a trolleybus's pole in the mouse's hand: let go, or taken (see `trolley_mouse`)
        if pressed && self.menus.game_menu.is_none() && self.trolley_mouse_click() {
            return;
        }
        if self.hud_grip_button(pressed) || self.navigator_button(pressed) {
            return;
        }
        if pressed
            && self.ctrl_held()
            && self.view == "free"
            && self.menus.game_menu.is_none()
            && self.player.is_some()
        {
            self.move_bus_to_cursor();
            return;
        }
        // a click on the chat opens its input box (and is the chat's, not the cockpit's)
        if pressed && self.net.lan.is_some() && self.settings.chat {
            if self.ui.as_ref().map(|u| u.chat.hovered).unwrap_or(false) {
                self.net.remotes.chat.open();
                return;
            }
            // a click anywhere else leaves the line and goes on to the game
            self.net.remotes.chat.blur();
        }
        // in another player's bus: a passenger, whose clicks work nothing of it (they
        // went to the driver's game, which worked its switches for them)
        if self.view == "foot" && self.net.inside_remote.is_some() {
            return;
        }
        // a page (`[htmltexture]`) on a scenery object: pressed and released like the bus's own
        if self.html_object_click(pressed) {
            return;
        }
        if self.scenery_object_click_event(pressed) {
            return;
        }
        // on foot: the own bus's switches, doors and flaps from inside it or standing by it
        if self.view == "foot" && !self.foot_reaches_bus() {
            return;
        }
        #[cfg(windows)]
        if self.xr.vr.is_some()
            && self.input.mouse_drive
            && self.menus.game_menu.is_none()
            && matches!(self.view.as_str(), "driver" | "pax")
        {
            if !pressed {
                if let Some(player) = self.player.as_mut() {
                    player.release();
                }
                self.input.dragging = false;
            }
            return;
        }
        if self.cockpit_button(pressed) {
            return;
        }
        if pressed
            && self.view == "free"
            && !self.cam.ego
            && !self.input.dragging
            && self.menus.game_menu.is_none()
            && !self.mouse_steering_now()
        {
            self.free_camera_click();
        }
    }

    fn ctrl_held(&self) -> bool {
        self.input.keys.contains(&KeyCode::ControlLeft)
            || self.input.keys.contains(&KeyCode::ControlRight)
    }

    fn on_rails(&self) -> bool {
        self.player
            .as_ref()
            .is_some_and(|p| crate::rail_drive::is_rail(&p.vehicle.ty.def))
    }

    fn ground_under_cursor(&self) -> Option<glam::DVec3> {
        let (o, d, _) = self.cursor_ray_now()?;
        let world = self.world.clone()?;
        crate::placing::ground_hit(&world, o, d.as_dvec3(), 2000.0)
    }

    /// The MileZero card: its buttons, and a press on it goes no further.
    fn milezero_click(&mut self) -> bool {
        let (x, y) = self.input.cursor;
        let at =
            |r: Option<[f32; 4]>| r.is_some_and(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]);
        let (play, request, volume, card) =
            self.ui.as_ref().map_or((false, false, false, false), |u| {
                (
                    at(u.mz.play),
                    at(u.mz.request),
                    at(u.mz.volume),
                    at(u.mz.rect),
                )
            });
        if volume {
            self.sound.milezero.dragging = true;
            self.milezero_volume_at(x);
        } else if play {
            self.sound.milezero.want_play = !self.sound.milezero.want_play;
        } else if request {
            self.sound.milezero.typing = Some(String::new());
        }
        volume || play || request || card
    }

    /// A part of the interface pulled at its corner to size it: let go, or taken.
    fn hud_grip_button(&mut self, pressed: bool) -> bool {
        let (x, y) = self.input.cursor;
        if !pressed {
            if let Some((k, ..)) = self.menus.hud_resize.take() {
                crate::game_lists::remember_setting(
                    crate::ui::SIZE_KEYS[k],
                    &format!("{:.2}", self.settings.hud_sizes[k]),
                );
                return true;
            }
        }
        if pressed && self.menus.game_menu.is_none() && !self.clean_screen_shown() {
            if let Some((k, w0, shown)) = self.ui.as_ref().and_then(|u| u.grip_at(x, y)) {
                self.settings.hud_sizes[k] = shown;
                self.menus.hud_resize = Some((k, shown, [x, y], w0));
                return true;
            }
        }
        false
    }

    /// A click on the navigator opens the city map; while it is open the mouse is the map's
    /// (a click outside closes it).
    fn navigator_button(&mut self, pressed: bool) -> bool {
        let (x, y) = self.input.cursor;
        let clean = self.clean_screen_shown();
        let vr_active = self.vr_active();
        let Some(n) = self.menus.navigator.as_mut() else {
            return false;
        };
        if n.map_open() {
            self.city_map_button(pressed);
            return true;
        }
        self.menus.map_place_from = None;
        // (a click opens the city map, a drag moves the navigator: #940)
        if pressed && !vr_active && !clean && n.over_panel(x, y) {
            n.panel_press(x, y);
            return true;
        }
        if pressed {
            return false;
        }
        match n.panel_release() {
            Some(false) => n.toggle_map(),
            Some(true) => {
                let at = n.placement();
                self.settings.navigator_corner = at.clone();
                crate::game_lists::remember_setting("navigator_corner", &at);
                // (and its size, when it was pulled at its corner)
                if (n.size - self.settings.nav_size).abs() > 1e-3 {
                    self.settings.nav_size = n.size;
                    crate::game_lists::remember_setting("nav_size", &format!("{:.2}", n.size));
                }
            }
            None => return false,
        }
        true
    }

    fn city_map_button(&mut self, pressed: bool) {
        let (x, y) = self.input.cursor;
        let ctrl = self.ctrl_held();
        let alt = self.input.keys.contains(&KeyCode::AltLeft)
            || self.input.keys.contains(&KeyCode::AltRight);
        let Some(n) = self.menus.navigator.as_mut() else {
            return;
        };
        if pressed && alt && !ctrl {
            if let Some(at) = n.map_point(x, y) {
                if !self
                    .net
                    .lan
                    .as_ref()
                    .is_some_and(|l| l.role == omsi_net::Role::Client)
                {
                    n.toggle_map();
                }
                self.walk_to(at);
            }
        } else if pressed && ctrl {
            // Ctrl+click: the bus to the street nearest that point, as OMSI's map
            // window places vehicles
            self.menus.map_place_from = n.map_point(x, y).map(|at| (at, [x, y]));
        } else if let Some((from, press)) = self.menus.map_place_from.take().filter(|_| !pressed) {
            let facing = drag_heading(press, [x, y], from, n.map_point(x, y));
            if std::mem::take(&mut self.menus.teleport_pick) {
                n.toggle_map();
            }
            self.place_bus_facing(from, facing);
        } else if pressed {
            n.map_press(x, y);
        } else if n.map_release() {
            if !self.menus.teleport_pick {
                n.map_destination(x, y);
                return;
            }
            // after Esc → Move the bus the map is dragged to the place as ever, and
            // the click that lets go where it was pressed puts the bus there (the
            // press used to put it at once, so only what the map showed could be
            // chosen)
            if let Some(at) = n.map_point(x, y) {
                self.menus.teleport_pick = false;
                n.toggle_map();
                self.place_bus_at(at);
            }
        }
    }

    /// The map camera (F4): Ctrl+click on the ground puts the bus on the street nearest
    /// that point, as Ctrl+click on the city map does - OMSI's map view moves the vehicle
    /// to a place clicked as well (#1039). A rail vehicle stays on its track.
    fn move_bus_to_cursor(&mut self) {
        if self.on_rails() {
            self.service_msg = Some(("A rail vehicle cannot be moved off its track".into(), 3.0));
            return;
        }
        match self.ground_under_cursor() {
            Some(at) => {
                self.place_bus_facing(at.truncate(), self.camera.as_ref().map(|c| c.yaw as f64))
            }
            None => {
                self.service_msg =
                    Some(("Ctrl+click on the ground to move the bus there".into(), 3.0))
            }
        }
    }

    /// The button on the bus itself. True when something in it took the click whole.
    fn cockpit_button(&mut self, pressed: bool) -> bool {
        let precise = self.vr_active() && matches!(self.view.as_str(), "driver" | "pax");
        let (Some((o, d, spread)), Some(p)) = (self.cursor_ray_now(), self.player.as_mut()) else {
            return false;
        };
        let drag = std::mem::take(&mut self.input.drag_delta);
        p.occlude_controls = self.view == "outside";
        p.drawn_outside = !self.cam.in_cab;
        if !pressed {
            return self.cockpit_release(o, d, drag, precise);
        }
        if self.html_page_press(o, d) || self.take_from_desk(o, d) {
            self.input.dragging = false;
            return true;
        }
        if let Some(p) = self.player.as_mut() {
            self.input.dragging = if precise {
                p.click_precise(o, d, spread)
            } else {
                p.click(o, d, spread)
            }
            .is_some();
        }
        false
    }

    fn cockpit_release(
        &mut self,
        o: glam::DVec3,
        d: glam::Vec3,
        (dx, dy): (f32, f32),
        precise: bool,
    ) -> bool {
        let Some(p) = self.player.as_mut() else {
            return false;
        };
        if let Some((page, u, v)) = self.input.html_pressed.take() {
            let (u, v) = p
                .html_hit(o, d, &self.integrations.plugin_pointer)
                .filter(|h| h.0 == page)
                .map_or((u, v), |h| (h.1, h.2));
            p.html_pointer(
                page,
                u,
                v,
                omsi_sim::htmltex::PointerKind::Up,
                &mut self.integrations.plugin_pointer,
            );
            self.input.dragging = false;
            return true;
        }
        // CursorMoved and the release can arrive between redraws. Deliver the
        // last movement before `_off`, so a short adjustment is not lost or
        // mistaken for a stationary click on a drag-only control.
        if self.input.dragging && (dx != 0.0 || dy != 0.0) {
            p.drag(dx, dy);
        }
        if self.input.dragging && self.input.buttons_held.1 {
            p.release_keeping();
        } else if precise {
            p.release_precise();
        } else {
            p.release();
        }
        self.input.dragging = false;
        false
    }

    /// A page (`[htmltexture]`) of the bus pressed.
    fn html_page_press(&mut self, o: glam::DVec3, d: glam::Vec3) -> bool {
        let Some(p) = self.player.as_mut() else {
            return false;
        };
        let Some((page, u, v)) = p.html_hit(o, d, &self.integrations.plugin_pointer) else {
            return false;
        };
        p.release();
        p.html_pointer(
            page,
            u,
            v,
            omsi_sim::htmltex::PointerKind::Down,
            &mut self.integrations.plugin_pointer,
        );
        self.input.html_pressed = Some((page, u, v));
        true
    }

    /// A ticket torn off its block, or a ticket or a piece of money picked up from the desk.
    fn take_from_desk(&mut self, o: glam::DVec3, d: glam::Vec3) -> bool {
        let Some(p) = self.player.as_mut() else {
            return false;
        };
        // A tear-off ticket block: a ticket of its type torn off for the passenger.
        let ticket = self
            .session
            .humans
            .as_ref()
            .and(self.gfx.sim_view.people.ticket_blocks.as_ref())
            .and_then(|b| b.hit(o, d, &p.vehicle));

        if let Some(n) = ticket {
            log::info!("ticket block {n}: a ticket torn off");

            // Queue a physical ticket for the desk.
            if let Some(blocks) = self.gfx.sim_view.people.ticket_blocks.as_mut() {
                blocks.request_ticket(n);
            }

            p.vehicle.set_engine_var("GivenTicket", n as f32);
            p.vehicle
                .host
                .fired_triggers
                .push("ev_ticketsale_giveticket".into());
            return true;
        }
        // An individual ticket on the desk: picked up by the driver.
        let desk_ticket = self
            .session
            .humans
            .as_ref()
            .and(self.gfx.sim_view.people.ticket_blocks.as_ref())
            .and_then(|b| b.hit_desk_ticket(o, d, &p.vehicle));
        if let Some(instance) = desk_ticket {
            log::info!("individual ticket picked up by the driver");

            if let Some(blocks) = self.gfx.sim_view.people.ticket_blocks.as_mut() {
                blocks.request_remove_ticket(instance);
            }
            return true;
        }
        // A piece of money on the desk/change tray: picked up by the driver.
        if let Some((m, k)) = self
            .session
            .humans
            .as_mut()
            .and_then(|h| h.sim.money.as_mut())
            .and_then(|m| crate::money::money_hit(m, o, d, &p.vehicle).map(|k| (m, k)))
        {
            log::info!("a piece of money picked up");
            let coin_count = m
                .currency
                .as_ref()
                .map(|currency| currency.coins.len())
                .unwrap_or(0);
            let is_coin = m.placed.get(k).is_some_and(|piece| piece.2 < coin_count);
            m.take_coin(k);
            if is_coin {
                p.vehicle
                    .host
                    .fired_triggers
                    .push("ev_ticketsale_takemoney".into());
            }
            return true;
        }
        false
    }

    /// The map camera (F4): a click on the ground that worked nothing of the bus asks
    /// whether to move the bus there (`game_panels::move_here`).
    fn free_camera_click(&mut self) {
        // (a timetable bus: take control of it; any other AI vehicle: take it off the
        // road, #1453)
        match crate::game_panels::take_control::vehicle_under_cursor(self) {
            Some((id, true)) if crate::game_panels::take_control::ask(self, id) => return,
            Some((id, false)) if crate::game_panels::remove_car::ask(self, id) => return,
            _ => {}
        }
        if self.on_rails() {
            return;
        }
        if let Some(at) = self.ground_under_cursor() {
            crate::game_panels::ask_move(self, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::App;
    use clap::Parser;
    use winit::keyboard::KeyCode;

    fn app() -> App {
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.menus.game_menu = None;
        app
    }

    fn click_at(app: &mut App, x: f32, y: f32) {
        app.input.cursor = (x, y);
        app.on_left(true);
    }

    fn message(app: &App) -> Option<&str> {
        app.service_msg.as_ref().map(|m| m.0.as_str())
    }

    /// The card lies over the city map: a click on it is not the map's.
    #[test]
    fn a_click_on_the_milezero_card_goes_no_further() {
        let mut app = app();
        app.settings.milezero = true;
        app.menus.navigator = Some(omsi_navigator::Navigator::new(true, 0.85, "bottom-left"));
        app.menus.navigator.as_mut().unwrap().toggle_map();
        app.menus.map_place_from = Some((glam::DVec2::ZERO, [0.0, 0.0]));
        app.input.keys.insert(KeyCode::ControlLeft);
        let mut ui = crate::ui::Ui::new().unwrap();
        ui.mz.rect = Some([0.0, 0.0, 200.0, 100.0]);
        ui.mz.play = Some([10.0, 10.0, 30.0, 30.0]);
        ui.mz.request = Some([40.0, 10.0, 60.0, 30.0]);
        ui.mz.volume = Some([10.0, 60.0, 110.0, 80.0]);
        app.ui = Some(ui);
        let play = app.sound.milezero.want_play;

        click_at(&mut app, 20.0, 20.0);
        assert_eq!(app.sound.milezero.want_play, !play);
        click_at(&mut app, 50.0, 20.0);
        assert_eq!(app.sound.milezero.typing.as_deref(), Some(""));
        click_at(&mut app, 60.0, 70.0);
        assert!(app.sound.milezero.dragging);
        assert_eq!(app.settings.milezero_volume, 0.5);
        click_at(&mut app, 150.0, 50.0);
        assert!(app.menus.map_place_from.is_some(), "the map got the click");

        click_at(&mut app, 300.0, 50.0);
        assert!(app.menus.map_place_from.is_none(), "beside the card");
    }

    #[test]
    fn a_ctrl_click_in_the_map_camera_moves_the_bus_only() {
        let mut app = app();
        app.view = "free".into();
        app.input.keys.insert(KeyCode::ControlLeft);
        click_at(&mut app, 5.0, 5.0);
        assert_eq!(message(&app), None, "no bus to move");

        let v = crate::schedule::tests::script_test_vehicle("", "", "");
        app.player = Some(crate::spawn::test_player(v, vec![]));
        app.menus.game_menu = Some(0);
        click_at(&mut app, 5.0, 5.0);
        assert_eq!(message(&app), None, "the menu is open");
        app.menus.game_menu = None;
        app.on_left(false);
        assert_eq!(message(&app), None, "a release moves nothing");
        click_at(&mut app, 5.0, 5.0);
        assert_eq!(
            message(&app),
            Some("Ctrl+click on the ground to move the bus there")
        );
    }

    #[test]
    fn a_click_beside_the_open_city_map_never_reaches_the_bus() {
        let mut app = app();
        app.menus.navigator = Some(omsi_navigator::Navigator::new(true, 0.85, "bottom-left"));
        app.menus.map_place_from = Some((glam::DVec2::ZERO, [0.0, 0.0]));
        app.on_left(false);
        assert!(
            app.menus.map_place_from.is_none(),
            "dropped with the map shut"
        );

        app.menus.navigator.as_mut().unwrap().toggle_map();
        app.view = "free".into();
        let v = crate::schedule::tests::script_test_vehicle("", "", "");
        app.player = Some(crate::spawn::test_player(v, vec![]));
        app.input.keys.insert(KeyCode::ControlLeft);
        click_at(&mut app, 5.0, 5.0);
        assert_eq!(message(&app), None);
    }
}
