use ab_glyph::{Font, FontRef, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::time::Duration;

use super::{GraphicsBackend, LoadingVisualState, background::Backgrounds};

const INTER: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");
const EMBEDDED_WORDMARK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wordmark.png"));
const EMBEDDED_SHEET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mark.png"));
const EMBEDDED_TIMINGS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mark-frames.json"));
const INK: [u8; 3] = [245, 245, 245];
const MUTED: [u8; 3] = [167, 169, 174];
const ACCENT: [u8; 3] = [255, 139, 39];
const FOOT: [u8; 3] = [132, 139, 149];
const VEIL: [u8; 3] = [5, 7, 9];

pub struct Canvas {
    image: RgbaImage,
    font: FontRef<'static>,
    wordmark: RgbaImage,
    mark: AnimatedLogo,
}

impl Canvas {
    pub fn new() -> Self {
        let wordmark = decode_png(EMBEDDED_WORDMARK).unwrap_or_default();
        let mark = decode_png(EMBEDDED_SHEET)
            .zip(serde_json::from_slice(EMBEDDED_TIMINGS).ok())
            .and_then(|(sheet, frames)| AnimatedLogo::new(sheet, frames))
            .unwrap_or_else(AnimatedLogo::empty);
        Self {
            image: RgbaImage::new(1, 1),
            font: FontRef::try_from_slice(INTER).expect("embedded openOMSI font"),
            wordmark,
            mark,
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
        let scale = (960.0 / width as f32).min(540.0 / height as f32).min(1.0);
        let width = ((width as f32 * scale).round() as u32).max(1);
        let height = ((height as f32 * scale).round() as u32).max(1);
        if self.image.dimensions() != (width, height) {
            self.image = RgbaImage::new(width, height);
        }

        let (before, current, mix) = backgrounds
            .map(|images| images.frame(now))
            .unwrap_or((None, None, 0.0));
        let (w, h) = (width as f32, height as f32);
        // Fill and darken in one pass, with no intermediate full-sized images.
        for (x, y, pixel) in self.image.enumerate_pixels_mut() {
            let (xf, yf) = (x as f32 / w, y as f32 / h);
            let base = backdrop(xf, yf);
            let old = before
                .map(|img| cover(img, x, y, width, height, base))
                .unwrap_or(base);
            let rgb = current
                .map(|img| {
                    let next = cover(img, x, y, width, height, base);
                    std::array::from_fn(|i| lerp(old[i], next[i], mix))
                })
                .unwrap_or(old);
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

        // Full-screen coordinates from V3. Limit the unit on ultrawide displays
        // so the wordmark and footer still have vertical room.
        let unit = (w / 100.0).min(h / 55.0);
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
                &mut self.image,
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
                &mut self.image,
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
            &mut self.image,
            &self.font,
            tagline,
            (w - tagline_width) * 0.5,
            hero_top + hero_height + 2.1 * unit + tagline_size,
            tagline_width + 1.0,
            tagline_size,
            MUTED,
        );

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
        let backend = match visual.backend {
            Some(GraphicsBackend::Vulkan) => "GRAPHICS · VULKAN",
            Some(GraphicsBackend::Dx12) => "GRAPHICS · DIRECTX 12",
            Some(GraphicsBackend::Metal) => "GRAPHICS · METAL",
            Some(GraphicsBackend::Gl) => "GRAPHICS · OPENGL",
            Some(_) => "GRAPHICS",
            None => "GRAPHICS · DETECTING",
        };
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
        let phase = visual.phase.caption();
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
        let Frame {
            x,
            y,
            width: sw,
            height: sh,
            ..
        } = self.frame;
        blit(output, left, top, width, height, |u, v| {
            self.image
                .get_pixel(x + (u * sw as f32) as u32, y + (v * sh as f32) as u32)
                .0
        });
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
    blit(output, left, top, width, height, |u, v| {
        image
            .get_pixel(
                (u * image.width() as f32) as u32,
                (v * image.height() as f32) as u32,
            )
            .0
    });
}

fn blit(
    output: &mut RgbaImage,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    sample: impl Fn(f32, f32) -> [u8; 4],
) {
    let (left, top) = (left.max(0.0).round() as u32, top.max(0.0).round() as u32);
    let (width, height) = (
        width.round().max(1.0) as u32,
        height.round().max(1.0) as u32,
    );
    for y in 0..height.min(output.height().saturating_sub(top)) {
        for x in 0..width.min(output.width().saturating_sub(left)) {
            let [r, g, b, a] = sample(x as f32 / width as f32, y as f32 / height as f32);
            blend(
                output.get_pixel_mut(left + x, top + y),
                [r, g, b],
                a as f32 / 255.0,
            );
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

fn text_width(font: &FontRef<'_>, text: &str, size: f32) -> f32 {
    let scaled = font.as_scaled(size);
    text.chars()
        .map(|c| scaled.h_advance(scaled.glyph_id(c)))
        .sum()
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
    let font = font.as_scaled(size.max(1.0));
    let mut x = left;
    let mut previous = None;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        x += previous.map(|p| font.kern(p, id)).unwrap_or(0.0);
        let advance = font.h_advance(id);
        if x + advance > left + max_width {
            break;
        }
        if let Some(glyph) =
            font.outline_glyph(id.with_scale_and_position(font.scale(), point(x, baseline)))
        {
            let bounds = glyph.px_bounds();
            glyph.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px >= 0 && py >= 0 && (px as u32) < image.width() && (py as u32) < image.height()
                {
                    blend(image.get_pixel_mut(px as u32, py as u32), ink, coverage);
                }
            });
        }
        x += advance;
        previous = Some(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
