//! What the cursor points at: the rays under it, the switch named, the cursor's shape.

use super::*;

/// A still cursor over a still view is looked under this often.
const HOVER_EVERY: std::time::Duration = std::time::Duration::from_millis(200);

/// The cursor's place and the view's direction; None without a camera.
type HoverKey = Option<(i32, i32, i32, i32)>;

/// What the cursor was last looked under for, and when.
#[derive(Default)]
pub(crate) struct HoverLook {
    key: HoverKey,
    at: Option<Instant>,
}

impl HoverLook {
    /// Whether to look under the cursor now: it moved, the view turned, or it is time again.
    pub(crate) fn due(&mut self, key: HoverKey, frame: u32, now: Instant) -> bool {
        let cursor = |k: HoverKey| k.map(|k| (k.0, k.1));
        // (the cab sways with the suspension: a view that only turned waits a few frames)
        let due = cursor(key) != cursor(self.key)
            || (key != self.key && frame % 6 == 0)
            || self.at.is_none_or(|at| now - at >= HOVER_EVERY);
        if due {
            *self = Self { key, at: Some(now) };
        }
        due
    }
}

impl App {
    pub(crate) fn hud_size(&self) -> (f32, f32) {
        hud_size(&self.settings, &self.gfx)
    }

    /// Where the interface lies in the window; an open menu has all of it, in a headset as well.
    pub(crate) fn hud_viewport(&self, size: (u32, u32)) -> [f32; 4] {
        if self.vr_active() && self.menus.game_menu.is_none() && self.menus.chooser.is_none() {
            settings::headset_viewport(size)
        } else {
            self.settings.hud_viewport(size)
        }
    }

    pub(crate) fn hud_cursor(&self) -> (f32, f32) {
        hud_cursor(&self.settings, &self.gfx, &self.input)
    }

    pub(crate) fn cockpit_cursor_ray(
        &self,
        cam: &Camera,
        size: (u32, u32),
    ) -> (glam::DVec3, glam::Vec3, f32) {
        #[cfg(windows)]
        if let Some(ray) = self
            .xr
            .vr
            .as_ref()
            .and_then(|vr| vr.cursor_ray(self.input.cursor.0, self.input.cursor.1, size))
        {
            return (ray.0, ray.1, ray.2 * 6.0);
        }
        if let Some(rig) = self.triple_rig(size) {
            let (o, d, spread) = rig.cursor_ray(cam, self.input.cursor, size);
            return (o, d, spread * 6.0);
        }
        let (o, d) = cursor_ray(
            cam,
            self.input.cursor.0,
            self.input.cursor.1,
            size.0 as f32,
            size.1 as f32,
        );
        (o, d, pixel_angle(cam, size.1 as f32) * 6.0)
    }

    /// The triple screen's rig as drawn this frame (the view's zoom applied), while it is on
    /// and no headset is asked for.
    pub(crate) fn triple_rig(&self, size: (u32, u32)) -> Option<omsi_render::TripleScreen> {
        triple_rig(&self.settings, &self.cam, &self.view, size)
    }

    /// The desktop ray under the cursor for placing and editing on the ground: the window's
    /// own projection, or the triple screen panel's under the cursor.
    pub(crate) fn world_cursor_ray(
        &self,
        cam: &Camera,
        size: (u32, u32),
    ) -> (glam::DVec3, glam::Vec3) {
        match self.triple_rig(size) {
            Some(rig) => {
                let (o, d, _) = rig.cursor_ray(cam, self.input.cursor, size);
                (o, d)
            }
            None => cursor_ray(
                cam,
                self.input.cursor.0,
                self.input.cursor.1,
                size.0 as f32,
                size.1 as f32,
            ),
        }
    }

    pub(crate) fn update_hover(&mut self) {
        let sim = self.player_to_drawn_pose();
        self.hover_now();
        self.player_back_to_sim_pose(sim);
    }

    fn hover_now(&mut self) {
        if self.xr.vr_nav_edit.is_some()
            || self.input.cursor_hidden.is_some()
            || self.trip_report_shown()
            || self.vr_cab_covered()
        {
            self.menus.hover = None;
            self.menus.hover_part = None;
            self.menus.hover_hand = false;
            return;
        }
        #[cfg(windows)]
        if !self.input.mouse_drive && self.xr.vr.is_some() {
            let surface = self
                .player
                .as_ref()
                .zip(self.camera.as_ref())
                .zip(self.gfx.surface.as_ref())
                .filter(|_| matches!(self.view.as_str(), "driver" | "pax"))
                .map(|((player, camera), window)| {
                    let (origin, direction, _) = self
                        .cockpit_cursor_ray(camera, (window.config.width, window.config.height));
                    (
                        player.surface_hit(origin, direction),
                        (player.vehicle.position, player.vehicle.body_rotation()),
                    )
                });
            if let Some(vr) = self.xr.vr.as_mut() {
                vr.set_cursor_surface(surface.as_ref().and_then(|s| s.0), surface.map(|s| s.1));
            }
        }
        let outside = self.view == "outside";
        if let Some(p) = self.player.as_mut() {
            p.occlude_controls = outside;
            p.drawn_outside = !self.cam.in_cab;
        }
        let ray = self.cursor_ray_now();
        let inside_placed = self.inside_placed_uid().is_some();
        let (found, hand) = if inside_placed && let Some(hit) = self.placed_hover(ray, false) {
            (hit.label.map(|ev| (ev, true)), true)
        } else {
            let (found, hand) = match (
                self.player.as_ref(),
                self.camera.as_ref(),
                self.gfx.surface.as_ref(),
            ) {
                (Some(p), Some(cam), Some(s))
                    if self.view != "free"
                        && (self.view != "foot" || self.foot_reaches_bus())
                        && !(self.vr_active()
                            && self.input.mouse_drive
                            && matches!(self.view.as_str(), "driver" | "pax")) =>
                {
                    let (o, d, spread) =
                        self.cockpit_cursor_ray(cam, (s.config.width, s.config.height));
                    p.hovered_part(o, d, spread)
                }
                // (in another player's bus nothing is offered: its switches are the driver's)
                _ => (None, false),
            };
            match if inside_placed {
                None
            } else {
                self.placed_hover(ray, hand)
            } {
                Some(hit) => (hit.label.map(|ev| (ev, true)), true),
                None => (found, hand),
            }
        };
        let (found, hand) = if hand {
            (found, true)
        } else if let (Some(w), Some((o, d, spread))) = (self.world.as_ref(), ray) {
            // Only a scenery hit needs a second ray through the entire bus for occlusion.
            if let Some(hit) = w
                .scenery_object_hit(o, d, crate::input_script::SCENERY_OBJECT_REACH, spread)
                .filter(|h| {
                    self.player
                        .as_ref()
                        .and_then(|p| p.opaque_body_hit(o, d))
                        .is_none_or(|t| t >= h.t)
                })
            {
                (Some((hit.event, true)), true)
            } else {
                (found, hand)
            }
        } else {
            (found, hand)
        };
        let (found, hand) = match self.ride_button_at_cursor() {
            Some(button) => (Some((button.2, true)), true),
            None => (found, hand),
        };
        // a ticket block or the change on the tray: they are clicked too (#2399)
        let hand = hand || (found.is_none() && self.over_desk_money());
        self.menus.hover_hand = hand;
        match found {
            Some((name, true)) => {
                self.menus.hover = Some(name);
                self.menus.hover_part = None;
            }
            Some((name, false)) => {
                self.menus.hover = None;
                self.menus.hover_part = Some(name);
            }
            None => {
                self.menus.hover = None;
                self.menus.hover_part = None;
            }
        }
        // the cursor itself says when it is over something that can be operated
        // (steering with the mouse: a cross, as OMSI shows it; turning the view with the
        // right button held: the four arrows OMSI shows then, #185)
        // (zooming with the mouse: the up-down arrows, Omsi's crSizeNS)
        // SIZENS only while the right button really zooms (with `alt_view`
        // it turns the view instead, and keeps the four arrows).
        let rmb_zoom = self.input.buttons_held.1
            && !self.input.mmb_held
            && !self.settings.alt_view
            && self.player.is_some()
            && self.input.both_drag.is_none()
            && matches!(self.view.as_str(), "driver" | "outside" | "pax" | "free");
        // 5 is the closed hand for a drag; 4 stays the up-down resize the right-button zoom
        // shows - they used to share a kind, so the software cursor drew a fist while zooming.
        let kind: u8 = if self.input.both_drag.is_some() && self.menus.game_menu.is_none() {
            5
        } else if rmb_zoom && self.menus.game_menu.is_none() {
            4
        } else if self.input.mouse_look && self.menus.game_menu.is_none() {
            3
        } else if self.input.mouse_drive
            && self.mouse_steers_in_view()
            && self.menus.game_menu.is_none()
        {
            2
        } else if self.menus.game_menu.is_some() {
            // (the game menu's own cursor: not overwritten here, or it flips back and forth)
            self.menu_cursor_kind()
        } else if self.menus.hover.is_some() || self.menus.hover_hand {
            1
        } else {
            0
        };
        self.set_cursor_kind(kind);
    }

    /// Whether the cursor is over a tear-off ticket block or the change lying on the tray of
    /// the player's bus, which a click works as `left_now` does.
    fn over_desk_money(&self) -> bool {
        if !matches!(self.view.as_str(), "driver" | "pax") {
            return false;
        }
        let (Some(p), Some(h), Some(cam), Some(s)) = (
            self.player.as_ref(),
            self.session.humans.as_ref(),
            self.camera.as_ref(),
            self.gfx.surface.as_ref(),
        ) else {
            return false;
        };
        let (o, d, _) = self.cockpit_cursor_ray(cam, (s.config.width, s.config.height));
        self.gfx
            .sim_view
            .people
            .ticket_blocks
            .as_ref()
            .is_some_and(|b| b.hit(o, d, &p.vehicle).is_some())
            || h.sim
                .money
                .as_ref()
                .is_some_and(|m| crate::money::money_hit(m, o, d, &p.vehicle).is_some())
    }

    /// Show the mouse cursor `kind` (0 arrow, 1 pointing hand, 2 cross, 3 arrows, 4 up-down resize, 5 closed hand).
    pub(crate) fn set_cursor_kind(&mut self, kind: u8) {
        if kind != self.input.cursor_kind {
            self.input.cursor_kind = kind;
            // (the mouse steering's blank cursor stays until the cursor is let go: shown then)
            if self.input.mouse_grab.blanked {
                return;
            }
            if let Some(w) = self.window.as_ref() {
                w.set_cursor(cursor_icon(kind));
            }
        }
    }

    /// The cursor over the open game menu: a pointing hand over what can be clicked (a line,
    /// a page, a control, the scroll bar), the closed hand while a slider or the scroll bar
    /// is held.
    pub(crate) fn menu_cursor_kind(&self) -> u8 {
        if self.menus.menu_drag.is_some()
            || self.menus.menu_scroll_drag
            || self.menus.dd_scroll_drag.is_some()
            || self.menus.pane_scroll_drag.is_some()
        {
            return 5; // the closed hand, not the kind 4 the zoom resize uses
        }
        let Some(u) = self.ui.as_ref() else { return 0 };
        let (x, y) = self.input.cursor;
        let inside = |r: &[f32; 4]| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3];
        let clickable = u.menu_scroll_thumb.is_some_and(|r| inside(&r))
            || u.menu_side.iter().any(|r| inside(r))
            || u.menu_pane.iter().any(|r| inside(r))
            || u.menu_pane_go.as_ref().is_some_and(|r| inside(r))
            || u.menu_time.iter().any(|r| inside(r))
            || u.menu_ctl.iter().flatten().any(|r| inside(r))
            || u.menu_rects
                .iter()
                .enumerate()
                .any(|(i, r)| inside(r) && !self.menu_item_off(i + u.menu_start));
        if clickable { 1 } else { 0 }
    }
}

/// The system cursor for a cursor `kind` (`App::set_cursor_kind`).
pub(crate) fn cursor_icon(kind: u8) -> winit::window::CursorIcon {
    match kind {
        5 => winit::window::CursorIcon::Grabbing,
        4 => winit::window::CursorIcon::NsResize,
        3 => winit::window::CursorIcon::Move,
        2 => winit::window::CursorIcon::Crosshair,
        1 => winit::window::CursorIcon::Pointer,
        _ => winit::window::CursorIcon::Default,
    }
}

/// The triple screen's panels as the view's zoom has them (None: no triple screen).
pub(crate) fn triple_rig(
    settings: &settings::Settings,
    cam: &ViewState,
    view: &str,
    size: (u32, u32),
) -> Option<omsi_render::TripleScreen> {
    (settings.triple.enabled && !settings.vr_requested()).then(|| {
        settings.triple.zoomed(
            size.0,
            size.1,
            cam.view_zoom.get(view).copied().unwrap_or(1.0) * cam.zoom_hold.factor,
        )
    })
}

/// With a triple screen, the frustum around all three panels for "nothing appears or
/// vanishes in sight": tangents of its half-angles, horizontal and vertical (None: the
/// window's own view is the whole picture).
pub(crate) fn sight_extent(
    settings: &settings::Settings,
    view: &crate::app::ViewPart<'_>,
    cam: &Camera,
    size: (u32, u32),
) -> Option<(f64, f64)> {
    let rig = triple_rig(settings, view.cam, view.view, size)?;
    let (tx, ty) = rig.view_extent(cam, size.0, size.1);
    Some((tx as f64, ty as f64))
}

fn hud_size_in_viewport(v: [f32; 4]) -> (f32, f32) {
    (v[2], v[3])
}

fn hud_cursor_in_viewport(cursor: (f32, f32), v: [f32; 4]) -> (f32, f32) {
    (cursor.0 - v[0], cursor.1 - v[1])
}

/// The HUD's width and height in the window (`App::hud_size`).
pub(crate) fn hud_size(settings: &settings::Settings, gfx: &GfxState) -> (f32, f32) {
    let v = gfx
        .surface
        .as_ref()
        .map(|s| settings.hud_viewport((s.config.width, s.config.height)))
        .unwrap_or([0.0, 0.0, 1.0, 1.0]);
    hud_size_in_viewport(v)
}

/// The cursor in the HUD's frame (`App::hud_cursor`): the window's, not `App::hud_viewport` of a
/// headset, where what asks for it (the arranging, the mirror panels) is off.
pub(crate) fn hud_cursor(
    settings: &settings::Settings,
    gfx: &GfxState,
    input: &InputState,
) -> (f32, f32) {
    let v = gfx
        .surface
        .as_ref()
        .map(|s| settings.hud_viewport((s.config.width, s.config.height)))
        .unwrap_or([0.0, 0.0, 0.0, 0.0]);
    hud_cursor_in_viewport(input.cursor, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_cursor_is_looked_under_at_its_pace_in_and_out_of_the_cab() {
        let start = Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        let mut look = HoverLook::default();
        let cab = Some((10, 20, 0, 0));
        assert!(look.due(cab, 1, at(0)), "the first time");
        assert!(!look.due(cab, 2, at(1)));
        assert!(look.due(Some((11, 20, 0, 0)), 3, at(2)), "the cursor moved");
        let turned = Some((11, 20, 5, 0));
        assert!(!look.due(turned, 5, at(3)), "a turned view waits");
        assert!(look.due(turned, 6, at(4)));
        // no camera: once at the change, then five times a second, not at every frame
        assert!(look.due(None, 7, at(5)));
        assert!((8..200).all(|n| !look.due(None, n, at(n.into()))));
        assert!(look.due(None, 200, at(205)));
        assert!(!look.due(None, 201, at(206)));
        assert!(look.due(turned, 202, at(207)), "back in the cab");
        assert!(!look.due(turned, 203, at(208)));
    }

    #[test]
    fn hud_cursor_matches_the_drawn_ultrawide_viewport() {
        let s = settings::Settings::from_text("hud_safe_area=1\n");
        let v = s.hud_viewport((3440, 1440));
        if crate::platform::MOBILE {
            assert_eq!(v, [0.0, 0.0, 3440.0, 1440.0]);
        } else {
            assert_eq!(v, [440.0, 0.0, 2560.0, 1440.0]);
            assert_eq!(hud_size_in_viewport(v), (2560.0, 1440.0));
        }
        // a point 123 px into the drawn HUD is 123 px into it for hit-testing too
        assert_eq!(
            hud_cursor_in_viewport((v[0] + 123.0, v[1] + 77.0), v),
            (123.0, 77.0)
        );
        // by default the interface is edge to edge, so the cursor is not shifted
        let full = settings::Settings::from_text("").hud_viewport((3440, 1440));
        assert_eq!(full, [0.0, 0.0, 3440.0, 1440.0]);
        assert_eq!(hud_cursor_in_viewport((123.0, 77.0), full), (123.0, 77.0));
    }
}
