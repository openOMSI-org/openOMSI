//! The main pass's pipelines for each of the three ways the scene is drawn: vanilla into
//! the target, enhanced into the high-range picture, and vanilla with reflections.

use super::coronas::{ADDITIVE, ALPHA_BLEND, Coronas, Precip, SCREEN};
use super::parallel::{Job, catching, compile_all, compile_later};
use super::scene::SceneBase;
use super::sky::SkyPipelineBase;
use crate::*;

/// What the main pass's pipelines are made from.
pub(crate) struct PassKit<'a> {
    pub device: &'a wgpu::Device,
    pub scene: &'a SceneBase,
    pub coronas: &'a Coronas,
    pub snow: &'a Precip,
    pub rain: &'a Precip,
    pub sky: &'a SkyPipelineBase,
    pub msaa: u32,
    /// The plain pictures' sky (`plain_sky`).
    pub plain_sky: &'static str,
    /// `RenderOptions::studio`.
    pub studio: bool,
}

/// The fragment entry points (and the coronas' blending) of one way of drawing.
#[derive(Clone, Copy)]
struct PassShaders {
    scene: &'static str,
    corona: &'static str,
    corona_blend: wgpu::BlendState,
    smoke: &'static str,
    snow: &'static str,
    rain: &'static str,
    sky: &'static str,
    /// The world's shading without the rain's and the snow's code (`dry::Look`).
    dry: Option<super::dry::Look>,
}

pub(crate) struct Passes {
    pub pass: PassPipelines,
    pub hdr_pass: Option<PassPipelines>,
    pub hdr_eye_pass: Option<PassPipelines>,
    pub eye_pipeline_kit: Option<OwnedPassKit>,
    pub dry_shading: Option<super::dry::DryShading>,
    pub sky_mirror_pipeline: Option<wgpu::RenderPipeline>,
    pub reflection_pass: Option<ReflectionPass>,
}

/// Decide before making shader modules and cloud/probe resources, not only before the
/// draw pipelines: WGSL validation still processes unused entry points, and the probe's
/// unused pipelines would invoke the native shader compiler.
pub(crate) fn leave_out_enhanced(options: &RenderOptions, _adapter_name: &str) -> bool {
    options.preview_only || sixteen_texture_units() || options.no_enhanced
}

/// Of Enhanced only the sky is made (`RenderOptions::enhanced_sky`): the world's Enhanced
/// pipelines, the lamps' shadow tiles and the fog are never drawn under the plain shading.
pub(crate) fn only_the_sky(options: &RenderOptions) -> bool {
    options.enhanced_sky
}

/// The sky.wgsl or sky_enhanced.wgsl entry the plain pictures' dome is drawn with: OMSI 2's own
/// sky, or the Enhanced one (`RenderOptions::enhanced_sky`) where the device can draw it.
pub(crate) fn plain_sky(options: &RenderOptions) -> &'static str {
    if options.enhanced_sky && !leave_out_enhanced(options, "") {
        "fs_enhanced_plain"
    } else {
        "fs_main"
    }
}

pub(crate) fn reflections_wanted(options: &RenderOptions) -> bool {
    !options.studio
        && options.reflections
        && options.puddle_reflections
        && !gl_backend()
        && !sixteen_texture_units()
}

pub(crate) type Made = Option<wgpu::RenderPipeline>;

fn one(made: &mut impl Iterator<Item = Made>) -> wgpu::RenderPipeline {
    made.next().flatten().expect("a pipeline of the main pass")
}

/// OpenGL keeps one full shader for every slot but where `GL_SPLIT` is set.
/// The DX12 A/B can request the same sharing for its FXC/WARP pixel readback. The isolated
/// native FXC tests still compile the rich, plain and no-dirt sources independently; avoiding
/// their Cartesian product here keeps the renderer gate about pixels rather than WARP speed.
pub(crate) fn plain_variants() -> bool {
    #[cfg(test)]
    let reuse_rich = omsi_cfg::flags::OMSI_TEST_REUSE_RICH_SCENE_VARIANTS.is_set();
    #[cfg(not(test))]
    let reuse_rich = false;
    (!gl_backend() || GL_SPLIT.load(std::sync::atomic::Ordering::Relaxed)) && !reuse_rich
}

/// Whether slot `i` of `scene`'s set is compiled with its own shader (else it shares its twin).
/// Apple's shader compiler service aborts in its backend on the enhanced shader's plain
/// cut-out variant (M4 Pro, macOS 27: MCObjectStreamer::emitInstruction, XPC interrupted),
/// and the renderer fell back to 1x MSAA without snowfall: there the cut-outs keep the full one,
/// and the other plain slots without the road dirt share the plain one with it (it aborts on
/// them too since the bodies' drops moved behind `DIRT`).
pub(crate) fn own_shader(i: usize, plain: bool, scene: &str) -> bool {
    (SceneBase::compiled_at(i, plain)
        || (plain && scene.starts_with("fs_enhanced") && dry_glass_slot(i as u8))
        || (plain
            && film_slots()
            && dry_glass_slot(i as u8)
            && pipe_kind(i as u8) != PIPE_TERRAIN_PAINT))
        && !(cfg!(target_vendor = "apple")
            && scene.starts_with("fs_enhanced")
            && i & PIPE_PLAIN as usize != 0
            && (pipe_kind(i as u8) == PIPE_ALPHA_TEST || i & PIPE_DIRT as usize == 0))
}

/// The rain films' set (`film`) takes the shader with only the film's code
/// (`FILM`); a film is never plain (`MaterialUniform::is_rich`), so it has no plain slots.
pub(crate) fn take_scene(
    made: &mut impl Iterator<Item = Made>,
    film: bool,
    scene: &str,
) -> Vec<wgpu::RenderPipeline> {
    let plain = plain_variants() && !film;
    let own: Vec<Made> = (0..SceneBase::PIPELINES)
        .map(|i| own_shader(i, plain, scene).then(|| one(made)))
        .collect();
    (0..SceneBase::PIPELINES)
        .map(|i| {
            own[i]
                .clone()
                .or_else(|| own[i | PIPE_DIRT as usize].clone())
                .unwrap_or_else(|| own[SceneBase::twin_of(i)].clone().expect("a twin"))
        })
        .collect()
}

/// The dry shading of a set: the one it asks for, else the scene's own, which the studio sets.
fn dry_look(
    scene: Option<super::dry::Look>,
    set: Option<super::dry::Look>,
    film: bool,
) -> Option<super::dry::Look> {
    set.or(scene).filter(|_| !film)
}

#[test]
fn the_studio_keeps_its_dry_shading() {
    use super::dry::Look;
    assert_eq!(
        dry_look(Some(Look::Classic), None, false),
        Some(Look::Classic)
    );
    assert_eq!(
        dry_look(None, Some(Look::Enhanced), false),
        Some(Look::Enhanced)
    );
    assert_eq!(dry_look(None, None, false), None);
    assert_eq!(dry_look(None, Some(Look::Enhanced), true), None);
}

/// The slots the studio compiles (`RenderOptions::studio`), as on GL one shader for all the
/// variants of a slot. It has no terrain.
fn studio_slot(i: usize) -> bool {
    SceneBase::compiled_at(i, false) && pipe_kind(i as u8) != PIPE_TERRAIN_PAINT
}

fn take_studio(made: &mut impl Iterator<Item = Made>) -> Vec<wgpu::RenderPipeline> {
    let own: Vec<Made> = (0..SceneBase::PIPELINES)
        .map(|i| studio_slot(i).then(|| one(made)))
        .collect();
    let paint = usize::from(PIPE_TERRAIN_PAINT - PIPE_BLEND_NO_WRITE) * 16;
    (0..SceneBase::PIPELINES)
        .map(SceneBase::twin_of)
        .map(|i| own[i].clone().or_else(|| own[i - paint].clone()))
        .map(|p| p.expect("a twin"))
        .collect()
}

fn take(made: &mut impl Iterator<Item = Made>, scene: &str, studio: bool) -> PassPipelines {
    let pipelines = if studio {
        take_studio(made)
    } else {
        take_scene(made, false, scene)
    };
    PassPipelines {
        rain_pipelines: if studio {
            pipelines.clone()
        } else {
            take_scene(made, true, scene)
        },
        pipelines,
        corona_pipeline: one(made),
        smoke_pipeline: one(made),
        snow_pipeline: made.next().flatten(),
        rain_fall_pipeline: made.next().flatten(),
        sky_pipeline: one(made),
        sun_probe: match (made.next().flatten(), made.next().flatten()) {
            (Some(seen), Some(all)) => Some([seen, all]),
            _ => None,
        },
        prefill: None,
        weather: Default::default(),
        unlit: Vec::new(),
        dashboard: Vec::new(),
        rain_free: false,
    }
}

/// One pipeline of a way of drawing.
#[derive(Clone, Copy)]
enum Want {
    Scene {
        slot: usize,
        film: bool,
    },
    Corona,
    Smoke,
    Snow,
    Rain,
    Sky,
    /// The sun's sight for its glow (lighting/sun_glow.rs).
    Sun {
        all: bool,
    },
}

impl Want {
    /// What a driver may refuse: the picture is drawn without it.
    fn optional(self) -> Option<&'static str> {
        match self {
            Want::Snow => Some("the snowfall"),
            Want::Rain => Some("the rainfall"),
            Want::Sun { .. } => Some("the sun's sight"),
            _ => None,
        }
    }
}

impl PassKit<'_> {
    fn pass<'s>(
        &'s self,
        f: wgpu::TextureFormat,
        fs: PassShaders,
        surfaces: bool,
        jobs: &mut Vec<Job<'s, Made>>,
    ) {
        let studio = self.studio;
        let mut wants = Vec::new();
        if studio {
            wants.extend(
                (0..SceneBase::PIPELINES)
                    .filter(|&i| studio_slot(i))
                    .map(|slot| (Want::Scene { slot, film: false }, true)),
            );
        }
        // (the second set draws the rain films, `encode_rain_film`)
        for film in [false, true].into_iter().filter(|_| !studio) {
            let plain = plain_variants() && !film;
            wants.extend(
                (0..SceneBase::PIPELINES)
                    .filter(|&i| own_shader(i, plain, fs.scene))
                    .map(|slot| (Want::Scene { slot, film }, true)),
            );
        }
        // (the sun's sight for its glow: in the classic pictures only)
        let sun = fs.sky == "fs_main";
        wants.extend([
            (Want::Corona, true),
            (Want::Smoke, true),
            (Want::Snow, !studio && snowfall_pipeline()),
            (Want::Rain, !studio && rainfall_pipeline()),
            (Want::Sky, true),
            (Want::Sun { all: false }, sun),
            (Want::Sun { all: true }, sun),
        ]);
        for (want, there) in wants {
            jobs.push(Box::new(move || {
                if !there {
                    return None;
                }
                match want.optional() {
                    Some(what) => {
                        optional_pipeline(self.device, what, || self.make(f, fs, surfaces, want))
                    }
                    None => Some(self.make(f, fs, surfaces, want)),
                }
            }));
        }
    }

    fn make(
        &self,
        f: wgpu::TextureFormat,
        fs: PassShaders,
        surfaces: bool,
        want: Want,
    ) -> wgpu::RenderPipeline {
        let (device, msaa) = (self.device, self.msaa);
        match want {
            Want::Scene { slot, film } => {
                let samples = if film { 1 } else { msaa };
                let film = film && plain_variants();
                let mut scene = self.scene.clone();
                scene.dry = dry_look(scene.dry, fs.dry, film);
                scene.pipeline_at_for(device, f, fs.scene, samples, slot, surfaces, film)
            }
            Want::Corona => {
                self.coronas
                    .pipeline_for(device, f, fs.corona, fs.corona_blend, msaa, surfaces)
            }
            Want::Smoke => {
                self.coronas
                    .pipeline_for(device, f, fs.smoke, ALPHA_BLEND, msaa, surfaces)
            }
            Want::Snow => self.snow.pipeline_for(device, f, fs.snow, msaa, surfaces),
            Want::Rain => self.rain.pipeline_for(device, f, fs.rain, msaa, surfaces),
            Want::Sky => self.sky.pipeline_for(device, f, fs.sky, msaa, surfaces),
            Want::Sun { all } => self.sky.sun_probe_for(device, f, msaa, surfaces, all),
        }
    }

    fn build_eye(&self) -> PassPipelines {
        let mut jobs = Vec::new();
        self.pass(
            HDR_FORMAT,
            PassShaders {
                scene: "fs_enhanced_color",
                corona: "fs_enhanced",
                corona_blend: ADDITIVE,
                smoke: "fs_smoke_enhanced",
                snow: "fs_snow_enhanced",
                rain: "fs_rain_enhanced",
                sky: "fs_enhanced",
                dry: None,
            },
            false,
            &mut jobs,
        );
        take(
            &mut compile_all(self.device, jobs).into_iter(),
            "fs_enhanced_color",
            self.studio,
        )
    }

    fn build_reflections(
        &self,
        compile: impl for<'j> FnOnce(&wgpu::Device, Vec<Job<'j, Made>>) -> Vec<Made>,
    ) -> PassPipelines {
        let scene = "fs_vanilla_reflections";
        let mut jobs = Vec::new();
        self.pass(
            HDR_FORMAT,
            PassShaders {
                scene,
                corona: "fs_main",
                corona_blend: SCREEN,
                smoke: "fs_smoke",
                snow: "fs_snow",
                rain: "fs_rain",
                sky: self.plain_sky,
                dry: None,
            },
            rt_gbuf(),
            &mut jobs,
        );
        let pass = take(
            &mut compile(self.device, jobs).into_iter(),
            scene,
            self.studio,
        );
        PassPipelines {
            prefill: super::scene::plain_prefill()
                .then(|| super::scene::prefill(self.device, self.scene, self.msaa, HDR_FORMAT)),
            ..pass
        }
    }

    pub(crate) fn build(
        &self,
        format: wgpu::TextureFormat,
        hdr_format: wgpu::TextureFormat,
        options: &RenderOptions,
    ) -> Passes {
        let leave_out_enhanced = leave_out_enhanced(options, "");
        let enhanced = !leave_out_enhanced;
        let whole = enhanced && !only_the_sky(options);
        let dry_shading = super::dry::DryShading::new(self.scene, self.msaa, format, options);
        let starts_dry = whole && options.starts_dry && options.in_window && dry_shading.is_some();
        let mut jobs: Vec<Job<Made>> = Vec::new();
        // (the Enhanced studio has no mirror, the only plain picture there)
        let plain = !(self.studio && whole);
        if plain {
            self.pass(
                format,
                PassShaders {
                    scene: "fs_main",
                    corona: "fs_main",
                    corona_blend: SCREEN,
                    smoke: "fs_smoke",
                    snow: "fs_snow",
                    rain: "fs_rain",
                    sky: self.plain_sky,
                    dry: None,
                },
                rt_gbuf(),
                &mut jobs,
            );
        }
        if enhanced {
            jobs.push(Box::new(move || {
                Some(
                    self.sky
                        .pipeline(self.device, format, "fs_enhanced_mirror", self.msaa),
                )
            }));
        }
        if whole {
            self.pass(
                hdr_format,
                PassShaders {
                    scene: "fs_enhanced",
                    corona: "fs_enhanced",
                    corona_blend: ADDITIVE,
                    smoke: "fs_smoke_enhanced",
                    snow: "fs_snow_enhanced",
                    rain: "fs_rain_enhanced",
                    sky: "fs_enhanced",
                    dry: starts_dry.then_some(super::dry::Look::Enhanced),
                },
                rt_gbuf(),
                &mut jobs,
            );
        }
        let mut made = compile_all(self.device, jobs).into_iter();
        let pass = plain.then(|| take(&mut made, "fs_main", self.studio));
        let sky_mirror_pipeline = enhanced.then(|| one(&mut made));
        let mut hdr_pass = whole.then(|| take(&mut made, "fs_enhanced", self.studio));
        if let (true, Some(dry), Some(d)) = (starts_dry, &mut hdr_pass, &dry_shading) {
            dry.weather = super::dry::Weather::Dry;
            d.starts_with(dry);
        }
        let pass = pass
            .or_else(|| hdr_pass.clone())
            .expect("a picture's pipelines");
        let hdr_eye_pass = None;
        let reflection_pass =
            reflections_wanted(options).then(|| ReflectionPass::new(self, options.in_window));
        Passes {
            pass,
            hdr_pass,
            hdr_eye_pass,
            eye_pipeline_kit: (whole && options.ray_tracing).then(|| OwnedPassKit::new(self)),
            dry_shading,
            sky_mirror_pipeline,
            reflection_pass,
        }
    }
}

/// Cheap clones of existing resource handles; no pipeline compilation at desktop start.
#[derive(Clone)]
pub(crate) struct OwnedPassKit {
    scene: SceneBase,
    coronas: Coronas,
    snow: Precip,
    rain: Precip,
    sky: SkyPipelineBase,
    msaa: u32,
    plain_sky: &'static str,
    studio: bool,
}

impl OwnedPassKit {
    pub(crate) fn new(kit: &PassKit<'_>) -> Self {
        Self {
            scene: kit.scene.clone(),
            coronas: kit.coronas.clone(),
            snow: kit.snow.clone(),
            rain: kit.rain.clone(),
            sky: kit.sky.clone(),
            msaa: kit.msaa,
            plain_sky: kit.plain_sky,
            studio: kit.studio,
        }
    }

    fn on<'a>(&'a self, device: &'a wgpu::Device) -> PassKit<'a> {
        PassKit {
            device,
            scene: &self.scene,
            coronas: &self.coronas,
            snow: &self.snow,
            rain: &self.rain,
            sky: &self.sky,
            msaa: self.msaa,
            plain_sky: self.plain_sky,
            studio: self.studio,
        }
    }

    pub(crate) fn build_eyes(
        self,
        device: &wgpu::Device,
    ) -> (PassPipelines, [wgpu::RenderPipeline; 6]) {
        let pass = self.on(device).build_eye();
        let prefill = super::scene::eye_prepass(device, &self.scene, self.msaa);
        (pass, prefill)
    }
}

/// The classic picture with the puddles' reflections. In a window it is made on a thread once
/// a classic picture is drawn: Enhanced never needs it, and compiling it held up the first
/// start by five seconds.
pub(crate) struct ReflectionPass {
    kit: OwnedPassKit,
    set: super::dry::Set,
}

impl ReflectionPass {
    fn new(kit: &PassKit<'_>, later: bool) -> Self {
        let set = super::dry::Set::default();
        if !later {
            let _ = set.made.set(kit.build_reflections(compile_all));
        }
        Self {
            kit: OwnedPassKit::new(kit),
            set,
        }
    }

    pub(crate) fn get(&self, device: &wgpu::Device) -> Option<&PassPipelines> {
        self.set.made.get().or_else(|| {
            self.set.get(|| {
                let (kit, device) = (self.kit.clone(), device.clone());
                move || {
                    // (the helpers' errors come back in `caught`, this thread's in `made`)
                    let (made, caught) = catching(|| {
                        crate::gpu::optional_pipeline(&device, "the puddles' reflections", || {
                            kit.on(&device).build_reflections(compile_later)
                        })
                    });
                    if let Some(e) = caught.first() {
                        log::warn!("renderer: the puddles' reflections left out: {e}");
                    }
                    made.filter(|_| caught.is_empty())
                }
            })
        })
    }

    #[cfg(test)]
    pub(crate) fn made_mut(&mut self) -> &mut PassPipelines {
        let made = std::sync::Arc::get_mut(&mut self.set.made).expect("no thread holds it");
        made.get_mut().expect("made without a window")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plain_picture_takes_the_enhanced_sky_only_where_it_is_made() {
        let of = |enhanced_sky, no_enhanced| {
            plain_sky(&RenderOptions {
                enhanced_sky,
                no_enhanced,
                ..Default::default()
            })
        };
        assert_eq!(of(false, false), "fs_main");
        assert_eq!(of(true, true), "fs_main");
        if !sixteen_texture_units() {
            assert_eq!(of(true, false), "fs_enhanced_plain");
        }
    }

    /// What `parallel::one_of_each_first` relies on.
    #[test]
    fn the_compiled_slots_come_in_fours_of_one_shader_code() {
        for scene in ["fs_main", "fs_enhanced", "fs_vanilla_reflections"] {
            for plain in [false, true] {
                for i in 0..SceneBase::PIPELINES {
                    let first = i & !3;
                    assert_eq!(own_shader(i, plain, scene), own_shader(first, plain, scene));
                    assert_eq!(pipe_kind(i as u8), pipe_kind(first as u8));
                    assert_eq!(dry_glass_slot(i as u8), dry_glass_slot(first as u8));
                }
            }
        }
    }

    #[test]
    fn only_apples_enhanced_plain_slots_share_a_compiled_one() {
        let cut_out = (PIPE_ALPHA_TEST * 16 + PIPE_PLAIN) as usize;
        assert_eq!(
            own_shader(cut_out, true, "fs_enhanced"),
            !cfg!(target_vendor = "apple")
        );
        assert!(own_shader(cut_out, true, "fs_main"));
        assert_eq!(
            own_shader(PIPE_PLAIN as usize, true, "fs_enhanced"),
            !cfg!(target_vendor = "apple")
        );
        assert!(own_shader(
            (PIPE_PLAIN | PIPE_DIRT) as usize,
            true,
            "fs_enhanced"
        ));
        assert!(own_shader(SceneBase::twin_of(cut_out), true, "fs_enhanced"));
    }
}
