//! `[texttexture]`: textures generated from script string variables with `.oft` fonts.
//!
//! Every text texture is identified by its index in the model's `[texttexture]` list;
//! materials refer to it with `[useTextTexture] n`.

#[cfg(test)]
#[path = "texttex/refresh_tests.rs"]
mod refresh_tests;

use hashbrown::{HashMap, HashSet};
use omsi_content::font::{Font, FontAtlas};
use omsi_model::TextTexture;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
struct DecodedFontBitmap {
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
}

pub struct FontLibrary {
    atlases: HashMap<String, Option<Arc<FontAtlas>>>,
    // An .oft can describe several sizes using one image. Loading each size must not
    // decode that image again while scripts wait for the font library's lock.
    images: HashMap<std::path::PathBuf, Option<DecodedFontBitmap>>,
    root: std::path::PathBuf,
    /// Every `[newfont]` under the content roots' Fonts folders, in lookup order; read once.
    index: Option<Vec<Font>>,
    /// The fonts of `root/Fonts` and no other (`only`).
    only_root: bool,
    /// None of a session's or a protected pack's files (`unsealed`).
    unsealed: bool,
}

/// Style words at the end of a font name ("churafont++ 32x8 Bold").
const STYLE_WORDS: &[&str] = &[
    "bold",
    "heavy",
    "black",
    "light",
    "thin",
    "medium",
    "regular",
    "italic",
    "narrow",
    "condensed",
    "wide",
];

/// A font name without its trailing style words, lower case: the family and size.
fn family_of(name: &str) -> String {
    let mut words: Vec<String> = name
        .split_whitespace()
        .map(|w| w.to_ascii_lowercase())
        .collect();
    while words.len() > 1
        && words
            .last()
            .map(|w| STYLE_WORDS.contains(&w.as_str()))
            .unwrap_or(false)
    {
        words.pop();
    }
    words.join(" ")
}

/// The cell size a font's name carries ("Krueger 16x9", "churafont++ Numeric 26x11 Bold"),
/// used to keep a substitute the same size as the font a script asked for.
fn size_of(name: &str) -> Option<(u32, u32)> {
    name.split_whitespace().find_map(|w| {
        let (a, b) = w.split_once(['x', 'X'])?;
        Some((a.parse().ok()?, b.parse().ok()?))
    })
}

impl FontLibrary {
    pub fn new(root: &Path) -> FontLibrary {
        FontLibrary {
            atlases: HashMap::new(),
            images: HashMap::new(),
            root: root.to_path_buf(),
            index: None,
            only_root: false,
            unsealed: false,
        }
    }

    /// The fonts a picture kept on disk may be drawn with: none of a joined session's or a
    /// protected pack's.
    pub fn unsealed(&self) -> FontLibrary {
        FontLibrary {
            unsealed: true,
            only_root: self.only_root,
            ..FontLibrary::new(&self.root)
        }
    }

    /// The fonts of `root/Fonts` alone - not of every content folder: one bus's own (another
    /// player's bus, mounted as its driver has it), which this machine's fonts of the same
    /// names must not stand in for.
    pub fn only(root: &Path) -> FontLibrary {
        FontLibrary {
            only_root: true,
            ..FontLibrary::new(root)
        }
    }

    /// Read the fonts' folders now, so that the first text drawn does not wait for them.
    pub fn warm(&mut self) {
        self.index();
    }

    fn index(&mut self) -> &[Font] {
        if self.index.is_none() {
            let mut dirs = if self.only_root {
                Vec::new()
            } else {
                omsi_cfg::content_dirs("Fonts")
            };
            if self.unsealed {
                dirs.retain(|d| !omsi_cfg::vfs::is_sealed(d));
            }
            if dirs.is_empty() {
                dirs.push(self.root.join("Fonts"));
            }
            let start = std::time::Instant::now();
            let fonts = index_fonts(dirs);
            log::info!(
                "fonts: {} read in {:.2} s",
                fonts.len(),
                start.elapsed().as_secs_f64()
            );
            self.index = Some(fonts);
        }
        self.index.as_deref().unwrap_or(&[])
    }

    /// Internal names declared by installed .oft files.
    pub fn available_names(&mut self) -> Vec<String> {
        let mut names: Vec<_> = self.index().iter().map(|f| f.name.clone()).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// Explicitly discover newly installed fonts, including ones previously missing.
    /// Keep decoded working fonts shared by vehicles; never rescan during a frame.
    pub fn refresh_index(&mut self) {
        self.index = None;
        self.atlases.retain(|_, atlas| atlas.is_some());
        self.images.retain(|_, image| image.is_some());
    }

    /// Preserve working originals. Script textures with named cell sizes need the same
    /// size in a replacement because their scripts lay out individual cells.
    pub fn get_for_vehicle(
        &mut self,
        name: &str,
        fallback: Option<&str>,
        script: bool,
        decode: &dyn Fn(&Path) -> Option<(u32, u32, Vec<u8>)>,
    ) -> Option<Arc<FontAtlas>> {
        if name.trim().is_empty() {
            return None;
        }
        self.get(name, decode).or_else(|| {
            let fallback = fallback.filter(|f| !f.trim().is_empty())?;
            if script {
                // Prefer a matching cell size in the selected family before adapting it.
                if let Some(size) = size_of(name) {
                    let family = |n: &str| {
                        family_of(n)
                            .split_whitespace()
                            .filter(|w| size_of(w).is_none())
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    let wanted = family(fallback);
                    let sibling = self
                        .index()
                        .iter()
                        .find(|f| size_of(&f.name) == Some(size) && family(&f.name) == wanted)
                        .map(|f| f.name.clone());
                    if let Some(sibling) = sibling {
                        if let Some(atlas) = self.get(&sibling, decode) {
                            return Some(atlas);
                        }
                    }
                    let atlas = self.get(fallback, decode)?;
                    if size_of(fallback) != Some(size) {
                        let adapted = adapt_script_font(&atlas, size)?;
                        log::info!("font {name:?}: adapted replacement {fallback:?} to {size:?}");
                        return Some(Arc::new(adapted));
                    }
                    return Some(atlas);
                }
                // A manually chosen replacement is an explicit opt-in for missing
                // script fonts even if their names omit WxH. Without a replacement,
                // preserve the absent-font result used by optional HOF probes.
                return self.get(fallback, decode);
            }
            self.get(fallback, decode)
        })
    }

    pub fn load_script_font(
        &mut self,
        name: &str,
        fallback: Option<&str>,
    ) -> Option<Arc<FontAtlas>> {
        self.get_for_vehicle(name, fallback, true, &|p| {
            crate::image_decode::decode(p)
                .ok()
                .map(|i| (i.width, i.height, i.rgba))
        })
    }

    /// Whether a font of exactly this name is installed.
    pub fn has_exact(&mut self, name: &str) -> bool {
        let wanted = name.trim();
        self.index()
            .iter()
            .any(|f| f.name.trim().eq_ignore_ascii_case(wanted))
    }

    /// The font called `name`, or - when there is none - one of the same family and size in
    /// another weight: mods ask for weights their packs never shipped (the Citaro pack's
    /// Krüger matrix wants "churafont++ Numeric 26x11 Bold" and "churafont++ 32x8 Bold";
    /// the fonts are "churafont++ Numeric 26x11" and "churafont++ 32x8"), and without it
    /// the line number stayed off the destination display. A name of no known family (the
    /// depot strings the matrix tries as custom fonts) is still not found.
    fn find(&mut self, name: &str) -> Option<Font> {
        let wanted = name.trim();
        if wanted.is_empty() {
            return None;
        }
        let index = self.index();
        if let Some(f) = index
            .iter()
            .find(|f| f.name.trim().eq_ignore_ascii_case(wanted))
        {
            return Some(f.clone());
        }
        let family = family_of(wanted);
        // the plain weight first, then the others in file order - but only a font of the same
        // size. A dot-matrix display (the Krüger matrix asks for eight sizes by name, from
        // "Krueger 7x4" to "Krueger 16x9") draws its letters cell by cell: substituting
        // another size there does not make the text wider or narrower, it makes it a soup of
        // letter fragments. Without a font of that size the script must hear "no font" (-1)
        // and pick the next size itself, which is what the original does.
        let size = size_of(wanted);
        let sibling = index
            .iter()
            .filter(|f| size_of(&f.name) == size)
            .find(|f| f.name.trim().eq_ignore_ascii_case(&family))
            .or_else(|| {
                index
                    .iter()
                    .filter(|f| size_of(&f.name) == size)
                    .find(|f| family_of(&f.name) == family)
            });
        let Some(sibling) = sibling else {
            // a display whose font is missing is worth a line in the log: it is the first
            // thing to look at when letters come out wrong on a matrix or a plate
            log::warn!("font \"{wanted}\" is in no Fonts folder of any content root");
            return None;
        };
        log::warn!(
            "font \"{wanted}\" not found; drawing with \"{}\" (same family and size)",
            sibling.name.trim()
        );
        Some(sibling.clone())
    }

    /// `get` with the registered picture decoder (`crate::image_decode`).
    pub fn load(&mut self, name: &str) -> Option<Arc<FontAtlas>> {
        self.get(name, &|p| {
            crate::image_decode::decode(p)
                .ok()
                .map(|i| (i.width, i.height, i.rgba))
        })
    }

    fn decoded_image(
        &mut self,
        file: std::path::PathBuf,
        decode: &dyn Fn(&Path) -> Option<(u32, u32, Vec<u8>)>,
    ) -> Option<DecodedFontBitmap> {
        if let Some(image) = self.images.get(&file) {
            return image.clone();
        }
        let image = decode(&file).map(|(width, height, rgba)| DecodedFontBitmap {
            width,
            height,
            pixels: rgba.into(),
        });
        self.images.insert(file, image.clone());
        image
    }

    /// Fonts are looked up by their `[newfont]` name in the Fonts tree of every
    /// content root (installed mods first, then the installation): a mod's display fonts
    /// live in the content folder, and looking only in the installation's `Fonts` left the
    /// O530's number plate, matrix and dashboard displays empty.
    pub fn get(
        &mut self,
        name: &str,
        decode: &dyn Fn(&Path) -> Option<(u32, u32, Vec<u8>)>,
    ) -> Option<Arc<FontAtlas>> {
        let key = name.to_ascii_lowercase();
        if let Some(a) = self.atlases.get(&key) {
            return a.clone();
        }
        let found = self.find(name);
        let atlas = found.and_then(|f| {
            // the bitmaps sit beside the .oft that names them
            let fonts_dir = f
                .path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.root.join("Fonts"));
            let beside = |name: &str| {
                let path = omsi_cfg::resolve_path(&fonts_dir, name);
                if self.unsealed && omsi_cfg::vfs::is_sealed(&path) {
                    return fonts_dir.join(name.trim());
                }
                path
            };
            let (alpha_path, color_path) = (beside(&f.alpha), beside(&f.bitmap));
            let alpha = self.decoded_image(alpha_path, decode)?;
            let (aw, ah) = (alpha.width, alpha.height);
            let color = match self.decoded_image(color_path, decode) {
                Some(c) if (c.width, c.height) == (aw, ah) => c.pixels,
                Some(c)
                    if c.width > 0
                        && c.height > 0
                        && c.pixels.len() == (c.width as usize * c.height as usize * 4) =>
                {
                    color_at_alpha_pixels(&c.pixels, c.width, c.height, aw, ah).into()
                }
                _ => alpha.pixels.clone(),
            };
            Some(Arc::new(FontAtlas::from_shared(
                f,
                aw,
                ah,
                color,
                alpha.pixels,
            )))
        });
        if atlas.is_none() && !name.trim().is_empty() {
            log::warn!("font \"{name}\" not found");
        }
        self.atlases.insert(key, atlas.clone());
        atlas
    }
}

/// Index top-level fonts first, preserving their lookup order across content roots.
fn index_fonts(dirs: Vec<PathBuf>) -> Vec<Font> {
    let mut pending: VecDeque<_> = dirs.into_iter().map(|dir| (dir, String::new())).collect();
    let mut seen_files = HashSet::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    let mut fonts = Vec::new();
    while let Some((dir, relative)) = pending.pop_front() {
        let mut entries = omsi_cfg::vfs::list_dir(&dir).unwrap_or_default();
        entries.retain(|(name, is_dir)| {
            *is_dir
                || Path::new(name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("oft"))
        });
        // Match the original's Windows listing order within each directory.
        entries.sort_by(|(a, _), (b, _)| {
            omsi_cfg::collate::cmp_as_listed(&a.to_string_lossy(), &b.to_string_lossy())
        });
        let first_in_dir = fonts.len();
        for (name, is_dir) in entries {
            let path = dir.join(&name);
            let relative = format!("{relative}{}", omsi_cfg::name_key(&name.to_string_lossy()));
            if is_dir {
                if omsi_cfg::vfs::is_virtual(&path) || is_plain_directory(&path) {
                    pending.push_back((path, relative + "/"));
                }
            } else if seen_files.insert(relative) {
                // A higher-priority file at the same relative path hides the lower one.
                match Font::load_all(&path) {
                    Err(e) => log::warn!("font file {} not read: {e:#}", path.display()),
                    Ok(list) => {
                        for font in list {
                            let name = font.name.trim().to_ascii_lowercase();
                            match by_name.entry(name) {
                                hashbrown::hash_map::Entry::Occupied(entry) => {
                                    let i = *entry.get();
                                    // Prefer the fuller edited copy only within one directory.
                                    if i >= first_in_dir && same_bitmap_fuller(&fonts[i], &font) {
                                        fonts[i] = font;
                                    }
                                }
                                hashbrown::hash_map::Entry::Vacant(entry) => {
                                    entry.insert(fonts.len());
                                    fonts.push(font);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    fonts
}

/// Skip directory links and Windows junctions so the walk stays inside the font tree.
fn is_plain_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return false;
            }
        }
        metadata.is_dir()
    })
}

/// Repack glyphs into the requested matrix cell size using nearest-neighbour sampling.
fn adapt_script_font(atlas: &FontAtlas, (w, h): (u32, u32)) -> Option<FontAtlas> {
    if h == 0 || w == 0 || h > 256 || w > 256 || atlas.font.height <= 0 {
        return None;
    }
    let mut font = atlas.font.clone();
    let count = u32::try_from(font.chars.len()).ok()?;
    let cols = count.clamp(1, 32);
    let width = cols.checked_mul(w)?;
    let height = count.max(1).div_ceil(cols).checked_mul(h)?;
    let len = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if len > 64 * 1024 * 1024 {
        return None;
    }
    let mut color = vec![0; len];
    let mut alpha = vec![0; len];
    let source_h = font.height as u32;
    for (i, glyph) in font.chars.iter_mut().enumerate() {
        let dx = (i as u32 % cols) * w;
        let dy = (i as u32 / cols) * h;
        let sw = glyph.x1.saturating_sub(glyph.x0).max(0) as u32;
        let dw = if sw == 0 { 0 } else { w };
        for y in 0..h {
            for x in 0..dw {
                let sx = glyph.x0 as i64 + (x as u64 * sw as u64 / w as u64) as i64;
                let sy = glyph.y as i64 + (y as u64 * source_h as u64 / h as u64) as i64;
                if sx < 0 || sy < 0 || sx >= atlas.width as i64 || sy >= atlas.height as i64 {
                    continue;
                }
                let src = (sy as usize * atlas.width as usize + sx as usize) * 4;
                let dst = ((dy + y) as usize * width as usize + (dx + x) as usize) * 4;
                if let (Some(c), Some(a)) =
                    (atlas.color.get(src..src + 4), atlas.alpha.get(src..src + 4))
                {
                    color[dst..dst + 4].copy_from_slice(c);
                    alpha[dst..dst + 4].copy_from_slice(a);
                }
            }
        }
        glyph.x0 = dx as i32;
        glyph.x1 = (dx + dw) as i32;
        glyph.y = dy as i32;
    }
    font.height = h as i32;
    Some(FontAtlas::new(font, width, height, color, alpha))
}

/// `later`, a font of the same name as `kept` in the same folder, is an edited copy of it
/// that only adds letters (see `FontLibrary::index`): cut from the same alpha bitmap, the same
/// height, every letter of `kept` at the same place in it, and more of them. A copy that
/// moves or drops a letter is another font, and Omsi.exe's first one stays.
fn same_bitmap_fuller(kept: &Font, later: &Font) -> bool {
    let bitmap = |f: &Font| {
        f.path.parent().map(|d| {
            omsi_cfg::resolve_path(d, f.alpha.trim())
                .to_string_lossy()
                .to_lowercase()
        })
    };
    let keeps_every_letter = kept.chars.iter().all(|k| {
        later
            .chars
            .iter()
            .any(|c| c.ch == k.ch && (c.x0, c.x1, c.y) == (k.x0, k.x1, k.y))
    });
    bitmap(kept) == bitmap(later)
        && later.height == kept.height
        && later.chars.len() > kept.chars.len()
        && keeps_every_letter
}

/// A font's colour bitmap laid over its alpha bitmap pixel for pixel. Omsi.exe reads a
/// glyph's colour at the very pixel it reads its coverage at, in the colour bitmap's own
/// rows (0x5d67bc: the same scanline row and byte column in both), whatever size either
/// has - a colour bitmap need not be the alpha's size, and often is a small swatch of the
/// one colour (the stock `EFADfont.bmp` is 128 x 128 under a 128 x 200 alpha). Past its
/// edges, where Omsi.exe reads into other rows or fails, the swatch repeats. (Taken as no
/// colour bitmap at all, a full-colour text came out in the alpha's white, #829.)
fn color_at_alpha_pixels(color: &[u8], cw: u32, ch: u32, aw: u32, ah: u32) -> Vec<u8> {
    let mut out = vec![0u8; (aw * ah * 4) as usize];
    for y in 0..ah {
        for x in 0..aw {
            let s = (((y % ch) * cw + x % cw) * 4) as usize;
            let d = ((y * aw + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&color[s..s + 4]);
        }
    }
    out
}

/// Runtime state of one `[texttexture]`.
#[derive(Clone)]
pub struct TextTextureState {
    pub def: TextTexture,
    pub atlas: Option<Arc<FontAtlas>>,
    pub last_text: Option<String>,
    /// Latest rendered RGBA image, present when it changed since the last upload.
    pub pending: Option<Vec<u8>>,
}

impl TextTextureState {
    pub fn new(def: TextTexture, atlas: Option<Arc<FontAtlas>>) -> Self {
        Self {
            def,
            atlas,
            last_text: None,
            pending: None,
        }
    }

    /// Resolve the original font again, or the selected replacement, and invalidate the image.
    pub fn refresh_font(&mut self, lib: &mut FontLibrary, fallback: Option<&str>) {
        self.atlas = lib.get_for_vehicle(&self.def.font, fallback, false, &|p| {
            crate::image_decode::decode(p)
                .ok()
                .map(|i| (i.width, i.height, i.rgba))
        });
        self.last_text = None;
    }

    /// Re-render when the string variable changed. Returns true when a new image is pending.
    pub fn update(&mut self, text: &str) -> bool {
        if self.last_text.as_deref() == Some(text) {
            return false;
        }
        self.last_text = Some(text.to_string());
        self.pending = Some(self.image(text));
        true
    }

    /// The picture of `text` in this texture's font, size, colour and placement.
    pub fn image(&self, text: &str) -> Vec<u8> {
        self.image_with_multiline_alignment(text, omsi_content::font::MultilineAlignment::Automatic)
    }

    /// The picture of `text` with an explicit layout for lines separated by `@`.
    pub fn image_with_multiline_alignment(
        &self,
        text: &str,
        multiline: omsi_content::font::MultilineAlignment,
    ) -> Vec<u8> {
        let (w, h) = (self.def.width.max(1) as u32, self.def.height.max(1) as u32);
        let rgb = [
            self.def.color[0] as u8,
            self.def.color[1] as u8,
            self.def.color[2] as u8,
        ];
        let align = omsi_content::font::TextAlign {
            orientation: self.def.orientation,
            grid: self.def.grid,
        };
        match &self.atlas {
            Some(a) => a.render_aligned_with_multiline(
                text,
                w,
                h,
                self.def.full_color,
                rgb,
                align,
                multiline,
            ),
            None => vec![0u8; (w * h * 4) as usize],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_index_merges_nested_folders_and_keeps_top_level_priority() {
        let root = std::env::temp_dir().join(format!("openomsi-font-index-{}", std::process::id()));
        let addon = root.join("addon/Fonts");
        let stock = root.join("stock/Fonts");
        let write_font = |dir: &Path, file: &str, name: &str| {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(
                path,
                format!("[newfont]\n{name}\ncolor.bmp\nalpha.bmp\n8\n0\n"),
            )
            .unwrap();
        };
        write_font(&stock, "stock.oft", "Original");
        write_font(&addon, "Pack/copy.oft", "Original");
        write_font(&addon, "Pack/Deep/replacement.OFT", "Replacement");
        write_font(&stock, "pack/deep/REPLACEMENT.oft", "Hidden");
        write_font(&stock, "pack/Other.oft", "Other");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&addon, addon.join("Pack/Loop")).unwrap();

        let fonts = index_fonts(vec![addon.clone(), stock.clone()]);
        let mut library = FontLibrary::only(&root.join("addon"));
        let names = library.available_names();
        let atlas = library
            .get("Replacement", &|path| {
                assert!(path.starts_with(addon.join("Pack/Deep")));
                Some((2, 8, vec![255; 64]))
            })
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();

        assert_eq!(names, ["Original", "Replacement"]);
        assert_eq!(atlas.font.name, "Replacement");
        assert_eq!(
            fonts
                .iter()
                .map(|font| font.name.as_str())
                .collect::<Vec<_>>(),
            ["Original", "Other", "Replacement"]
        );
        assert_eq!(fonts[0].path, stock.join("stock.oft"));
    }

    fn bitmap_font(name: &str, folder: &str) -> Font {
        Font {
            path: Path::new(folder).join("display.oft"),
            name: name.into(),
            bitmap: "shared.bmp".into(),
            alpha: "shared.bmp".into(),
            height: 2,
            chars: vec![omsi_content::font::FontChar {
                ch: 'A',
                x0: 0,
                x1: 1,
                y: 0,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn text_texture_multiline_alignment_distinguishes_menu_rows_from_fixed_fields() {
        let font = Font {
            name: "multiline-alignment-test".into(),
            height: 2,
            gap: 0,
            chars: vec![
                omsi_content::font::FontChar {
                    ch: 'A',
                    x0: 0,
                    x1: 1,
                    y: 0,
                },
                omsi_content::font::FontChar {
                    ch: 'B',
                    x0: 1,
                    x1: 3,
                    y: 0,
                },
                omsi_content::font::FontChar {
                    ch: 'D',
                    x0: 0,
                    x1: 1,
                    y: 0,
                },
                omsi_content::font::FontChar {
                    ch: 'N',
                    x0: 1,
                    x1: 2,
                    y: 0,
                },
            ],
            ..Default::default()
        };
        let pixels = vec![255; 3 * 2 * 4];
        let atlas = Arc::new(FontAtlas::new(font, 3, 2, pixels.clone(), pixels));
        let state = TextTextureState::new(
            omsi_model::TextTexture {
                width: 20,
                height: 6,
                ..Default::default()
            },
            Some(atlas),
        );
        let left = |image: &[u8], row: usize| {
            (0..20)
                .find(|&x| image[(row * 20 + x) * 4 + 3] != 0)
                .unwrap()
        };

        let per_line = state.image("AB@A");
        assert_eq!((left(&per_line, 1), left(&per_line, 3)), (8, 9));

        let padded_single_line = state.image("AB   ");
        assert_eq!(left(&padded_single_line, 2), 7);

        let padded_line_number = state.image(&format!("AB{}", " ".repeat(8)));
        assert_eq!(left(&padded_line_number, 2), 4);

        let single_menu_item = state.image(&format!("  AB{}", " ".repeat(33)));
        assert_eq!(left(&single_menu_item, 2), 2);

        let gear_letter = state.image("D       @@");
        assert_eq!(left(&gear_letter, 0), 6);

        let neutral_gear = state.image("N       @@");
        assert_eq!(left(&neutral_gear, 0), 6);

        let padded_menu = state.image("AB        @ A      ");
        assert_eq!((left(&padded_menu, 1), left(&padded_menu, 3)), (4, 5));

        let route_list = state.image("AB@AB  @AB ");
        assert_eq!(
            (
                left(&route_list, 0),
                left(&route_list, 2),
                left(&route_list, 4)
            ),
            (8, 7, 8)
        );

        let different_fixed_fields =
            state.image(&format!("  AB{}@A{}", " ".repeat(25), " ".repeat(14)));
        assert_eq!(
            (
                left(&different_fixed_fields, 1),
                left(&different_fixed_fields, 3)
            ),
            (2, 2)
        );

        let stop_name_after_padded_field = state.image("  AB   @A@AB");
        assert_eq!(
            (
                left(&stop_name_after_padded_field, 1),
                left(&stop_name_after_padded_field, 3),
                left(&stop_name_after_padded_field, 5),
            ),
            (8, 9, 8)
        );

        let shared = state.image_with_multiline_alignment(
            "AB@A",
            omsi_content::font::MultilineAlignment::SharedOrigin,
        );
        assert_eq!(left(&shared, 1), left(&shared, 3));
    }

    #[test]
    fn vehicle_fallback_keeps_native_fonts_and_script_cell_sizes() {
        let mut lib = FontLibrary::new(Path::new("fonts"));
        lib.index = Some(vec![
            bitmap_font("Native 16x9", "fonts"),
            bitmap_font("Replacement 16x9", "fonts"),
        ]);
        let decode = |_: &Path| Some((2, 2, vec![255; 16]));
        let resolve = |lib: &mut FontLibrary, name: &str, script: bool| {
            lib.get_for_vehicle(name, Some("Replacement 16x9"), script, &decode)
                .map(|a| a.font.name.clone())
        };
        assert_eq!(
            resolve(&mut lib, "Native 16x9", true).as_deref(),
            Some("Native 16x9")
        );
        assert_eq!(
            resolve(&mut lib, "Missing 16x9", true).as_deref(),
            Some("Replacement 16x9")
        );
        assert_eq!(
            resolve(&mut lib, "Missing 7x4", true).as_deref(),
            Some("Replacement 16x9")
        );
        assert_eq!(resolve(&mut lib, "", true), None);
        assert_eq!(
            resolve(&mut lib, "Unlabelled Script Font", true).as_deref(),
            Some("Replacement 16x9")
        );
        assert!(
            lib.get_for_vehicle("Optional HOF Probe", None, true, &decode)
                .is_none()
        );
        assert_eq!(
            resolve(&mut lib, "Missing 7x4", false).as_deref(),
            Some("Replacement 16x9")
        );
        assert!(
            lib.get_for_vehicle("Missing 16x9", None, true, &decode)
                .is_none()
        );
    }

    #[test]
    fn different_fonts_share_pixels_without_sharing_their_metrics() {
        let mut lib = FontLibrary::new(Path::new("fonts"));
        let first = bitmap_font("Small", "fonts");
        let mut second = bitmap_font("Wide", "fonts");
        second.gap = 3;
        lib.index = Some(vec![first.clone(), second.clone()]);
        let reads = std::cell::Cell::new(0);
        let pixels = vec![255; 16];
        let decode = |_: &Path| {
            reads.set(reads.get() + 1);
            Some((2, 2, pixels.clone()))
        };
        let small = lib.get("Small", &decode).unwrap();
        let wide = lib.get("Wide", &decode).unwrap();
        assert_eq!(reads.get(), 1);
        assert!(Arc::ptr_eq(&small.alpha, &wide.alpha));
        assert!(Arc::ptr_eq(&small.color, &small.alpha));
        assert_eq!(small.text_width("AA"), 2);
        assert_eq!(wide.text_width("AA"), 8);
        for (actual, font) in [(&small, first), (&wide, second)] {
            let uncached = FontAtlas::new(font, 2, 2, pixels.clone(), pixels.clone());
            assert_eq!(
                actual.render("AA", 12, 4, true, [0; 3]),
                uncached.render("AA", 12, 4, true, [0; 3])
            );
        }
        assert!(Arc::ptr_eq(&small, &lib.get("SMALL", &decode).unwrap()));
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn equal_bitmap_names_in_different_folders_stay_separate() {
        let mut lib = FontLibrary::new(Path::new("fonts"));
        lib.index = Some(vec![
            bitmap_font("Pack A", "pack_a"),
            bitmap_font("Pack B", "pack_b"),
        ]);
        let reads = std::cell::Cell::new(0);
        let decode = |p: &Path| {
            reads.set(reads.get() + 1);
            Some((
                2,
                2,
                vec![if p.starts_with("pack_a") { 10 } else { 20 }; 16],
            ))
        };
        let a = lib.get("Pack A", &decode).unwrap();
        let b = lib.get("Pack B", &decode).unwrap();
        assert_eq!(reads.get(), 2);
        assert_eq!((a.color[0], b.color[0]), (10, 20));
        assert!(!Arc::ptr_eq(&a.color, &b.color));
    }

    #[test]
    fn failed_images_are_remembered_only_in_this_library() {
        let fonts = vec![
            bitmap_font("First", "fonts"),
            bitmap_font("Second", "fonts"),
        ];
        let mut lib = FontLibrary::new(Path::new("fonts"));
        lib.index = Some(fonts.clone());
        let reads = std::cell::Cell::new(0);
        let missing = |_: &Path| {
            reads.set(reads.get() + 1);
            None
        };
        assert!(lib.get("First", &missing).is_none());
        assert!(lib.get("Second", &missing).is_none());
        assert_eq!(reads.get(), 1);
        let mut next = FontLibrary::new(Path::new("fonts"));
        next.index = Some(fonts);
        assert!(
            next.get("First", &|_| Some((2, 2, vec![255; 16])))
                .is_some()
        );
    }

    /// A full-colour font whose colour bitmap is not the alpha's size takes each glyph
    /// pixel's colour from the same pixel of the colour bitmap, as Omsi.exe reads it, not
    /// the alpha's white (#829).
    #[test]
    fn a_colour_bitmap_of_another_size_still_colours_the_glyphs() {
        let dir = std::path::PathBuf::from("/fonts");
        let font = Font {
            path: dir.join("colour.oft"),
            name: "Colour".into(),
            bitmap: "colour.bmp".into(),
            alpha: "colour_alpha.bmp".into(),
            height: 4,
            gap: 0,
            chars: Vec::new(),
        };
        let mut lib = FontLibrary::new(&dir);
        lib.index = Some(vec![font]);
        // a 4 x 4 white alpha under a 2 x 2 swatch: red, green / blue, yellow
        let swatch = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
        ];
        let decode = |p: &Path| -> Option<(u32, u32, Vec<u8>)> {
            match p.file_name()?.to_str()? {
                "colour_alpha.bmp" => Some((4, 4, vec![255; 64])),
                "colour.bmp" => Some((2, 2, swatch.concat())),
                _ => None,
            }
        };
        let atlas = lib.get("Colour", &decode).expect("the font loads");
        assert_eq!((atlas.width, atlas.height), (4, 4));
        for (x, y) in [(0usize, 0usize), (1, 0), (0, 1), (1, 1), (3, 2)] {
            let i = (y * 4 + x) * 4;
            assert_eq!(
                atlas.color[i..i + 4],
                swatch[(y % 2) * 2 + x % 2],
                "pixel ({x}, {y})"
            );
        }
    }

    #[test]
    fn font_families() {
        assert_eq!(
            family_of("churafont++ Numeric 26x11 Bold"),
            "churafont++ numeric 26x11"
        );
        assert_eq!(family_of("churafont++ 32x10 Heavy"), "churafont++ 32x10");
        assert_eq!(family_of("churafont++ 14x10"), "churafont++ 14x10");
        assert_eq!(family_of("Bold"), "bold");
        assert_eq!(family_of("LEERFELD"), "leerfeld");
    }

    #[test]
    fn an_edited_copy_on_the_same_bitmap_wins_only_with_more_letters() {
        let font = |file: &str, alpha: &str, letters: &str| Font {
            path: Path::new("Fonts").join(file),
            name: "Matrix 8x5".into(),
            alpha: alpha.into(),
            height: 8,
            chars: letters
                .chars()
                .map(|ch| omsi_content::font::FontChar {
                    ch,
                    x0: 0,
                    x1: 4,
                    y: 0,
                })
                .collect(),
            ..Default::default()
        };
        let original = font("matrix.oft", "matrix_a.tga", "ABC");
        assert!(same_bitmap_fuller(
            &original,
            &font("matrix (2).oft", "MATRIX_A.tga", "ABCD")
        ));
        assert!(!same_bitmap_fuller(
            &original,
            &font("matrix (2).oft", "matrix_a.tga", "AB")
        ));
        assert!(!same_bitmap_fuller(
            &original,
            &font("matrix big.oft", "matrix_big.tga", "ABCDEFG")
        ));
        // more letters, but one of the original's gone or another height: not a copy
        assert!(!same_bitmap_fuller(
            &original,
            &font("matrix (3).oft", "matrix_a.tga", "ABDE")
        ));
        let mut taller = font("matrix (4).oft", "matrix_a.tga", "ABCD");
        taller.height = 9;
        assert!(!same_bitmap_fuller(&original, &taller));
    }
}
