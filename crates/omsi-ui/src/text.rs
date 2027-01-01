//! Inter, the interface font (SIL Open Font Licence 1.1), in several weights of its variable font.

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, VariableFont};

const INTER: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Weight {
    Regular,
    Medium,
    Bold,
    Black,
    /// Semi-bold, a little narrower than bold: figures in a tight space (Inter has no width
    /// axis, so this is a lighter weight rather than a narrow one).
    Condensed,
}

impl Weight {
    const ALL: [Weight; 5] = [
        Weight::Regular,
        Weight::Medium,
        Weight::Bold,
        Weight::Black,
        Weight::Condensed,
    ];
    fn wght(self) -> f32 {
        match self {
            Weight::Regular => 400.0,
            Weight::Medium => 500.0,
            Weight::Bold => 700.0,
            Weight::Black => 900.0,
            Weight::Condensed => 600.0,
        }
    }
}

/// A line of text as coverage: `w` x `h` alpha values; the baseline is `ascent` pixels
/// below the top.
#[derive(Debug, Clone)]
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    pub alpha: Vec<u8>,
    pub ascent: f32,
}

/// A character Inter has in place of one it has not (a box would show).
fn substitute(c: char) -> char {
    match c {
        '→' | '▸' | '➜' | '⟶' | '►' | '▶' => '›',
        '←' | '◂' | '◀' => '‹',
        '★' | '☆' => '•',
        '⚠' => '!',
        '✓' | '✔' => '•',
        '✕' | '✖' => '×',
        // every kind of dash and the raised dot: a plain hyphen
        '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' | '⸺' | '⸻' | '﹘' | '－' | '·' => {
            '-'
        }
        c => c,
    }
}

/// Letters written as a base and a combining mark (Unicode's decomposed form, which is how
/// macOS stores file names: "Eiseska\u{308}lte.owt") as the one letter Inter draws - the
/// mark alone was a box after a plain "a" in the launcher's weather list.
pub fn composed(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.chars().any(|c| ('\u{300}'..='\u{36f}').contains(&c)) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if ('\u{300}'..='\u{36f}').contains(&c) {
            if let Some(base) = out.pop() {
                match compose(base, c) {
                    Some(k) => out.push(k),
                    None => out.push(base),
                }
            }
            continue;
        }
        out.push(c);
    }
    std::borrow::Cow::Owned(out)
}

/// The precomposed letter for `base` + combining `mark` (the Latin letters of the maps'
/// countries: German, French, Polish, Czech, Hungarian, Serbian/Croatian latin).
fn compose(base: char, mark: char) -> Option<char> {
    let table: &[(char, &str, &str)] = &[
        ('\u{308}', "aeiouyAEIOUY", "äëïöüÿÄËÏÖÜŸ"),
        (
            '\u{301}',
            "aeiouyAEIOUYcnszlrCNSZLR",
            "áéíóúýÁÉÍÓÚÝćńśźĺŕĆŃŚŹĹŔ",
        ),
        ('\u{300}', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ('\u{302}', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        ('\u{303}', "anoANO", "ãñõÃÑÕ"),
        ('\u{30c}', "cdenrstzCDENRSTZ", "čďěňřšťžČĎĚŇŘŠŤŽ"),
        ('\u{30a}', "auAU", "åůÅŮ"),
        ('\u{327}', "cstCST", "çşţÇŞŢ"),
        ('\u{328}', "aeAE", "ąęĄĘ"),
        ('\u{307}', "zZ", "żŻ"),
        ('\u{30b}', "ouOU", "őűŐŰ"),
    ];
    let (_, from, to) = table.iter().find(|(m, _, _)| *m == mark)?;
    let k = from.chars().position(|c| c == base)?;
    to.chars().nth(k)
}

/// Padding around a rendered line (pixels), so that linear filtering does not bleed.
pub const PAD: u32 = 1;

pub struct Fonts {
    /// One copy for every interface of the game.
    faces: &'static [(Weight, FontVec)],
}

const KEPT_WIDTHS: usize = 4096;
const KEPT_CAP_HEIGHTS: usize = 256;

/// Widths and capital heights already worked out, by weight and size: an interface asks for
/// the same ones at every redraw, and the variable font works each glyph out anew.
#[derive(Default)]
struct Measures {
    language: String,
    widths: hashbrown::HashMap<(Weight, u32), hashbrown::HashMap<String, f32>>,
    kept_widths: usize,
    cap_heights: hashbrown::HashMap<(Weight, u32), f32>,
}

impl Measures {
    fn width(&mut self, language: &str, text: &str, px: f32, weight: Weight) -> Option<f32> {
        // (the fallback font of a character goes by the language)
        if self.language != language {
            self.language = language.to_string();
            self.widths.clear();
            self.kept_widths = 0;
        }
        self.widths.get(&(weight, px.to_bits()))?.get(text).copied()
    }

    fn keep_width(&mut self, text: &str, px: f32, weight: Weight, width: f32) {
        if self.kept_widths >= KEPT_WIDTHS {
            self.widths.clear();
            self.kept_widths = 0;
        }
        let of_size = self.widths.entry((weight, px.to_bits())).or_default();
        if of_size.insert(text.to_string(), width).is_none() {
            self.kept_widths += 1;
        }
    }
}

thread_local! {
    static MEASURES: std::cell::RefCell<Measures> = std::cell::RefCell::default();
}

/// The system's fonts for the scripts Inter has not (Chinese, Japanese, Korean, the
/// Devanagari of Hindi, Arabic, Thai, Georgian ...): read the first time such a character is drawn,
/// from where each system keeps them - nothing is shipped, and nothing is read for a
/// language Inter covers. Each carries the interface language it is best for: Chinese,
/// Japanese and Korean share thousands of characters and each font draws them its own
/// country's way, so the interface's own language picks first.
fn fallback_fonts() -> &'static [(&'static str, FontVec)] {
    static FALLBACK: std::sync::OnceLock<Vec<(&'static str, FontVec)>> = std::sync::OnceLock::new();
    FALLBACK.get_or_init(|| {
        const PATHS: &[(&str, &str)] = &[
            // Windows
            ("ja", "C:\\Windows\\Fonts\\YuGothM.ttc"),
            ("zh", "C:\\Windows\\Fonts\\msyh.ttc"),
            ("zh-tw", "C:\\Windows\\Fonts\\msjh.ttc"),
            ("ja", "C:\\Windows\\Fonts\\meiryo.ttc"),
            ("ko", "C:\\Windows\\Fonts\\malgun.ttf"),
            // (Thai from fonts whose marks sit right without a shaper: Tahoma's do, those of
            // Leelawadee and macOS's Thonburi wait for one - Thonburi even draws them on
            // dotted circles)
            ("th", "C:\\Windows\\Fonts\\tahoma.ttf"),
            ("hi", "C:\\Windows\\Fonts\\Nirmala.ttf"),
            ("hi", "C:\\Windows\\Fonts\\NirmalaUI.ttf"),
            ("ka", "C:\\Windows\\Fonts\\sylfaen.ttf"),
            ("", "C:\\Windows\\Fonts\\segoeui.ttf"),
            // macOS
            ("zh", "/System/Library/Fonts/Hiragino Sans GB.ttc"),
            ("ja", "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc"),
            ("zh-tw", "/System/Library/Fonts/STHeiti Light.ttc"),
            ("ko", "/System/Library/Fonts/AppleSDGothicNeo.ttc"),
            ("th", "/System/Library/Fonts/Supplemental/SukhumvitSet.ttc"),
            ("th", "/System/Library/Fonts/Supplemental/Silom.ttf"),
            ("hi", "/System/Library/Fonts/Kohinoor.ttc"),
            (
                "hi",
                "/System/Library/Fonts/Supplemental/Devanagari Sangam MN.ttc",
            ),
            ("ka", "/System/Library/Fonts/SFGeorgian.ttf"),
            ("", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
            ("", "/System/Library/Fonts/GeezaPro.ttc"),
            // Android
            ("", "/system/fonts/NotoSansCJK-Regular.ttc"),
            ("", "/system/fonts/NotoSerifCJK-Regular.ttc"),
            ("th", "/system/fonts/NotoSansThai-Regular.ttf"),
            ("hi", "/system/fonts/NotoSansDevanagari-Regular.otf"),
            ("hi", "/system/fonts/NotoSansDevanagariUI-VF.ttf"),
            ("hi", "/system/fonts/NotoSansDevanagari-VF.ttf"),
            ("ka", "/system/fonts/NotoSansGeorgian-VF.ttf"),
            ("", "/system/fonts/NotoNaskhArabic-Regular.ttf"),
            ("", "/system/fonts/DroidSansFallback.ttf"),
            // Linux
            ("", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            ("", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc"),
            (
                "",
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            ),
            (
                "",
                "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
            ),
            (
                "",
                "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc",
            ),
            (
                "th",
                "/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
            ),
            ("th", "/usr/share/fonts/truetype/tlwg/Garuda.ttf"),
            (
                "hi",
                "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf",
            ),
            ("hi", "/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf"),
            (
                "ka",
                "/usr/share/fonts/truetype/noto/NotoSansGeorgian-Regular.ttf",
            ),
            (
                "",
                "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            ),
            (
                "",
                "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
            ),
            ("", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        ];
        let mut out = Vec::new();
        for (lang, p) in PATHS {
            let Ok(data) = std::fs::read(p) else { continue };
            if let Ok(f) = FontVec::try_from_vec_and_index(data, 0) {
                out.push((*lang, f));
            }
        }
        out
    })
}

/// The system font that draws `c` when Inter has it not: one meant for the interface's
/// language first, then any. For the game's own texts as much as the launcher's.
pub fn fallback_font(c: char) -> Option<&'static FontVec> {
    crate::i18n::with_language(|lang| fallback_font_in(lang, c))
}

/// [`fallback_font`] for the interface language `lang`.
pub fn fallback_font_in(lang: &str, c: char) -> Option<&'static FontVec> {
    let fonts = fallback_fonts();
    let has = |f: &FontVec| f.glyph_id(c).0 != 0;
    if !lang.is_empty() {
        if let Some((_, f)) = fonts.iter().find(|(l, f)| *l == lang && has(f)) {
            return Some(f);
        }
    }
    fonts.iter().find(|(_, f)| has(f)).map(|(_, f)| f)
}

/// Whether `c` has to come from another font than Inter (`main`).
pub fn needs_fallback(main: &impl Font, c: char) -> bool {
    !(main.glyph_id(c).0 != 0
        || (c as u32) < 0x2000 && !((c as u32) >= 0x0590 && (c as u32) < 0x1100))
}

/// The font that draws `c`: Inter (`main`), else the first system font that has it.
fn font_for<'a>(main: &'a FontVec, c: char) -> &'a FontVec {
    if !needs_fallback(main, c) {
        return main;
    }
    fallback_font(c).unwrap_or(main)
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

impl Fonts {
    pub fn new() -> Fonts {
        static FACES: std::sync::OnceLock<Vec<(Weight, FontVec)>> = std::sync::OnceLock::new();
        let faces = FACES.get_or_init(|| {
            Weight::ALL
                .iter()
                .filter_map(|&w| {
                    let mut f = FontVec::try_from_vec(INTER.to_vec()).ok()?;
                    f.set_variation(b"wght", w.wght());
                    Some((w, f))
                })
                .collect()
        });
        Fonts { faces }
    }

    fn face(&self, w: Weight) -> &FontVec {
        &self
            .faces
            .iter()
            .find(|(k, _)| *k == w)
            .unwrap_or(&self.faces[0])
            .1
    }

    /// Width of `text` in pixels at `px`.
    pub fn width(&self, text: &str, px: f32, weight: Weight) -> f32 {
        self.width_as_is(&crate::i18n::tr(text), px, weight)
    }

    /// [`Fonts::width`] of a text that is not the interface's own (a Lua plugin's): as it
    /// is, not looked up in the translations.
    pub fn width_as_is(&self, text: &str, px: f32, weight: Weight) -> f32 {
        let kept = MEASURES.with_borrow_mut(|m| {
            crate::i18n::with_language(|language| m.width(language, text, px, weight))
        });
        if let Some(w) = kept {
            return w;
        }
        let w = self.measured_width(text, px, weight);
        MEASURES.with_borrow_mut(|m| m.keep_width(text, px, weight, w));
        w
    }

    fn measured_width(&self, text: &str, px: f32, weight: Weight) -> f32 {
        let comp = composed(text);
        let text = &*comp;
        let main = self.face(weight);
        let mut w = 0.0;
        let mut prev: Option<(ab_glyph::GlyphId, *const FontVec)> = None;
        for c in text.chars().map(substitute) {
            let font = font_for(main, c);
            let f = font.as_scaled(PxScale::from(px));
            let id = f.glyph_id(c);
            if let Some((p, pf)) = prev {
                if std::ptr::eq(pf, font) {
                    w += f.kern(p, id);
                }
            }
            w += f.h_advance(id);
            prev = Some((id, font as *const FontVec));
        }
        w
    }

    /// Line height (ascent − descent) at `px`.
    pub fn line_height(&self, px: f32, weight: Weight) -> f32 {
        let f = self.face(weight).as_scaled(PxScale::from(px));
        f.ascent() - f.descent()
    }

    /// Height of capitals above the baseline at `px` (for centring a line on a box).
    pub fn cap_height(&self, px: f32, weight: Weight) -> f32 {
        let key = (weight, px.to_bits());
        if let Some(h) = MEASURES.with_borrow(|m| m.cap_heights.get(&key).copied()) {
            return h;
        }
        let h = self.measured_cap_height(px, weight);
        MEASURES.with_borrow_mut(|m| {
            if m.cap_heights.len() >= KEPT_CAP_HEIGHTS {
                m.cap_heights.clear();
            }
            m.cap_heights.insert(key, h);
        });
        h
    }

    fn measured_cap_height(&self, px: f32, weight: Weight) -> f32 {
        let f = self.face(weight).as_scaled(PxScale::from(px));
        let id = f.glyph_id('H');
        let g = id.with_scale(PxScale::from(px));
        self.face(weight)
            .outline_glyph(g)
            .map(|o| -o.px_bounds().min.y)
            .unwrap_or(f.ascent() * 0.7)
    }

    /// The longest start of `text` that fits in `max` pixels, with an ellipsis when cut.
    pub fn fit(&self, text: &str, px: f32, weight: Weight, max: f32) -> String {
        let translated = crate::i18n::tr(text);
        let comp = composed(&translated);
        let text = &*comp;
        if self.width(text, px, weight) <= max {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let s: String = chars[..mid]
                .iter()
                .collect::<String>()
                .trim_end()
                .to_string()
                + "…";
            if self.width(&s, px, weight) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        chars[..lo]
            .iter()
            .collect::<String>()
            .trim_end()
            .to_string()
            + "…"
    }

    /// Rasterise one line.
    pub fn render(&self, text: &str, px: f32, weight: Weight) -> Bitmap {
        let comp = composed(text);
        let text = &*comp;
        let font = self.face(weight);
        let f = font.as_scaled(PxScale::from(px));
        let pad = PAD as f32;
        let asc = f.ascent();
        let h = ((asc - f.descent()).ceil() as u32 + 2 * PAD).max(1);
        let mut glyphs: Vec<(&FontVec, ab_glyph::Glyph)> = Vec::new();
        let mut x = pad;
        let mut prev: Option<(ab_glyph::GlyphId, *const FontVec)> = None;
        for c in text.chars().map(substitute) {
            let gf = font_for(font, c);
            let sf = gf.as_scaled(PxScale::from(px));
            let id = sf.glyph_id(c);
            if let Some((p, pf)) = prev {
                if std::ptr::eq(pf, gf) {
                    x += sf.kern(p, id);
                }
            }
            glyphs.push((
                gf,
                id.with_scale_and_position(PxScale::from(px), ab_glyph::point(x, pad + asc)),
            ));
            x += sf.h_advance(id);
            prev = Some((id, gf as *const FontVec));
        }
        let _ = &f;
        let w = (x.ceil() as u32 + PAD).max(1);
        let mut cov = vec![0f32; (w * h) as usize];
        for (gf, g) in glyphs {
            if let Some(o) = gf.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, c| {
                    let xx = b.min.x as i32 + gx as i32;
                    let yy = b.min.y as i32 + gy as i32;
                    if xx >= 0 && yy >= 0 && (xx as u32) < w && (yy as u32) < h {
                        let i = (yy as u32 * w + xx as u32) as usize;
                        cov[i] = (cov[i] + c).min(1.0);
                    }
                });
            }
        }
        Bitmap {
            w,
            h,
            alpha: cov.iter().map(|c| (c * 255.0).round() as u8).collect(),
            ascent: asc + pad,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_differ_and_text_fits() {
        let f = Fonts::new();
        let regular = f.render("Bauernhof", 20.0, Weight::Regular);
        let bold = f.render("Bauernhof", 20.0, Weight::Bold);
        let ink = |b: &Bitmap| b.alpha.iter().map(|&a| a as u64).sum::<u64>();
        assert!(
            ink(&bold) > ink(&regular) * 11 / 10,
            "bold {} regular {}",
            ink(&bold),
            ink(&regular)
        );
        assert!(
            f.width("Bauernhof", 20.0, Weight::Condensed)
                < f.width("Bauernhof", 20.0, Weight::Bold)
        );
        let cut = f.fit("Krankenhaus Grundorf Nord", 16.0, Weight::Regular, 100.0);
        assert!(
            cut.ends_with('…') && f.width(&cut, 16.0, Weight::Regular) <= 100.0,
            "{cut}"
        );
        assert_eq!(f.fit("Kurz", 16.0, Weight::Regular, 100.0), "Kurz");
    }

    #[test]
    fn a_measure_asked_again_is_the_one_worked_out() {
        let f = Fonts::new();
        for (text, px, weight) in [
            ("Rathaus Spandau", 12.5, Weight::Bold),
            ("350 m", 19.0, Weight::Medium),
            ("Żółć › 12", 11.0, Weight::Regular),
        ] {
            let fresh = f.measured_width(text, px, weight);
            assert_eq!(f.width_as_is(text, px, weight), fresh);
            assert_eq!(f.width_as_is(text, px, weight), fresh);
            assert_ne!(f.width_as_is(text, px * 2.0, weight), fresh);
            let cap = f.measured_cap_height(px, weight);
            assert_eq!(f.cap_height(px, weight), cap);
            assert_eq!(f.cap_height(px, weight), cap);
        }
    }

    #[test]
    fn widths_are_kept_by_size_emptied_when_full_and_dropped_with_the_language() {
        let mut m = Measures::default();
        assert_eq!(m.width("", "Bauernhof", 14.0, Weight::Regular), None);
        m.keep_width("Bauernhof", 14.0, Weight::Regular, 61.5);
        assert_eq!(m.width("", "Bauernhof", 14.0, Weight::Regular), Some(61.5));
        assert_eq!(m.width("", "Bauernhof", 15.0, Weight::Regular), None);
        assert_eq!(m.width("", "Bauernhof", 14.0, Weight::Bold), None);
        for k in 0..KEPT_WIDTHS + 10 {
            m.keep_width(&k.to_string(), 14.0, Weight::Regular, k as f32);
        }
        assert!(m.kept_widths <= KEPT_WIDTHS, "{}", m.kept_widths);
        assert_eq!(m.width("", "4100", 14.0, Weight::Regular), Some(4100.0));
        assert_eq!(m.width("ja", "4100", 14.0, Weight::Regular), None);
        assert_eq!(m.kept_widths, 0);
    }

    #[test]
    fn kept_capital_heights_are_emptied_when_full() {
        let f = Fonts::new();
        for k in 0..KEPT_CAP_HEIGHTS + 10 {
            f.cap_height(8.0 + k as f32 * 0.25, Weight::Regular);
        }
        let kept = MEASURES.with_borrow(|m| m.cap_heights.len());
        assert!((1..=KEPT_CAP_HEIGHTS).contains(&kept), "{kept}");
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;
    /// Scripts Inter lacks are drawn with a system font where the system has one.
    #[test]
    fn cjk_and_devanagari_come_from_the_system() {
        if fallback_fonts().is_empty() {
            return;
        }
        let f = Fonts::new();
        for t in ["日本語", "中文", "हिन्दी"] {
            let b = f.render(t, 20.0, Weight::Regular);
            let ink: u64 = b.alpha.iter().map(|&a| a as u64).sum();
            assert!(ink > 1000, "{t}: {ink}");
        }
    }
}

#[cfg(test)]
mod glyph_tests {
    use super::*;
    #[test]
    fn portuguese_letters_are_present_in_inter() {
        let f = ab_glyph::FontRef::try_from_slice(INTER).unwrap();
        // PT-BR + PT-PT: acute, grave, circumflex, tilde and cedilla, both cases.
        for c in "áàâãéêíóôõúçÁÀÂÃÉÊÍÓÔÕÚÇ".chars() {
            assert_ne!(f.glyph_id(c).0, 0, "missing Portuguese glyph {c}");
        }
    }

    #[test]
    fn missing_symbols_are_substituted() {
        let f = ab_glyph::FontRef::try_from_slice(INTER).unwrap();
        for c in "→★⚠✓▸ Bauernhof · 12 °C - ДёЖ".chars() {
            assert!(
                f.glyph_id(substitute(c)).0 != 0 || substitute(c) == ' ',
                "{c}"
            );
        }
    }
}
