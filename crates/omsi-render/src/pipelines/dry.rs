//! The main pass's shading for dry weather: the same pipelines with the rain's and the snow's
//! code compiled out (`DRY` in the scene shader). Made on a thread of its own the first time a
//! dry frame asks for it; until then, and whenever it rains or snows, the full shading draws.

use super::parallel::STACK;
use super::passes::{Made, own_shader, plain_variants, take_scene};
use super::scene::SceneBase;
use crate::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

pub(crate) struct DryShading {
    scene: SceneBase,
    msaa: u32,
    format: wgpu::TextureFormat,
    sets: [Set; 3],
}

/// The pictures with a dry set of their own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Look {
    Classic,
    Plain,
    Enhanced,
}

impl Look {
    pub(crate) fn of(l: &Lighting, enhanced: bool) -> Self {
        match (enhanced, l.classic) {
            (true, _) => Look::Enhanced,
            (false, true) => Look::Classic,
            (false, false) => Look::Plain,
        }
    }
}

#[derive(Default)]
struct Set {
    asked: AtomicBool,
    made: Arc<OnceLock<PassPipelines>>,
}

/// The set for a frame where nothing the `DRY` shading leaves out would show. The classic
/// picture draws no snow of its own (its maps bring theirs as textures), so only the rain
/// counts there. The panes' condensation is no rain: it stays in the `WEATHER_GLASS` slots.
pub(crate) fn dry_frame(l: &Lighting, enhanced: bool) -> Option<Look> {
    let look = Look::of(l, enhanced);
    let snow = look != Look::Classic && (l.snow > 0.0 || l.road_snow.is_some());
    (l.wetness <= 0.0 && !snow).then_some(look)
}

impl DryShading {
    pub(crate) fn new(
        scene: &SceneBase,
        msaa: u32,
        format: wgpu::TextureFormat,
        options: &RenderOptions,
    ) -> Option<Self> {
        if !plain_variants()
            || options.preview_only
            || omsi_cfg::flags::OMSI_NO_DRY_SHADING.is_set()
        {
            return None;
        }
        Some(Self {
            scene: scene.clone(),
            msaa,
            format,
            sets: Default::default(),
        })
    }

    /// The dry set standing in for `full`, once it is made.
    pub(crate) fn get(
        &self,
        device: &wgpu::Device,
        full: &PassPipelines,
        look: Look,
    ) -> Option<&PassPipelines> {
        let set = &self.sets[look as usize];
        // (the tests compare pictures: they make the set themselves, `make_now`)
        if !cfg!(test) && !set.asked.swap(true, Ordering::Relaxed) {
            let (scene, device, full) = (self.scene.clone(), device.clone(), full.clone());
            let (msaa, format, made) = (self.msaa, self.format, set.made.clone());
            let thread = std::thread::Builder::new()
                .name("renderer dry shading".into())
                .stack_size(STACK)
                .spawn(move || {
                    omsi_cfg::par::lower_thread_priority();
                    if let Some(p) = make(scene, &device, &full, msaa, format, look) {
                        let _ = made.set(p);
                    }
                });
            if let Err(e) = thread {
                log::warn!("renderer: no thread for the dry weather's shading: {e}");
            }
        }
        set.made.get()
    }

    #[cfg(test)]
    pub(crate) fn make_now(&self, device: &wgpu::Device, full: &PassPipelines, look: Look) {
        let scene = self.scene.clone();
        let p = make(scene, device, full, self.msaa, self.format, look);
        let _ = self.sets[look as usize]
            .made
            .set(p.expect("the dry shading"));
    }
}

fn make(
    mut scene: SceneBase,
    device: &wgpu::Device,
    full: &PassPipelines,
    msaa: u32,
    format: wgpu::TextureFormat,
    look: Look,
) -> Option<PassPipelines> {
    let started = std::time::Instant::now();
    scene.dry = Some(look);
    let (format, fs) = if look == Look::Enhanced {
        (HDR_FORMAT, "fs_enhanced")
    } else {
        (format, "fs_main")
    };
    let mut made: Vec<Made> = Vec::new();
    for i in (0..SceneBase::PIPELINES).filter(|&i| own_shader(i, true, fs)) {
        let p = crate::gpu::optional_pipeline(device, "the dry weather's shading", || {
            scene.pipeline_at_for(device, format, fs, msaa, i, rt_gbuf(), false)
        });
        made.push(Some(p?));
    }
    let pipelines = take_scene(&mut made.into_iter(), false, fs);
    log::info!(
        "renderer: the dry weather's shading ({look:?}) made in {:.1} s",
        started.elapsed().as_secs_f32()
    );
    Some(PassPipelines {
        dry: true,
        pipelines,
        ..full.clone()
    })
}
