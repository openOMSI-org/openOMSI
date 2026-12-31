//! The lever of an automatic gearbox, and the buttons that leave their spot to the player's own.

use super::layout::push;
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

impl Touch {
    /// Where messages go: between the buttons along the top, or under them when too narrow.
    pub(crate) fn notice_room(&self) -> Option<[f32; 3]> {
        const NARROWEST: f32 = 200.0;
        let under = self.info_room.filter(|_| self.enabled)?;
        let Some([left, _, bottom]) = self.top_gap else {
            return Some(under);
        };
        let (right, top) = self
            .buttons
            .iter()
            .map(|b| b.rect)
            .filter(|r| r.x > left && r.y < bottom)
            .fold((self.size.0 * 0.75, bottom), |(x, y), r| {
                (r.x.min(x), r.y.min(y))
            });
        let right = right - 6.0 * self.u;
        if right - left >= NARROWEST * self.u && top < bottom {
            Some([left, right, top])
        } else {
            Some(under)
        }
    }

    /// The horn in the middle of the wheel needs no picture; anywhere else it has one.
    pub(super) fn plain_hub(&self) -> Option<usize> {
        if self.editing() || self.tilt || self.wheel_r <= 0.0 {
            return None;
        }
        self.buttons
            .iter()
            .position(|b| b.btn == Btn::Horn && b.rect.center().distance(self.wheel_c) < 1.0)
    }
}

impl App {
    /// Whether the headlights and the wipers are on.
    pub(super) fn lights_and_wipers(&self) -> [bool; 2] {
        [
            &["lights_fern", "lights_abbl", "lights_main"][..],
            &["wiper_sw", "wiperrunning"][..],
        ]
        .map(|names| {
            let p = self.player.as_ref();
            let lit = |n: &&str| p.and_then(|p| p.vehicle.var(n)).is_some_and(|v| v > 0.5);
            names.iter().any(lit)
        })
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
    (knob, line, ink): (Color, Color, Color),
    u: f32,
) {
    if b.on {
        let r = b.rect.inset(3.0 * u);
        pt.rounded(r, 11.0 * u, knob);
        pt.rounded_border(r, 11.0 * u, 1.5 * u, line);
    }
    let (px, bold) = (15.0 * u, Weight::Bold);
    pt.text_in(atlas, fonts, &b.label, px, bold, b.rect, Align::Center, ink);
}
