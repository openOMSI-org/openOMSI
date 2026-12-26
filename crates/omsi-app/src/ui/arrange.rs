//! Where the player put the panels over the picture, and the mode in which they do so.

use super::*;

pub(crate) const PLACE_KEYS: [&str; 3] = ["info_at", "timetable_at", "perf_at"];

/// A panel's place as shares of the room left beside and above it; `None`: its own place.
pub(crate) type Place = Option<[f32; 2]>;

pub(crate) fn read_place(text: &str) -> Place {
    let (x, y) = text.split_once(',')?;
    let share = |v: &str| v.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    Some([share(x)?.clamp(0.0, 1.0), share(y)?.clamp(0.0, 1.0)])
}

pub(crate) fn place_text(place: Place) -> String {
    place.map_or(String::new(), |[x, y]| format!("{x:.3},{y:.3}"))
}

/// The place of a panel of `size` whose top left corner is dragged to `at`.
pub(crate) fn place_at(at: [f32; 2], size: [f32; 2], screen: (f32, f32)) -> Place {
    let share = |p: f32, room: f32| {
        if room > 0.0 {
            (p / room).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    Some([
        share(at[0], screen.0 - size[0]),
        share(at[1], screen.1 - size[1]),
    ])
}

impl Ui {
    /// The top left corner of panel `k`: where the player put it, else `own`.
    pub(super) fn placed(f: &Frame, k: usize, own: (f32, f32), size: (f32, f32)) -> (f32, f32) {
        let room = |whole: f32, part: f32| (whole - part).max(0.0);
        match f.places[k] {
            Some([x, y]) => (
                (x * room(f.width, size.0)).round(),
                (y * room(f.height, size.1)).round(),
            ),
            None => own,
        }
    }

    /// The panel under the mouse, with its rectangle.
    pub fn panel_at(&self, x: f32, y: f32) -> Option<(usize, [f32; 4])> {
        let inside = |r: &[f32; 4]| x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
        self.grips
            .iter()
            .enumerate()
            .rev()
            .find_map(|(k, g)| g.map(|g| (k, g.0)).filter(|(_, r)| inside(r)))
    }

    pub(super) fn draw_arrange(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, s: f32) {
        if !f.arrange {
            return;
        }
        let line = self.text.solid(r, scene, self.hud.accent);
        let t = (2.0 * s).round().max(1.0);
        let panels = self.grips.iter().flatten().map(|g| g.0);
        for [x0, y0, x1, y1] in panels.chain(f.nav_rect) {
            scene.overlays.extend([
                (line, [x0, y0, x1, y0 + t]),
                (line, [x0, y1 - t, x1, y1]),
                (line, [x0, y0 + t, x0 + t, y1 - t]),
                (line, [x1 - t, y0 + t, x1, y1 - t]),
            ]);
        }
        let px = (14.0 * s).round() as u32;
        let rows: Vec<Label> = [
            "Drag a panel to move it, pull its corner to resize it",
            "Backspace: everything back in its place. Esc: done",
        ]
        .iter()
        .map(|t| {
            let t = omsi_ui::tr(t);
            self.text
                .label_op(r, scene, &t, px, hud::text(self.hud.ink), 1.0)
        })
        .collect();
        let (pad, step) = (16.0 * s, 24.0 * s);
        let w = rows.iter().map(|l| l.w).max().unwrap_or(0) as f32 + pad * 2.0;
        let h = step * rows.len() as f32 + pad;
        let (x, y) = (((f.width - w) * 0.5).round(), ((f.height - h) * 0.5).round());
        self.hud_card(r, scene, [x, y, x + w, y + h], hud::RADIUS * s, 1.0, s);
        for (i, l) in rows.iter().enumerate() {
            let x = ((f.width - l.w as f32) * 0.5).round();
            let y = (y + pad * 0.5 + step * (i as f32 + 0.5) - l.h as f32 * 0.5).round();
            scene
                .overlays
                .push((l.tex, [x, y, x + l.w as f32, y + l.h as f32]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_panel_stays_on_the_screen_and_is_kept() {
        let screen = (1600.0, 900.0);
        let at = place_at([700.0, 400.0], [200.0, 100.0], screen);
        assert_eq!(at, Some([0.5, 0.5]));
        assert_eq!(read_place(&place_text(at)), at);
        let off = place_at([-50.0, 2000.0], [200.0, 100.0], screen);
        assert_eq!(off, Some([0.0, 1.0]));
        let too_wide = place_at([10.0, 10.0], [1700.0, 100.0], screen);
        assert_eq!(too_wide.unwrap()[0], 0.0);
        assert_eq!((read_place(""), read_place("x,1")), (None, None));
        assert_eq!(place_text(None), "");
    }
}
