use super::{Renderer, Scene, Ui};
use omsi_mapdraw::style;
use omsi_ui::Color;
use omsi_ui::vision::shown8;

#[derive(Clone, Copy, Debug)]
pub(super) struct Hud {
    pub card: [u8; 4],
    pub ink: [u8; 4],
    pub dim: [u8; 4],
    pub muted: [u8; 4],
    pub accent: [u8; 4],
    pub light: bool,
    pub glass: bool,
    pub delay_box: bool,
}

pub(super) const RADIUS: f32 = 14.0;
const GLASS_RADIUS: f32 = 10.0;
pub(crate) const SIZE_KEYS: [&str; 3] = ["info_size", "timetable_size", "perf_size"];

pub(crate) fn window_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(0.6, 2.0)
    } else {
        1.0
    }
}

pub(super) fn fit_cap(used: f32, rect: [f32; 4], room: [f32; 4]) -> f32 {
    let (w, h) = ((rect[2] - rect[0]).max(1.0), (rect[3] - rect[1]).max(1.0));
    let ratio = ((room[3] - rect[1]) / h).min((room[2] - room[0]) / w);
    (used * ratio).max(0.3)
}

/// [`fit_cap`] of a panel that `below` moves under the information bar where it would lie over
/// it. Growing into the bar's columns it went under it, shrank there, came back up and grew again.
fn steady_cap(
    used: f32,
    wanted: f32,
    rect: [f32; 4],
    room: [f32; 4],
    below: impl Fn(f32, f32, f32) -> f32,
) -> f32 {
    let cap = fit_cap(used, rect, room);
    let more = (rect[2] - rect[0]) * (cap.min(wanted) / used - 1.0).max(0.0);
    let top = below(rect[0] - more, rect[2] + more, rect[1]);
    if top <= rect[1] {
        return cap;
    }
    cap.min(fit_cap(
        used,
        [rect[0], top, rect[2], top + rect[3] - rect[1]],
        room,
    ))
}

fn grip_pixels(n: u32, s: f32, c: [u8; 4]) -> Vec<u8> {
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    for py in 0..n {
        for px in 0..n {
            let along = (n as f32 - px as f32 - 0.5) + (n as f32 - py as f32 - 0.5);
            let cover = [3.0, 7.0, 11.0]
                .iter()
                .map(|o| {
                    (0.7 * s + 0.5 - (along - o * s).abs() / std::f32::consts::SQRT_2)
                        .clamp(0.0, 1.0)
                })
                .fold(0.0, f32::max);
            let i = ((py * n + px) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[
                c[0],
                c[1],
                c[2],
                (c[3] as f32 * 0.7 * cover).round() as u8,
            ]);
        }
    }
    rgba
}
pub(super) const LINE: [u8; 4] = [226, 58, 52, 255];
pub(super) const WARN: [u8; 4] = [235, 170, 60, 255];
pub(super) const ON_TIME: [u8; 4] = [47, 168, 79, 255];
pub(super) const LATE: [u8; 4] = rgba(style::TRAFFIC[2]);
pub(super) const EARLY: [u8; 4] = rgba(style::TRAFFIC[0]);
/// The delay's plates on the information bar: solid, and dark enough for white text.
const ON_TIME_PLATE: [u8; 4] = [31, 122, 58, 255];
const LATE_PLATE: [u8; 4] = [179, 38, 30, 255];
const EARLY_PLATE: [u8; 4] = [138, 90, 0, 255];

const fn rgba(c: Color) -> [u8; 4] {
    let [r, g, b, a] = c.0;
    [
        (r * 255.0 + 0.5) as u8,
        (g * 255.0 + 0.5) as u8,
        (b * 255.0 + 0.5) as u8,
        (a * 255.0 + 0.5) as u8,
    ]
}

impl Hud {
    pub fn new(light: bool, glass: bool) -> Self {
        let pal = style::palette(light);
        Self {
            card: match (glass, light) {
                (false, _) => rgba(pal.card),
                (true, false) => [12, 13, 15, 163],
                (true, true) => [250, 250, 252, 184],
            },
            ink: rgba(pal.card_text),
            dim: match (glass, light) {
                (false, _) => rgba(pal.card_dim),
                (true, false) => [212, 212, 217, 255],
                (true, true) => [58, 58, 64, 255],
            },
            muted: if glass {
                if light {
                    [92, 92, 98, 255]
                } else {
                    [172, 172, 179, 255]
                }
            } else if light {
                [142, 142, 147, 255]
            } else {
                [118, 118, 124, 255]
            },
            accent: rgba(pal.route),
            light,
            glass,
            delay_box: false,
        }
    }

    pub fn thin_delay(&self, seconds: f32) -> [u8; 4] {
        shown8(match (seconds > 59.0, seconds < -59.0, self.light) {
            (true, _, false) => [255, 179, 92, 255],
            (true, _, true) => [160, 80, 0, 255],
            (_, true, false) => [140, 190, 255, 255],
            (_, true, true) => [0, 90, 200, 255],
            (_, _, false) => [134, 214, 152, 255],
            _ => [24, 116, 56, 255],
        })
    }

    pub fn shade(&self, toward: [u8; 4], k: f32, opacity: f32) -> [u8; 4] {
        let mix = |i: usize| {
            (self.card[i] as f32 + (toward[i] as f32 - self.card[i] as f32) * k).round() as u8
        };
        [
            mix(0),
            mix(1),
            mix(2),
            (self.card[3] as f32 * opacity.clamp(0.0, 1.0)).round() as u8,
        ]
    }
}

pub(super) fn text(c: [u8; 4]) -> [u8; 4] {
    [c[0], c[1], c[2], 0]
}

pub(super) fn tint(c: [u8; 4], alpha: u8) -> [u8; 4] {
    [c[0], c[1], c[2], alpha]
}

pub(super) fn delay_color(seconds: f32) -> [u8; 4] {
    shown8(if seconds > 59.0 {
        LATE
    } else if seconds < -59.0 {
        EARLY
    } else {
        ON_TIME
    })
}

/// The information bar's delay plate. It is opaque whatever the panels' opacity, so that
/// the delay reads over any cab while the rest of the bar stays see-through.
pub(super) fn delay_plate(seconds: f32) -> [u8; 4] {
    shown8(if seconds > 59.0 {
        LATE_PLATE
    } else if seconds < -59.0 {
        EARLY_PLATE
    } else {
        ON_TIME_PLATE
    })
}

impl Ui {
    pub(super) fn shown_size(&self, k: usize, size: f32) -> f32 {
        size.min(self.caps[k])
    }

    pub(super) fn hud_grip(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        k: usize,
        rect: [f32; 4],
        used: f32,
        f: &super::Frame,
        s: f32,
    ) {
        // (one put lower by the player moves up as it grows)
        let top = if f.places[k].is_some() { 0.0 } else { rect[1] };
        // (the classic stop list loses rows before it shrinks: its head and three of them)
        let list = k == 1 && !self.hud.glass;
        let least = if list { 200.0 * s } else { f32::MAX };
        let grown = [rect[0], top, rect[2], top + (rect[3] - rect[1]).min(least)];
        let room = [0.0, 0.0, f.width, f.height - 8.0 * s];
        let cap = if k == 0 || f.places[k].is_some() {
            fit_cap(used, grown, room)
        } else {
            steady_cap(used, f.sizes[k], grown, room, |x0, x1, top| {
                self.below_info(x0, x1, top, s)
            })
        };
        if (cap - self.caps[k]).abs() > cap.min(self.caps[k]) * 0.02 {
            self.caps[k] = cap;
        }
        if f.vr || crate::platform::touch_controls() {
            return;
        }
        self.grips[k] = Some((rect, 24.0 * s, used));
        let (cx, cy) = f.cursor;
        let hovered = cx >= rect[0] && cx <= rect[2] && cy >= rect[1] && cy <= rect[3];
        if self.hud.glass && !hovered && !f.arrange {
            return;
        }
        let n = (13.0 * s).round().max(8.0) as u32;
        let dim = self.hud.dim;
        let tex = self
            .text
            .cached(r, scene, ("\u{0}grip", n, dim), (n, n), || {
                grip_pixels(n, n as f32 / 13.0, dim)
            });
        let (x1, y1) = ((rect[2] - 4.0 * s).round(), (rect[3] - 4.0 * s).round());
        scene
            .overlays
            .push((tex, [x1 - n as f32, y1 - n as f32, x1, y1]));
    }

    pub fn grip_at(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        self.grips.iter().enumerate().find_map(|(k, g)| {
            let (r, zone, used) = (*g)?;
            (x > r[2] - zone && x <= r[2] && y > r[3] - zone && y <= r[3]).then_some((
                k,
                (r[2] - r[0]).max(100.0),
                used,
            ))
        })
    }

    pub(super) fn below_info(&self, x0: f32, x1: f32, top: f32, s: f32) -> f32 {
        match self.info_rect {
            Some(bar) if !self.info_moved && bar[0] < x1 && bar[2] > x0 => {
                top.max(bar[3] + 10.0 * s)
            }
            _ => top,
        }
    }

    pub(super) fn hud_card(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        rect: [f32; 4],
        radius: f32,
        opacity: f32,
        s: f32,
    ) {
        let card = self.hud.card;
        if self.hud.glass {
            let alpha = (card[3] as f32 * opacity.clamp(0.0, 1.3)).round() as u8;
            let radius = radius * GLASS_RADIUS / RADIUS;
            self.text.rounded(r, scene, rect, radius, tint(card, alpha));
            return;
        }
        let k = opacity.clamp(0.0, 1.0);
        self.text.shadow(
            r,
            scene,
            rect,
            radius,
            8.0 * s,
            2.0 * s,
            (42.0 * k).round() as u8,
        );
        self.text.rounded(
            r,
            scene,
            rect,
            radius,
            tint(card, (card[3] as f32 * k).round() as u8),
        );
    }

    /// The ticket note against the right edge, under the frame rate and the performance
    /// panel: one bounded card, for a driver looking at the ticket machine on their right.
    /// `top` is the ordinary corner; `perf_bottom` is used only when a note is drawn.
    /// Returns where the next panel on that side can start.
    pub(super) fn draw_right_notes(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &super::Frame,
        s: f32,
        top: f32,
        perf_bottom: Option<f32>,
    ) -> f32 {
        let px = (13.0 * s).round() as u32;
        let pad_x = 12.0 * s;
        let room = (360.0 * s).min(f.width * 0.4) - pad_x * 2.0;
        // The lines already carry their translation and their kind; translating again would
        // undo the values filled in by the game and lose the accent colour.
        let lines: Vec<(String, super::NoticeKind)> = f
            .ticket_notes
            .iter()
            .filter(|(text, _)| !text.trim().is_empty())
            .take(3)
            .map(|(text, kind)| (super::clip_to(&self.text, text, px as f32, room), *kind))
            .collect();
        if lines.is_empty() {
            return top;
        }
        let note_top = perf_bottom.unwrap_or(top);
        let lh = (px as f32 * 1.5).round();
        let pad_y = 8.0 * s;
        let w = lines
            .iter()
            .map(|(t, _)| self.text.width_raw(t, px as f32))
            .fold(0.0f32, f32::max)
            + pad_x * 2.0;
        let x0 = (f.width - w - 16.0 * s).max(16.0 * s);
        let h = pad_y * 2.0 + lh * lines.len() as f32;
        let y0 = self
            .below_info(x0, x0 + w, note_top, s)
            .min((f.height - h - 8.0 * s).max(note_top));
        self.hud_card(
            r,
            scene,
            [x0, y0, x0 + w, y0 + h],
            RADIUS * s,
            self.text.backdrop,
            s,
        );
        for (i, (t, kind)) in lines.iter().enumerate() {
            let (rgb, _) = kind.look();
            let l = self.text.label_op(
                r,
                scene,
                t,
                px,
                text(shown8([rgb[0], rgb[1], rgb[2], 255])),
                1.0,
            );
            let ly = (y0 + pad_y + lh * (i as f32 + 0.5) - l.h as f32 * 0.5).round();
            scene.overlays.push((
                l.tex,
                [x0 + pad_x, ly, x0 + pad_x + l.w as f32, ly + l.h as f32],
            ));
        }
        y0 + h + 10.0 * s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_follow_the_navigator_look() {
        let dark = Hud::new(false, false);
        let light = Hud::new(true, false);
        assert_eq!(dark.ink, [242, 242, 247, 255]);
        assert_eq!(light.ink, [28, 28, 30, 255]);
        assert_eq!(dark.card, [30, 30, 32, 240]);
        assert_eq!(light.card[..3], [255, 255, 255]);
        assert_eq!(LATE, [255, 69, 58, 255]);
        assert_eq!(dark.shade(dark.ink, 0.0, 1.0), dark.card);
        assert_eq!(
            light.shade([0, 0, 0, 255], 0.5, 0.5)[..],
            [128, 128, 128, 120]
        );
        assert_eq!(delay_color(120.0), LATE);
        assert_eq!(delay_color(-120.0), EARLY);
        assert_eq!(delay_color(30.0), ON_TIME);
        assert_eq!(delay_plate(120.0), LATE_PLATE);
        assert_eq!(delay_plate(-120.0), EARLY_PLATE);
        assert_eq!(delay_plate(30.0), ON_TIME_PLATE);
    }

    #[test]
    fn a_window_keeps_to_its_sizes_and_its_grip_draws_three_strokes() {
        assert_eq!(window_size(5.0), 2.0);
        assert_eq!(window_size(0.1), 0.6);
        assert_eq!(window_size(f32::NAN), 1.0);
        let px = grip_pixels(13, 1.0, [255, 255, 255, 255]);
        let alpha = |x: u32, y: u32| px[((y * 13 + x) * 4 + 3) as usize];
        assert!(alpha(12, 12) == 0 && alpha(0, 0) == 0);
        assert!(alpha(12, 10) > 100 && alpha(12, 6) > 100 && alpha(12, 2) > 100);
        assert_eq!(alpha(12, 8), 0);
    }

    #[test]
    fn a_window_too_tall_for_a_short_screen_is_shrunk_until_its_grip_is_on_it() {
        let screen = [0.0, 0.0, 1280.0, 712.0];
        let below_large_bar = 170.0;
        let tall = [600.0, below_large_bar, 1400.0, below_large_bar + 714.0];
        let cap = fit_cap(2.0, tall, screen);
        assert!(cap < 2.0 && cap >= 0.6);
        let h = 714.0 * cap / 2.0;
        let w = 800.0 * cap / 2.0;
        assert!(below_large_bar + h <= screen[3] + 0.5 && w <= screen[2]);
        let roomy = [600.0, 60.0, 900.0, 300.0];
        assert!(fit_cap(1.0, roomy, screen) > 2.0);
        assert!(fit_cap(2.0, [0.0, 700.0, 100.0, 900.0], screen) >= 0.3);
    }

    #[test]
    fn a_panel_beside_the_information_bar_keeps_its_size() {
        // (the stop list on a phone, 400 by 300 at its full size, the bar from 200 to 650)
        let below = |x0: f32, x1: f32, top: f32| {
            if x0 < 650.0 && x1 > 200.0 {
                top.max(130.0)
            } else {
                top
            }
        };
        let mut used = 1.0f32;
        let mut sizes = Vec::new();
        for _ in 0..12 {
            let (w, h) = (400.0 * used, 300.0 * used);
            let top = below(1000.0 - w, 1000.0, 40.0);
            let rect = [1000.0 - w, top, 1000.0, top + h];
            used = steady_cap(used, 1.0, rect, [0.0, 0.0, 1100.0, 322.0], below).min(1.0);
            sizes.push(used);
        }
        assert!((sizes[1] - 0.64).abs() < 1e-3, "{sizes:?}");
        assert!(
            sizes[1..].iter().all(|s| (s - sizes[1]).abs() < 1e-4),
            "{sizes:?}"
        );
    }
}
