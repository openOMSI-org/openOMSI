//! Where the player put the panels over the picture, and the mode in which they do so.

use super::*;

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

    /// Where the information bar, the next stops and the frame rate were drawn.
    pub fn hud_panels(&self) -> [Option<[f32; 4]>; 3] {
        self.grips.map(|g| g.map(|g| g.0))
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
        let (x, y) = (
            ((f.width - w) * 0.5).round(),
            ((f.height - h) * 0.5).round(),
        );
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
