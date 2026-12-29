//! A tutorial page, on the right.

use super::*;

/// Line height of the text, in its size.
const LINE: f32 = 1.25;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum LessonTap {
    Back,
    Next,
    Fold,
}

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
        self.tutorial_rects = [None; 2];
        if crate::platform::touch_controls() {
            return self.draw_tutorial_touch(r, scene, f, s, right_top);
        }
        let Some((title, text, image, at, count)) = f.tutorial else {
            return;
        };
        let w = tutorial_width(f, s);
        let x = f.width - w - 16.0 * s;
        let mut y = self.below_info(x, x + w, right_top, s);
        let top = y;
        let pad = 14.0 * s;
        let mut items: Vec<(TextureId, [f32; 4])> = Vec::new();
        if let Some((tex, iw, ih)) = image.and_then(|p| self.picture(r, scene, p)) {
            let dw = w - pad * 2.0;
            let dh = dw * ih as f32 / iw.max(1) as f32;
            items.push((tex, [x + pad, y + pad, x + pad + dw, y + pad + dh]));
            y += dh + pad;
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

    fn picture(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        p: &std::path::Path,
    ) -> Option<(TextureId, u32, u32)> {
        *self.images.entry(p.to_path_buf()).or_insert_with(|| {
            omsi_texture::decode_file(p).ok().map(|img| {
                let (iw, ih) = (img.width, img.height);
                (r.add_texture(scene, &img, false), iw, ih)
            })
        })
    }

    /// The page on a touch screen: in the middle, clear of the controls at both sides, its
    /// buttons on top. A phone has room for the text, the picture takes what that leaves.
    fn draw_tutorial_touch(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &Frame,
        s: f32,
        top: f32,
    ) {
        let Some((title, text, image, at, count)) = f.tutorial else {
            return;
        };
        let w = tutorial_width(f, s);
        let x = (f.width - w) * 0.5;
        let top = self.below_info(x, x + w, top, s);
        let pad = 14.0 * s;
        let inner = w - pad * 2.0;
        let (ink, dim) = (hud::text(self.hud.ink), hud::text(self.hud.dim));
        let mut items: Vec<(TextureId, [f32; 4])> = Vec::new();
        let line = |ui: &mut Self, scene: &mut Scene, text: &str, px, color, along, y| {
            let l = ui.text.label_op(r, scene, text, px as u32, color, 1.0);
            let (lw, lh) = (l.w as f32, l.h as f32);
            let lx: f32 = x + pad + (inner - lw) * along;
            (l.tex, [lx, y, lx + lw, y + lh])
        };
        let mut y = top + pad;
        let head = 16.0 * s;
        if at > 0 {
            let back = format!("‹ {}", omsi_ui::tr("Back"));
            items.push(line(self, scene, &back, head, ink, 0.0, y));
        }
        let fold = if f.tutorial_folded { "▼" } else { "▲" };
        let page = format!("{}/{count} {fold}", at + 1);
        items.push(line(self, scene, &page, head, ink, 0.5, y));
        if at + 1 < count {
            let next = format!("{} ›", omsi_ui::tr("Next"));
            items.push(line(self, scene, &next, head, ink, 1.0, y));
        }
        y += head * LINE + pad;
        self.tutorial_rects[1] = Some([x + w / 3.0, top, x + w * 2.0 / 3.0, y]);
        if !f.tutorial_folded {
            let bottom = f.height - pad * 2.0;
            let tp = 18.0 * s;
            let heading = wrap(&self.text, title, tp, inner);
            let mut px = 14.0 * s;
            let mut body = lines(&self.text, text, px, inner);
            let height = |px: f32, body: &[String]| {
                (heading.len() as f32 * tp + body.len() as f32 * px) * LINE + pad
            };
            if y + height(px, &body) > bottom {
                px = 12.0 * s;
                body = lines(&self.text, text, px, inner);
            }
            let left = bottom - y - height(px, &body);
            let picture = image.filter(|_| left > 60.0 * s);
            if let Some((tex, iw, ih)) = picture.and_then(|p| self.picture(r, scene, p)) {
                let shape = iw as f32 / ih.max(1) as f32;
                let dh = (left - pad).min(inner / shape);
                let px0 = x + (w - dh * shape) * 0.5;
                items.push((tex, [px0, y, px0 + dh * shape, y + dh]));
                y += dh + pad;
            }
            for l in &heading {
                items.push(line(self, scene, l, tp, ink, 0.0, y));
                y += tp * LINE;
            }
            for l in &body {
                if y + px * LINE > f.height - pad {
                    break;
                }
                items.push(line(self, scene, l, px, dim, 0.0, y));
                y += px * LINE;
            }
            y += pad;
        }
        self.tutorial_rects[0] = Some([x, top, x + w, y]);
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

    /// What a tap on the page does: the middle of its top row folds it, else its right half
    /// turns to the next page and its left one back.
    pub(crate) fn tutorial_tap(&self, x: f32, y: f32) -> Option<LessonTap> {
        let on = |r: &[f32; 4]| x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
        let [card, fold] = self.tutorial_rects;
        let card = card.filter(on)?;
        Some(if fold.as_ref().is_some_and(on) {
            LessonTap::Fold
        } else if x >= (card[0] + card[2]) * 0.5 {
            LessonTap::Next
        } else {
            LessonTap::Back
        })
    }
}

fn lines(tc: &TextCache, text: &str, px: f32, width: f32) -> Vec<String> {
    text.lines().flat_map(|p| wrap(tc, p, px, width)).collect()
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
