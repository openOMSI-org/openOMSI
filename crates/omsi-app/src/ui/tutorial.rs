//! A tutorial page, on the right.

use super::*;

pub(super) fn tutorial_width(f: &Frame, s: f32) -> f32 {
    (420.0 * s).min(f.width * 0.42)
}

impl Ui {
    pub(super) fn draw_tutorial(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &Frame,
        s: f32,
        right_top: f32,
    ) {
        self.tutorial_rect = None;
        let Some((title, text, image, at, count)) = f.tutorial else {
            return;
        };
        let touch = crate::platform::touch_controls();
        let tr = |t: &str| omsi_ui::tr(t).into_owned();
        let w = tutorial_width(f, s);
        let x = f.width - w - 16.0 * s;
        let mut y = self.below_info(x, x + w, right_top, s);
        let top = y;
        let pad = 14.0 * s;
        let mut items: Vec<(TextureId, [f32; 4])> = Vec::new();
        // (above the page: the pedals and the gears lie over the foot of the card)
        if touch {
            let back = (at > 0).then(|| format!("‹ {}", tr("Back")));
            let next = (at + 1 < count).then(|| format!("{} ›", tr("Next")));
            let page = Some(format!("{}/{count}", at + 1));
            y += pad;
            let mut row = 0.0f32;
            for (label, along) in [(back, 0.0), (page, 0.5), (next, 1.0)] {
                let Some(label) = label else { continue };
                let ink = hud::text(self.hud.ink);
                let l = self
                    .text
                    .label_op(r, scene, &label, (16.0 * s) as u32, ink, 1.0);
                let (lw, lh) = (l.w as f32, l.h as f32);
                let lx = x + pad + (w - pad * 2.0 - lw) * along;
                items.push((l.tex, [lx, y, lx + lw, y + lh]));
                row = row.max(lh);
            }
            y += row;
        }
        if let Some(p) = image {
            let entry = self.images.entry(p.to_path_buf()).or_insert_with(|| {
                omsi_texture::decode_file(p).ok().map(|img| {
                    let (iw, ih) = (img.width, img.height);
                    (r.add_texture(scene, &img, false), iw, ih)
                })
            });
            if let Some((tex, iw, ih)) = *entry {
                let dw = w - pad * 2.0;
                let dh = dw * ih as f32 / iw.max(1) as f32;
                items.push((tex, [x + pad, y + pad, x + pad + dw, y + pad + dh]));
                y += dh + pad;
            }
        }
        y += pad * 0.6;
        let tp = (18.0 * s) as u32;
        if !title.is_empty() {
            for line in wrap(&self.text, title, tp as f32, w - pad * 2.0) {
                let l = self.text.label_op(
                    r,
                    scene,
                    &omsi_ui::tr(&line),
                    tp,
                    hud::text(self.hud.ink),
                    1.0,
                );
                items.push((l.tex, [x + pad, y, x + pad + l.w as f32, y + l.h as f32]));
                y += l.h as f32;
            }
            y += 6.0 * s;
        }
        let bp = (14.0 * s) as u32;
        let max_y = f.height - 60.0 * s;
        'text: for para in text.lines() {
            for line in wrap(&self.text, para, bp as f32, w - pad * 2.0) {
                if y > max_y {
                    break 'text;
                }
                let l = self.text.label_op(
                    r,
                    scene,
                    &omsi_ui::tr(&line),
                    bp,
                    hud::text(self.hud.dim),
                    1.0,
                );
                items.push((l.tex, [x + pad, y, x + pad + l.w as f32, y + l.h as f32]));
                y += l.h as f32 * 0.95;
            }
            y += 5.0 * s;
        }
        if touch {
            y += pad * 0.6;
        } else {
            let foot = format!(
                "{} {}/{}   |   {}   |   {}   |   {}",
                tr("Page"),
                at + 1,
                count,
                tr("Enter next"),
                tr("Page Up back"),
                tr("Ctrl+T hide")
            );
            let l = self.text.label_op(
                r,
                scene,
                &foot,
                (12.0 * s) as u32,
                hud::text(self.hud.muted),
                1.0,
            );
            y += 4.0 * s;
            items.push((l.tex, [x + pad, y, x + pad + l.w as f32, y + l.h as f32]));
            y += l.h as f32 + pad;
        }
        self.tutorial_rect = Some([x, top, x + w, y]);
        self.hud_card(
            r,
            scene,
            [x, top, x + w, y],
            hud::RADIUS * s,
            self.text.backdrop,
            s,
        );
        scene.overlays.extend(items);
    }

    /// Where a tap turns the lesson's page: on with its right half, back with its left one.
    pub(crate) fn tutorial_tap(&self, x: f32, y: f32) -> Option<bool> {
        self.tutorial_rect
            .filter(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3])
            .map(|r| x >= (r[0] + r[2]) * 0.5)
    }
}

/// `text` broken into lines of at most `width` pixels, between words.
fn wrap(tc: &TextCache, text: &str, px: f32, width: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let try_line = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if tc.width(&try_line, px) > width && !line.is_empty() {
            out.push(std::mem::take(&mut line));
            line = word.to_string();
        } else {
            line = try_line;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}
