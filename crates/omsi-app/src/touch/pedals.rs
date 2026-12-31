//! The screen's pedals: how hard a finger presses them, and the colour that shows it.

use super::*;

/// The lower `v` (0 .. 1) of the pedal drawn in `r`, in the pedal's own outline.
pub(super) fn pressed(
    pt: &mut Painter,
    atlas: &mut Atlas,
    (name, png): (&'static str, &[u8]),
    r: Rect,
    v: f32,
    fill: Color,
) {
    let size = (r.w.round().max(4.0) as u32, r.h.round().max(4.0) as u32);
    let Some(mut shape) = atlas.silhouette(name, png, size.0, size.1) else {
        return;
    };
    // (made with the pedal, not at the first press while driving)
    if v <= 0.0 {
        return;
    }
    let v = v.min(1.0);
    shape.uv[1] = shape.uv[3] - (shape.uv[3] - shape.uv[1]) * v;
    let at = Vec2::new(r.x, r.bottom() - r.h * v);
    pt.sprite(shape, at, Vec2::new(r.w, r.h * v), fill);
}

/// How far a screen pedal is pressed with a finger at `at` of its height (0 its foot, 1 its
/// top): nothing in the rest zone, then a curve that gives the first part of the travel to
/// gentle presses (a car's pedal does the same with its progressive spring) - a soft brake
/// is a third of the way up, full braking the top.
pub(super) fn pedal_press(at: f32, rest: f32) -> f32 {
    let u = ((at - rest) / (1.0 - rest).max(0.05)).clamp(0.0, 1.0);
    if u >= 0.95 { 1.0 } else { u.powf(1.8) }
}

impl InputState {
    /// The pedals from where the fingers on them are: the higher up the pedal, the harder
    /// it is pressed - nothing at all in the rest zone at its foot (#1458: a finger put on the
    /// brake pressed a fifth of it at once, a hard stop where a gentle one was meant).
    /// `rest`: the rest zone's share of the pedal (Settings, `touch_pedal_deadzone`).
    pub(super) fn touch_pedals(&mut self, _p: Vec2, rest: f32) {
        let rest = rest.clamp(0.0, 0.4);
        let t = &mut self.touch;
        let depth =
            |r: Rect, y: f32| pedal_press(((r.bottom() - y) / r.h.max(1.0)).clamp(0.0, 1.0), rest);
        for f in &t.fingers {
            match f.role {
                Role::Throttle => t.throttle = depth(t.throttle_r, f.pos.y),
                Role::Brake => t.brake = depth(t.brake_r, f.pos.y),
                // (the clutch pushed in most of the way is in: the gearboxes want it at 1
                // to take a gear, see `pedal_ends`, and a thumb seldom sits at the top edge)
                // (the clutch as it was: no rest zone, straight up the pedal)
                Role::Clutch => {
                    let c = (0.2 + 0.8 * ((t.clutch_r.bottom() - f.pos.y) / t.clutch_r.h.max(1.0)))
                        .clamp(0.2, 1.0);
                    t.clutch = if c >= 0.75 { 1.0 } else { c };
                }
                _ => {}
            }
        }
    }
}
