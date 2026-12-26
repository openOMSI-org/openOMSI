//! A livery drawn over the texture the player has: `EN92_1.tga.paint.png` beside a `.cti`
//! holds the new paint only, and the bodywork of `EN92_1.tga` takes it. Its lamps, seams and
//! windows stay, so a repaint can be shared without a pixel of the original in it.

use crate::Image;
use std::path::{Path, PathBuf};

const SUFFIX: &str = ".paint.png";
/// Part of the name of the finished pictures: raise it when `lay` draws differently.
const VERSION: u32 = 1;

fn is_paint(file: &Path) -> bool {
    file.file_name().is_some_and(|n| {
        let n = n.to_string_lossy();
        n.to_ascii_lowercase().ends_with(SUFFIX)
    })
}

/// A paint file and the texture it is laid over, for whoever sends the bus on (what
/// `find_texture` answers is a picture of this computer's cache); empty for other textures.
pub fn sources(name: &str, dirs: &[&Path]) -> Vec<PathBuf> {
    crate::find_as_it_is(name, dirs)
        .filter(|p| is_paint(p))
        .map(|p| base_of(&p).into_iter().chain([p]).collect())
        .unwrap_or_default()
}

/// The finished picture of a paint file; any other file is its own.
pub(crate) fn finished(found: PathBuf) -> Option<PathBuf> {
    if !is_paint(&found) {
        return Some(found);
    }
    match finish(&found) {
        Ok(p) => Some(p),
        Err(e) => {
            log::warn!("paint {}: {e}", found.display());
            None
        }
    }
}

fn finish(paint: &Path) -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let base = base_of(paint).ok_or("the texture it is laid over is not there")?;
    let read = |p: &Path| omsi_cfg::vfs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let (over, under) = (read(paint)?, read(&base)?);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (VERSION, &over, &under).hash(&mut h);
    let dir = omsi_cfg::folders::cache_dir()
        .ok_or("no cache folder")?
        .join("paints");
    let out = dir.join(format!("{:016x}.png", h.finish()));
    crate::trust_generated_dir(&dir);
    if out.is_file() {
        return Ok(out);
    }
    let decode = |b: &[u8], p: &Path| crate::decode_bytes(b, p).map_err(|e| e.to_string());
    let done = lay(&decode(&under, &base)?, &decode(&over, paint)?);
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        &mut png,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    );
    image::ImageEncoder::write_image(
        encoder,
        &done.rgba,
        done.width,
        done.height,
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    omsi_cfg::write_whole(&out, &png).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The texture a paint file names, in its own folder or one above it, in any content root.
fn base_of(paint: &Path) -> Option<PathBuf> {
    let name = paint.file_name()?.to_str()?;
    let name = &name[..name.len() - SUFFIX.len()];
    // (`Texture\Repaints\O530_2d\x.paint.png` over `Texture\x`: up to the texture folder)
    paint
        .ancestors()
        .skip(1)
        .take(5)
        .flat_map(omsi_cfg::mirrored_dirs)
        .map(|d| omsi_cfg::resolve_path(&d, name))
        .find(|p| omsi_cfg::vfs::is_file(p))
}

/// `paint` over `base`, at the paint's size. The paint's alpha: 0 keeps the base, up to 128
/// covers its bodywork more and more, above that also what is not bodywork, 255 everything.
/// The bodywork is what has the base's most common light colour, in any shade of it.
fn lay(base: &Image, paint: &Image) -> Image {
    let (w, h) = (paint.width as usize, paint.height as usize);
    let under = |x: usize, y: usize| -> [f32; 4] {
        let at = |v: usize, n: usize, of: u32| {
            let p = ((v as f32 + 0.5) * of as f32 / n as f32 - 0.5).clamp(0.0, of as f32 - 1.0);
            (p as usize, (p as usize + 1).min(of as usize - 1), p.fract())
        };
        let ((x0, x1, fx), (y0, y1, fy)) = (at(x, w, base.width), at(y, h, base.height));
        let px =
            |x: usize, y: usize, c: usize| base.rgba[(y * base.width as usize + x) * 4 + c] as f32;
        std::array::from_fn(|c| {
            let row = |y| px(x0, y, c) * (1.0 - fx) + px(x1, y, c) * fx;
            row(y0) * (1.0 - fy) + row(y1) * fy
        })
    };
    let key = body_colour(base);
    let len2: f32 = key.iter().map(|k| k * k).sum();
    let step = |v: f32, lo: f32, hi: f32| {
        let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let mut rgba = vec![0u8; w * h * 4];
    use rayon::prelude::*;
    rgba.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        for (x, out) in row.chunks_exact_mut(4).enumerate() {
            let b = under(x, y);
            let p = &paint.rgba[(y * w + x) * 4..][..4];
            let (body_a, all_a) = (p[3].min(128) as f32 / 128.0, p[3].max(128) as f32 - 128.0);
            let all_a = all_a / 127.0;
            let shade = (0..3).map(|c| b[c] * key[c]).sum::<f32>() / len2;
            let off = (0..3).map(|c| (b[c] - shade * key[c]).powi(2)).sum::<f32>();
            let off = (off / len2).sqrt() / shade.max(0.05);
            let body = (1.0 - step(off, 0.1, 0.2)) * step(shade, 0.12, 0.38);
            let cover = (body * body_a).max(all_a);
            let light = if all_a > 0.5 { 1.0 } else { shade.min(1.12) };
            for c in 0..3 {
                out[c] = (p[c] as f32 * light * cover + b[c] * (1.0 - cover)).min(255.0) as u8;
            }
            out[3] = b[3] as u8;
        }
    });
    Image {
        width: paint.width,
        height: paint.height,
        rgba,
        ..base.clone()
    }
}

fn body_colour(base: &Image) -> [f32; 3] {
    let mut count = vec![0u32; 1 << 15];
    for p in base.rgba.chunks_exact(4) {
        if p[..3].iter().any(|&c| c > 100) {
            count[(p[0] as usize >> 3) << 10 | (p[1] as usize >> 3) << 5 | p[2] as usize >> 3] += 1;
        }
    }
    let most = (0..count.len()).max_by_key(|&i| count[i]).unwrap_or(0);
    [most >> 10, most >> 5 & 31, most & 31].map(|v| v as f32 * 8.0 + 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(px: &[[u8; 4]]) -> Image {
        Image {
            width: px.len() as u32,
            height: 1,
            rgba: px.concat(),
            ..Image::solid([0; 4])
        }
    }

    #[test]
    fn the_paint_covers_the_bodywork_and_leaves_the_rest() {
        let (yellow, shadow) = ([212, 188, 108, 15], [106, 94, 54, 15]);
        let (window, lamp) = ([64, 64, 64, 0], [220, 40, 30, 0]);
        let base = picture(&[yellow, yellow, yellow, shadow, window, lamp, lamp, yellow]);
        let white = [240, 240, 240, 128];
        let mut over = vec![white; 8];
        over[6] = [10, 20, 30, 255];
        over[7] = [240, 240, 240, 0];
        let out = lay(&base, &picture(&over));
        let at = |i: usize| <[u8; 4]>::try_from(&out.rgba[i * 4..i * 4 + 4]).unwrap();
        assert!(at(0)[..3].iter().all(|&c| c > 230), "{:?}", at(0));
        assert_eq!(at(0)[3], 15, "the reflection mask stays the base's");
        assert!(
            at(3)[..3].iter().all(|&c| (110..130).contains(&c)),
            "a shadow on the bodywork is one on the paint: {:?}",
            at(3)
        );
        assert_eq!(at(4), window);
        assert_eq!(at(5), lamp);
        assert_eq!(at(6)[..3], [10, 20, 30], "full alpha covers everything");
        assert_eq!(at(7), yellow);
    }
}
