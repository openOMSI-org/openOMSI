//! The AI half of `--pbr-map`: Kim2091's PBRify models (CC0, made for RTX Remix and used
//! by NVIDIA's ComfyUI-RTX-Remix), run with ONNX Runtime. From a diffuse texture they make
//! a normal map (Direct3D style, green down), a roughness map and a height map (for the
//! Enhanced picture's parallax relief), and the upscaler a
//! sharper texture four times the size, without the DXT1 blocks and blur of the original.
//!
//! The models folder (`--pbr-models`, else `pbr-models` beside the game or in its content
//! folder) holds the models as ONNX files and ONNX Runtime itself (`onnxruntime.dll` with
//! `DirectML.dll` on Windows, which runs them on any Direct3D 12 graphics card;
//! `libonnxruntime.so` / `.dylib` elsewhere, on the processor).
//!
//! Tiled textures wrap: each picture is run with a border taken from its opposite edge and
//! the border cut off again, so the maps have no seam where the texture repeats.

use anyhow::{Context, Result, bail};
use ort::session::Session;
use std::path::{Path, PathBuf};

pub(crate) const NORMAL: &str = "1x-PBRify_NormalV3.onnx";
pub(crate) const ROUGHNESS: &str = "1x-PBRify_RoughnessV2.onnx";
pub(crate) const HEIGHT: &str = "1x-PBRify_Height.onnx";
pub(crate) const UPSCALER: &str = "4x-PBRify_UpscalerSPAN_Neutral.onnx";
/// The release's own upscaler (DAT2, a transformer): far truer stone, brick and window
/// frames than the SPAN model's blotches and dots, at some twenty times the work. Exported
/// for pictures of `BEST_TILE` texels a side only (its attention windows fix the size), so
/// it is run in tiles.
pub(crate) const UPSCALER_BEST: &str = "4x-PBRify-UpscalerV4.onnx";
const BEST_TILE: usize = 128;
/// Texels of a tile's edge that are run but not kept (the model sees past a tile's edge
/// there, so the tiles meet without a seam).
const TILE_MARGIN: usize = 16;

/// Texels of border, from the opposite edge, around a picture as it is run.
const PAD: usize = 16;

pub(crate) struct Ai {
    normal: Session,
    rough: Session,
    upscale: Option<Session>,
    /// The upscaler is the tiled one (`UPSCALER_BEST`).
    tiled: bool,
    /// The height model (optional: without it there is no parallax relief).
    height: Option<Session>,
    /// Where the models run, for the console.
    pub device: &'static str,
}

/// An RGB picture of floats, 0..1, channel by channel (the models' layout).
pub(crate) struct Planes {
    pub w: usize,
    pub h: usize,
    pub data: Vec<f32>,
}

impl Planes {
    pub fn from_rgba(rgba: &[u8], w: usize, h: usize) -> Planes {
        let n = w * h;
        let mut data = vec![0.0; 3 * n];
        for (i, p) in rgba.chunks_exact(4).enumerate() {
            for c in 0..3 {
                data[c * n + i] = p[c] as f32 / 255.0;
            }
        }
        Planes { w, h, data }
    }

    /// Back to RGBA, opaque.
    pub fn to_rgba(&self) -> Vec<u8> {
        let n = self.w * self.h;
        let mut out = Vec::with_capacity(4 * n);
        for i in 0..n {
            for c in 0..3 {
                out.push((self.data[c * n + i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
            out.push(255);
        }
        out
    }

    /// With a border of `p` texels from the opposite edges (as the texture repeats).
    fn wrapped(&self, p: usize) -> Planes {
        let (w, h) = (self.w + 2 * p, self.h + 2 * p);
        let mut data = vec![0.0; 3 * w * h];
        for c in 0..3 {
            for y in 0..h {
                let sy = (y + self.h * p - p) % self.h;
                for x in 0..w {
                    let sx = (x + self.w * p - p) % self.w;
                    data[c * w * h + y * w + x] = self.data[c * self.w * self.h + sy * self.w + sx];
                }
            }
        }
        Planes { w, h, data }
    }

    /// At least `t` a side, the picture repeated (a texture tiles).
    fn filled_to(self, t: usize) -> Planes {
        if self.w >= t && self.h >= t {
            return self;
        }
        let (w, h) = (self.w.max(t), self.h.max(t));
        let mut data = vec![0.0; 3 * w * h];
        for c in 0..3 {
            for y in 0..h {
                for x in 0..w {
                    data[c * w * h + y * w + x] =
                        self.data[c * self.w * self.h + (y % self.h) * self.w + x % self.w];
                }
            }
        }
        Planes { w, h, data }
    }

    /// Its top-left `w` x `h`.
    fn cropped_to(self, w: usize, h: usize) -> Planes {
        if (w, h) == (self.w, self.h) {
            return self;
        }
        let mut data = Vec::with_capacity(3 * w * h);
        for c in 0..3 {
            for y in 0..h {
                let o = c * self.w * self.h + y * self.w;
                data.extend_from_slice(&self.data[o..o + w]);
            }
        }
        Planes { w, h, data }
    }

    /// Without a border of `p` texels.
    fn cropped(&self, p: usize) -> Planes {
        let (w, h) = (self.w - 2 * p, self.h - 2 * p);
        let mut data = Vec::with_capacity(3 * w * h);
        for c in 0..3 {
            for y in 0..h {
                let o = c * self.w * self.h + (y + p) * self.w + p;
                data.extend_from_slice(&self.data[o..o + w]);
            }
        }
        Planes { w, h, data }
    }
}

/// The models folder: `given`, else `pbr-models` beside the game or in its content folder (a
/// player's own), else the game's folder (the models a release brings).
pub(crate) fn models_dir(given: Option<&Path>) -> Option<PathBuf> {
    if let Some(g) = given {
        return Some(g.to_path_buf());
    }
    let game = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let content = omsi_cfg::content_dir().map(|c| c.join("pbr-models"));
    [Some(game.join("pbr-models")), content, Some(game)]
        .into_iter()
        .flatten()
        .find(|d| d.join(NORMAL).is_file())
}

fn runtime_library(dir: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    };
    dir.join(name)
}

impl Ai {
    /// The models of `dir`; the upscaler only when `upscale` (and it is there).
    /// `fine`: the release's own upscaler (`UPSCALER_BEST`) where it is there, not the SPAN one.
    pub fn load(dir: &Path, upscale: bool, fine: bool) -> Result<Ai> {
        for f in [NORMAL, ROUGHNESS] {
            if !dir.join(f).is_file() {
                bail!("{} has no {f}", dir.display());
            }
        }
        let lib = runtime_library(dir);
        if !lib.is_file() {
            bail!(
                "{} has no {}",
                dir.display(),
                lib.file_name().unwrap_or_default().to_string_lossy()
            );
        }
        let env = ort::init_from(&lib)
            .with_context(|| lib.display().to_string())?
            .with_name("openomsi-pbr")
            .build()?;
        #[cfg(windows)]
        let (eps, device) = (
            vec![ort::ep::DirectML::default().build()],
            "the graphics card (DirectML)",
        );
        #[cfg(not(windows))]
        let (eps, device): (Vec<ort::ep::ExecutionProviderDispatch>, _) =
            (Vec::new(), "the processor");
        let open = |f: &str| -> Result<Session> {
            let s = Session::builder(&env)?
                // (DirectML runs one thing at a time, from fixed buffers)
                .with_memory_pattern(false)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .with_parallel_execution(false)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .with_execution_providers(&eps)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .commit_from_file(dir.join(f))
                .with_context(|| f.to_string())?;
            Ok(s)
        };
        let best = upscale && fine && dir.join(UPSCALER_BEST).is_file();
        let upscale = if best {
            Some(open(UPSCALER_BEST)?)
        } else if upscale && dir.join(UPSCALER).is_file() {
            Some(open(UPSCALER)?)
        } else {
            None
        };
        let height = if dir.join(HEIGHT).is_file() {
            Some(open(HEIGHT)?)
        } else {
            None
        };
        Ok(Ai {
            height,
            normal: open(NORMAL)?,
            rough: open(ROUGHNESS)?,
            upscale,
            tiled: best,
            device,
        })
    }

    pub fn can_upscale(&self) -> bool {
        self.upscale.is_some()
    }

    /// Upscaling with the release's own (slow, fine) model.
    pub fn upscales_best(&self) -> bool {
        self.upscale.is_some() && self.tiled
    }

    fn run(s: &mut Session, input: &Planes, scale: usize) -> Result<Planes> {
        let x = input.wrapped(PAD);
        let t = ort::value::Tensor::from_array(([1usize, 3, x.h, x.w], x.data))?;
        let out = s.run(ort::inputs![t])?;
        let (shape, data) = out[0].try_extract_tensor::<f32>()?;
        let (h, w) = (shape[2] as usize, shape[3] as usize);
        if (w, h) != (x.w * scale, x.h * scale) {
            bail!("the model gave {w}x{h} for {}x{}", x.w, x.h);
        }
        Ok(Planes {
            w,
            h,
            data: data.to_vec(),
        }
        .cropped(PAD * scale))
    }

    /// The normal map, as RGB 0..1 (Direct3D style).
    pub fn normal(&mut self, p: &Planes) -> Result<Planes> {
        Self::run(&mut self.normal, p, 1)
    }

    /// The roughness, one value a texel (0 smooth, 1 rough).
    pub fn roughness(&mut self, p: &Planes) -> Result<Vec<f32>> {
        let r = Self::run(&mut self.rough, p, 1)?;
        let n = r.w * r.h;
        Ok((0..n)
            .map(|i| ((r.data[i] + r.data[n + i] + r.data[2 * n + i]) / 3.0).clamp(0.0, 1.0))
            .collect())
    }

    /// The height, one value a texel (white high), if the model is there.
    pub fn height(&mut self, p: &Planes) -> Result<Option<Vec<f32>>> {
        let Some(s) = self.height.as_mut() else {
            return Ok(None);
        };
        let r = Self::run(s, p, 1)?;
        let n = r.w * r.h;
        Ok(Some(
            (0..n)
                .map(|i| ((r.data[i] + r.data[n + i] + r.data[2 * n + i]) / 3.0).clamp(0.0, 1.0))
                .collect(),
        ))
    }

    /// The picture four times the size.
    pub fn upscale(&mut self, p: &Planes) -> Result<Planes> {
        let tiled = self.tiled;
        match self.upscale.as_mut() {
            Some(s) if tiled => Self::run_tiled(s, p, 4),
            Some(s) => Self::run(s, p, 4),
            None => bail!("no upscaler"),
        }
    }

    /// As `run`, for a model of one picture size (`BEST_TILE`): the wrapped picture in tiles
    /// that overlap by twice `TILE_MARGIN`, each keeping its inside.
    fn run_tiled(s: &mut Session, input: &Planes, scale: usize) -> Result<Planes> {
        let t = BEST_TILE;
        // (a picture smaller than a tile is repeated to fill it, as it tiles anyway)
        let x = input.wrapped(PAD).filled_to(t);
        let (w, h) = (x.w, x.h);
        let mut out = Planes {
            w: w * scale,
            h: h * scale,
            data: vec![0.0; 3 * w * h * scale * scale],
        };
        let starts = |n: usize| -> Vec<usize> {
            let step = t - 2 * TILE_MARGIN;
            let mut v: Vec<usize> = (0..).map(|k| k * step).take_while(|&o| o + t < n).collect();
            v.push(n - t);
            v
        };
        for &y0 in &starts(h) {
            for &x0 in &starts(w) {
                let mut tile = vec![0.0f32; 3 * t * t];
                for c in 0..3 {
                    for y in 0..t {
                        let o = c * w * h + (y0 + y) * w + x0;
                        tile[c * t * t + y * t..c * t * t + (y + 1) * t]
                            .copy_from_slice(&x.data[o..o + t]);
                    }
                }
                let v = ort::value::Tensor::from_array(([1usize, 3, t, t], tile))?;
                let res = s.run(ort::inputs![v])?;
                let (shape, data) = res[0].try_extract_tensor::<f32>()?;
                let ts = t * scale;
                if (shape[2] as usize, shape[3] as usize) != (ts, ts) {
                    bail!("the model gave {}x{} for a tile of {t}", shape[3], shape[2]);
                }
                // keep the inside; an edge of the picture is kept to the edge
                let keep = |o: usize, n: usize| {
                    let a = if o == 0 { 0 } else { TILE_MARGIN };
                    let b = if o + t >= n { t } else { t - TILE_MARGIN };
                    (a * scale, b * scale)
                };
                let ((ya, yb), (xa, xb)) = (keep(y0, h), keep(x0, w));
                let (ow, oh) = (out.w, out.h);
                for c in 0..3 {
                    for y in ya..yb {
                        let src = c * ts * ts + y * ts;
                        let dst = c * ow * oh + (y0 * scale + y) * ow + x0 * scale;
                        out.data[dst + xa..dst + xb].copy_from_slice(&data[src + xa..src + xb]);
                    }
                }
            }
        }
        Ok(out
            .cropped_to(
                input.w * scale + 2 * PAD * scale,
                input.h * scale + 2 * PAD * scale,
            )
            .cropped(PAD * scale))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_comes_from_the_opposite_edge_and_goes_again() {
        let p = Planes {
            w: 3,
            h: 2,
            data: (0..18).map(|v| v as f32).collect(),
        };
        let x = p.wrapped(1);
        assert_eq!((x.w, x.h), (5, 4));
        // top-left corner: the bottom-right texel of the red plane
        assert_eq!(x.data[0], 5.0);
        // the row above the first: the last row
        assert_eq!(&x.data[1..4], &[3.0, 4.0, 5.0]);
        let back = x.cropped(1);
        assert_eq!(back.data, p.data);
    }

    #[test]
    fn a_small_picture_fills_a_tile_by_repeating() {
        let p = Planes {
            w: 2,
            h: 1,
            data: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        };
        let f = p.filled_to(3);
        assert_eq!((f.w, f.h), (3, 3));
        // red plane: 1 2 1 / 1 2 1 / 1 2 1
        assert_eq!(
            &f.data[0..9],
            &[1.0, 2.0, 1.0, 1.0, 2.0, 1.0, 1.0, 2.0, 1.0]
        );
        let back = f.cropped_to(2, 1);
        assert_eq!(back.data, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    }

    #[test]
    fn rgba_round_trips_through_planes() {
        let rgba = vec![10, 20, 30, 77, 200, 100, 0, 255];
        let p = Planes::from_rgba(&rgba, 2, 1);
        assert_eq!(p.to_rgba(), vec![10, 20, 30, 255, 200, 100, 0, 255]);
    }
}
