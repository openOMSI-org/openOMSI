//! The bus as a badge on the maps, in place of the arrow (the `nav_badge` setting, #5110): a
//! dark tag with a bus and its plate, as the maps of live public transport show theirs, and a
//! point on its edge the way it heads. The other players' tags take their arrows' place too.

use super::panel::puck;
use super::roads::rects_overlap;
use super::{NavPlayer, Navigator, player_color};
use glam::Vec2;
use omsi_ui::paint::Align;
use omsi_ui::{Atlas, Color, Fonts, Painter, Rect, Weight};

const OWN: Color = Color::hex(0x2B3038);

/// A tag to draw: whose it is decides its colour and whether a bus stands in it.
struct Badge<'a> {
    text: &'a str,
    /// The way it heads on the screen: radians, clockwise from up.
    angle: f32,
    own: bool,
    fill: Color,
    scale: f32,
}

impl Badge<'_> {
    fn text_size(&self) -> f32 {
        11.0 * self.scale
    }

    /// The bus in it, with the gap to the text.
    fn icon_room(&self) -> f32 {
        if self.own { 17.0 * self.scale } else { 0.0 }
    }

    fn fitted(&self, fonts: &Fonts) -> String {
        fonts.fit(
            self.text,
            self.text_size(),
            Weight::Bold,
            110.0 * self.scale,
        )
    }

    /// The tag's place with its middle at `at`.
    fn rect(&self, fonts: &Fonts, at: Vec2) -> Rect {
        let text = self.fitted(fonts);
        let text = fonts.width(&text, self.text_size(), Weight::Bold);
        let w = text + self.icon_room() + 14.0 * self.scale;
        let h = 20.0 * self.scale;
        Rect::new(at.x - w * 0.5, at.y - h * 0.5, w, h)
    }

    fn draw(&self, ui: &mut Painter, atlas: &mut Atlas, fonts: &Fonts, at: Vec2) {
        let s = self.scale;
        let r = self.rect(fonts, at);
        ui.shadow(r, 7.0 * s, 5.0 * s, Color::rgba(0, 0, 0, 0.25));
        // (a white edge round the tag and its point, so that it stands out on every ground)
        for (r, edge, c) in [
            (r.inset(-1.5 * s), 2.0 * s, Color::WHITE),
            (r, 0.0, self.fill),
        ] {
            let [tip, a, b] = point(r, self.angle, s, edge);
            ui.tri(tip, a, b, c, c, c);
            ui.rounded(r, 6.0 * s, c);
        }
        let mut inner = r.pad(7.0 * s, 0.0);
        if self.own {
            let middle = Vec2::new(inner.x + 6.0 * s, at.y);
            ui.icon(atlas, "directions_bus", middle, 14.0 * s, Color::WHITE);
            inner = Rect::new(
                inner.x + self.icon_room(),
                inner.y,
                inner.w - self.icon_room(),
                inner.h,
            );
        }
        let (text, px) = (self.fitted(fonts), self.text_size());
        let white = Color::WHITE;
        ui.text_in(
            atlas,
            fonts,
            &text,
            px,
            Weight::Bold,
            inner,
            Align::Center,
            white,
        );
    }
}

impl Navigator {
    /// Where the bus's own badge stands with its middle at `at`; None with the arrow.
    pub(super) fn own_place(&self, at: Vec2, s: f32) -> Option<Rect> {
        let badge = Badge {
            text: self.badge.as_deref()?,
            angle: 0.0,
            own: true,
            fill: OWN,
            scale: s,
        };
        Some(badge.rect(&self.fonts, at))
    }

    /// The bus as an arrow, where it has no badge.
    pub(super) fn own_arrow(&self, ui: &mut Painter, at: Vec2, angle: f32, s: f32, c: Color) {
        if self.badge.is_none() {
            puck(ui, at, angle, 10.0 * s, c);
        }
    }

    /// The bus as a badge, if it has one: after the map's entry points and the chosen
    /// destinations, which would cover its text.
    pub(super) fn own_badge(&mut self, ui: &mut Painter, at: Option<Vec2>, angle: f32, s: f32) {
        let (Some(at), Some(text)) = (at, self.badge.as_deref()) else {
            return;
        };
        let badge = Badge {
            text,
            angle,
            own: true,
            fill: OWN,
            scale: s,
        };
        badge.draw(ui, &mut self.atlas, &self.fonts, at);
    }

    /// Another player as a badge with their name. False where there is no room for one, or
    /// badges are off: the arrow is drawn then.
    pub(super) fn player_badge(
        &mut self,
        ui: &mut Painter,
        player: &NavPlayer,
        at: Vec2,
        angle: f32,
        s: f32,
        taken: &mut Vec<Rect>,
    ) -> bool {
        let badge = Badge {
            text: &player.name,
            angle,
            own: false,
            fill: player_color(player),
            scale: s,
        };
        let r = badge.rect(&self.fonts, at);
        if self.badge.is_none() || taken.iter().any(|o| rects_overlap(o, &r)) {
            return false;
        }
        taken.push(r);
        badge.draw(ui, &mut self.atlas, &self.fonts, at);
        true
    }
}

/// The point on the edge of `r` towards `angle`: its tip and the two corners in the tag.
fn point(r: Rect, angle: f32, s: f32, edge: f32) -> [Vec2; 3] {
    let dir = Vec2::new(angle.sin(), -angle.cos());
    let side = Vec2::new(-dir.y, dir.x) * (6.0 * s + edge);
    // from the middle to the edge that way
    let reach = |half: f32, d: f32| half / d.abs().max(1e-4);
    let out = reach(r.w * 0.5, dir.x).min(reach(r.h * 0.5, dir.y));
    let base = r.center() + dir * (out - 4.0 * s);
    [
        r.center() + dir * (out + 7.0 * s + edge),
        base + side,
        base - side,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_point_stands_out_of_the_tag_the_way_the_bus_heads() {
        let r = Rect::new(100.0, 50.0, 60.0, 20.0);
        for (degrees, ahead) in [
            (0.0f32, Vec2::new(0.0, -1.0)),
            (90.0, Vec2::new(1.0, 0.0)),
            (180.0, Vec2::new(0.0, 1.0)),
            (225.0, Vec2::new(-1.0, 1.0).normalize()),
        ] {
            let [tip, a, b] = point(r, degrees.to_radians(), 1.0, 0.0);
            assert!(!r.contains(tip), "{degrees}: the tip is seen");
            let way = (tip - r.center()).normalize();
            assert!(way.dot(ahead) > 0.999, "{degrees}: {way}");
            assert!(
                r.contains((a + b) * 0.5),
                "{degrees}: it grows out of the tag"
            );
        }
    }
}
