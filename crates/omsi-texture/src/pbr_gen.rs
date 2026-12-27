//! PBR maps made from a plain diffuse texture, for a map whose author made none: the
//! classic way, without a trained model. The texture's brightness stands in for its height
//! (mortar joints, cracks and cobble gaps are dark, the stones and bricks light), and from
//! that come a normal map, the cavities' occlusion and a roughness that the kind of surface
//! sets (its `.cfg`'s `[surface]`, else words in its name) and the detail varies.
//!
//! Tiled textures wrap around at their edges, so every filter here does too: a seam in the
//! normal map would show at every repeat.
//!
//! The results go beside the texture as `<name>_nn.png` and `<name>_orm.png`
//! (see [`crate::pbr`]), in a content folder of their own - never into the OMSI 2
//! installation.

use crate::Image;
pub use crate::pbr::capped;

/// How the maps are made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GenOptions {
    /// Largest side of the maps made (a larger texture is halved until it fits).
    pub max_side: u32,
    /// How deep the relief is: 1 is moderate, 2 strong.
    pub strength: f32,
}

impl Default for GenOptions {
    fn default() -> Self {
        GenOptions {
            max_side: 512,
            strength: 1.0,
        }
    }
}

/// The maps made for one texture.
pub struct Generated {
    /// Tangent-space normal map, Direct3D style (green down): saved as `_nn`. None for a
    /// texture without detail (a plain colour), which has no relief to show.
    pub normal: Option<Image>,
    /// Occlusion, roughness, metalness in red, green, blue: saved as `_orm`.
    pub orm: Image,
}

/// The words of a texture's name, lower case: split at anything not a letter or a digit,
/// between letters and digits, and before a capital after a small letter
/// (`WaterlooStn_1A`: waterloo, stn, 1, a).
fn words_of(name: &str) -> Vec<String> {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut prev: Option<char> = None;
    for c in stem.chars() {
        let split = match prev {
            _ if !c.is_alphanumeric() => true,
            Some(p) => {
                (p.is_ascii_digit() != c.is_ascii_digit()) || (p.is_lowercase() && c.is_uppercase())
            }
            None => false,
        };
        if split && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if c.is_alphanumeric() {
            cur.extend(c.to_lowercase());
        }
        prev = Some(c).filter(|c| c.is_alphanumeric());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// What a surface is, for its roughness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// Roughness of the surface as a whole (0 mirror, 1 matt).
    pub roughness: f32,
    pub metal: bool,
}

impl Surface {
    /// From the texture's `.cfg` `[surface]` (when it has one) and its file name.
    pub fn of(name: &str, cfg_surface: Option<i32>) -> Surface {
        Self::named(name, cfg_surface).unwrap_or(Surface {
            roughness: 0.75,
            metal: false,
        })
    }

    /// As `of`, and where the name and the `.cfg` say nothing, from how the texture looks
    /// (`look`); `object`: a scenery object's texture (not the ground's).
    pub fn guess(name: &str, cfg_surface: Option<i32>, img: &Image, object: bool) -> Surface {
        Self::named(name, cfg_surface)
            .or_else(|| Self::look(img, object))
            .unwrap_or(Surface {
                roughness: 0.75,
                metal: false,
            })
    }

    /// What the name or the `.cfg` says the surface is.
    fn named(name: &str, cfg_surface: Option<i32>) -> Option<Surface> {
        let n = name.to_ascii_lowercase();
        // the loose test, for the matt surfaces (a wrong guess there is still matt)
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        // the glossy ones by whole words, or a German compound's last part
        // (`Schaufenster`): `WaterlooStation` is no water, `Glaskontainer` no glass,
        // `black` no lacquer, `tactile` paving no tiles
        let tokens = words_of(name);
        let word = |exact: &[&str], ending: &[&str]| {
            tokens.iter().any(|t| {
                exact.contains(&t.as_str())
                    || ending.iter().any(|e| t.len() > e.len() && t.ends_with(e))
            })
        };
        let plain = |roughness| {
            Some(Surface {
                roughness,
                metal: false,
            })
        };
        // (OMSI's content is largely German: both languages)
        if tokens.iter().any(|t| t.starts_with("chrom")) {
            return Some(Surface {
                roughness: 0.2,
                metal: true,
            });
        }
        if word(
            &[
                "glass", "glas", "window", "windows", "fenster", "scheibe", "scheiben", "pane",
            ],
            &["fenster", "scheibe", "scheiben"],
        ) {
            return plain(0.08);
        }
        if word(&["water", "wasser"], &["wasser"]) {
            return plain(0.05);
        }
        match cfg_surface {
            Some(0) => return plain(0.85),
            Some(1) => return plain(0.8),
            Some(2) => return plain(0.75),
            Some(3..=5) => return plain(0.95),
            Some(6 | 7) => return plain(0.6),
            _ => {}
        }
        if word(
            &["metal", "metall", "steel", "stahl", "blech"],
            &["blech", "stahl"],
        ) {
            return plain(0.4);
        }
        if word(&["paint", "lack", "lacquer"], &[]) {
            return plain(0.45);
        }
        if word(
            &["fliese", "fliesen", "kachel", "kacheln", "marmor"],
            &["fliesen", "kacheln", "marmor"],
        ) {
            return plain(0.35);
        }
        if has(&[
            "asphalt", "street", "strasse", "straße", "road", "beton", "concrete", "stone",
            "stein", "brick", "ziegel", "wall", "wand", "mauer", "putz", "plaster", "pflaster",
            "tile", "roof", "dach",
        ]) {
            return plain(0.85);
        }
        if has(&[
            "grass", "gras", "dirt", "erde", "sand", "kies", "gravel", "wiese", "bark", "rinde",
            "wood", "holz",
        ]) {
            return plain(0.9);
        }
        None
    }

    /// What a texture looks like it is, when its name says nothing (most of OMSI's are named
    /// `tex01` or after the object): leaves and grass, green all over, are matt.
    pub fn look(img: &Image, object: bool) -> Option<Surface> {
        let _ = object;
        // (a guess of glass from see-through texels took trees, reeds and shadow decals,
        // whose cut-outs are soft-edged, for panes; one of metal from grey stripes took road
        // signs, roofs and white boards: London's came out as mirrors. Only matt is guessed.)
        let mut rgb = [0f32; 3];
        let (mut sat, mut solid) = (0f32, 0f32);
        for p in img.rgba.chunks_exact(4) {
            if p[3] < 128 {
                continue;
            }
            solid += 1.0;
            for c in 0..3 {
                rgb[c] += p[c] as f32 / 255.0;
            }
            let (hi, lo) = (
                p[0].max(p[1]).max(p[2]) as f32,
                p[0].min(p[1]).min(p[2]) as f32,
            );
            sat += if hi > 0.0 { (hi - lo) / hi } else { 0.0 };
        }
        if solid < 16.0 {
            return None;
        }
        let [r, g, b] = rgb.map(|v| v / solid);
        if g > r * 1.08 && g > b * 1.15 && sat / solid > 0.2 {
            return Some(Surface {
                roughness: 0.9,
                metal: false,
            });
        }
        None
    }
}

impl Surface {
    /// A vehicle's texture: painted metal unless its name says otherwise (its seats, floor,
    /// tyres and rubber, its glass, its chrome).
    pub fn of_vehicle(name: &str) -> Surface {
        let n = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        let plain = |roughness| Surface {
            roughness,
            metal: false,
        };
        if has(&["chrom"]) {
            return Surface {
                roughness: 0.2,
                metal: true,
            };
        }
        if has(&["glass", "glas", "window", "fenster", "scheibe"]) {
            return plain(0.08);
        }
        if has(&[
            "seat", "sitz", "stoff", "fabric", "polster", "boden", "floor", "gummi", "rubber",
            "reifen", "tyre", "tire", "wheel", "teppich",
        ]) {
            return plain(0.9);
        }
        if has(&[
            "cockpit", "dash", "armatur", "plastik", "plastic", "innen", "interior",
        ]) {
            return plain(0.65);
        }
        plain(0.4)
    }
}

/// Stems of pictures that are no diffuse texture, or are maps of one already: night and
/// light maps, reflection masks and PBR maps (see [`crate::pbr`]).
pub fn is_diffuse_name(stem: &str) -> bool {
    let s = stem.to_ascii_lowercase();
    const NOT: [&str; 34] = [
        "_n",
        "_night",
        "_nm",
        "_lm",
        "_light",
        "_lightmap",
        "_env",
        "_refl",
        "_alpha",
        "_nn",
        "_nn_gl",
        "_nn_dx",
        "_normal",
        "_normal_gl",
        "_normal_dx",
        "_normalgl",
        "_normal_opengl",
        "_normalmap",
        "_nrm",
        "_nrm_gl",
        "_rr",
        "_rough",
        "_roughness",
        "_rgh",
        "_gg",
        "_gloss",
        "_mm",
        "_metal",
        "_aa",
        "_ao",
        "_orm",
        "_hh",
        "_height",
        "_bump",
    ];
    !NOT.iter()
        .any(|x| s.ends_with(x) || s.ends_with(&x.replacen('_', "-", 1)))
}

/// The maps for `diffuse`, a surface of the kind `surface`. None for a picture too small to
/// be worth one (an icon, a 1x1 colour).
pub fn generate(diffuse: &Image, surface: Surface, opt: GenOptions) -> Option<Generated> {
    if diffuse.width < 16 || diffuse.height < 16 {
        return None;
    }
    let img = crate::pbr::capped(diffuse.clone(), opt.max_side.max(16));
    let (w, h) = (img.width as usize, img.height as usize);
    let lum: Vec<f32> = img
        .rgba
        .chunks_exact(4)
        .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0)
        .collect();
    let mean = lum.iter().sum::<f32>() / lum.len() as f32;
    // the relief: the brightness less its broad course (the light and shade baked into a
    // photo is no relief), lightly smoothed (nor is the photo's noise), in units of its spread
    let broad = blur(&lum, w, h, (w.max(h) / 16).max(2));
    let detail: Vec<f32> = lum.iter().zip(&broad).map(|(l, b)| l - b).collect();
    let detail = blur(&detail, w, h, 1);
    let spread = (detail.iter().map(|d| d * d).sum::<f32>() / detail.len() as f32).sqrt();
    let flat = spread < 0.01;
    let height: Vec<f32> = detail
        .iter()
        .map(|d| (d / (3.0 * spread.max(1e-4))).clamp(-1.0, 1.0))
        .collect();
    // cavities: below the surroundings
    let around = blur(&height, w, h, 4);
    let cavity: Vec<f32> = if flat {
        vec![0.0; w * h]
    } else {
        around
            .iter()
            .zip(&height)
            .map(|(a, h)| (a - h).max(0.0))
            .collect()
    };
    let normal = (!flat).then(|| normal_map(&height, w, h, opt.strength));
    let mut orm = Vec::with_capacity(w * h * 4);
    for i in 0..w * h {
        let ao = 1.0 - (cavity[i] * 0.5).min(0.5);
        let rough = surface.roughness + 0.15 * cavity[i] - 0.1 * (lum[i] - mean);
        orm.extend_from_slice(&[
            to_u8(ao),
            to_u8(rough.clamp(0.04, 1.0)),
            if surface.metal { 255 } else { 0 },
            255,
        ]);
    }
    Some(Generated {
        normal,
        orm: Image {
            width: w as u32,
            height: h as u32,
            rgba: orm,
            has_alpha: false,
        },
    })
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// A model's normal map (Direct3D style, RGB 0..1, `w` x `h`) as a tiled texture wants it:
/// without its broad swells - over a whole road a low sun turned them into the ripples of
/// beaten metal - and its fine relief at `strength` (1 as the model made it).
pub fn refine_normal(rgb: &[[f32; 3]], w: usize, h: usize, strength: f32) -> Image {
    let x: Vec<f32> = rgb.iter().map(|p| p[0] * 2.0 - 1.0).collect();
    let y: Vec<f32> = rgb.iter().map(|p| p[1] * 2.0 - 1.0).collect();
    let r = (w.max(h) / 16).max(2);
    let (bx, by) = (blur(&x, w, h, r), blur(&y, w, h, r));
    let mut rgba = Vec::with_capacity(w * h * 4);
    for i in 0..w * h {
        let (mut nx, mut ny) = ((x[i] - bx[i]) * strength, (y[i] - by[i]) * strength);
        // (a weaker relief is a shallower one all over, its steepest slopes too)
        let most = 0.9 * strength.min(1.0);
        let l = (nx * nx + ny * ny).sqrt();
        if l > most {
            nx *= most / l;
            ny *= most / l;
        }
        let nz = (1.0 - nx * nx - ny * ny).sqrt();
        rgba.extend_from_slice(&[
            to_u8(nx * 0.5 + 0.5),
            to_u8(ny * 0.5 + 0.5),
            to_u8(nz * 0.5 + 0.5),
            255,
        ]);
    }
    Image {
        width: w as u32,
        height: h as u32,
        rgba,
        has_alpha: false,
    }
}

/// A height map (white high) from the height model's (0..1, a texel): its broad swell taken
/// out, as the normal map's, and set so that the highest of the surface (the stones' tops, a
/// kerb) is white and a cobble's joint some way down. The renderer's relief is a fixed depth
/// (2.5 cm, `POM_DEPTH`): `gain` 3 puts a joint the model made 0.2 down at about 1.5 cm,
/// and the model's faint tremble on asphalt at a few millimetres.
pub fn refine_height(model: &[f32], w: usize, h: usize, gain: f32) -> Vec<u8> {
    if model.len() != w * h || model.is_empty() {
        return Vec::new();
    }
    let r = (w.max(h) / 16).max(2);
    let low = blur(model, w, h, r);
    let hp: Vec<f32> = model.iter().zip(&low).map(|(m, l)| m - l).collect();
    let mut sorted = hp.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let top = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)];
    hp.iter()
        .map(|v| to_u8(1.0 - ((top - v) * gain).clamp(0.0, 1.0)))
        .collect()
}

/// An upscaled picture made true to its original (`up` a whole `k` times its size; else it is
/// left as it is): wherever the average of a `k` x `k` block of `up` is off the original's
/// texel, the difference is spread back over the block's neighbourhood, a few times over.
/// The upscaler shifted the colour of whole textures (the grey cobbles of a square went
/// warmer) and moved small strokes about; this keeps its sharpness and the original's colours.
pub fn back_project(orig: &Image, up: &mut Image, iters: usize) {
    let (w, h) = (orig.width as usize, orig.height as usize);
    let (uw, uh) = (up.width as usize, up.height as usize);
    if w == 0 || h == 0 || uw % w != 0 || uh % h != 0 || uw / w != uh / h {
        return;
    }
    let k = uw / w;
    let mut x: Vec<f32> = up.rgba.iter().map(|v| *v as f32).collect();
    for _ in 0..iters {
        // the difference at the original's size, three channels
        let mut res = vec![0.0f32; w * h * 3];
        for ty in 0..h {
            for tx in 0..w {
                let mut s = [0.0f32; 3];
                for yy in 0..k {
                    let row = (ty * k + yy) * uw;
                    for xx in 0..k {
                        let o = (row + tx * k + xx) * 4;
                        for c in 0..3 {
                            s[c] += x[o + c];
                        }
                    }
                }
                for c in 0..3 {
                    res[(ty * w + tx) * 3 + c] =
                        orig.rgba[(ty * w + tx) * 4 + c] as f32 - s[c] / (k * k) as f32;
                }
            }
        }
        // spread back bilinearly (texel centres where they are drawn)
        for y in 0..uh {
            let sy = ((y as f32 + 0.5) / k as f32 - 0.5).clamp(0.0, (h - 1) as f32);
            let (y0, fy) = (sy.floor() as usize, sy.fract());
            let y1 = (y0 + 1).min(h - 1);
            for xx in 0..uw {
                let sx = ((xx as f32 + 0.5) / k as f32 - 0.5).clamp(0.0, (w - 1) as f32);
                let (x0, fx) = (sx.floor() as usize, sx.fract());
                let x1 = (x0 + 1).min(w - 1);
                let o = (y * uw + xx) * 4;
                for c in 0..3 {
                    let r = |ty: usize, tx: usize| res[(ty * w + tx) * 3 + c];
                    let v = (r(y0, x0) * (1.0 - fx) + r(y0, x1) * fx) * (1.0 - fy)
                        + (r(y1, x0) * (1.0 - fx) + r(y1, x1) * fx) * fy;
                    x[o + c] = (x[o + c] + v).clamp(0.0, 255.0);
                }
            }
        }
    }
    for (d, v) in up.rgba.iter_mut().zip(&x) {
        *d = (v + 0.5) as u8;
    }
}

/// A model's roughness (0..1 a texel) on the level the surface's kind sets: the model tells
/// rougher from smoother parts well, but rated asphalt and brick as smooth as paint, and the
/// road shone in the sun. Glass, water and chrome keep their own level throughout.
pub fn refine_roughness(model: &[f32], surface: Surface) -> Vec<u8> {
    if surface.roughness < 0.3 || model.is_empty() {
        return vec![to_u8(surface.roughness); model.len()];
    }
    let mean = model.iter().sum::<f32>() / model.len() as f32;
    model
        .iter()
        .map(|r| to_u8((surface.roughness + (r - mean)).clamp(0.04, 1.0)))
        .collect()
}

/// The normal map of a height field (-1 to 1), Direct3D style: green down.
fn normal_map(height: &[f32], w: usize, h: usize, strength: f32) -> Image {
    let at = |x: isize, y: isize| {
        height[(y.rem_euclid(h as isize) as usize) * w + x.rem_euclid(w as isize) as usize]
    };
    // (the slope per texel shrinks as the texture grows: steepen it to keep the relief the
    // same on a large texture as on a small one)
    let s = strength * (w.max(h) as f32 / 256.0).sqrt();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h as isize {
        for x in 0..w as isize {
            // Sobel
            let dx = (at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1))
                - (at(x - 1, y - 1) + 2.0 * at(x - 1, y) + at(x - 1, y + 1));
            let dy = (at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1))
                - (at(x - 1, y - 1) + 2.0 * at(x, y - 1) + at(x + 1, y - 1));
            // a rise to the right faces the surface left; one down the picture faces it up
            // the picture, and Direct3D's green points down it
            let (nx, ny, nz) = (-dx * s / 8.0, -dy * s / 8.0, 1.0f32);
            let l = (nx * nx + ny * ny + nz * nz).sqrt();
            rgba.extend_from_slice(&[
                to_u8(nx / l * 0.5 + 0.5),
                to_u8(ny / l * 0.5 + 0.5),
                to_u8(nz / l * 0.5 + 0.5),
                255,
            ]);
        }
    }
    Image {
        width: w as u32,
        height: h as u32,
        rgba,
        has_alpha: false,
    }
}

/// A box blur of radius `r`, wrapping around the edges, twice over (near enough a gaussian).
fn blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut a = v.to_vec();
    for _ in 0..2 {
        a = box_pass(&a, w, h, r, true);
        a = box_pass(&a, w, h, r, false);
    }
    a
}

fn box_pass(v: &[f32], w: usize, h: usize, r: usize, along_rows: bool) -> Vec<f32> {
    let (n, lines) = if along_rows { (w, h) } else { (h, w) };
    let idx = |line: usize, i: usize| {
        if along_rows {
            line * w + i
        } else {
            i * w + line
        }
    };
    let r = r.min((n - 1) / 2);
    let k = (2 * r + 1) as f32;
    let mut out = vec![0.0; v.len()];
    for line in 0..lines {
        let mut sum: f32 = (0..=2 * r).map(|j| v[idx(line, (j + n - r) % n)]).sum();
        for i in 0..n {
            out[idx(line, i)] = sum / k;
            sum += v[idx(line, (i + r + 1) % n)] - v[idx(line, (i + n - r) % n)];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    fn texels(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&f(x, y));
            }
        }
        let has_alpha = rgba.chunks_exact(4).any(|p| p[3] < 255);
        Image {
            width: w,
            height: h,
            rgba,
            has_alpha,
        }
    }

    #[test]
    fn a_texture_unnamed_is_known_by_its_look() {
        // leaves cut out: green, matt
        let leaves = texels(32, 32, |x, y| {
            if (x / 4 + y / 4) % 2 == 0 {
                [40, 120, 30, 255]
            } else {
                [0, 0, 0, 0]
            }
        });
        assert_eq!(Surface::look(&leaves, true).map(|s| s.roughness), Some(0.9));
        // ... soft-edged, still no glass
        let soft = texels(32, 32, |x, _| [40, 120, 30, (x * 8) as u8]);
        assert_eq!(Surface::look(&soft, true).map(|s| s.roughness), Some(0.9));
        // grey stripes (a road sign's back, a roof): nothing to say
        let sheet = texels(32, 32, |x, _| {
            let v = if x % 4 < 2 { 150 } else { 110 };
            [v, v, v + 4, 255]
        });
        assert_eq!(Surface::look(&sheet, true), None);
        // a name still wins
        assert_eq!(
            Surface::guess("wall_plaster.bmp", None, &leaves, true).roughness,
            0.85
        );
    }

    #[test]
    fn glossy_names_are_whole_words() {
        assert_eq!(
            words_of("WaterlooStn_1A.bmp"),
            ["waterloo", "stn", "1", "a"]
        );
        for matt in [
            "WaterlooStation_01.bmp",
            "wasserpumpe.bmp",
            "Glaskontainer_b.bmp",
            "black_tex.bmp",
            "tactile_red.bmp",
            "tiled_pavement.bmp",
            "MarbleArch_1A.bmp",
            "leckwith_rd_autocentre.bmp",
        ] {
            assert!(Surface::of(matt, None).roughness >= 0.75, "{matt}");
        }
        for glossy in [
            "Water.bmp",
            "Schaufenster_2.dds",
            "bay_windows_white.bmp",
            "Glass_1.bmp",
            "Wellblech.bmp",
            "Fenster01.bmp",
        ] {
            assert!(Surface::of(glossy, None).roughness < 0.5, "{glossy}");
        }
    }

    #[test]
    fn a_heights_joints_lie_below_its_tops() {
        let (w, h) = (64, 64);
        // stones at 0.6 with joints at 0.4 every 8 texels
        let m: Vec<f32> = (0..w * h)
            .map(|i| {
                if i % w % 8 == 0 || i / w % 8 == 0 {
                    0.4
                } else {
                    0.6
                }
            })
            .collect();
        let out = refine_height(&m, w, h, 3.0);
        assert_eq!(out.len(), w * h);
        let stone = out[3 * w + 3];
        let joint = out[3 * w + 8];
        assert!(stone > 240, "{stone}");
        assert!(joint < stone - 100, "{joint} {stone}");
        // a flat one stays at the top
        assert!(
            refine_height(&vec![0.5; w * h], w, h, 3.0)
                .iter()
                .all(|v| *v == 255)
        );
    }

    use super::*;

    fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Image {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let v = f(x, y);
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        Image {
            width: w,
            height: h,
            rgba,
            has_alpha: false,
        }
    }

    /// Bricks: light stones with dark joints every 16 texels.
    fn bricks() -> Image {
        picture(
            64,
            64,
            |x, y| if x % 16 == 0 || y % 16 == 0 { 60 } else { 190 },
        )
    }

    #[test]
    fn a_brick_wall_gets_a_normal_map_the_game_takes_for_one() {
        let g = generate(
            &bricks(),
            Surface::of("brick.dds", None),
            GenOptions::default(),
        )
        .unwrap();
        let n = g.normal.unwrap();
        assert_eq!((n.width, n.height), (64, 64));
        assert!(crate::pbr::looks_like_normal_map(&n));
    }

    #[test]
    fn the_normals_lean_away_from_the_joints() {
        let g = generate(
            &bricks(),
            Surface::of("brick.dds", None),
            GenOptions::default(),
        )
        .unwrap();
        let n = g.normal.unwrap();
        let px = |x: usize, y: usize| &n.rgba[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        // the joint at x = 16 is a groove: its right side faces left (red down), its left
        // side right (red up)
        assert!(px(17, 8)[0] < 116, "{:?}", px(17, 8));
        assert!(px(15, 8)[0] > 140, "{:?}", px(15, 8));
        // below the joint at y = 16 the groove's side faces up the picture: in Direct3D
        // style (green down) green below the middle
        assert!(px(8, 17)[1] < 116, "{:?}", px(8, 17));
        assert!(px(8, 15)[1] > 140, "{:?}", px(8, 15));
    }

    #[test]
    fn the_joints_are_shaded_and_rougher() {
        let g = generate(
            &bricks(),
            Surface::of("brick.dds", None),
            GenOptions::default(),
        )
        .unwrap();
        let o = |x: usize, y: usize| &g.orm.rgba[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert!(
            o(16, 8)[0] < o(8, 8)[0],
            "occlusion {:?} {:?}",
            o(16, 8),
            o(8, 8)
        );
        assert!(
            o(16, 8)[1] > o(8, 8)[1],
            "roughness {:?} {:?}",
            o(16, 8),
            o(8, 8)
        );
        assert_eq!(o(8, 8)[2], 0);
    }

    #[test]
    fn the_maps_tile_without_a_seam() {
        // a joint on the texture's edge: the stones beside it lean as they do at x = 16
        let g = generate(
            &bricks(),
            Surface::of("brick.dds", None),
            GenOptions::default(),
        )
        .unwrap();
        let n = g.normal.unwrap();
        let r = |x: usize| n.rgba[(8 * 64 + x) * 4];
        assert_eq!(r(1), r(17));
        assert_eq!(r(63), r(15));
    }

    #[test]
    fn a_plain_colour_gets_no_relief_and_a_tiny_picture_nothing() {
        let plain = picture(32, 32, |_, _| 128);
        let g = generate(&plain, Surface::of("x", None), GenOptions::default()).unwrap();
        assert!(g.normal.is_none());
        assert!(
            generate(
                &picture(8, 8, |_, _| 1),
                Surface::of("x", None),
                GenOptions::default()
            )
            .is_none()
        );
    }

    #[test]
    fn large_textures_are_capped() {
        let big = picture(512, 256, |x, y| ((x ^ y) & 255) as u8);
        let opt = GenOptions {
            max_side: 128,
            ..Default::default()
        };
        let g = generate(&big, Surface::of("x", None), opt).unwrap();
        assert_eq!((g.orm.width, g.orm.height), (128, 64));
    }

    #[test]
    fn the_surface_sets_the_roughness() {
        assert!(Surface::of("Fenster_01.dds", None).roughness < 0.2);
        assert!(Surface::of("x.dds", Some(0)).roughness > 0.8);
        assert!(Surface::of("chrome_bar.tga", None).metal);
        assert!(
            Surface::of("Grass.bmp", None).roughness > Surface::of("auto_lack.bmp", None).roughness
        );
        assert!(Surface::of("Dachziegel.bmp", None).roughness > 0.8);
    }

    #[test]
    fn a_models_broad_swell_goes_and_its_fine_relief_stays() {
        // a slow tilt across the whole picture, with a fine ridge every 8 texels on it
        let (w, h) = (64, 64);
        let rgb: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let x = i % w;
                let swell = 0.15 * ((x as f32 / w as f32) * std::f32::consts::TAU).sin();
                let ridge = if x % 8 == 0 { 0.3 } else { 0.0 };
                [0.5 + swell + ridge, 0.5, 1.0]
            })
            .collect();
        let n = refine_normal(&rgb, w, h, 1.0);
        let red = |x: usize| n.rgba[(8 * w + x) * 4] as i32;
        // between the ridges: flat again wherever the swell was
        assert!((red(4) - 128).abs() < 12, "{}", red(4));
        assert!((red(20) - 128).abs() < 12, "{}", red(20));
        // on a ridge: still leaning
        assert!(red(16) > 160, "{}", red(16));
        assert!(crate::pbr::looks_like_normal_map(&n));
    }

    #[test]
    fn back_projection_takes_an_upscalers_colour_shift_out() {
        let orig = picture(16, 16, |x, y| ((x * 13 + y * 7) % 200) as u8 + 20);
        // four times the size, nearest, and 25 warmer throughout
        let mut rgba = Vec::new();
        for y in 0..64 {
            for x in 0..64 {
                let o = ((y / 4) * 16 + x / 4) * 4;
                let v = orig.rgba[o];
                rgba.extend_from_slice(&[v.saturating_add(25), v, v, 255]);
            }
        }
        let mut up = Image {
            width: 64,
            height: 64,
            rgba,
            has_alpha: false,
        };
        back_project(&orig, &mut up, 3);
        let mut worst = 0.0f32;
        for ty in 0..16 {
            for tx in 0..16 {
                let mut s = 0.0;
                for yy in 0..4 {
                    for xx in 0..4 {
                        s += up.rgba[((ty * 4 + yy) * 64 + tx * 4 + xx) * 4] as f32;
                    }
                }
                worst = worst.max((s / 16.0 - orig.rgba[(ty * 16 + tx) * 4] as f32).abs());
            }
        }
        assert!(worst < 4.0, "red still off by {worst}");
    }

    #[test]
    fn a_road_keeps_the_roughness_of_asphalt() {
        let model = vec![0.5, 0.6, 0.7];
        let r = refine_roughness(&model, Surface::of("x.bmp", Some(0)));
        assert_eq!(r[1], to_u8(0.85));
        assert!(r[0] < r[1] && r[1] < r[2]);
        let glass = refine_roughness(&model, Surface::of("fenster.dds", None));
        assert!(glass.iter().all(|v| *v == to_u8(0.08)));
    }

    #[test]
    fn a_bus_is_painted_and_its_seats_are_cloth() {
        assert!(Surface::of_vehicle("sd200_aussen.bmp").roughness < 0.5);
        assert!(Surface::of_vehicle("Sitze_blau.bmp").roughness > 0.8);
        assert!(Surface::of_vehicle("Scheibe.tga").roughness < 0.2);
        assert!(Surface::of_vehicle("chrom.bmp").metal);
    }

    #[test]
    fn night_maps_and_pbr_maps_are_no_diffuse_texture() {
        assert!(is_diffuse_name("bord_bwc"));
        assert!(!is_diffuse_name("bord_bwc_n"));
        assert!(!is_diffuse_name("Haus_LM"));
        assert!(!is_diffuse_name("wall_nn"));
        assert!(!is_diffuse_name("wall-normal"));
        assert!(!is_diffuse_name("wall_orm"));
    }
}
