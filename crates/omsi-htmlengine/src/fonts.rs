//! The faces pages are drawn with, for both engines.

use ab_glyph::{Font, FontRef, VariableFont};
use std::path::Path;
use std::sync::OnceLock;

pub const INTER: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");
thread_local! {
    /// The regular and the bold face, parsed once per thread instead of once per frame.
    static FONTS: Option<(FontRef<'static>, FontRef<'static>)> = FontRef::try_from_slice(INTER).ok().map(|reg| {
        let mut bold = reg.clone();
        bold.set_variation(b"wght", 700.0);
        (reg, bold)
    });
}

/// Run `f` with the regular and the bold face; `None` when the font does not parse.
pub fn with_fonts<R>(f: impl FnOnce(&FontRef<'static>, &FontRef<'static>) -> R) -> Option<R> {
    FONTS.with(|p| p.as_ref().map(|(reg, bold)| f(reg, bold)))
}

/// A regular and a bold face.
type Faces = (FontRef<'static>, FontRef<'static>);

/// The system's files for the characters Inter lacks, regular and bold (a bare name is one
/// of the Windows fonts); of each list the first that is there.
const KOREAN: &[(&str, &str)] = &[
    ("malgun.ttf", "malgunbd.ttf"),
    ("/System/Library/Fonts/Supplemental/AppleGothic.ttf", ""),
];
const CHINESE: &[(&str, &str)] = &[
    ("msyh.ttc", "msyhbd.ttc"),
    ("msjh.ttc", "msjhbd.ttc"),
    ("/System/Library/Fonts/Hiragino Sans GB.ttc", ""),
    ("/system/fonts/NotoSansCJK-Regular.ttc", ""),
    ("/system/fonts/NotoSerifCJK-Regular.ttc", ""),
    ("/system/fonts/DroidSansFallback.ttf", ""),
    (
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
    ),
    (
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Bold.ttc",
    ),
    (
        "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Bold.ttc",
    ),
    (
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        "",
    ),
    (
        "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
        "",
    ),
];

fn read_faces(regular: &Path, bold: &Path) -> Option<Faces> {
    let face = |path: &Path| {
        let bytes: &'static [u8] = std::fs::read(path).ok()?.leak();
        FontRef::try_from_slice_and_index(bytes, 0).ok()
    };
    let regular = face(regular)?;
    let bold = face(bold).unwrap_or_else(|| regular.clone());
    Some((regular, bold))
}

fn first_of(files: &[(&str, &str)]) -> Option<Faces> {
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let dir = Path::new(&windows).join("Fonts");
    (files.iter()).find_map(|(regular, bold)| read_faces(&dir.join(regular), &dir.join(bold)))
}

/// The faces for the characters Inter lacks, in the order to ask them for `ch`: the file in
/// `OMSI_HTML_FALLBACK_FONT` (and `..._BOLD`), then the system's. A Korean font has a part of
/// the Chinese characters only, so those come from a Chinese font first (#5351). Each is
/// read once per process, when a character first needs it.
fn fallbacks(ch: char) -> impl Iterator<Item = (u8, &'static Faces)> {
    static OWN: OnceLock<Option<Faces>> = OnceLock::new();
    static HANGUL: OnceLock<Option<Faces>> = OnceLock::new();
    static HAN: OnceLock<Option<Faces>> = OnceLock::new();
    let own = || {
        OWN.get_or_init(|| {
            let regular = omsi_cfg::flags::OMSI_HTML_FALLBACK_FONT.os()?;
            let bold = omsi_cfg::flags::OMSI_HTML_FALLBACK_FONT_BOLD.os();
            read_faces(regular.as_ref(), bold.unwrap_or_default().as_ref())
        })
    };
    let hangul =
        matches!(ch, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7ff}');
    let order = if hangul { [1, 2, 3] } else { [1, 3, 2] };
    order.into_iter().filter_map(move |k| {
        let faces = match k {
            1 => own(),
            2 => HANGUL.get_or_init(|| first_of(KOREAN)),
            _ => HAN.get_or_init(|| first_of(CHINESE)),
        };
        Some((k, faces.as_ref()?))
    })
}

/// The face that draws `ch`, its glyph and which face it is (0 = `font`, else a fallback):
/// `font` itself, or a fallback face when `font` has no glyph for it.
pub fn face_for<R>(
    font: &FontRef<'static>,
    bold: bool,
    ch: char,
    f: impl FnOnce(&FontRef<'static>, ab_glyph::GlyphId, u8) -> R,
) -> R {
    let id = font.glyph_id(ch);
    if id.0 != 0 || ch.is_ascii() {
        return f(font, id, 0);
    }
    let other = fallbacks(ch).find_map(|(k, (regular, b))| {
        let face = if bold { b } else { regular };
        let id = face.glyph_id(ch);
        (id.0 != 0).then_some((face, id, k))
    });
    match other {
        Some((face, id, k)) => f(face, id, k),
        None => f(font, id, 0),
    }
}
