//! The main pass's shading for dry weather: the same pipelines with the rain's and the snow's
//! code compiled out (`DRY` in the scene shader). Made on a thread of its own the first time a
//! dry frame asks for it; until then, and whenever it rains or snows, the full shading draws.
//! In the rain the snow's code is left out (`SNOW`) and, outside Enhanced, the surfaces the rain
//! does not wet keep the dry shading (`rain_free`). Under the snow of Enhanced and Vanilla+ the
//! rain's code is left out (`WET`).

use super::parallel::{Job, STACK, compile_later};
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
    /// The rain's shading by `rain_set`, the dry one in the `rain_free_slot`s of the classic and
    /// the plain picture.
    rain_sets: [Set; 7],
    /// Enhanced's snow where a lamp reaches, and elsewhere, then the plain picture's.
    snow_sets: [Set; 3],
    /// Enhanced night without sun/moon shadows (`DAYLIGHT` off): [0] dry, [1] rain.
    night_sets: [Set; 2],
    /// Enhanced night unlit (`DAYLIGHT` off, `LAMPS` off): [0] dry, [1] rain.
    night_unlit_sets: [Set; 2],
    /// The classic and the plain dry picture's, with the `SIMPLE` shading beside it.
    simple_sets: [Set; 2],
}

/// The weather a set of pipelines leaves code out for.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) enum Weather {
    #[default]
    Any,
    Dry,
    Rain,
    Snow,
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
                        // (a phone ends the app without a word: half a minute's compiling was lost)
                        crate::pipeline_cache::save();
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

/// The set for a wet frame without snow.
pub(crate) fn rainy_frame(l: &Lighting, enhanced: bool) -> Option<Look> {
    let look = Look::of(l, enhanced);
    (l.wetness > 0.0 && !snows(l, look)).then_some(look)
}

/// The set for a frame of snow without rain or wet: under a full cover (`snow` 1) the shading
/// takes no wetness.
pub(crate) fn snowy_frame(l: &Lighting, enhanced: bool) -> Option<Look> {
    let look = Look::of(l, enhanced);
    (snows(l, look) && (l.wetness <= 0.0 || l.snow >= 1.0)).then_some(look)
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
            || options.studio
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
            snow_sets: Default::default(),
            night_sets: Default::default(),
            night_unlit_sets: Default::default(),
            simple_sets: Default::default(),
        })
    }

    /// Already-compiled dry set without starting a background build.
    pub(crate) fn ready(&self, look: Look) -> Option<&PassPipelines> {
        let dry = self.sets[look as usize].made.get()?;
        if look != Look::Enhanced {
            return Some(dry);
        }
        Some(self.sets[Look::Unlit as usize].made.get().unwrap_or(dry))
    }

    /// Already-compiled rainy set without starting a background build.
    pub(crate) fn ready_rainy(&self, look: Look, reflections: bool) -> Option<&PassPipelines> {
        let rainy = self.rain_sets[rain_set(look, reflections)].made.get()?;
        if look != Look::Enhanced {
            return Some(rainy);
        }
        Some(
            self.rain_sets[rain_set(Look::Unlit, false)]
                .made
                .get()
                .unwrap_or(rainy),
        )
    }

    /// The dry set standing in for `full`, once it is made; for a `simple` frame with the
    /// `SIMPLE` shading beside it.
    pub(crate) fn get(
        &self,
        device: &wgpu::Device,
        full: &PassPipelines,
        look: Look,
        simple: bool,
    ) -> Option<&PassPipelines> {
        let (msaa, format) = (self.msaa, self.format);
        let dry = self.sets[look as usize].get(|| {
            let (scene, device, full) = (self.scene.clone(), device.clone(), full.clone());
            move || make(scene, &device, &full, msaa, format, look, Weather::Dry)
        })?;
        if look != Look::Enhanced {
            if !simple {
                return Some(dry);
            }
            let simple = self.simple_sets[look as usize].get(|| {
                let (scene, device, dry) = (self.scene.clone(), device.clone(), dry.clone());
                move || make_simple(scene, &device, &dry, msaa, format, look)
            });
            return Some(simple.unwrap_or(dry));
        }
        Some(self.unlit(&self.sets[Look::Unlit as usize], device, dry))
    }

    /// `lit` with the unlit shading beside it, once that is made.
    fn unlit<'s>(
        &self,
        set: &'s Set,
        device: &wgpu::Device,
        lit: &'s PassPipelines,
    ) -> &'s PassPipelines {
        self.unlit_with(set, device, lit, false)
    }

    fn unlit_with<'s>(
        &self,
        set: &'s Set,
        device: &wgpu::Device,
        lit: &'s PassPipelines,
        night: bool,
    ) -> &'s PassPipelines {
        set.get(|| {
            let (mut scene, device, lit) = (self.scene.clone(), device.clone(), lit.clone());
            scene.night = night;
            let msaa = self.msaa;
            move || make_unlit(scene, &device, &lit, msaa)
        })
        .unwrap_or(lit)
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
        let rainy = self.rain_sets[rain_set(look, reflections)].get(|| {
            let (scene, device, full) = (self.scene.clone(), device.clone(), full.clone());
            move || make_rainy(scene, &device, &full, msaa, format, look, reflections)
        })?;
        if look != Look::Enhanced {
            return Some(rainy);
        }
        let set = &self.rain_sets[rain_set(Look::Unlit, false)];
        Some(self.unlit(set, device, rainy))
    }

    /// Enhanced night shading with sun shadows compiled out (`DAYLIGHT` off):
    /// `rainy = false` for dry nights, `true` for rainy nights.
    pub(crate) fn get_night(
        &self,
        device: &wgpu::Device,
        full: &PassPipelines,
        rainy: bool,
    ) -> Option<&PassPipelines> {
        let (msaa, format) = (self.msaa, self.format);
        let lit = self.night_sets[usize::from(rainy)].get(|| {
            let (mut scene, device, full) = (self.scene.clone(), device.clone(), full.clone());
            scene.night = true;
            move || {
                if rainy {
                    make_rainy(scene, &device, &full, msaa, format, Look::Enhanced, false)
                } else {
                    make(
                        scene,
                        &device,
                        &full,
                        msaa,
                        format,
                        Look::Enhanced,
                        Weather::Dry,
                    )
                }
            }
        })?;
        let unlit_set = &self.night_unlit_sets[usize::from(rainy)];
        Some(self.unlit_with(unlit_set, device, lit, true))
    }

    /// The set for a `snowy_frame` standing in for `full`, once it is made.
    pub(crate) fn get_snowy(
        &self,
        device: &wgpu::Device,
        full: &PassPipelines,
        look: Look,
    ) -> Option<&PassPipelines> {
        let (msaa, format) = (self.msaa, self.format);
        let [lit, unlit, plain] = &self.snow_sets;
        let set = if look == Look::Enhanced { lit } else { plain };
        let snowy = set.get(|| {
            let (scene, device, full) = (self.scene.clone(), device.clone(), full.clone());
            move || make(scene, &device, &full, msaa, format, look, Weather::Snow)
        })?;
        if look != Look::Enhanced {
            return Some(snowy);
        }
        Some(self.unlit(unlit, device, snowy))
    }

    #[cfg(test)]
    pub(crate) fn make_snowy_now(&self, device: &wgpu::Device, full: &PassPipelines, look: Look) {
        let scene = self.scene.clone();
        let p = make(
            scene,
            device,
            full,
            self.msaa,
            self.format,
            look,
            Weather::Snow,
        );
        let [lit, unlit, plain] = &self.snow_sets;
        let set = if look == Look::Enhanced { lit } else { plain };
        let _ = set.made.set(p.expect("the snow's shading"));
        if look != Look::Enhanced {
            return;
        }
        let lit = lit.made.get().unwrap();
        let p = make_unlit(self.scene.clone(), device, lit, self.msaa);
        let _ = unlit.made.set(p.expect("the unlit shading"));
    }

    #[cfg(test)]
    pub(crate) fn make_now(&self, device: &wgpu::Device, full: &PassPipelines, look: Look) {
        let scene = self.scene.clone();
        let p = make(
            scene,
            device,
            full,
            self.msaa,
            self.format,
            look,
            Weather::Dry,
        );
        let _ = self.sets[look as usize]
            .made
            .set(p.expect("the dry shading"));
        if look == Look::Enhanced {
            let dry = self.sets[look as usize].made.get().unwrap();
            let p = make_unlit(self.scene.clone(), device, dry, self.msaa);
            let _ = self.sets[Look::Unlit as usize]
                .made
                .set(p.expect("the unlit shading"));
        } else {
            let dry = self.sets[look as usize].made.get().unwrap();
            let p = make_simple(
                self.scene.clone(),
                device,
                dry,
                self.msaa,
                self.format,
                look,
            );
            let _ = self.simple_sets[look as usize]
                .made
                .set(p.expect("the simple shading"));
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
        let made = &self.rain_sets[rain_set(look, reflections)].made;
        let _ = made.set(p.expect("the rainy shading"));
        if look == Look::Enhanced {
            let p = make_unlit(self.scene.clone(), device, made.get().unwrap(), self.msaa);
            let _ = self.rain_sets[rain_set(Look::Unlit, false)]
                .made
                .set(p.expect("the unlit shading"));
        }
    }
}

/// The pipelines of `slots`, or none of them once the driver fails on one.
fn make_slots(
    device: &wgpu::Device,
    slots: impl Iterator<Item = usize>,
    make: impl Fn(usize) -> wgpu::RenderPipeline + Sync,
) -> Option<Vec<Made>> {
    let failed = AtomicBool::new(false);
    let one = |i| {
        if failed.load(Ordering::Relaxed) {
            return None;
        }
        let made = crate::gpu::optional_pipeline(device, "the later shading", || make(i));
        failed.fetch_or(made.is_none(), Ordering::Relaxed);
        made
    };
    let one = &one;
    let jobs = slots.map(|i| Box::new(move || one(i)) as Job<Made>);
    let made = compile_later(device, jobs.collect());
    made.iter().all(|m| m.is_some()).then_some(made)
}

fn own_slots(fs: &str) -> impl Iterator<Item = usize> {
    (0..SceneBase::PIPELINES).filter(move |&i| own_shader(i, true, fs))
}

fn make_unlit(
    mut scene: SceneBase,
    device: &wgpu::Device,
    lit: &PassPipelines,
    msaa: u32,
) -> Option<PassPipelines> {
    let started = std::time::Instant::now();
    match lit.weather {
        Weather::Rain => scene.rain = Some(Look::Unlit),
        Weather::Snow => scene.snow = Some(Look::Unlit),
        _ => scene.dry = Some(Look::Unlit),
    }
    let fs = "fs_enhanced";
    let own = make_slots(device, own_slots(fs), |i| {
        scene.pipeline_at_for(device, HDR_FORMAT, fs, msaa, i, rt_gbuf(), false)
    })?;
    let unlit = take_scene(&mut own.into_iter(), false, fs);
    let tag = if scene.night { " night" } else { "" };
    log::info!(
        "renderer: the unlit{tag} shading for {:?} weather made in {:.1} s",
        lit.weather,
        started.elapsed().as_secs_f32()
    );
    Some(PassPipelines {
        unlit,
        ..lit.clone()
    })
}

/// `dry` with the `SIMPLE` shading beside it, in the `simple_slot`s.
fn make_simple(
    mut scene: SceneBase,
    device: &wgpu::Device,
    dry: &PassPipelines,
    msaa: u32,
    format: wgpu::TextureFormat,
    look: Look,
) -> Option<PassPipelines> {
    let started = std::time::Instant::now();
    (scene.dry, scene.simple) = (Some(look), true);
    let slots = || (0..SceneBase::PIPELINES).filter(|&i| simple_slot(i as u8));
    let made = make_slots(device, slots(), |i| {
        scene.pipeline_at_for(device, format, "fs_main", msaa, i, rt_gbuf(), false)
    })?;
    let mut unlit = dry.pipelines.clone();
    for (i, p) in slots().zip(made.into_iter().flatten()) {
        unlit[i] = p;
    }
    if !dry.dashboard.is_empty() {
        let cab = scene.dashboard_pipelines(device, format, false);
        unlit.extend(cab.into_iter().map(Into::into));
    }
    log::info!(
        "renderer: the simple shading ({look:?}) made in {:.1} s",
        started.elapsed().as_secs_f32()
    );
    Some(PassPipelines {
        unlit,
        ..dry.clone()
    })
}

/// The `PANE` shading (`simple_pane`) in its slots of a Vanilla set; `scene` is set to the dry
/// look. The panes on a depth bias keep the rich shading: rare, and each slot is a compilation.
fn add_clear_panes(
    scene: &SceneBase,
    device: &wgpu::Device,
    pipelines: &mut [wgpu::RenderPipeline],
    format: wgpu::TextureFormat,
    fs: &str,
    msaa: u32,
) -> Option<()> {
    let slots = [PIPE_BLEND, PIPE_BLEND_NO_WRITE]
        .into_iter()
        .flat_map(|kind| [0, 2].map(|cull| (kind * 16 + cull) as usize));
    let made = make_slots(device, slots.clone(), |i| {
        scene.pipeline_at_for(device, format, fs, msaa, i, rt_gbuf(), false)
    })?;
    for (i, p) in slots.zip(made.into_iter().flatten()) {
        pipelines[i] = p;
    }
    Some(())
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
    let (format, fs) = match (look, reflections) {
        (Look::Enhanced, _) => (HDR_FORMAT, "fs_enhanced"),
        (_, true) => (HDR_FORMAT, "fs_vanilla_reflections"),
        _ => (format, "fs_main"),
    };
    // (Enhanced wets every surface)
    let rain_free = look != Look::Enhanced;
    scene.rain = Some(look);
    let own = make_slots(device, own_slots(fs), |i| {
        scene.pipeline_at_for(device, format, fs, msaa, i, rt_gbuf(), false)
    })?;
    let mut set = PassPipelines {
        weather: Weather::Rain,
        rain_free,
        pipelines: take_scene(&mut own.into_iter(), false, fs),
        ..full.clone()
    };
    (scene.rain, scene.dry) = (None, Some(look));
    let free = || (0..SceneBase::PIPELINES).filter(|&i| rain_free && rain_free_slot(i as u8));
    let dry = make_slots(device, free(), |i| {
        let plain = i | PIPE_PLAIN as usize;
        scene.pipeline_at_for(device, format, fs, msaa, plain, rt_gbuf(), false)
    })?;
    for (i, p) in free().zip(dry.into_iter().flatten()) {
        set.pipelines[i] = p;
    }
    if look != Look::Enhanced {
        add_clear_panes(&scene, device, &mut set.pipelines, format, fs, msaa)?;
    }
    let tag = if scene.night { " night" } else { "" };
    log::info!(
        "renderer: the rain's{tag} shading ({look:?}) made in {:.1} s",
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
    weather: Weather,
) -> Option<PassPipelines> {
    let started = std::time::Instant::now();
    match weather {
        Weather::Snow => scene.snow = Some(look),
        _ => scene.dry = Some(look),
    }
    let (format, fs) = if look == Look::Enhanced {
        (HDR_FORMAT, "fs_enhanced")
    } else {
        (format, "fs_main")
    };
    let made = make_slots(device, own_slots(fs), |i| {
        scene.pipeline_at_for(device, format, fs, msaa, i, rt_gbuf(), false)
    })?;
    let mut pipelines = take_scene(&mut made.into_iter(), false, fs);
    if look != Look::Enhanced && weather == Weather::Dry {
        add_clear_panes(&scene, device, &mut pipelines, format, fs, msaa)?;
    }
    let tag = if scene.night { " night" } else { "" };
    log::info!(
        "renderer: the{tag} shading for {weather:?} weather ({look:?}) made in {:.1} s",
        started.elapsed().as_secs_f32()
    );
    Some(PassPipelines {
        weather,
        pipelines,
        ..full.clone()
    })
}
