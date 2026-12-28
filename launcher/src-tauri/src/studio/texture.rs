use super::*;
use image::{
    ImageEncoder, Rgba, RgbaImage,
    imageops::{self, FilterType},
};
use std::sync::OnceLock;

pub fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains(':') || name.starts_with(['\\', '/']) {
        return None;
    }
    let p = dir.join(name);
    if p.is_file() {
        return Some(p);
    }
    ["dds", "png", "tga", "bmp", "jpg"]
        .iter()
        .map(|e| p.with_extension(e))
        .find(|p| p.is_file())
}
#[derive(Default)]
pub struct Lookup {
    pub roots: Vec<PathBuf>,
    pub ctc: HashMap<String, String>,
    index: OnceLock<HashMap<String, PathBuf>>,
}
impl Lookup {
    pub fn resolve(&self, name: &str, paint: Option<&cti::Paint>) -> Option<PathBuf> {
        let base = basename(name);
        if let Some(p) = paint
            && let Some(key) = self.ctc.get(&base)
            && let Some((_, file)) = p.items.iter().find(|(k, _)| k.to_lowercase() == *key)
        {
            if let Some(f) = find(&p.dir, file) {
                return Some(f);
            }
            for root in &self.roots {
                if let Some(f) = find(root, file) {
                    return Some(f);
                }
            }
        }
        for dir in &self.roots {
            if let Some(f) =
                find(dir, name).or_else(|| (name != base).then(|| find(dir, &base)).flatten())
            {
                return Some(f);
            }
        }
        let index = self.index.get_or_init(|| {
            let mut idx = HashMap::new();
            if let Some(root) = self.roots.first() {
                walk(root, 8, &mut |p| {
                    idx.entry(basename(&p.to_string_lossy())).or_insert(p);
                });
            }
            idx
        });
        index.get(&base).cloned().or_else(|| {
            ["dds", "png", "tga", "bmp", "jpg"].iter().find_map(|e| {
                index
                    .get(
                        &Path::new(&base)
                            .with_extension(e)
                            .to_string_lossy()
                            .into_owned(),
                    )
                    .cloned()
            })
        })
    }
}
pub fn load(path: &Path) -> Option<RgbaImage> {
    let data = read_asset(path).ok()?;
    if data.starts_with(b"DDS ")
        && let Ok(mut d) = dds::Decoder::new(&data[..])
    {
        let size = d.main_size();
        if size.pixels() > 67108864 {
            return None;
        }
        let mut data = vec![0; size.pixels() as usize * 4];
        let dst = dds::ImageViewMut::new(&mut data, size, dds::ColorFormat::RGBA_U8)?;
        if d.read_surface(dst).is_ok() {
            return RgbaImage::from_raw(size.width, size.height, data);
        }
    }
    if ext(path) == "tga" && data.len() >= 22 && data[2] == 10 && data[12..16] == [1, 0, 1, 0] {
        let pos = 19 + data[0] as usize;
        let p = data.get(pos..)?;
        return Some(RgbaImage::from_pixel(
            1,
            1,
            Rgba([
                *p.get(2)?,
                *p.get(1)?,
                p[0],
                p.get(3).copied().unwrap_or(255),
            ]),
        ));
    }
    let format = image::guess_format(&data)
        .ok()
        .or_else(|| image::ImageFormat::from_path(path).ok())?;
    image::load_from_memory_with_format(&data, format)
        .ok()
        .map(|i| i.into_rgba8())
}
pub fn fit(img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let m = w.max(h);
    if m <= 2048 {
        return img;
    }
    imageops::resize(
        &img,
        (w * 2048 / m).max(1),
        (h * 2048 / m).max(1),
        FilterType::Triangle,
    )
}
pub fn encode(img: &RgbaImage) -> Option<Vec<u8>> {
    use image::codecs::png::*;
    let mut b = vec![];
    PngEncoder::new_with_quality(&mut b, CompressionType::Fast, FilterType::Sub)
        .write_image(
            img,
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(b)
}
pub fn material(mut img: RgbaImage, trans: Option<RgbaImage>, opaque: bool) -> RgbaImage {
    img = fit(img);
    if let Some(t) = trans {
        let mask = imageops::resize(&t, img.width(), img.height(), FilterType::Triangle);
        // OMSI 2 DDS/TGA transmaps (e.g. O550_Trans.dds, S315UL_Trans.dds) store solid white RGB
        // with the actual cutout mask in the alpha channel. Fall back to luminance only when alpha is flat opaque.
        let use_alpha = mask.pixels().any(|p| p[3] < 250);
        for (a, m) in img.pixels_mut().zip(mask.pixels()) {
            a[3] = if use_alpha {
                m[3]
            } else {
                ((m[0] as u32 * 77 + m[1] as u32 * 150 + m[2] as u32 * 29) >> 8) as u8
            };
        }
    } else if opaque {
        for p in img.pixels_mut() {
            p[3] = 255
        }
    }
    img
}
/// Opaque stock text BMPs carry a white matte instead of a transparency channel.
/// Only strip it from clamped text overlays. Preserve genuine alpha masks.
pub fn remove_text_background(img: &mut RgbaImage) {
    if img.pixels().any(|p| p[3] < 255)
        || !img
            .pixels()
            .next()
            .is_some_and(|p| p[0].min(p[1]).min(p[2]) >= 248)
    {
        return;
    }
    for p in img.pixels_mut() {
        let white = p[0].min(p[1]).min(p[2]);
        p[3] = 255 - white;
        if p[3] != 0 {
            for k in 0..3 {
                p[k] = ((p[k] - white) as u16 * 255 / p[3] as u16) as u8;
            }
        }
    }
}
pub fn script(canvas: &RgbaImage, base: Option<RgbaImage>, direct: bool) -> Option<RgbaImage> {
    let has_alpha = canvas.pixels().any(|p| p[3] > 0);
    if !has_alpha && !canvas.pixels().any(|p| p[0] | p[1] | p[2] > 0) {
        return None;
    }
    let mut img = if direct {
        canvas.clone()
    } else if let Some(b) = base {
        imageops::resize(&b, canvas.width(), canvas.height(), FilterType::Triangle)
    } else {
        RgbaImage::from_pixel(canvas.width(), canvas.height(), Rgba([255, 172, 36, 0]))
    };
    let mut max = 0;
    for (a, m) in img.pixels_mut().zip(canvas.pixels()) {
        a[3] = if has_alpha {
            m[3]
        } else {
            m[0].max(m[1]).max(m[2])
        };
        if a[3] > 20 {
            max = max.max(a[0]).max(a[1]).max(a[2])
        }
    }
    if !direct && max < 190 {
        for a in img.pixels_mut() {
            if max <= 1 {
                a.0[..3].copy_from_slice(&[255, 172, 36])
            } else {
                for c in &mut a.0[..3] {
                    *c = (*c as f32 * (235. / max as f32).min(2.2)) as u8
                }
            }
        }
    }
    Some(fit(img))
}
#[test]
fn opacity() {
    let a = RgbaImage::from_pixel(1, 1, Rgba([1, 2, 3, 0]));
    assert_eq!(material(a, None, true)[(0, 0)][3], 255);
    // White-RGB DDS transmap with alpha cutout (e.g. O550_Trans.dds) must use alpha channel
    let base = RgbaImage::from_pixel(2, 1, Rgba([10, 20, 30, 255]));
    let mut trans = RgbaImage::from_pixel(2, 1, Rgba([255, 255, 255, 255]));
    trans.put_pixel(0, 0, Rgba([255, 255, 255, 0]));
    let out = material(base, Some(trans), false);
    assert_eq!(out[(0, 0)][3], 0);
    assert_eq!(out[(1, 0)][3], 255);
}
