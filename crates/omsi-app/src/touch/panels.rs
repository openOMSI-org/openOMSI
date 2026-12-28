//! The plugins' panels and the game's own under the fingers.

use super::{Rect, Role, Touch, Vec2};

impl Touch {
    /// The part of `whole` (x, y, w, h) without a control, for the plugins' panels: the
    /// controls take a finger first, so a button of a panel under one could not be pressed.
    pub(crate) fn free_room(&self, whole: [f32; 4]) -> [f32; 4] {
        let Some([.., bar]) = self
            .top_gap
            .filter(|_| self.enabled && !self.panel && self.edit.is_none())
        else {
            return whole;
        };
        let round = |c: Vec2, r: f32| Rect::new(c.x - r, c.y - r, r * 2.0, r * 2.0);
        let wheel = if self.tilt { 0.0 } else { self.wheel_r };
        let controls = self.buttons.iter().map(|b| b.rect).chain([
            round(self.wheel_c, wheel),
            round(self.stick_c, self.stick_r),
            self.throttle_r,
            self.brake_r,
            self.clutch_r,
        ]);
        let gap = 6.0 * self.u;
        let [x0, y0, w, h] = whole;
        let y0 = y0.max(bar + gap);
        let (mut left, mut right, mut top) = (x0, x0 + w, whole[1] + h);
        for r in controls.filter(|r| r.w > 0.0 && r.center().y > bar) {
            if r.center().x < x0 + w * 0.5 {
                left = left.max(r.right() + gap);
            } else {
                right = right.min(r.x - gap);
            }
            top = top.min(r.y - gap);
        }
        let between = [left, y0, (right - left).max(0.0), whole[1] + h - y0];
        let above = [x0, y0, w, (top - y0).max(0.0)];
        let best = if between[2] * between[3] >= above[2] * above[3] {
            between
        } else {
            above
        };
        // (controls moved all over the screen leave no room worth the name)
        if best[2] < 200.0 * self.u || best[3] < 100.0 * self.u {
            return whole;
        }
        best
    }

    /// A finger has a panel already: its slider or drag is that finger's alone.
    fn panel_held(&self) -> bool {
        self.fingers.iter().any(|f| f.role == Role::Panel(true))
    }
}

impl crate::App {
    /// A finger down at `p`: a panel's when it is on one. Another finger on a panel meanwhile
    /// does nothing, and neither moves nor ends what the first one holds.
    pub(super) fn panel_finger(&mut self, p: Vec2) -> Option<Role> {
        if self.input.touch.panel_held() {
            let over = self.game_panels_mouse() || self.plugin_under(p.x, p.y);
            return over.then_some(Role::Panel(false));
        }
        (self.game_panel_touch(p.x, p.y) || self.plugin_touch(p.x, p.y))
            .then_some(Role::Panel(true))
    }

    /// The finger that holds a panel moved.
    pub(super) fn panel_follow(&mut self, p: Vec2) {
        self.input.cursor = (p.x, p.y);
        if !self.integrations.plugin_drag_move(p.x, p.y) {
            self.game_panel_drag(p.x);
        }
    }

    /// The game went to the background: no finger holds a panel any more, as its release may
    /// never come.
    pub(crate) fn panels_lost(&mut self) {
        self.panel_let_go();
        let fingers = &mut self.input.touch.fingers;
        fingers.retain(|f| !matches!(f.role, Role::Panel(_)));
    }
}
