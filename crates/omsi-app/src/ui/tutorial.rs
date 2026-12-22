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
        let Some((title, text, image, at, count)) = f.tutorial else {
            return;
        };
        let w = tutorial_width(f, s);
        let x = f.width - w - 16.0 * s;
        let mut y = self.below_info(x, x + w, right_top, s);
        let top = y;
        let pad = 14.0 * s;
        let mut items: Vec<(TextureId, [f32; 4])> = Vec::new();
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
        let tr = |t: &str| omsi_ui::tr(t).into_owned();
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
