//! The buttons beside the wheel (horn, headlight flash, headlights, wipers) and the lever of an
//! automatic gearbox.

use super::layout::{dot, push};
use super::*;
use crate::app_impl::{SELECTOR, selector_place};
use omsi_input::touch_hud::TouchHud;

/// Shown by the game itself, so they leave a spot the player has given to another control.
pub(super) const GIVE_WAY: [&str; 4] = ["flash", "headlights", "wipers", "bus_kneel"];

/// Where a button `w` wide at `x` beside the control at `middle` goes: on its other side when
/// the screen ends before it.
pub(super) fn beside(x: f32, w: f32, middle: f32, screen: f32) -> f32 {
    if x + w * 0.25 > screen || x < w * 0.25 {
        2.0 * middle - x
    } else {
        x
    }
}

impl App {
    /// In a column right of the wheel; on a narrow screen, where the brakes are there, in a
    /// row above it.
    pub(super) fn touch_layout_beside_the_wheel(
        &self,
        b: &mut Vec<Button>,
        h: f32,
        pad: f32,
        u: f32,
    ) {
        let t = &self.input.touch;
        let Some(p) = self.player.as_ref() else {
            return;
        };
        let on = |names: &[&str]| {
            let lit = |n: &&str| p.vehicle.var(n).is_some_and(|v| v > 0.5);
            names.iter().any(lit)
        };
        let lights = on(&["lights_fern", "lights_abbl", "lights_main"]);
        let wipers = on(&["wiper_sw", "wiperrunning"]);
        let (r, step) = (19.0 * u, 44.0 * u);
        let narrow = t.size.0 < 600.0 * u;
        for (k, (btn, icon, on)) in [
            (Btn::Horn, "campaign", false),
            (Btn::Flash, "omsi_flash", false),
            (Btn::Headlights, "omsi_headlights", lights),
            (Btn::Wipers, "omsi_wipers", wipers),
        ]
        .into_iter()
        .enumerate()
        {
            let k = k as f32;
            let (x, y) = if narrow {
                let y = t.wheel_c.y - t.wheel_r - 50.0 * u - r;
                (t.wheel_c.x + (k - 1.5) * step, y)
            } else {
                let x = t.wheel_c.x + t.wheel_r + 12.0 * u + r;
                (x, h - pad - r - k * step)
            };
            dot(b, btn, (x, y, r), icon, on);
        }
    }

    /// The lever above the brakes' buttons, R at its top; the top of the pedals is returned.
    pub(super) fn touch_layout_lever(
        &self,
        b: &mut Vec<Button>,
        h: f32,
        pad: f32,
        u: f32,
        gears: &[(&'static str, &'static str)],
    ) -> f32 {
        let t = &self.input.touch;
        let script = self
            .player
            .as_ref()
            .and_then(|p| p.vehicle.var("antrieb_getr_gangvorwahl"));
        let engaged = SELECTOR[selector_place(script, t.gear)];
        let (w, cell) = (44.0 * u, 36.0 * u);
        let x = t.brake_r.x - 14.0 * u - 25.0 * u - w * 0.5;
        let top = h - pad - 122.0 * u - cell * gears.len() as f32;
        for (k, (action, letter)) in gears.iter().enumerate() {
            let rect = Rect::new(x, top + k as f32 * cell, w, cell);
            let btn = Btn::Gear(action, letter);
            push(b, btn, rect, "", letter, *letter == engaged, false);
        }
        t.throttle_r.y
    }

    pub(super) fn pick_gear(&mut self, action: &str, letter: &'static str) {
        self.input.touch.gear = Some(letter);
        self.vehicle_action(action, true);
        self.vehicle_action(action, false);
    }

    /// The finger `finger` slides the lever from `at` to the gear at the height `y`.
    pub(super) fn lever_follow(&mut self, finger: usize, at: Btn, y: f32) {
        let t = &mut self.input.touch;
        let Some(next) = t.lever_gear(y).filter(|g| *g != at) else {
            return;
        };
        t.fingers[finger].role = Role::Lever(next);
        if let Btn::Gear(action, letter) = next {
            crate::platform::buzz(12);
            self.pick_gear(action, letter);
        }
    }
}

impl Touch {
    /// The horn's button for a finger in the middle of the wheel.
    pub(super) fn horn_in_the_hub(&self, p: Vec2) -> Option<usize> {
        let hub = self.hub_horn
            && !self.editing()
            && self.on_the_wheel(p)
            && p.distance(self.wheel_c) <= self.wheel_r * 0.3;
        hub.then(|| self.buttons.iter().position(|b| b.btn == Btn::Horn))?
    }

    /// The lever's gear nearest to the height `y`.
    pub(super) fn lever_gear(&self, y: f32) -> Option<Btn> {
        let off = |b: &&Button| (b.rect.center().y - y).abs();
        self.buttons
            .iter()
            .filter(|b| self.lever && matches!(b.btn, Btn::Gear(..)))
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .map(|b| b.btn)
    }

    pub(super) fn give_way(&mut self, hud: &TouchHud) {
        for id in GIVE_WAY {
            if hud.controls.contains_key(id) {
                continue;
            }
            let Some(own) = self.box_of(id) else {
                continue;
            };
            let taken = hud.controls.iter().any(|(other, place)| {
                place.is_some()
                    && self
                        .box_of(other)
                        .is_some_and(|r| editor::overlap(own, r) > 0.0)
            });
            if taken {
                self.take_off(id);
            }
        }
    }
}

/// What the lever slides in.
pub(super) fn lever_track(pt: &mut Painter, r: Rect, glass: Color, u: f32) {
    pt.rounded(r, 14.0 * u, glass);
    pt.rounded_border(r, 14.0 * u, 1.0 * u, Color::rgba(255, 255, 255, 0.09));
}

/// A gear of the lever, the knob on the one engaged.
pub(super) fn lever_gear(
    pt: &mut Painter,
    atlas: &mut Atlas,
    fonts: &Fonts,
    b: &Button,
    (knob, ink): (Color, Color),
    u: f32,
) {
    if b.on {
        pt.rounded(b.rect.inset(3.0 * u), 11.0 * u, knob);
    }
    let (px, bold) = (15.0 * u, Weight::Bold);
    pt.text_in(atlas, fonts, &b.label, px, bold, b.rect, Align::Center, ink);
}
