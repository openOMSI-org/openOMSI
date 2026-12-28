//! The AI half of `--pbr-map`: Kim2091's PBRify models (CC0, made for RTX Remix and used
//! by NVIDIA's ComfyUI-RTX-Remix), run with ONNX Runtime. From a diffuse texture they make
//! a normal map (Direct3D style, green down), a roughness map and a height map (for the
//! Enhanced picture's parallax relief).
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
/// Texels of border, from the opposite edge, around a picture as it is run.
const PAD: usize = 16;

pub(crate) struct Ai {
    normal: Session,
    rough: Session,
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
    /// The models of `dir`.
    pub fn load(dir: &Path) -> Result<Ai> {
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
            .with_telemetry(false)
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
        let height = if dir.join(HEIGHT).is_file() {
            Some(open(HEIGHT)?)
        } else {
            None
        };
        Ok(Ai {
            height,
            normal: open(NORMAL)?,
            rough: open(ROUGHNESS)?,
            device,
        })
    }

    fn run(s: &mut Session, input: &Planes) -> Result<Planes> {
        let x = input.wrapped(PAD);
        let t = ort::value::Tensor::from_array(([1usize, 3, x.h, x.w], x.data))?;
        let out = s.run(ort::inputs![t])?;
        let (shape, data) = out[0].try_extract_tensor::<f32>()?;
        let (h, w) = (shape[2] as usize, shape[3] as usize);
        if (w, h) != (x.w, x.h) {
            bail!("the model gave {w}x{h} for {}x{}", x.w, x.h);
        }
        Ok(Planes {
            w,
            h,
            data: data.to_vec(),
        }
        .cropped(PAD))
    }

    /// The normal map, as RGB 0..1 (Direct3D style).
    pub fn normal(&mut self, p: &Planes) -> Result<Planes> {
        Self::run(&mut self.normal, p)
    }

    /// The roughness, one value a texel (0 smooth, 1 rough).
    pub fn roughness(&mut self, p: &Planes) -> Result<Vec<f32>> {
        let r = Self::run(&mut self.rough, p)?;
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
        let r = Self::run(s, p)?;
        let n = r.w * r.h;
        Ok(Some(
            (0..n)
                .map(|i| ((r.data[i] + r.data[n + i] + r.data[2 * n + i]) / 3.0).clamp(0.0, 1.0))
                .collect(),
        ))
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
}
