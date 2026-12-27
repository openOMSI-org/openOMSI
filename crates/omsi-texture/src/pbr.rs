//! PBR texture sets: maps that lie beside a diffuse texture and share its name with a
//! suffix, as the common PBR tools export them. For `Texture/bus.dds`:
//!
//! - `bus_nn`, `bus_normal`, `bus_nrm` (`_gl` after it - `bus_nn_gl` - for an OpenGL-style
//!   map, green up; Direct3D's green-down is taken otherwise): a tangent-space normal map;
//! - `bus_rr`, `bus_rough`, `bus_roughness` (or `bus_gg`, `bus_gloss`, `bus_glossiness`:
//!   inverted);
//! - `bus_mm`, `bus_metal`, `bus_metallic`, `bus_metalness`;
//! - `bus_aa`, `bus_ao`, `bus_occlusion`;
//!
//! The short suffixes are doubled letters: OMSI's mods name their night maps `_n` (the
//! Procity's `bord_bwc_n.tga`) and use `_r` and `_m` for all sorts of things.
//! - `bus_orm`, `bus_arm` (occlusion, roughness, metalness in red, green, blue), `bus_mra`
//!   (metalness, roughness, occlusion), `bus_ormh` (`_orm` with a height map in its alpha);
//!
//! each as `.png`, `.tga`, `.dds`, `.bmp` or `.jpg`. The single maps are packed into one
//! occlusion/roughness/metalness picture for the GPU. OMSI itself knows none of this: a map
//! without such files looks as it always did.
//!
//! A `_nn`, `_orm` or `_ormh` written as BC7 with its mip chain goes to the GPU as it is, at a quarter
//! of the memory (what `openomsi --pbr-map` writes).

use crate::{GpuOptions, Image, TextureData};
use std::path::{Path, PathBuf};

const EXTS: [&str; 6] = ["png", "tga", "dds", "bmp", "jpg", "jpeg"];

/// The files of a PBR set found beside a diffuse texture.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PbrFiles {
    /// The first normal map candidate (see `normals`).
    pub normal: Option<PathBuf>,
    /// The normal map is OpenGL-style (green up).
    pub normal_gl: bool,
    /// Every candidate, in order, with its style (OpenGL: true): the first one that is a
    /// normal map is taken (`bord_bwc_n` is the Procity's night map, `bord_bwc_nm` might not be).
    pub normals: Vec<(PathBuf, bool)>,
    pub rough: Option<PathBuf>,
    /// `rough` is a gloss map (1 - roughness).
    pub gloss: bool,
    pub metal: Option<PathBuf>,
    pub ao: Option<PathBuf>,
    /// A packed map and its channel order: occlusion, roughness, metalness as (r, g, b)
    /// indices.
    pub packed: Option<(PathBuf, [usize; 3])>,
    /// The packed map has the height map in its alpha.
    pub packed_height: bool,
    /// A height map (white high): the Enhanced picture's parallax occlusion mapping.
    pub height: Option<PathBuf>,
}

impl PbrFiles {
    pub fn is_empty(&self) -> bool {
        self.normals.is_empty()
            && self.rough.is_none()
            && self.metal.is_none()
            && self.ao.is_none()
            && self.packed.is_none()
            && self.height.is_none()
    }
}

/// The PBR maps as they go to the GPU.
pub struct PbrImages {
    pub normal: Option<TextureData>,
    /// Occlusion, roughness, metalness in red, green, blue.
    pub orm: Option<TextureData>,
    /// normal (1, or 2 for an OpenGL-style map; 4 more with a height map in the ORM map's
    /// alpha), occlusion, roughness, metalness present.
    pub flags: [f32; 4],
}

/// Largest side a PBR map is kept at on the GPU (uncompressed, unless it comes as BC7: a
/// normal map does not survive DXT1).
const MAX_SIDE: u32 = 4096;

/// The PBR files beside `diffuse` (none: an empty set).
pub fn find(diffuse: &Path) -> PbrFiles {
    let mut out = PbrFiles::default();
    let (Some(dir), Some(stem)) = (
        diffuse.parent(),
        diffuse.file_stem().map(|s| s.to_string_lossy().to_string()),
    ) else {
        return out;
    };
    // (the folder's pictures listed once, archives too, and compared case-insensitively:
    // mods mix `_N` and `_n`; and the same folder in every content root, highest priority
    // first - maps put into the content folder beside a texture of the OMSI install were
    // never found)
    let stem_l = stem.to_ascii_lowercase();
    let mut names: Vec<(String, PathBuf)> = Vec::new();
    for d in omsi_cfg::mirrored_dirs(dir) {
        for (s, name) in pictures_in(&d).iter() {
            if let Some(rest) = s.strip_prefix(&stem_l) {
                if let Some(suffix) = rest.strip_prefix('_').or_else(|| rest.strip_prefix('-')) {
                    if !names.iter().any(|(k, _)| k == suffix) {
                        names.push((suffix.to_string(), d.join(name)));
                    }
                }
            }
        }
    }
    let pick = |keys: &[&str]| -> Option<PathBuf> {
        keys.iter()
            .find_map(|k| names.iter().find(|(s, _)| s == k).map(|(_, p)| p.clone()))
    };
    for (keys, gl) in [
        (
            &["nn_gl", "normal_gl", "nrm_gl", "normalgl", "normal_opengl"][..],
            true,
        ),
        (
            &["nn", "normal", "nrm", "normal_dx", "nn_dx", "normalmap"][..],
            false,
        ),
    ] {
        for k in keys {
            if let Some((_, p)) = names.iter().find(|(s, _)| s == k) {
                out.normals.push((p.clone(), gl));
            }
        }
    }
    if let Some((p, gl)) = out.normals.first() {
        out.normal = Some(p.clone());
        out.normal_gl = *gl;
    }
    // (no single letters: the Procity's `lumini_r.tga` is a night map, grey enough to pass)
    if let Some(p) = pick(&["rr", "rough", "roughness", "rgh"]) {
        out.rough = Some(p);
    } else if let Some(p) = pick(&["gg", "gloss", "glossiness"]) {
        out.rough = Some(p);
        out.gloss = true;
    }
    out.metal = pick(&["mm", "metal", "metallic", "metalness", "mtl"]);
    out.ao = pick(&[
        "aa",
        "ao",
        "occlusion",
        "ambientocclusion",
        "ambient_occlusion",
    ]);
    out.height = pick(&["height", "heightmap", "displacement", "parallax"]);
    if let Some(p) = pick(&["ormh"]) {
        out.packed = Some((p, [0, 1, 2]));
        out.packed_height = true;
    } else if let Some(p) = pick(&["orm", "arm"]) {
        out.packed = Some((p, [0, 1, 2]));
    } else if let Some(p) = pick(&["mra"]) {
        out.packed = Some((p, [2, 1, 0]));
    } else if let Some(p) = pick(&["rma"]) {
        out.packed = Some((p, [2, 0, 1]));
    }
    out
}

type Listing = std::sync::Arc<Vec<(String, std::ffi::OsString)>>;

/// The pictures of a folder whose names could be a PBR map's (they have a `_` or `-`):
/// (lower-case stem, file name). Kept per folder: a scenery folder of thousands of files is
/// asked once for every texture in it.
fn pictures_in(dir: &Path) -> Listing {
    static DIRS: std::sync::Mutex<Option<std::collections::HashMap<PathBuf, Listing>>> =
        std::sync::Mutex::new(None);
    let mut g = DIRS.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(Default::default);
    if let Some(l) = map.get(dir) {
        return l.clone();
    }
    let mut v = Vec::new();
    for (name, is_dir) in omsi_cfg::vfs::list_dir(dir).unwrap_or_default() {
        if is_dir {
            continue;
        }
        let p = Path::new(&name);
        let (Some(s), Some(x)) = (p.file_stem(), p.extension()) else {
            continue;
        };
        let x = x.to_string_lossy().to_ascii_lowercase();
        let s = s.to_string_lossy().to_ascii_lowercase();
        if EXTS.contains(&x.as_str()) && (s.contains('_') || s.contains('-')) {
            v.push((s, name));
        }
    }
    let l = std::sync::Arc::new(v);
    map.insert(dir.to_path_buf(), l.clone());
    l
}

fn load(p: &Path) -> Option<Image> {
    crate::decode_file(p)
        .map_err(|e| log::warn!("PBR map {}: {e}", p.display()))
        .ok()
}

/// A map the GPU takes as the file has it: BC7 with its whole mip chain.
fn ready(p: &Path, o: GpuOptions) -> Option<TextureData> {
    if !o.bc || !p.extension()?.eq_ignore_ascii_case("dds") {
        return None;
    }
    let bytes = omsi_cfg::vfs::read(p).ok()?;
    if bytes.get(84..88)? != b"DX10" || !matches!(bytes.get(128)?, 97..=99) {
        return None;
    }
    let (t, _) = crate::gpu::load_gpu_bytes(&bytes, p, o).ok()?;
    (t.format == crate::PixelFormat::Bc7).then_some(t)
}

/// A level of `t` of some 64 texels a side as a picture, to tell what it shows.
fn glance(t: &TextureData) -> Image {
    let level = (t.width.max(t.height) / 64).checked_ilog2().unwrap_or(0) as usize;
    let level = level.min(t.levels.len() - 1);
    let (w, h) = ((t.width >> level).max(1), (t.height >> level).max(1));
    Image {
        width: w,
        height: h,
        rgba: t.format.decode_level(&t.levels[level], w, h, false),
        has_alpha: t.has_alpha,
    }
}

/// An image no larger than `max` a side (halved as often as needed).
pub fn capped(mut img: Image, max: u32) -> Image {
    while img.width > max || img.height > max {
        let (rgba, w, h) = crate::bc::downsample(&img.rgba, img.width, img.height);
        img = Image {
            width: w,
            height: h,
            rgba,
            has_alpha: img.has_alpha,
        };
    }
    img
}

/// A channel of `img` at `w` x `h` (resized when it has another size).
fn channel(img: &Image, c: usize, w: u32, h: u32) -> Vec<u8> {
    let src = if img.width == w && img.height == h {
        img.rgba.clone()
    } else {
        crate::bc::resize(&img.rgba, img.width, img.height, w, h)
    };
    src.chunks_exact(4).map(|px| px[c]).collect()
}

/// Whether a picture is a tangent-space normal map: bluish throughout, its red and green
/// about the middle. OMSI's mods name their night maps `_n` as well (the Procity's
/// `bord_bwc_n.tga`, `[matl_nightmap]`): mostly black with the lit parts, they are not.
pub fn looks_like_normal_map(img: &Image) -> bool {
    let n = (img.width as usize * img.height as usize).max(1);
    // (every 7th texel is plenty)
    let (mut r, mut g, mut b, mut blue, mut k) = (0u64, 0u64, 0u64, 0usize, 0usize);
    for px in img.rgba.chunks_exact(4).step_by(7) {
        r += px[0] as u64;
        g += px[1] as u64;
        b += px[2] as u64;
        if px[2] >= 110 && px[2] >= px[0].max(px[1]).saturating_sub(20) {
            blue += 1;
        }
        k += 1;
    }
    let _ = n;
    if k == 0 {
        return false;
    }
    let (r, g, b) = (
        r as f64 / k as f64,
        g as f64 / k as f64,
        b as f64 / k as f64,
    );
    b > 170.0
        && (r - 128.0).abs() < 45.0
        && (g - 128.0).abs() < 45.0
        && blue as f64 >= 0.9 * k as f64
}

/// A grey picture: red, green and blue within a few steps of each other nearly everywhere.
fn is_grey(img: &Image) -> bool {
    let (mut k, mut grey) = (0usize, 0usize);
    for px in img.rgba.chunks_exact(4).step_by(7) {
        let (lo, hi) = (px[0].min(px[1]).min(px[2]), px[0].max(px[1]).max(px[2]));
        if hi - lo <= 12 {
            grey += 1;
        }
        k += 1;
    }
    k > 0 && grey as f64 >= 0.95 * k as f64
}

/// Read and pack the maps of `files` for the GPU (None: nothing usable).
pub fn load_set(files: &PbrFiles) -> Option<PbrImages> {
    load_set_with(files, crate::gpu_options())
}

fn load_set_with(files: &PbrFiles, o: GpuOptions) -> Option<PbrImages> {
    if files.is_empty() {
        return None;
    }
    // the first candidate that is a normal map
    let mut normal_gl = false;
    let normal = files.normals.iter().find_map(|(p, gl)| {
        let t = match ready(p, o) {
            Some(t) => t,
            None => TextureData::from_image(capped(load(p)?, MAX_SIDE)),
        };
        if looks_like_normal_map(&glance(&t)) {
            normal_gl = *gl;
            Some(t)
        } else {
            log::info!(
                "{}: not a normal map (a night map by OMSI's `_n` naming?): left alone",
                p.display()
            );
            None
        }
    });
    // single maps are grey pictures (a `_r` or `_m` that is coloured is some other texture:
    // a seat's right half, a mask)
    let grey = |p: &Option<PathBuf>| -> Option<Image> {
        let i = load(p.as_deref()?)?;
        if is_grey(&i) {
            Some(i)
        } else {
            log::info!(
                "{}: not a grey PBR map: left alone",
                p.as_deref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            );
            None
        }
    };
    let rough = grey(&files.rough);
    let metal = grey(&files.metal);
    let ao = grey(&files.ao);
    let mut flags = [0.0f32; 4];
    if normal.is_some() {
        flags[0] = if normal_gl { 2.0 } else { 1.0 };
    }
    if let Some((p, [0, 1, 2])) = &files.packed {
        let whole = files.packed_height || files.height.is_none();
        if let Some(orm) = ready(p, o).filter(|_| whole) {
            let relief = if files.packed_height { 4.0 } else { 0.0 };
            flags = [flags[0] + relief, 1.0, 1.0, 1.0];
            return Some(PbrImages {
                normal,
                orm: Some(orm),
                flags,
            });
        }
    }
    let packed = files
        .packed
        .as_ref()
        .and_then(|(p, order)| load(p).map(|i| (i, *order)));
    let orm = if let Some((img, order)) = packed {
        let img = capped(img, MAX_SIDE);
        let (w, h) = (img.width, img.height);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for (i, px) in img.rgba.chunks_exact(4).enumerate() {
            rgba[i * 4] = px[order[0]];
            rgba[i * 4 + 1] = px[order[1]];
            rgba[i * 4 + 2] = px[order[2]];
            if files.packed_height {
                rgba[i * 4 + 3] = px[3];
            }
        }
        if files.packed_height {
            flags[0] += 4.0;
        }
        flags[1] = 1.0;
        flags[2] = 1.0;
        flags[3] = 1.0;
        Some(Image {
            width: w,
            height: h,
            rgba,
            has_alpha: files.packed_height,
        })
    } else if rough.is_some() || metal.is_some() || ao.is_some() {
        // the largest of the single maps sets the size
        let (w, h) = [&rough, &metal, &ao]
            .iter()
            .filter_map(|m| m.as_ref())
            .map(|m| (m.width, m.height))
            .max_by_key(|s| s.0 as u64 * s.1 as u64)
            .unwrap_or((1, 1));
        let (mut w, mut h) = (w, h);
        while w > MAX_SIDE || h > MAX_SIDE {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        let n = (w * h) as usize;
        let mut rgba = vec![255u8; n * 4];
        if let Some(a) = &ao {
            for (i, v) in channel(a, 0, w, h).into_iter().enumerate() {
                rgba[i * 4] = v;
            }
            flags[1] = 1.0;
        }
        if let Some(r) = &rough {
            for (i, v) in channel(r, 0, w, h).into_iter().enumerate() {
                rgba[i * 4 + 1] = if files.gloss { 255 - v } else { v };
            }
            flags[2] = 1.0;
        }
        if let Some(m) = &metal {
            for (i, v) in channel(m, 0, w, h).into_iter().enumerate() {
                rgba[i * 4 + 2] = v;
            }
            flags[3] = 1.0;
        }
        Some(Image {
            width: w,
            height: h,
            rgba,
            has_alpha: false,
        })
    } else {
        None
    };
    // the height map into the ORM map's alpha (one more texture slot is none the scene shader
    // has to spare): an ORM map of "nothing known" made for it where there is none
    let height = files.height.as_ref().filter(|_| !files.packed_height);
    let height = height.and_then(|p| {
        let i = load(p)?;
        if is_grey(&i) {
            Some(i)
        } else {
            log::info!("{}: not a grey height map: left alone", p.display());
            None
        }
    });
    let mut orm = orm;
    if let Some(hm) = &height {
        let mut o = orm.take().unwrap_or_else(|| {
            let hm = capped(hm.clone(), MAX_SIDE);
            Image {
                width: hm.width,
                height: hm.height,
                // (occlusion open, roughness and metalness unknown: their flags stay off)
                rgba: [255u8, 255, 0, 255].repeat((hm.width * hm.height) as usize),
                has_alpha: false,
            }
        });
        for (i, v) in channel(hm, 0, o.width, o.height).into_iter().enumerate() {
            o.rgba[i * 4 + 3] = v;
        }
        o.has_alpha = true;
        flags[0] += 4.0;
        orm = Some(o);
    }
    if normal.is_none() && orm.is_none() {
        return None;
    }
    Some(PbrImages {
        normal,
        orm: orm.map(TextureData::from_image),
        flags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_night_map_is_no_normal_map() {
        let flat = Image {
            width: 4,
            height: 4,
            rgba: [128u8, 128, 255, 255].repeat(16),
            has_alpha: false,
        };
        assert!(looks_like_normal_map(&flat));
        let mut night = [0u8, 0, 0, 255].repeat(16);
        night[0..4].copy_from_slice(&[255, 220, 120, 255]);
        let night = Image {
            width: 4,
            height: 4,
            rgba: night,
            has_alpha: false,
        };
        assert!(!looks_like_normal_map(&night));
    }

    /// What `openomsi --pbr-map` writes goes up as BC7 blocks, its height map in the packed
    /// map's alpha; without BC it is decoded, the height map kept.
    #[test]
    fn a_written_set_goes_up_compressed() {
        let dir = std::env::temp_dir().join(format!("omsi_pbr_bc7_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let map = |px: [u8; 4]| Image {
            width: 30,
            height: 32,
            rgba: px.repeat(30 * 32),
            has_alpha: true,
        };
        let (nn, orm) = (map([128, 128, 255, 255]), map([255, 200, 0, 90]));
        std::fs::write(dir.join("road_nn.dds"), crate::dds::encode_map(&nn)).unwrap();
        std::fs::write(dir.join("road_ormh.dds"), crate::dds::encode_map(&orm)).unwrap();
        let files = find(&dir.join("road.bmp"));
        for bc in [true, false] {
            let o = GpuOptions {
                bc,
                ..Default::default()
            };
            let set = load_set_with(&files, o).unwrap();
            assert_eq!(set.flags, [5.0, 1.0, 1.0, 1.0]);
            for (t, want) in [
                (set.normal, [128, 128, 255, 255]),
                (set.orm, [255, 200, 0, 90]),
            ] {
                let t = t.unwrap();
                assert_eq!((t.width, t.height), (32, 32));
                assert_eq!(t.format == crate::PixelFormat::Bc7, bc);
                assert_eq!(t.levels.len(), if bc { 6 } else { 1 });
                let px = t.format.decode_level(&t.levels[0], 32, 32, false);
                let off = |i: usize| px[i].abs_diff(want[i]);
                assert!((0..4).all(|i| off(i) < 4), "{:?}", &px[..4]);
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_a_set_beside_the_texture() {
        let dir = std::env::temp_dir().join(format!("omsi_pbr_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        for f in [
            "Bus.dds",
            "Bus_NN.png",
            "bus_rr.tga",
            "bus_mm.png",
            "bus_aa.jpg",
            "busstop_nn.png",
            "lamp.tga",
            "lamp_r.tga",
            "lamp_n.tga",
            "tram.dds",
            "tram_normal_gl.png",
        ] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let set = find(&dir.join("Bus.dds"));
        assert_eq!(
            set.normal
                .as_deref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string()),
            Some("Bus_NN.png".into())
        );
        assert!(set.rough.is_some() && set.metal.is_some() && set.ao.is_some());
        assert!(!set.normal_gl && !set.gloss);
        // another texture's maps are not taken (busstop_nn is not bus_nn)
        let other = find(&dir.join("busstop.dds"));
        assert!(other.normal.is_some() && other.rough.is_none());
        // (single letters are no PBR maps: OMSI's mods name night maps so)
        assert!(find(&dir.join("lamp.tga")).is_empty());
        let gl = find(&dir.join("tram.dds"));
        assert!(gl.normal.is_some() && gl.normal_gl);
        assert!(find(&dir.join("ferry.dds")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
