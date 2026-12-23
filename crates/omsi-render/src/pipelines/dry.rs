//! The main pass's shading for dry weather: the same pipelines with the rain's and the snow's
//! code compiled out (`DRY` in the scene shader). Made on a thread of its own the first time a
//! dry frame asks for it; until then, and whenever it rains or snows, the full shading draws.
//! In the rain, outside Enhanced, the surfaces it does not wet keep the dry shading (`rain_free`)
//! and the others leave the snow's code out (`SNOW`).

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
    sets: [Set; 4],
    /// The rain's shading, the dry one in the `rain_free_slot`s: classic and plain, each
    /// without and with the puddles' reflections.
    rain_sets: [Set; 4],
}

/// The pictures with a dry set of their own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Look {
    Classic,
    Plain,
    Enhanced,
    /// Enhanced where no lamp reaches.
    Unlit,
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
pub(crate) struct Set {
    asked: AtomicBool,
    pub(crate) made: Arc<OnceLock<PassPipelines>>,
}

impl Set {
    /// `job` makes the thread's work, only once: its copies of every pipeline cost a few
    /// microseconds, and several passes of each view ask.
    pub(crate) fn get<J>(&self, job: impl FnOnce() -> J) -> Option<&PassPipelines>
    where
        J: FnOnce() -> Option<PassPipelines> + Send + 'static,
    {
        // (the tests compare pictures: they make the set themselves, `make_now`)
        if !cfg!(test) && !self.asked.swap(true, Ordering::Relaxed) {
            let (made, make) = (self.made.clone(), job());
            let thread = std::thread::Builder::new()
                .name("renderer later shading".into())
                .stack_size(STACK)
                .spawn(move || {
                    omsi_cfg::par::lower_thread_priority();
                    if let Some(p) = make() {
                        let _ = made.set(p);
                    }
                });
            if let Err(e) = thread {
                log::warn!("renderer: no thread for a later shading: {e}");
            }
        }
        self.made.get()
    }
}

/// The set for a frame where nothing the `DRY` shading leaves out would show. The classic
/// picture draws no snow of its own (its maps bring theirs as textures), so only the rain
/// counts there. The panes' condensation is no rain: it stays in the `WEATHER_GLASS` slots.
pub(crate) fn dry_frame(l: &Lighting, enhanced: bool) -> Option<Look> {
    let look = Look::of(l, enhanced);
    (l.wetness <= 0.0 && !snows(l, look)).then_some(look)
}

fn snows(l: &Lighting, look: Look) -> bool {
    look != Look::Classic && (l.snow > 0.0 || l.road_snow.is_some())
}

/// The picture whose `rain_free` surfaces keep the dry shading in this wet frame. Enhanced
/// wets every surface.
pub(crate) fn rainy_frame(l: &Lighting, enhanced: bool) -> Option<Look> {
    let look = Look::of(l, enhanced);
    (look != Look::Enhanced && l.wetness > 0.0 && !snows(l, look)).then_some(look)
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
            rain_sets: Default::default(),
        })
    }

    /// The dry set standing in for `full`, once it is made.
    pub(crate) fn get(
        &self,
        device: &wgpu::Device,
        full: &PassPipelines,
        look: Look,
    ) -> Option<&PassPipelines> {
        let (msaa, format) = (self.msaa, self.format);
        let dry = self.sets[look as usize].get(|| {
            let (scene, device, full) = (self.scene.clone(), device.clone(), full.clone());
            move || make(scene, &device, &full, msaa, format, look)
        })?;
        if look != Look::Enhanced {
            return Some(dry);
        }
        self.sets[Look::Unlit as usize]
            .get(|| {
                let (scene, device, base) = (self.scene.clone(), device.clone(), dry.clone());
                move || make_unlit(scene, &device, &base, msaa)
            })
            .or(Some(dry))
    }

    /// The set for a frame of rain without snow standing in for `full`, once it is made.
    pub(crate) fn get_rainy(
        &self,
        device: &wgpu::Device,
        full: &PassPipelines,
        look: Look,
        reflections: bool,
    ) -> Option<&PassPipelines> {
        let (msaa, format) = (self.msaa, self.format);
        self.rain_sets[rain_set(look, reflections)].get(|| {
            let (scene, device, full) = (self.scene.clone(), device.clone(), full.clone());
            move || make_rainy(scene, &device, &full, msaa, format, look, reflections)
        })
    }

    #[cfg(test)]
    pub(crate) fn make_now(&self, device: &wgpu::Device, full: &PassPipelines, look: Look) {
        let scene = self.scene.clone();
        let p = make(scene, device, full, self.msaa, self.format, look);
        let _ = self.sets[look as usize]
            .made
            .set(p.expect("the dry shading"));
        if look == Look::Enhanced {
            let dry = self.sets[look as usize].made.get().unwrap();
            let p = make_unlit(self.scene.clone(), device, dry, self.msaa);
            let _ = self.sets[Look::Unlit as usize]
                .made
                .set(p.expect("the unlit shading"));
        }
    }

    #[cfg(test)]
    pub(crate) fn make_rainy_now(
        &self,
        device: &wgpu::Device,
        full: &PassPipelines,
        look: Look,
        reflections: bool,
    ) {
        let scene = self.scene.clone();
        let p = make_rainy(
            scene,
            device,
            full,
            self.msaa,
            self.format,
            look,
            reflections,
        );
        let _ = self.rain_sets[rain_set(look, reflections)]
            .made
            .set(p.expect("the rainy shading"));
    }
}

fn make_unlit(
    mut scene: SceneBase,
    device: &wgpu::Device,
    dry: &PassPipelines,
    msaa: u32,
) -> Option<PassPipelines> {
    scene.dry = Some(Look::Unlit);
    let mut own: Vec<Made> = Vec::new();
    for i in (0..SceneBase::PIPELINES).filter(|&i| own_shader(i, true, "fs_enhanced")) {
        own.push(Some(crate::gpu::optional_pipeline(
            device,
            "the unlit shading",
            || scene.pipeline_at_for(device, HDR_FORMAT, "fs_enhanced", msaa, i, rt_gbuf(), false),
        )?));
    }
    let unlit = take_scene(&mut own.into_iter(), false, "fs_enhanced");
    Some(PassPipelines {
        unlit,
        ..dry.clone()
    })
}

fn rain_set(look: Look, reflections: bool) -> usize {
    look as usize * 2 + reflections as usize
}

fn make_rainy(
    mut scene: SceneBase,
    device: &wgpu::Device,
    full: &PassPipelines,
    msaa: u32,
    format: wgpu::TextureFormat,
    look: Look,
    reflections: bool,
) -> Option<PassPipelines> {
    let started = std::time::Instant::now();
    let (format, fs) = if reflections {
        (HDR_FORMAT, "fs_vanilla_reflections")
    } else {
        (format, "fs_main")
    };
    scene.rain = Some(look);
    let mut own: Vec<Made> = Vec::new();
    for i in (0..SceneBase::PIPELINES).filter(|&i| own_shader(i, true, fs)) {
        let p = crate::gpu::optional_pipeline(device, "the rainy shading", || {
            scene.pipeline_at_for(device, format, fs, msaa, i, rt_gbuf(), false)
        });
        own.push(Some(p?));
    }
    let mut set = PassPipelines {
        rain_free: true,
        pipelines: take_scene(&mut own.into_iter(), false, fs),
        ..full.clone()
    };
    (scene.rain, scene.dry) = (None, Some(look));
    for i in (0..SceneBase::PIPELINES).filter(|&i| rain_free_slot(i as u8)) {
        set.pipelines[i] = crate::gpu::optional_pipeline(device, "the rainy shading", || {
            let plain = i | PIPE_PLAIN as usize;
            scene.pipeline_at_for(device, format, fs, msaa, plain, rt_gbuf(), false)
        })?;
    }
    log::info!(
        "renderer: the rain's shading ({look:?}) made in {:.1} s",
        started.elapsed().as_secs_f32()
    );
    Some(set)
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
