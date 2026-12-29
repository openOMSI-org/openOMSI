//! The touch screen's wheel and pedals as they were drawn up to 0.3.60, for who prefers them.

use crate::paint::Align;
use crate::{Atlas, Color, Fonts, Painter, Rect, Weight};
use glam::Vec2;

/// The wheel turned by `turn` (rad). Every part is drawn once, side by side: see-through shapes
/// over one another showed as darker patches.
pub fn wheel(
    pt: &mut Painter,
    t: (Vec2, f32),
    held: bool,
    turn: f32,
    (bg, mark): (Color, Color),
    u: f32,
) {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let (c, r) = t;
    let (rim_in, hub) = (r - 12.0 * u, 16.0 * u);
    let part = Color::rgba(230, 230, 230, if held { 0.95 } else { 0.8 });
    pt.circle(c, rim_in, bg);
    let half = 3.5 * u;
    for k in 0..3 {
        let d = Vec2::from_angle(turn + FRAC_PI_2 + k as f32 * TAU / 3.0 + PI);
        let n = d.perp() * half;
        let (p0, p1) = (
            c + d * hub,
            c + d * (rim_in * rim_in - half * half).max(0.0).sqrt(),
        );
        pt.convex(&[p0 + n, p1 + n, p1 - n, p0 - n], part);
    }
    pt.circle(c, hub, part);
    let top = turn - FRAC_PI_2;
    pt.arc(c, rim_in, r, top + 0.12, top + TAU - 0.12, part);
    pt.arc(c, rim_in, r, top - 0.12, top + 0.12, mark);
}

/// A pedal pressed `v` (0 .. 1), its name at its foot.
#[allow(clippy::too_many_arguments)]
pub fn pedal(
    pt: &mut Painter,
    atlas: &mut Atlas,
    fonts: &mut Fonts,
    r: Rect,
    v: f32,
    name: &str,
    (bg, fill, ink): (Color, Color, Color),
    u: f32,
) {
    pt.rounded(r, 12.0 * u, bg);
    if v > 0.0 {
        let pressed = Rect::new(r.x, r.bottom() - r.h * v, r.w, r.h * v);
        pt.rounded(pressed, 12.0 * u, fill.alpha(1.5));
    }
    let line = Color::rgba(230, 230, 230, 0.35);
    pt.rounded_border(r, 12.0 * u, 2.0 * u, line);
    for k in 1..5 {
        let y = r.y + r.h * k as f32 / 5.0;
        let (a, b) = (r.x + 12.0 * u, r.right() - 12.0 * u);
        pt.line(Vec2::new(a, y), Vec2::new(b, y), 2.0 * u, line.alpha(0.5));
    }
    let at = Vec2::new(r.center().x, r.bottom() - 10.0 * u);
    let (name, size) = (crate::tr(name), 11.0 * u);
    pt.text(
        atlas,
        fonts,
        &name,
        size,
        Weight::Bold,
        at,
        Align::Center,
        ink,
    );
}
