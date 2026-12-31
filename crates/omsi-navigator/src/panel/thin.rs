//! The navigator's texts in the thin glass look: written on the map, over a shade at its top
//! and bottom, in place of the cards.

use super::cards::{delay_text, strike, turn_icon};
use super::*;

/// The shade under the texts, the texts and the lesser ones, on the dark and the light map.
const DARK: [Color; 3] = [
    Color::rgba(8, 9, 11, 1.0),
    Color::WHITE,
    Color::rgba(255, 255, 255, 0.82),
];
const LIGHT: [Color; 3] = [
    Color::rgba(250, 250, 252, 1.0),
    Color::rgba(22, 24, 28, 1.0),
    Color::rgba(22, 24, 28, 0.78),
];

impl Navigator {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_thin_texts(
        &mut self,
        ui: &mut Painter,
        f: &NavFrame,
        wd: &Words,
        net: Option<&Network>,
        map: Rect,
        radius: f32,
        s: f32,
    ) {
        let pad = 13.0 * s;
        let [shade, ink, dim] = self.thin_colors();
        let (top_shade, bottom_shade) = if self.light {
            (0.85, 0.92)
        } else {
            (0.66, 0.8)
        };
        if self.next_turn.is_some() || self.street_here.is_some() {
            let top = Rect::new(map.x, map.y, map.w, 84.0 * s);
            ui.rounded_gradient(top, radius, shade.alpha(top_shade), shade.alpha(0.0));
            self.draw_thin_turn(ui, map, pad, s);
        }
        let bottom = Rect::new(map.x, map.bottom() - 108.0 * s, map.w, 108.0 * s);
        ui.rounded_gradient(bottom, radius, shade.alpha(0.0), shade.alpha(bottom_shade));
        let speed_w = self.draw_thin_speed(ui, f, net, map, pad, s);
        let room = map.w - 2.0 * pad - speed_w - 12.0 * s;
        let name_r = Rect::new(map.x + pad, map.bottom() - 52.0 * s, room, 22.0 * s);
        let note_r = Rect::new(map.x + pad, map.bottom() - 29.0 * s, room, 18.0 * s);
        let name_r = stop_request_icon(ui, &mut self.atlas, f.stop_requested, name_r, 0.75 * s);

        let mut closed = false;
        let mut delay = None;
        let (name, note, color) = if let Some(d) = self.destination.as_ref() {
            let color = if d.status == destination::DestinationStatus::Unreachable {
                shown(WARN)
            } else {
                dim
            };
            (d.name.clone(), self.destination_info(net), color)
        } else if let Some(st) = f.stops.first() {
            closed = st.closed.is_some();
            delay = f.delay;
            let pal = Palette {
                card_dim: dim,
                ..*style::palette(self.light)
            };
            let (note, color) = self.stop_note(st, wd, &pal);
            let name = if f.stops.len() == 1 {
                format!("{} · {}", st.name.trim(), omsi_ui::tr(wd.last_stop))
            } else {
                st.name.trim().to_string()
            };
            (name, note, color)
        } else {
            let end = f.terminus.clone().filter(|t| !t.trim().is_empty());
            (
                end.unwrap_or_else(|| wd.no_duty.to_string()),
                self.street_here.clone().unwrap_or_default(),
                dim,
            )
        };
        let name = self.fonts.fit(&name, 16.5 * s, Weight::Bold, name_r.w);
        let name_color = if closed { dim } else { ink };
        let w = self.thin_text(ui, &name, 16.5 * s, Weight::Bold, name_r, name_color);
        if closed {
            strike(ui, name_r.x, w, name_r, s, dim);
        }
        let late = delay.map(|d| {
            let (_, color) = delay_text(d, wd);
            let sign = if d < 0.0 { "-" } else { "+" };
            let secs = d.abs() as i64;
            let text = format!("{sign}{}:{:02}", secs / 60, secs % 60);
            let w = self.fonts.width(&text, 13.0 * s, Weight::Bold) + 26.0 * s;
            (text, color, w)
        });
        let late_w = late.as_ref().map_or(0.0, |l| l.2);
        let note = self
            .fonts
            .fit(&note, 13.0 * s, Weight::Medium, note_r.w - late_w);
        let w = self.thin_text(ui, &note, 13.0 * s, Weight::Medium, note_r, color);
        if let Some((text, color, late_w)) = late {
            let r = Rect::new(note_r.x + w + 26.0 * s, note_r.y, late_w, note_r.h);
            let color = if self.light {
                color
            } else {
                color.lighten(0.35)
            };
            let icon = Vec2::new(r.x - 9.5 * s, r.y + r.h * 0.5);
            ui.icon(&mut self.atlas, "timer", icon, 15.0 * s, color);
            self.thin_text(ui, &text, 13.0 * s, Weight::Bold, r, color);
        }
    }

    fn thin_colors(&self) -> [Color; 3] {
        if self.light { LIGHT } else { DARK }
    }

    fn draw_thin_turn(&mut self, ui: &mut Painter, map: Rect, pad: f32, s: f32) {
        let [_, ink, dim] = self.thin_colors();
        let x = map.x + pad;
        let room = map.w - 2.0 * pad;
        let Some((dir, angle, dist, street)) = self.next_turn.clone() else {
            let street = self.street_here.clone().unwrap_or_default();
            let r = Rect::new(x, map.y + 9.0 * s, room, 20.0 * s);
            let street = self.fonts.fit(&street, 14.0 * s, Weight::Bold, r.w);
            self.thin_text(ui, &street, 14.0 * s, Weight::Bold, r, ink);
            return;
        };
        let icon = Vec2::new(x + 12.0 * s, map.y + 23.0 * s);
        ui.icon(&mut self.atlas, turn_icon(dir, angle), icon, 28.0 * s, ink);
        let text = omsi_ui::units::Units::now().distance(dist);
        let r = Rect::new(x + 32.0 * s, map.y + 10.0 * s, room - 32.0 * s, 26.0 * s);
        self.thin_text(ui, &text, 20.0 * s, Weight::Bold, r, ink);
        if let Some(street) = street {
            let r = Rect::new(r.x, map.y + 35.0 * s, r.w, 18.0 * s);
            let street = self.fonts.fit(&street, 13.0 * s, Weight::Medium, r.w);
            self.thin_text(ui, &street, 13.0 * s, Weight::Medium, r, dim);
        }
    }

    /// Bottom right: the speed and its limit. Returns how wide they are.
    fn draw_thin_speed(
        &mut self,
        ui: &mut Painter,
        f: &NavFrame,
        net: Option<&Network>,
        map: Rect,
        pad: f32,
        s: f32,
    ) -> f32 {
        let [_, ink, dim] = self.thin_colors();
        let (speed, unit) = omsi_ui::units::Units::now().speed(f.speed_kmh.abs());
        let limit = self.find_speed_limit(f, net);
        let base = map.bottom() - 17.0 * s;
        let mut right = map.right() - pad;
        if let Some(v) = limit {
            let radius = 14.0 * s;
            let center = Vec2::new(right - radius, base - 10.5 * s);
            self.draw_limit_sign(ui, center, radius, v);
            right -= 2.0 * radius + 9.0 * s;
        }
        let warning = limit.is_some_and(|l| f.speed_kmh.abs() > l);
        let over = limit.is_some_and(|l| {
            f.speed_kmh.abs()
                > l * (1.0 + self.laws.speeding_tolerance_percentage)
                    + self.laws.speeding_tolerance_kmh
        });
        let color = if over {
            style::traffic(2).lighten(if self.light { 0.0 } else { 0.25 })
        } else if warning {
            style::traffic(1).lighten(if self.light { 0.0 } else { 0.25 })
        } else {
            ink
        };
        let at = Vec2::new(right, base);
        let (atlas, fonts) = (&mut self.atlas, &self.fonts);
        let unit_w = ui.text(
            atlas,
            fonts,
            unit,
            10.5 * s,
            Weight::Medium,
            at,
            Align::Right,
            dim,
        );
        let at = Vec2::new(right - unit_w - 4.0 * s, base);
        let speed = format!("{speed:.0}");
        ui.text(
            atlas,
            fonts,
            &speed,
            29.0 * s,
            Weight::Bold,
            at,
            Align::Right,
            color,
        );
        // (room for three figures, so that the stop's name does not move with the speed)
        let widest = fonts.width("000", 29.0 * s, Weight::Bold);
        map.right() - pad - at.x + widest
    }

    fn thin_text(
        &mut self,
        ui: &mut Painter,
        text: &str,
        px: f32,
        weight: Weight,
        r: Rect,
        c: Color,
    ) -> f32 {
        ui.text_in(
            &mut self.atlas,
            &self.fonts,
            text,
            px,
            weight,
            r,
            Align::Left,
            c,
        )
    }
}
