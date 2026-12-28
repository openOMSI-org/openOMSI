//! The mode in which the mouse puts the panels over the picture where the player wants them.

use super::*;
use crate::game_lists::remember_setting;
use crate::ui::{PLACE_KEYS, SIZE_KEYS, place_at, place_text};

impl App {
    pub(crate) fn hud_arrange_start(&mut self) {
        self.close_game_menu();
        self.menus.clean_screen = false;
        self.menus.hud_arrange = true;
    }

    pub(crate) fn hud_arranging(&self) -> bool {
        self.menus.hud_arrange && self.menus.game_menu.is_none()
    }

    pub(super) fn hud_arrange_button(&mut self, pressed: bool) {
        if !pressed {
            if let Some((k, ..)) = self.menus.hud_drag.take() {
                let at = place_text(self.settings.hud_look.places[k]);
                remember_setting(PLACE_KEYS[k], &at);
                return;
            }
        }
        if self.hud_grip_button(pressed) {
            return;
        }
        let (x, y) = self.input.cursor;
        let under = self.ui.as_ref().and_then(|u| u.panel_at(x, y));
        match under.filter(|_| pressed) {
            Some((k, r)) => {
                let grab = [x - r[0], y - r[1]];
                self.menus.hud_drag = Some((k, grab, [r[2] - r[0], r[3] - r[1]]));
            }
            None => {
                self.navigator_button(pressed);
            }
        }
    }

    /// The panel held by the mouse follows it.
    pub(super) fn hud_arrange_move(&mut self) -> bool {
        let Some((k, grab, size)) = self.menus.hud_drag else {
            return false;
        };
        let (x, y) = self.hud_cursor();
        let screen = hover::hud_size(&self.settings, &self.gfx);
        self.settings.hud_look.places[k] = place_at([x - grab[0], y - grab[1]], size, screen);
        true
    }

    /// Nothing else on the screen is waiting for Escape or Backspace.
    fn hud_arrange_has_keys(&self) -> bool {
        self.hud_arranging()
            && self.menus.editor.is_none()
            && self.sound.milezero.typing.is_none()
            && !crate::lan::chat_open(&self.net.remotes)
            && !self.game_panels_mouse()
            && !self.integrations.plugin_focus()
            && !self.menus.navigator.as_ref().is_some_and(|n| n.map_open())
    }

    /// The mode's own keys; the others still drive the bus.
    pub(crate) fn hud_arrange_key(&mut self, code: KeyCode, pressed: bool) -> bool {
        if !self.hud_arrange_has_keys() || !matches!(code, KeyCode::Escape | KeyCode::Backspace) {
            return false;
        }
        if pressed && code == KeyCode::Escape {
            self.menus.hud_arrange = false;
        } else if pressed {
            self.settings.hud_look.places = [None; 3];
            self.settings.hud_sizes = [1.0; 3];
            for k in 0..3 {
                remember_setting(PLACE_KEYS[k], "");
                remember_setting(SIZE_KEYS[k], "1");
            }
            let (corner, size) = ("bottom-left", 1.0);
            self.settings.navigator_corner = corner.into();
            self.settings.nav_size = size;
            if let Some(n) = self.menus.navigator.as_mut() {
                n.put_back(corner, size);
            }
            remember_setting("navigator_corner", corner);
            remember_setting("nav_size", "1");
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use omsi_sim::ai_traffic::laws::TrafficLaws;

    #[test]
    fn the_mode_leaves_its_keys_to_whatever_is_being_typed() {
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.menus.game_menu = None;
        app.menus.hud_arrange = true;
        let moved = [Some([0.5, 0.5]); 3];
        app.settings.hud_look.places = moved;

        app.net.remotes.chat.typing = Some("helo".into());
        assert!(!app.hud_arrange_key(KeyCode::Backspace, true));
        assert!(!app.hud_arrange_key(KeyCode::Escape, true));
        app.net.remotes.chat.typing = None;

        app.sound.milezero.typing = Some("song".into());
        assert!(!app.hud_arrange_key(KeyCode::Backspace, true));
        app.sound.milezero.typing = None;

        app.menus.navigator = Some(omsi_navigator::Navigator::new(
            true,
            0.85,
            "bottom-left",
            &TrafficLaws::default(),
        ));
        app.menus.navigator.as_mut().unwrap().toggle_map();
        assert!(!app.hud_arrange_key(KeyCode::Escape, true));
        app.menus.navigator = None;

        assert!(app.menus.hud_arrange && app.settings.hud_look.places == moved);
        assert!(app.hud_arrange_key(KeyCode::Escape, true));
        assert!(!app.menus.hud_arrange);
        assert!(!app.hud_arrange_key(KeyCode::Backspace, true));
        assert_eq!(app.settings.hud_look.places, moved);
    }

    #[test]
    fn only_a_touch_screen_s_menu_covers_the_panels() {
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        for touch in [false, true] {
            app.input.touch.enabled = touch;
            app.menus.game_menu = None;
            assert!(!app.panels_covered());
            app.menus.game_menu = Some(0);
            assert_eq!(app.panels_covered(), touch);
        }
    }
}
