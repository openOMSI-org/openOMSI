//! `.oft` bitmap fonts (unit `mc_font`).

use omsi_cfg::CfgFile;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FontChar {
    pub ch: char,
    pub x0: i32,
    pub x1: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Font {
    pub path: PathBuf,
    pub name: String,
    pub bitmap: String,
    pub alpha: String,
    pub height: i32,
    pub gap: i32,
    pub chars: Vec<FontChar>,
}

impl Font {
    /// One `.oft` may define several fonts (`[newfont]` blocks).
    pub fn load_all(path: &Path) -> Result<Vec<Font>, omsi_cfg::CfgError> {
        let f = CfgFile::read(path)?;
        let mut out: Vec<Font> = Vec::new();
        let mut r = f.reader();
        while let Some(k) = r.next_keyword() {
            match k.as_str() {
                "newfont" => {
                    let name = r.str().to_string();
                    let bitmap = r.str().to_string();
                    let alpha = r.str().to_string();
                    let height = r.i32();
                    let gap = r.i32();
                    // Most stock .oft files document the format with a dummy block whose
                    // lines are placeholders ("{name}", "{Höhe in Pixeln …}"), so they read
                    // as a font of no height. Loading those as fonts only gives a lookup
                    // something wrong to land on.
                    if height > 0 && !name.starts_with('{') {
                        out.push(Font {
                            path: f.path.clone(),
                            name,
                            bitmap,
                            alpha,
                            height,
                            gap,
                            chars: Vec::new(),
                        });
                    }
                }
                "char" => {
                    let c = r.line();
                    let ch = c.chars().next().unwrap_or(' ');
                    let x0 = r.i32();
                    let x1 = r.i32();
                    let y = r.i32();
                    if let Some(font) = out.last_mut() {
                        font.chars.push(FontChar { ch, x0, x1, y });
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// Width of a space character in pixels: the font's own space glyph if defined,
    /// else the width of '0' (for digit-only fonts), else the font's first glyph
    /// (the font's default advance), or half the font height.
    pub fn space_width(&self) -> i32 {
        self.exact_glyph(' ')
            .map(|g| (g.x1 - g.x0).max(0))
            .or_else(|| self.exact_glyph('0').map(|g| (g.x1 - g.x0).max(0)))
            .or_else(|| self.chars.first().map(|g| (g.x1 - g.x0).max(0)))
            .unwrap_or_else(|| (self.height / 2).max(1))
    }

    /// The glyph Omsi.exe draws for `c` (0x5d66a4): the character itself (or the same
    /// character read in another code page: a font and the text it shows need not have
    /// been read in the same one - a Russian font's `Л` is the byte 0xCB, which a font file
    /// without other Cyrillic reads as `Ë`), else for a small Latin letter a-z its capital,
    /// else nothing: its lookup (0x5d660c) gives -1 and the text is drawn and measured
    /// without it (its callers skip a negative index), only the font's gap moves on.
    /// Whitespace the font lacks is still given a width ([`Font::space_width`]) so words
    /// keep their gaps - the font's first glyph, drawn in its place before, put a `|` in
    /// front of the MAN Lion's City's odometer (#360).
    pub fn glyph(&self, c: char) -> Option<&FontChar> {
        if c.is_whitespace() {
            return self.exact_glyph(' ').or_else(|| {
                omsi_cfg::codepage::char_variants(c)
                    .into_iter()
                    .find_map(|v| self.chars.iter().find(|g| g.ch == v))
            });
        }
        self.exact_glyph(c).or_else(|| {
            c.is_ascii_lowercase()
                .then(|| self.exact_glyph(c.to_ascii_uppercase()))
                .flatten()
        })
    }

    /// Whether the font has a glyph of its own for `c`.
    pub fn has_glyph(&self, c: char) -> bool {
        self.exact_glyph(c).is_some()
    }

    fn exact_glyph(&self, c: char) -> Option<&FontChar> {
        self.chars.iter().find(|g| g.ch == c).or_else(|| {
            if c.is_ascii() {
                return None;
            }
            omsi_cfg::codepage::char_variants(c)
                .into_iter()
                .find_map(|v| self.chars.iter().find(|g| g.ch == v))
        })
    }

    /// A text's width as Omsi.exe measures it (0x5d6c00, the scripts' `TextLength` too):
    /// its glyphs' widths and the font's gap between each two of them.
    pub fn text_width(&self, text: &str) -> i32 {
        let space = self.space_width();
        let mut n = 0i32;
        let mut w = 0i32;
        for c in text.chars() {
            n += 1;
            w += if c.is_whitespace() {
                space
            } else {
                self.glyph(c).map(|g| (g.x1 - g.x0).max(0)).unwrap_or(space)
            };
        }
        w + (n - 1).max(0) * self.gap
    }
}

/// Horizontal placement of a text in its texture (`[texttexture_enh]` orientation and
/// grid; a plain `[texttexture]` is centred).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextAlign {
    /// 0 and 4 centred over the letters (the gap behind the last one left out), leaning left
    /// when the centre falls between two pixels; 1 left, 2 right, 3 centred and rounded,
    /// 5 centred leaning right.
    pub orientation: i32,
    /// The text starts on a multiple of this many pixels (0 and 1: anywhere).
    pub grid: i32,
}

impl Default for TextAlign {
    fn default() -> Self {
        TextAlign {
            orientation: 0,
            grid: 1,
        }
    }
}

impl TextAlign {
    /// Left edge of a text `advance` pixels wide (gaps included) in a `width`-pixel texture.
    pub fn offset(&self, width: i32, advance: i32, gap: i32) -> i32 {
        // "over the spacing": the gap after the last letter is not part of the text
        let visible = (advance - gap.max(0)).max(0);
        let x = match self.orientation {
            1 => 0.0,
            2 => (width - visible) as f32,
            3 => ((width - visible) as f32 / 2.0).round(),
            5 => ((width - visible) as f32 / 2.0).ceil(),
            // a plain [texttexture] (0) is centred like 4: over the letters without the gap
            // behind the last one, halved downwards. The LiAZ 5292's line display maps its
            // three digit cells at u 0.078/0.306/0.535 of a 166 px texture (13, 51, 89 px)
            // and its letter cell at u 0.554 of the 512 px one (283.6 px) - exactly where
            // "092 " and "092D" land this way; centring the gap too put every cell 5-6 px
            // (2 px) to the left, the "0" lost its left side and read as "D92".
            _ => ((width - visible) as f32 / 2.0).floor(),
        };
        let g = self.grid.max(1) as f32;
        let x = match self.orientation {
            2 | 5 => (x / g).ceil() * g,
            3 => (x / g).round() * g,
            _ => (x / g).floor() * g,
        };
        (x as i32).max(0)
    }
}

/// Horizontal layout for lines separated by `@` in a bitmap-font text texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultilineAlignment {
    /// Share an origin only for blank-line-separated blocks with right-padded rows.
    Automatic,
    /// Align each line independently using the requested text orientation.
    PerLine,
    /// Use the widest line's origin, preserving indentation between lines.
    SharedOrigin,
}

/// Precomputed O(1) glyph lookup and cached space width for [`FontAtlas`].
struct GlyphLookup {
    ascii: [Option<usize>; 128],
    non_ascii: std::collections::HashMap<char, usize>,
    space_width: i32,
}

impl GlyphLookup {
    fn new(font: &Font) -> Self {
        let mut ascii = [None; 128];
        let base = font.chars.as_ptr() as usize;
        let stride = std::mem::size_of::<FontChar>();
        for (b, slot) in ascii.iter_mut().enumerate() {
            if let Some(g) = font.glyph(b as u8 as char) {
                *slot = Some((g as *const FontChar as usize - base) / stride);
            }
        }
        let mut non_ascii = std::collections::HashMap::new();
        for (i, g) in font.chars.iter().enumerate() {
            if !g.ch.is_ascii() {
                non_ascii.entry(g.ch).or_insert(i);
            }
        }
        Self {
            ascii,
            non_ascii,
            space_width: font.space_width(),
        }
    }
}

/// A loaded font with its glyph bitmaps, ready to draw text into RGBA images.
pub struct FontAtlas {
    pub font: Font,
    pub width: u32,
    pub height: u32,
    /// Shared colour and coverage pixels (RGBA8; coverage is in the red channel).
    pub color: Arc<[u8]>,
    pub alpha: Arc<[u8]>,
    lookup: GlyphLookup,
}

impl FontAtlas {
    /// `color`/`alpha` are the decoded font bitmaps (same size). When the font has no
    /// separate colour bitmap, pass the alpha image for both.
    pub fn new(font: Font, width: u32, height: u32, color: Vec<u8>, alpha: Vec<u8>) -> FontAtlas {
        Self::from_shared(font, width, height, color.into(), alpha.into())
    }

    /// Fonts with different glyph metrics may use the same immutable bitmap pixels.
    pub fn from_shared(
        font: Font,
        width: u32,
        height: u32,
        color: Arc<[u8]>,
        alpha: Arc<[u8]>,
    ) -> FontAtlas {
        let lookup = GlyphLookup::new(&font);
        FontAtlas {
            font,
            width,
            height,
            color,
            alpha,
            lookup,
        }
    }

    #[inline]
    fn glyph(&self, ch: char) -> Option<&FontChar> {
        let code = ch as u32;
        if code < 128 {
            return self.lookup.ascii[code as usize].map(|i| &self.font.chars[i]);
        }
        if !ch.is_whitespace() {
            if let Some(&i) = self.lookup.non_ascii.get(&ch) {
                return Some(&self.font.chars[i]);
            }
        }
        self.font.glyph(ch)
    }

    /// Pixel width of `text` in this font (glyph advances including the gap after each).
    pub fn text_width(&self, text: &str) -> i32 {
        let space = self.lookup.space_width;
        let gap = self.font.gap;
        text.chars()
            .map(|ch| {
                let w = if ch.is_whitespace() {
                    space
                } else {
                    self.glyph(ch)
                        .map(|g| (g.x1 - g.x0).max(0))
                        .unwrap_or(space)
                };
                w + gap
            })
            .sum()
    }

    /// Render `text` centred into a `w`×`h` RGBA image (a text wider than the image is
    /// clipped at its edge, as OMSI's text textures are).
    /// `full_color` uses the font's colour bitmap, otherwise glyphs are filled with `rgb`;
    /// the alpha channel holds the coverage.
    pub fn render(&self, text: &str, w: u32, h: u32, full_color: bool, rgb: [u8; 3]) -> Vec<u8> {
        self.render_aligned(text, w, h, full_color, rgb, TextAlign::default())
    }

    /// `render` with the horizontal placement of `[texttexture_enh]`.
    pub fn render_aligned(
        &self,
        text: &str,
        w: u32,
        h: u32,
        full_color: bool,
        rgb: [u8; 3],
        align: TextAlign,
    ) -> Vec<u8> {
        self.render_aligned_with_multiline(
            text,
            w,
            h,
            full_color,
            rgb,
            align,
            MultilineAlignment::Automatic,
        )
    }

    /// Render with an explicit layout policy for lines separated by `@`.
    pub fn render_aligned_with_multiline(
        &self,
        text: &str,
        w: u32,
        h: u32,
        full_color: bool,
        rgb: [u8; 3],
        align: TextAlign,
        multiline: MultilineAlignment,
    ) -> Vec<u8> {
        // '@' breaks the text into lines, one glyph height each, from the top: the SD202's
        // matrix hands over "   NORDSPITZE   @   BAUERNHOF    @NORDSP.BAUERNH. " for a
        // 512x128 texture whose meshes map the lines separately. Drawn as one line and
        // squeezed to fit, that came out as a row of unreadable dots.
        // The lines are a font height apart and centred as a block, empty ones (a leading or
        // trailing '@') counted, and a block taller than the texture is cut at both edges
        // (Omsi.exe 0x5fc1bc: top = (height - lines x font height) / 2, rounded towards
        // zero). Squeezed together and laid from the top instead, the New Lion's City's
        // settings list, which begins with an '@', stood a line too low (#1387).
        if text.contains('@') {
            let glyph_h = self.font.height.max(1);
            let mut out = vec![0u8; (w * h * 4) as usize];
            let lines: Vec<&str> = text.split('@').collect();
            let top = (h as i32 - glyph_h * lines.len() as i32) / 2;
            let mut line_x = vec![None; lines.len()];
            if align.orientation != 2 {
                match multiline {
                    MultilineAlignment::PerLine => {}
                    MultilineAlignment::SharedOrigin => {
                        let width = lines
                            .iter()
                            .map(|line| self.text_width(line))
                            .max()
                            .unwrap_or(0);
                        line_x.fill(Some(align.offset(w as i32, width, self.font.gap)));
                    }
                    MultilineAlignment::Automatic => {
                        let mut start = 0;
                        while start < lines.len() {
                            if lines[start].trim().is_empty() {
                                start += 1;
                                continue;
                            }
                            let mut end = start + 1;
                            while end < lines.len() && !lines[end].trim().is_empty() {
                                end += 1;
                            }
                            let block = &lines[start..end];
                            let right_padded = block.iter().filter(|line| {
                                line.chars().last().is_some_and(char::is_whitespace)
                            });
                            let right_padded_count = right_padded.count();
                            let shortest = block
                                .iter()
                                .map(|line| line.chars().count())
                                .min()
                                .unwrap_or(0);
                            let longest = block
                                .iter()
                                .map(|line| line.chars().count())
                                .max()
                                .unwrap_or(0);
                            let single_label_with_padded_rows =
                                block.len() >= 3 && right_padded_count == block.len() - 1;
                            // A label followed by padded entries uses one shared list origin.
                            if block.len() > 1
                                && right_padded_count == block.len()
                                && shortest.saturating_mul(3) >= longest.saturating_mul(2)
                            {
                                let width = block
                                    .iter()
                                    .map(|line| self.text_width(line))
                                    .max()
                                    .unwrap_or(0);
                                line_x[start..end].fill(Some(align.offset(
                                    w as i32,
                                    width,
                                    self.font.gap,
                                )));
                            } else if single_label_with_padded_rows {
                                for (index, line) in block.iter().enumerate() {
                                    if line.chars().last().is_some_and(char::is_whitespace) {
                                        line_x[start + index] = Some(align.offset(
                                            w as i32,
                                            self.text_width(line),
                                            self.font.gap,
                                        ));
                                    }
                                }
                            }
                            start = end;
                        }
                    }
                }
            }
            for (i, line) in lines.iter().enumerate() {
                self.render_unscaled_at(
                    line,
                    w,
                    h,
                    full_color,
                    rgb,
                    align,
                    top + i as i32 * glyph_h,
                    line_x[i],
                    &mut out,
                );
            }
            return out;
        }
        // (a text wider than the texture runs off its edge, as Omsi.exe draws it: the
        // start is not left of the texture and the rest is clipped, 0x5fb79c / 0x5d67bc)
        self.render_unscaled(text, w, h, full_color, rgb, align)
    }

    fn render_unscaled(
        &self,
        text: &str,
        w: u32,
        h: u32,
        full_color: bool,
        rgb: [u8; 3],
        align: TextAlign,
    ) -> Vec<u8> {
        let mut out = vec![0u8; (w * h * 4) as usize];
        let glyph_h = self.font.height.max(1) as i32;
        let y0 = (h as i32 - glyph_h) / 2;
        self.render_unscaled_at(text, w, h, full_color, rgb, align, y0, None, &mut out);
        out
    }

    fn render_unscaled_at(
        &self,
        text: &str,
        w: u32,
        h: u32,
        full_color: bool,
        rgb: [u8; 3],
        align: TextAlign,
        y0: i32,
        line_x: Option<i32>,
        out: &mut [u8],
    ) {
        let glyph_h = self.font.height.max(1);
        let sw = self.width as i32;
        let sh = self.height as i32;
        let dw = w as i32;
        let dh = h as i32;
        let space = self.lookup.space_width;
        let gap = self.font.gap;
        // Trailing spaces count: matrix scripts pad a field with them to place it (#4770).
        let mut x = line_x.unwrap_or_else(|| align.offset(dw, self.text_width(text), gap));
        for ch in text.chars() {
            // Explicit space glyphs can carry pixels in inverted bitmap fonts.
            let Some(g) = self.glyph(ch) else {
                x += space + gap;
                continue;
            };
            let gw = (g.x1 - g.x0).max(0);
            let gy_start = (-g.y).max(-y0).max(0);
            let gy_end = glyph_h.min(sh - g.y).min(dh - y0);
            let gx_start = (-g.x0).max(-x).max(0);
            let gx_end = gw.min(sw - g.x0).min(dw - x);
            if gy_start < gy_end && gx_start < gx_end {
                let alpha = &self.alpha;
                let color = &self.color;
                if full_color {
                    for gy in gy_start..gy_end {
                        let mut si = (((g.y + gy) as u32 * self.width + (g.x0 + gx_start) as u32)
                            * 4) as usize;
                        let mut di = (((y0 + gy) as u32 * w + (x + gx_start) as u32) * 4) as usize;
                        for _ in gx_start..gx_end {
                            let a = alpha[si];
                            if a == 255 {
                                out[di] = color[si];
                                out[di + 1] = color[si + 1];
                                out[di + 2] = color[si + 2];
                                out[di + 3] = 255;
                            } else if a != 0 {
                                let af = a as f32 / 255.0;
                                let inv = 1.0 - af;
                                out[di] = (color[si] as f32 * af + out[di] as f32 * inv) as u8;
                                out[di + 1] =
                                    (color[si + 1] as f32 * af + out[di + 1] as f32 * inv) as u8;
                                out[di + 2] =
                                    (color[si + 2] as f32 * af + out[di + 2] as f32 * inv) as u8;
                                out[di + 3] = out[di + 3].max(a);
                            }
                            si += 4;
                            di += 4;
                        }
                    }
                } else {
                    let [r, gcol, b] = rgb;
                    let (rf, gf, bf) = (r as f32, gcol as f32, b as f32);
                    for gy in gy_start..gy_end {
                        let mut si = (((g.y + gy) as u32 * self.width + (g.x0 + gx_start) as u32)
                            * 4) as usize;
                        let mut di = (((y0 + gy) as u32 * w + (x + gx_start) as u32) * 4) as usize;
                        for _ in gx_start..gx_end {
                            let a = alpha[si];
                            if a == 255 {
                                out[di] = r;
                                out[di + 1] = gcol;
                                out[di + 2] = b;
                                out[di + 3] = 255;
                            } else if a != 0 {
                                let af = a as f32 / 255.0;
                                let inv = 1.0 - af;
                                out[di] = (rf * af + out[di] as f32 * inv) as u8;
                                out[di + 1] = (gf * af + out[di + 1] as f32 * inv) as u8;
                                out[di + 2] = (bf * af + out[di + 2] as f32 * inv) as u8;
                                out[di + 3] = out[di + 3].max(a);
                            }
                            si += 4;
                            di += 4;
                        }
                    }
                }
            }
            x += gw + gap;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_does_not_draw_visible_first_glyph() {
        // A font like MAN New Lion's City odometer font: first character is '|',
        // digits follow, and there is no space character defined in the font.
        let font = Font {
            path: PathBuf::new(),
            name: "LCD_Test".into(),
            bitmap: "lcd.bmp".into(),
            alpha: "lcd_alpha.bmp".into(),
            height: 10,
            gap: 1,
            chars: vec![
                FontChar {
                    ch: '|',
                    x0: 0,
                    x1: 2,
                    y: 0,
                },
                FontChar {
                    ch: '0',
                    x0: 2,
                    x1: 10,
                    y: 0,
                },
                FontChar {
                    ch: '1',
                    x0: 10,
                    x1: 18,
                    y: 0,
                },
            ],
        };
        // Alpha bitmap where '|' has opaque pixels
        let mut alpha = vec![0u8; 18 * 10 * 4];
        for y in 0..10 {
            for x in 0..2 {
                let idx = (y * 18 + x) * 4;
                alpha[idx] = 255;
            }
        }
        let atlas = FontAtlas::new(font.clone(), 18, 10, alpha.clone(), alpha);

        // Leading spaces (as used in odometer padding e.g. "  1") must not draw '|'
        let rendered = atlas.render_aligned(
            "  1",
            40,
            10,
            false,
            [255, 255, 255],
            TextAlign {
                orientation: 1,
                grid: 1,
            },
        );
        // The first 10 pixels horizontally (where spaces sit) must have 0 alpha!
        for y in 0..10 {
            for x in 0..10 {
                let idx = (y * 40 + x) * 4;
                assert_eq!(
                    rendered[idx + 3],
                    0,
                    "space pixel at ({x}, {y}) must be transparent"
                );
            }
        }

        // glyph(' ') must not return the '|' character
        assert_eq!(font.glyph(' '), None);
        // space_width should fall back to '0' width (8)
        assert_eq!(font.space_width(), 8);
    }

    #[test]
    fn explicit_space_glyph_keeps_its_bitmap_coverage() {
        let font = Font {
            name: "inverted-test".into(),
            height: 2,
            chars: vec![
                FontChar {
                    ch: 'A',
                    x0: 0,
                    x1: 1,
                    y: 0,
                },
                FontChar {
                    ch: ' ',
                    x0: 1,
                    x1: 3,
                    y: 0,
                },
            ],
            ..Default::default()
        };
        let alpha = vec![255; 3 * 2 * 4];
        let color = [20, 40, 60, 255].repeat(3 * 2);
        let atlas = FontAtlas::new(font, 3, 2, color, alpha);
        assert_eq!(atlas.font.text_width("A A"), 4);
        assert_eq!(atlas.text_width("A A"), 4);
        for full_color in [false, true] {
            for (text, height) in [("A A", 2), ("A A@A A", 4)] {
                let rendered = atlas.render_aligned(
                    text,
                    4,
                    height,
                    full_color,
                    [236, 250, 249],
                    TextAlign {
                        orientation: 1,
                        grid: 1,
                    },
                );
                let expected = if full_color {
                    [20, 40, 60, 255]
                } else {
                    [236, 250, 249, 255]
                };
                for pixel in rendered.chunks_exact(4) {
                    assert_eq!(
                        pixel, expected,
                        "explicit spaces must render their atlas pixels"
                    );
                }
            }
        }
    }

    #[test]
    fn centered_multiline_text_centers_each_line_by_default() {
        let font = Font {
            name: "multiline-origin-test".into(),
            height: 2,
            gap: 0,
            chars: vec![
                FontChar {
                    ch: 'A',
                    x0: 0,
                    x1: 1,
                    y: 0,
                },
                FontChar {
                    ch: 'B',
                    x0: 1,
                    x1: 3,
                    y: 0,
                },
            ],
            ..Default::default()
        };
        let alpha = vec![255; 3 * 2 * 4];
        let atlas = FontAtlas::new(font, 3, 2, alpha.clone(), alpha);
        let image = atlas.render("AB@A", 10, 4, false, [255, 255, 255]);
        let left = |row: usize| {
            (0..10)
                .find(|&x| image[(row * 10 + x) * 4 + 3] != 0)
                .unwrap()
        };

        assert_eq!(left(0), 3);
        assert_eq!(left(2), 4);
    }

    #[test]
    fn centered_multiline_text_can_share_an_origin() {
        let font = Font {
            name: "multiline-origin-test".into(),
            height: 2,
            gap: 0,
            chars: vec![
                FontChar {
                    ch: 'A',
                    x0: 0,
                    x1: 1,
                    y: 0,
                },
                FontChar {
                    ch: 'B',
                    x0: 1,
                    x1: 3,
                    y: 0,
                },
            ],
            ..Default::default()
        };
        let alpha = vec![255; 3 * 2 * 4];
        let atlas = FontAtlas::new(font, 3, 2, alpha.clone(), alpha);
        let image = atlas.render_aligned_with_multiline(
            "AB@A",
            10,
            4,
            false,
            [255; 3],
            TextAlign::default(),
            MultilineAlignment::SharedOrigin,
        );
        let left = |row: usize| {
            (0..10)
                .find(|&x| image[(row * 10 + x) * 4 + 3] != 0)
                .unwrap()
        };

        assert_eq!(left(0), left(2));
    }

    #[test]
    fn overflowing_multiline_text_keeps_the_last_line_visible() {
        let font = Font {
            path: PathBuf::new(),
            name: "overflow-test".into(),
            height: 6,
            gap: 0,
            chars: vec![FontChar {
                ch: 'A',
                x0: 0,
                x1: 1,
                y: 0,
            }],
            ..Default::default()
        };
        let mut alpha = vec![0u8; 6 * 6 * 4];
        for y in 1..5 {
            alpha[(y * 6 * 4) as usize] = 255;
        }
        let atlas = FontAtlas::new(font, 6, 6, alpha.clone(), alpha);
        let image = atlas.render("A@A@A", 1, 12, false, [255, 255, 255]);
        assert!(
            image[(10 * 4) + 3] != 0,
            "last line must not be pushed below the texture"
        );
        // as Omsi.exe: the block centred at -3, cut at both edges - the first line's top
        // rows are gone, the middle one stands at 3
        let lit = |img: &[u8], y: usize| img[y * 4 + 3] != 0;
        assert!(lit(&image, 0) && !lit(&image, 2) && lit(&image, 4) && lit(&image, 7));
        // a leading '@' is an empty first line of the block (#1387): with ten lines of 6 in
        // 48 the block starts at -6, so the first text line stands at 0, not lower
        let image = atlas.render("@A@A@A@A@A@A@A@A@", 1, 48, false, [255, 255, 255]);
        assert!(lit(&image, 1) && !lit(&image, 0));
    }

    #[test]
    fn invalid_char_renders_as_space() {
        let font = Font {
            path: PathBuf::new(),
            name: "LCD_Test".into(),
            bitmap: "lcd.bmp".into(),
            alpha: "lcd_alpha.bmp".into(),
            height: 10,
            gap: 1,
            chars: vec![
                FontChar {
                    ch: '|',
                    x0: 0,
                    x1: 2,
                    y: 0,
                },
                FontChar {
                    ch: '0',
                    x0: 2,
                    x1: 10,
                    y: 0,
                },
                FontChar {
                    ch: '1',
                    x0: 10,
                    x1: 18,
                    y: 0,
                },
                FontChar {
                    ch: ' ',
                    x0: 18,
                    x1: 28,
                    y: 0,
                },
            ],
        };
        assert_eq!(font.text_width("0x1"), font.text_width("0 1"))
    }

    #[test]
    fn glyph_lookup_and_rasterizer_cover_ascii_unicode_and_blending() {
        let font = Font {
            name: "lookup-blend-test".into(),
            height: 2,
            gap: 0,
            chars: vec![
                FontChar {
                    ch: 'A',
                    x0: 0,
                    x1: 2,
                    y: 0,
                },
                FontChar {
                    ch: 'ä',
                    x0: 2,
                    x1: 4,
                    y: 0,
                },
                FontChar {
                    ch: ' ',
                    x0: 4,
                    x1: 6,
                    y: 0,
                },
            ],
            ..Default::default()
        };
        let (aw, ah) = (6usize, 2usize);
        let mut color = vec![0u8; aw * ah * 4];
        let mut alpha = vec![0u8; aw * ah * 4];
        // 'A': opaque (a=255) on row 0, semi-transparent (a=128) on row 1
        for x in 0..2 {
            color[x * 4..x * 4 + 4].copy_from_slice(&[100, 150, 200, 255]);
            alpha[x * 4] = 255;
            color[(aw + x) * 4..(aw + x) * 4 + 4].copy_from_slice(&[100, 150, 200, 255]);
            alpha[(aw + x) * 4] = 128;
        }
        // 'ä': opaque green
        for y in 0..2 {
            for x in 2..4 {
                color[(y * aw + x) * 4..(y * aw + x) * 4 + 4].copy_from_slice(&[10, 220, 30, 255]);
                alpha[(y * aw + x) * 4] = 255;
            }
        }
        let atlas = FontAtlas::new(font, aw as u32, ah as u32, color, alpha);
        // Lowercase 'a' falls back to 'A', unknown '?' falls back to ' '.
        assert_eq!(atlas.text_width("aä?"), 6);
        assert_eq!(atlas.text_width("Aä "), 6);

        // Full-color render: verify opaque fast path and blended alpha path.
        let img = atlas.render_aligned(
            "aä",
            4,
            2,
            true,
            [255, 255, 255],
            TextAlign {
                orientation: 1,
                grid: 1,
            },
        );
        assert_eq!(&img[0..4], &[100, 150, 200, 255]);
        assert_eq!(&img[8..12], &[10, 220, 30, 255]);
        assert_eq!(img[(4 * 4) + 3], 128);

        // Tinted render clipped to narrower width (2 px): must not panic and keeps 'a'.
        let clipped = atlas.render_aligned(
            "aä",
            2,
            2,
            false,
            [40, 80, 120],
            TextAlign {
                orientation: 1,
                grid: 1,
            },
        );
        assert_eq!(&clipped[0..4], &[40, 80, 120, 255]);
        assert_eq!(clipped[(2 * 4) + 3], 128);
    }
}
