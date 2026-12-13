use ab_glyph::{Font, FontRef, FontVec, GlyphId, PxScaleFont, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::time::Duration;

use super::{GraphicsBackend, LoadingVisualState, background::Backgrounds};

const INTER: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");
const EMBEDDED_WORDMARK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wordmark.png"));
const EMBEDDED_SHEET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mark.png"));
const EMBEDDED_TIMINGS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mark-frames.json"));
const CREDIT: &str = "Community photo by: \"{author}\"";
const INK: [u8; 3] = [245, 245, 245];
const MUTED: [u8; 3] = [167, 169, 174];
const ACCENT: [u8; 3] = [255, 139, 39];
const FOOT: [u8; 3] = [132, 139, 149];
const VEIL: [u8; 3] = [5, 7, 9];

pub struct Canvas {
    image: RgbaImage,
    backdrop: RgbaImage,
    backdrop_key: Option<(u64, bool)>,
    backdrop_credit: Option<String>,
    credit_template: String,
    previous_backdrop: Option<(RgbaImage, Option<String>)>,
    font: FontRef<'static>,
    wordmark: RgbaImage,
    mark: AnimatedLogo,
    tips: crate::tips::Tips,
    phase_labels: std::collections::HashMap<&'static str, String>,
    backend_labels: [String; 6],
}

impl Canvas {
    pub fn new() -> Self {
        Self::with_tip_translator(str::to_owned)
    }

    pub fn with_tip_translator(translate: fn(&str) -> String) -> Self {
        let wordmark = decode_png(EMBEDDED_WORDMARK).unwrap_or_default();
        let mark = decode_png(EMBEDDED_SHEET)
            .zip(serde_json::from_slice(EMBEDDED_TIMINGS).ok())
            .and_then(|(sheet, frames)| AnimatedLogo::new(sheet, frames))
            .unwrap_or_else(AnimatedLogo::empty);
        Self {
            image: RgbaImage::new(1, 1),
            backdrop: RgbaImage::new(1, 1),
            backdrop_key: None,
            backdrop_credit: None,
            credit_template: translate(CREDIT),
            previous_backdrop: None,
            font: FontRef::try_from_slice(INTER).expect("embedded openOMSI font"),
            wordmark,
            mark,
            tips: crate::tips::Tips::new(translate),
            phase_labels: [
                "Initializing engine",
                "Compiling shaders",
                "Map loading",
                "Preparing the session",
                "Graphics",
                "Multiplayer",
            ]
            .into_iter()
            .map(|key| (key, translate(key).to_uppercase()))
            .collect(),
            backend_labels: [
                "Vulkan",
                "DirectX 12",
                "Metal",
                "OpenGL",
                "",
                "Detecting graphics adapters",
            ]
            .map(|api| {
                if api.is_empty() {
                    return translate("Graphics").to_uppercase();
                }
                let api = if api == "Detecting graphics adapters" {
                    translate(api)
                } else {
                    api.into()
                };
                format!("{} · {api}", translate("Graphics")).to_uppercase()
            }),
        }
    }

    pub fn save(&self, path: &std::path::Path) -> image::ImageResult<()> {
        self.image.save(path)
    }

    pub fn draw(
        &mut self,
        width: u32,
        height: u32,
        fullscreen: bool,
        visual: &LoadingVisualState,
        elapsed: Duration,
        now: std::time::Instant,
        backgrounds: Option<&mut Backgrounds>,
    ) -> &RgbaImage {
        // Keep a native-resolution UI up to 4K independently of the game's render scale.
        let scale = (3840.0 / width as f32).min(2160.0 / height as f32).min(1.0);
        let width = ((width as f32 * scale).round() as u32).max(1);
        let height = ((height as f32 * scale).round() as u32).max(1);
        if self.image.dimensions() != (width, height) {
            self.image = RgbaImage::new(width, height);
            self.backdrop = RgbaImage::new(width, height);
            self.backdrop_key = None;
            self.previous_backdrop = None;
        }

        let (current, mix, revision) = backgrounds
            .map(|images| images.frame(now))
            .unwrap_or((None, 1.0, 0));
        let (w, h) = (width as f32, height as f32);
        // Full-screen coordinates from V3. Limit the unit on ultrawide displays
        // so the wordmark and footer still have vertical room.
        let unit = (w / 100.0).min(h / 55.0);
        if self.backdrop_key != Some((revision, fullscreen)) {
            self.previous_backdrop = if mix < 1.0 && self.backdrop_key.is_some() {
                let image = std::mem::replace(&mut self.backdrop, RgbaImage::new(width, height));
                Some((image, self.backdrop_credit.take()))
            } else {
                None
            };
            self.backdrop_credit = current
                .and_then(|photo| photo.credit.as_deref())
                .map(|author| self.credit_template.replace("{author}", author));
            // Fill and darken in one pass, with no intermediate full-sized images.
            for (x, y, pixel) in self.backdrop.enumerate_pixels_mut() {
                let (xf, yf) = (x as f32 / w, y as f32 / h);
                let base = backdrop(xf, yf);
                let rgb = current
                    .map(|photo| cover(&photo.image, x, y, width, height, base))
                    .unwrap_or(base);
                let shade = if yf <= 0.58 {
                    0.62 - 0.07 * (yf / 0.58)
                } else {
                    0.55 + 0.39 * ((yf - 0.58) / 0.42)
                };
                let diag = (xf + yf * 0.20) / 1.2;
                let accent = if (diag - 0.6615).abs() <= 0.0015 {
                    0.0476
                } else if (diag - 0.7415).abs() <= 0.0015 {
                    0.028
                } else {
                    0.0
                };
                let rgb: [u8; 3] =
                    std::array::from_fn(|i| lerp(lerp(rgb[i], VEIL[i], shade), ACCENT[i], accent));
                *pixel = Rgba([rgb[0], rgb[1], rgb[2], 255]);
            }
            let hero_width = if fullscreen {
                (w * 0.47).min(h * 0.55)
            } else {
                (w * 0.47).min(h * 0.93)
            };
            let tagline = "O P E N - S O U R C E   B U S   S I M U L A T O R";
            let hero_height =
                hero_width * self.wordmark.height() as f32 / self.wordmark.width().max(1) as f32;
            let tagline_size = 1.08 * unit;
            let hero_top = h * 0.44 - (hero_height + 2.1 * unit + tagline_size) * 0.5;
            if self.wordmark.width() > 0 {
                image_at(
                    &mut self.backdrop,
                    &self.wordmark,
                    (w - hero_width) * 0.5,
                    hero_top,
                    hero_width,
                    hero_height,
                );
            } else {
                let size = 4.0 * unit;
                let text = "openOMSI";
                let text_width = text_width(&self.font, text, size);
                draw_text(
                    &mut self.backdrop,
                    &self.font,
                    text,
                    (w - text_width) * 0.5,
                    hero_top,
                    text_width + 1.0,
                    size,
                    INK,
                );
            }
            let tagline_width = text_width(&self.font, tagline, tagline_size);
            draw_text(
                &mut self.backdrop,
                &self.font,
                tagline,
                (w - tagline_width) * 0.5,
                hero_top + hero_height + 2.1 * unit + tagline_size,
                tagline_width + 1.0,
                tagline_size,
                MUTED,
            );
            self.backdrop_key = Some((revision, fullscreen));
        }
        if mix >= 1.0 {
            self.previous_backdrop = None;
        }
        if let Some((previous, _)) = &self.previous_backdrop {
            let next_weight = (mix * 256.0).round() as u16;
            let old_weight = 256 - next_weight;
            for ((dst, &old), &next) in self
                .image
                .as_mut()
                .iter_mut()
                .zip(previous.as_raw())
                .zip(self.backdrop.as_raw())
            {
                *dst = ((u16::from(old) * old_weight + u16::from(next) * next_weight + 128) >> 8)
                    as u8;
            }
        } else {
            self.image.as_mut().copy_from_slice(self.backdrop.as_raw());
        }

        let left = w * 0.05;
        let row_width = w * 0.90;
        let right = left + row_width;
        let footer_y = h * if fullscreen { 0.93 } else { 0.94 };
        let footer_size = 0.91 * unit;
        let track_height = (0.45 * unit).max(2.0);
        let bar_y = footer_y - footer_size - 1.2 * unit - track_height;
        let spinner_size = 5.8 * unit;
        let row_y = bar_y - 1.6 * unit - spinner_size;
        if let Some((sprite, width, height)) = self.mark.frame(elapsed) {
            sprite.draw(
                &mut self.image,
                left,
                row_y,
                spinner_size,
                spinner_size * height as f32 / width as f32,
            );
        }
        let tip_size = (1.08 * unit).max(11.0);
        let (tips, opacity) = self
            .tips
            .layout(elapsed, (width, height), row_width, |text| {
                text_width(&self.font, text, tip_size)
            });
        let line_height = tip_size * 1.4;
        let top = row_y - 2.3 * unit - (tips.len().saturating_sub(1) as f32 * line_height);
        for (line, text) in tips.iter().enumerate() {
            draw_text_faded(
                &mut self.image,
                &self.font,
                text,
                left,
                top + line as f32 * line_height,
                row_width,
                tip_size,
                MUTED,
                opacity,
            );
        }
        let text_x = left + spinner_size + 1.35 * unit;
        let label = visual.progress.label();
        let label_size = 2.15 * unit;
        let label_width = text_width(&self.font, &label, label_size);
        let text_area = (right - text_x - label_width - 1.35 * unit).max(0.0);
        draw_text(
            &mut self.image,
            &self.font,
            &visual.status,
            text_x,
            row_y + 2.50 * unit,
            text_area,
            1.55 * unit,
            INK,
        );
        draw_text(
            &mut self.image,
            &self.font,
            &visual.detail,
            text_x,
            row_y + 4.40 * unit,
            text_area,
            1.02 * unit,
            MUTED,
        );
        draw_text(
            &mut self.image,
            &self.font,
            &label,
            right - label_width,
            row_y + 3.68 * unit,
            label_width + 1.0,
            label_size,
            INK,
        );
        capsule(
            &mut self.image,
            left,
            bar_y,
            row_width,
            track_height,
            [43, 45, 48],
        );
        let (offset, extent) = visual.progress.bar(elapsed);
        if extent > 0.0 {
            capsule(
                &mut self.image,
                left + row_width * offset,
                bar_y,
                row_width * extent,
                track_height,
                ACCENT,
            );
        }
        let backend = &self.backend_labels[match visual.backend {
            Some(GraphicsBackend::Vulkan) => 0,
            Some(GraphicsBackend::Dx12) => 1,
            Some(GraphicsBackend::Metal) => 2,
            Some(GraphicsBackend::Gl) => 3,
            Some(_) => 4,
            None => 5,
        }];
        draw_text(
            &mut self.image,
            &self.font,
            backend,
            left,
            footer_y,
            row_width * 0.5,
            footer_size,
            FOOT,
        );
        let phase = &self.phase_labels[visual.phase.caption()];
        let phase_width = text_width(&self.font, phase, footer_size);
        draw_text(
            &mut self.image,
            &self.font,
            phase,
            right - phase_width,
            footer_y,
            phase_width + 1.0,
            footer_size,
            FOOT,
        );
        let credit = if mix < 0.5 {
            self.previous_backdrop
                .as_ref()
                .map_or(self.backdrop_credit.as_deref(), |(_, credit)| {
                    credit.as_deref()
                })
        } else {
            self.backdrop_credit.as_deref()
        };
        if let Some(credit) = credit {
            let size = (1.16 * unit).max(12.0);
            let max_width = row_width.min(text_width(&self.font, credit, size) + 1.0);
            draw_text(
                &mut self.image,
                &self.font,
                credit,
                (w - max_width) * 0.5,
                (footer_y + 2.1 * unit).min(h - 2.0),
                max_width,
                size,
                INK,
            );
        }
        &self.image
    }
}

fn decode_png(bytes: &[u8]) -> Option<RgbaImage> {
    if bytes.is_empty() {
        return None;
    }
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
}

pub(super) struct AnimatedLogo {
    sheet: RgbaImage,
    frames: Vec<Frame>,
    duration: Duration,
}

#[derive(Clone, Copy, serde::Deserialize)]
pub(super) struct Frame {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    duration_ms: u32,
}

impl AnimatedLogo {
    fn empty() -> Self {
        Self {
            sheet: RgbaImage::default(),
            frames: Vec::new(),
            duration: Duration::ZERO,
        }
    }

    pub(super) fn new(sheet: RgbaImage, frames: Vec<Frame>) -> Option<Self> {
        if frames.is_empty()
            || frames.iter().any(|frame| {
                frame.width == 0
                    || frame.height == 0
                    || frame.duration_ms == 0
                    || frame
                        .x
                        .checked_add(frame.width)
                        .is_none_or(|x| x > sheet.width())
                    || frame
                        .y
                        .checked_add(frame.height)
                        .is_none_or(|y| y > sheet.height())
            })
        {
            return None;
        }
        let duration = frames
            .iter()
            .map(|frame| Duration::from_millis(u64::from(frame.duration_ms)))
            .sum();
        Some(Self {
            sheet,
            frames,
            duration,
        })
    }

    fn frame(&self, elapsed: Duration) -> Option<(Sprite<'_>, u32, u32)> {
        if self.duration.is_zero() {
            return None;
        }
        // Sample at 30 Hz using the original timeline. Slow display refresh skips samples
        // and never slows the animation or changes the length of its loop.
        let ticks = elapsed.as_nanos() * 30 / 1_000_000_000;
        let mut at = (ticks * 1_000_000_000 / 30) % self.duration.as_nanos();
        for frame in &self.frames {
            let duration = u128::from(frame.duration_ms) * 1_000_000;
            if at < duration {
                return Some((
                    Sprite {
                        image: &self.sheet,
                        frame: *frame,
                    },
                    frame.width,
                    frame.height,
                ));
            }
            at -= duration;
        }
        None
    }
}

struct Sprite<'a> {
    image: &'a RgbaImage,
    frame: Frame,
}

impl Sprite<'_> {
    fn draw(&self, output: &mut RgbaImage, left: f32, top: f32, width: f32, height: f32) {
        blit(output, self.image, self.frame, left, top, width, height);
    }
}

fn image_at(
    output: &mut RgbaImage,
    image: &RgbaImage,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) {
    let frame = Frame {
        x: 0,
        y: 0,
        width: image.width(),
        height: image.height(),
        duration_ms: 0,
    };
    blit(output, image, frame, left, top, width, height);
}

fn blit(
    output: &mut RgbaImage,
    source: &RgbaImage,
    frame: Frame,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) {
    let (left, top) = (left.max(0.0).round() as u32, top.max(0.0).round() as u32);
    let width = width.round().max(1.0) as u32;
    let height = height.round().max(1.0) as u32;
    let sample_axis = |pixel: u32, out: u32, span: u32| {
        let at =
            ((pixel as f32 + 0.5) * span as f32 / out as f32 - 0.5).clamp(0.0, (span - 1) as f32);
        let first = at as u32;
        (first, (first + 1).min(span - 1), at - first as f32)
    };
    let columns: Vec<_> = (0..width.min(output.width().saturating_sub(left)))
        .map(|x| sample_axis(x, width, frame.width))
        .collect();
    for y in 0..height.min(output.height().saturating_sub(top)) {
        let (y0, y1, fy) = sample_axis(y, height, frame.height);
        for (x, &(x0, x1, fx)) in columns.iter().enumerate() {
            let mut alpha = 0.0;
            let mut color = [0.0; 3];
            // Interpolate premultiplied colors. Transparent sprite pixels
            // must not darken the edge or bleed in from the adjacent frame.
            for (sx, sy, weight) in [
                (x0, y0, (1.0 - fx) * (1.0 - fy)),
                (x1, y0, fx * (1.0 - fy)),
                (x0, y1, (1.0 - fx) * fy),
                (x1, y1, fx * fy),
            ] {
                let [r, g, b, a] = source.get_pixel(frame.x + sx, frame.y + sy).0;
                let coverage = weight * f32::from(a) / 255.0;
                alpha += coverage;
                for (sum, channel) in color.iter_mut().zip([r, g, b]) {
                    *sum += f32::from(channel) * coverage;
                }
            }
            if alpha > 0.0 {
                let pixel = output.get_pixel_mut(left + x as u32, top + y);
                for (dst, ink) in pixel.0.iter_mut().zip(color) {
                    *dst = (f32::from(*dst) * (1.0 - alpha) + ink).round() as u8;
                }
            }
        }
    }
}

fn backdrop(x: f32, y: f32) -> [u8; 3] {
    let radius_squared = (x - 0.5).powi(2) / 0.50 + (y - 0.45).powi(2) / 0.61;
    let (start, end, mix) = if radius_squared < 0.2809 {
        ([34, 36, 42], [16, 18, 23], radius_squared / 0.2809)
    } else {
        (
            [16, 18, 23],
            [8, 10, 12],
            ((radius_squared - 0.2809) / 0.7191).min(1.0),
        )
    };
    std::array::from_fn(|i| lerp(start[i], end[i], mix))
}

fn cover(image: &RgbaImage, x: u32, y: u32, width: u32, height: u32, base: [u8; 3]) -> [u8; 3] {
    let scale = (width as f32 / image.width() as f32).max(height as f32 / image.height() as f32);
    let ix = ((x as f32 - width as f32 * 0.5) / scale + image.width() as f32 * 0.5)
        .clamp(0.0, image.width() as f32 - 1.0) as u32;
    let iy = ((y as f32 - height as f32 * 0.5) / scale + image.height() as f32 * 0.5)
        .clamp(0.0, image.height() as f32 - 1.0) as u32;
    let [r, g, b, a] = image.get_pixel(ix, iy).0;
    let alpha = a as f32 / 255.0;
    std::array::from_fn(|i| lerp(base[i], [r, g, b][i], alpha))
}

fn capsule(image: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, rgb: [u8; 3]) {
    let radius = (h * 0.5).min(w * 0.5);
    let (left_center, right_center) = (x + radius, x + w - radius);
    let center_y = y + h * 0.5;
    for py in y.floor() as u32..((y + h).ceil() as u32).min(image.height()) {
        for px in x.floor() as u32..((x + w).ceil() as u32).min(image.width()) {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            let dx = fx - fx.clamp(left_center, right_center.max(left_center));
            let distance = dx.hypot(fy - center_y);
            let coverage = (radius + 0.5 - distance).clamp(0.0, 1.0);
            blend(image.get_pixel_mut(px, py), rgb, coverage);
        }
    }
}

fn lerp(from: u8, to: u8, at: f32) -> u8 {
    (from as f32 + (to as f32 - from as f32) * at).round() as u8
}

fn blend(pixel: &mut Rgba<u8>, rgb: [u8; 3], coverage: f32) {
    for (component, ink) in pixel.0.iter_mut().zip(rgb) {
        *component = lerp(*component, ink, coverage);
    }
}

// Chinese, Japanese, Hindi... come from a system font, read only once such a text is drawn.
fn fallback_face(inter: &FontRef<'_>, lang: &str, c: char) -> Option<&'static FontVec> {
    omsi_ui::text::needs_fallback(inter, c)
        .then(|| omsi_ui::text::fallback_font_in(lang, c))
        .flatten()
}

fn text_width(font: &FontRef<'_>, text: &str, size: f32) -> f32 {
    let scaled = font.as_scaled(size);
    omsi_ui::i18n::with_language(|lang| {
        text.chars()
            .map(|c| match fallback_face(font, lang, c) {
                Some(face) => face.as_scaled(size).h_advance(face.glyph_id(c)),
                None => scaled.h_advance(scaled.glyph_id(c)),
            })
            .sum()
    })
}

fn draw_text(
    image: &mut RgbaImage,
    font: &FontRef<'_>,
    text: &str,
    left: f32,
    baseline: f32,
    max_width: f32,
    size: f32,
    ink: [u8; 3],
) {
    draw_text_faded(image, font, text, left, baseline, max_width, size, ink, 1.0);
}

fn draw_text_faded(
    image: &mut RgbaImage,
    font: &FontRef<'_>,
    text: &str,
    left: f32,
    baseline: f32,
    max_width: f32,
    size: f32,
    ink: [u8; 3],
    opacity: f32,
) {
    let size = size.max(1.0);
    let inter = font.as_scaled(size);
    let right = left + max_width;
    omsi_ui::i18n::with_language(|lang| {
        let mut x = left;
        let mut previous = None;
        for ch in text.chars() {
            let advance = match fallback_face(font, lang, ch) {
                Some(face) => {
                    previous = None;
                    let id = face.glyph_id(ch);
                    draw_glyph(
                        image,
                        face.as_scaled(size),
                        id,
                        x,
                        right,
                        baseline,
                        ink,
                        opacity,
                    )
                }
                None => {
                    let id = inter.glyph_id(ch);
                    x += previous.map(|p| inter.kern(p, id)).unwrap_or(0.0);
                    previous = Some(id);
                    draw_glyph(image, inter, id, x, right, baseline, ink, opacity)
                }
            };
            let Some(advance) = advance else { break };
            x += advance;
        }
    });
}

fn draw_glyph<F: Font>(
    image: &mut RgbaImage,
    font: PxScaleFont<&F>,
    id: GlyphId,
    x: f32,
    right: f32,
    baseline: f32,
    ink: [u8; 3],
    opacity: f32,
) -> Option<f32> {
    let advance = font.h_advance(id);
    if x + advance > right {
        return None;
    }
    if let Some(glyph) =
        font.outline_glyph(id.with_scale_and_position(font.scale(), point(x, baseline)))
    {
        let bounds = glyph.px_bounds();
        glyph.draw(|gx, gy, coverage| {
            let px = bounds.min.x as i32 + gx as i32;
            let py = bounds.min.y as i32 + gy as i32;
            if px >= 0 && py >= 0 && (px as u32) < image.width() && (py as u32) < image.height() {
                blend(
                    image.get_pixel_mut(px as u32, py as u32),
                    ink,
                    coverage * opacity,
                );
            }
        });
    }
    Some(advance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_comes_from_a_system_font_not_inter_missing_glyph_box() {
        if omsi_ui::text::fallback_font('中').is_none() {
            return;
        }
        let inter = FontRef::try_from_slice(INTER).unwrap();
        let draw = |text| {
            let mut image = RgbaImage::new(64, 64);
            draw_text(&mut image, &inter, text, 4.0, 48.0, 60.0, 40.0, INK);
            image
        };
        assert_ne!(draw("中"), draw("\u{10FFFF}"));
    }

    #[test]
    fn phase_and_backend_labels_use_the_interface_translator() {
        let canvas = Canvas::with_tip_translator(|text| format!("localized {text}"));
        assert!(
            canvas
                .phase_labels
                .values()
                .all(|label| label.starts_with("LOCALIZED "))
        );
        assert!(
            canvas
                .backend_labels
                .iter()
                .all(|label| label.starts_with("LOCALIZED "))
        );
        assert_eq!(canvas.credit_template, format!("localized {CREDIT}"));
    }

    #[test]
    fn samples_the_timeline_at_30_hz_and_keeps_unequal_frame_durations() {
        let sprite = AnimatedLogo::new(
            RgbaImage::new(2, 1),
            vec![
                Frame {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                    duration_ms: 70,
                },
                Frame {
                    x: 1,
                    y: 0,
                    width: 1,
                    height: 1,
                    duration_ms: 130,
                },
            ],
        )
        .unwrap();
        let x = |ms| sprite.frame(Duration::from_millis(ms)).unwrap().0.frame.x;
        assert_eq!(x(90), 0);
        assert_eq!(x(100), 1);
        assert_eq!(x(199), 1);
        assert_eq!(x(200), 0);
    }
}

#[cfg(test)]
mod resolution_tests {
    use super::*;
    use crate::{Phase, Progress};

    #[test]
    fn canvas_keeps_the_window_pixel_size_at_720p() {
        let visual = LoadingVisualState {
            phase: Phase::Session,
            status: "Preparing the session".into(),
            detail: "Loading traffic".into(),
            progress: Progress::count(3, 6),
            backend: Some(GraphicsBackend::Vulkan),
        };
        let mut canvas = Canvas::new();
        assert_eq!(
            canvas
                .draw(
                    1280,
                    720,
                    false,
                    &visual,
                    Duration::ZERO,
                    std::time::Instant::now(),
                    None
                )
                .dimensions(),
            (1280, 720)
        );
    }

    #[test]
    fn sprite_edges_mix_alpha_without_sampling_other_frames() {
        let source =
            RgbaImage::from_raw(3, 1, vec![255, 139, 39, 255, 0, 0, 0, 0, 0, 255, 0, 255]).unwrap();
        let frame = Frame {
            x: 0,
            y: 0,
            width: 2,
            height: 1,
            duration_ms: 1,
        };
        let mut output = RgbaImage::from_pixel(3, 1, Rgba([0, 0, 0, 255]));
        blit(&mut output, &source, frame, 0.0, 0.0, 3.0, 1.0);
        assert_eq!(output.get_pixel(1, 0).0, [128, 70, 20, 255]);
        assert_eq!(output.get_pixel(2, 0).0, [0, 0, 0, 255]);
    }
}
