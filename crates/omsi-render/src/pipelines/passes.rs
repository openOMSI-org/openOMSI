//! The main pass's pipelines for each of the three ways the scene is drawn: vanilla into
//! the target, enhanced into the high-range picture, and vanilla with reflections.

use super::coronas::{ADDITIVE, ALPHA_BLEND, Coronas, Precip, SCREEN};
use super::parallel::{Job, compile_all};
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
}

/// The fragment entry points (and the coronas' blending) of one way of drawing.
#[derive(Clone, Copy)]
struct PassShaders<'a> {
    scene: &'a str,
    corona: &'a str,
    corona_blend: wgpu::BlendState,
    smoke: &'a str,
    snow: &'a str,
    rain: &'a str,
    sky: &'a str,
}

pub(crate) struct Passes {
    pub pass: PassPipelines,
    pub hdr_pass: Option<PassPipelines>,
    pub hdr_eye_pass: Option<PassPipelines>,
    pub sky_mirror_pipeline: Option<wgpu::RenderPipeline>,
    pub reflection_pass: Option<PassPipelines>,
    pub leave_out_enhanced: bool,
}

/// Decide before making shader modules and cloud/probe resources, not only before the
/// draw pipelines: WGSL validation still processes unused entry points, and the probe's
/// unused pipelines would invoke the native shader compiler.
pub(crate) fn leave_out_enhanced(options: &RenderOptions, adapter_name: &str) -> bool {
    options.preview_only
        || sixteen_texture_units()
        || (options.no_enhanced
            && (cfg!(target_os = "android")
                || adapter_name.to_ascii_lowercase().contains("opengl")
                || gl_backend()))
}

type Made = Option<wgpu::RenderPipeline>;

fn one(made: &mut impl Iterator<Item = Made>) -> wgpu::RenderPipeline {
    made.next().flatten().expect("a pipeline of the main pass")
}

/// GL compiles one pipeline at a time (ANGLE on WARP took 14 min instead of 2): the plain
/// variants would nearly triple its startup, so there every slot takes the full shader.
fn plain_variants(plain: bool) -> bool {
    plain && !gl_backend()
}

fn take_scene(made: &mut impl Iterator<Item = Made>, plain: bool) -> Vec<wgpu::RenderPipeline> {
    let plain = plain_variants(plain);
    let own: Vec<Made> = (0..SceneBase::PIPELINES)
        .map(|i| SceneBase::compiled_at(i, plain).then(|| one(made)))
        .collect();
    (0..SceneBase::PIPELINES)
        .map(|i| {
            own[i]
                .clone()
                .unwrap_or_else(|| own[SceneBase::twin_of(i)].clone().expect("a twin"))
        })
        .collect()
}

fn take(made: &mut impl Iterator<Item = Made>, plain: bool) -> PassPipelines {
    PassPipelines {
        pipelines: take_scene(made, plain),
        rain_pipelines: take_scene(made, plain),
        corona_pipeline: one(made),
        smoke_pipeline: one(made),
        snow_pipeline: made.next().flatten(),
        rain_fall_pipeline: made.next().flatten(),
        sky_pipeline: one(made),
        sun_probe: match (made.next().flatten(), made.next().flatten()) {
            (Some(seen), Some(all)) => Some([seen, all]),
            _ => None,
        },
    }
}

impl PassShaders<'_> {
    fn plain(&self) -> bool {
        matches!(self.scene, "fs_main" | "fs_vanilla_reflections")
    }
}

impl PassKit<'_> {
    fn pass<'s>(
        &'s self,
        f: wgpu::TextureFormat,
        fs: PassShaders<'s>,
        surfaces: bool,
        jobs: &mut Vec<Job<'s, Made>>,
    ) {
        let device = self.device;
        for samples in [self.msaa, 1] {
            for i in (0..SceneBase::PIPELINES)
                .filter(|&i| SceneBase::compiled_at(i, plain_variants(fs.plain())))
            {
                jobs.push(Box::new(move || {
                    Some(
                        self.scene
                            .pipeline_at_for(device, f, fs.scene, samples, i, surfaces),
                    )
                }));
            }
        }
        jobs.push(Box::new(move || {
            Some(self.coronas.pipeline_for(
                device,
                f,
                fs.corona,
                fs.corona_blend,
                self.msaa,
                surfaces,
            ))
        }));
        jobs.push(Box::new(move || {
            Some(
                self.coronas
                    .pipeline_for(device, f, fs.smoke, ALPHA_BLEND, self.msaa, surfaces),
            )
        }));
        jobs.push(Box::new(move || {
            snowfall_pipeline()
                .then(|| {
                    optional_pipeline(device, "the snowfall", || {
                        self.snow
                            .pipeline_for(device, f, fs.snow, self.msaa, surfaces)
                    })
                })
                .flatten()
        }));
        jobs.push(Box::new(move || {
            rainfall_pipeline()
                .then(|| {
                    optional_pipeline(device, "the rainfall", || {
                        self.rain
                            .pipeline_for(device, f, fs.rain, self.msaa, surfaces)
                    })
                })
                .flatten()
        }));
        jobs.push(Box::new(move || {
            Some(
                self.sky
                    .pipeline_for(device, f, fs.sky, self.msaa, surfaces),
            )
        })); // the sun's sight for its glow, in the classic pictures only (lighting/sun_glow.rs)
        for all in [false, true] {
            jobs.push(Box::new(move || {
                (fs.sky == "fs_main")
                    .then(|| {
                        optional_pipeline(device, "the sun's sight", || {
                            self.sky.sun_probe_for(device, f, self.msaa, surfaces, all)
                        })
                    })
                    .flatten()
            }));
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
            },
            false,
            &mut jobs,
        );
        take(&mut compile_all(self.device, jobs).into_iter(), false)
    }

    pub(crate) fn build(
        &self,
        format: wgpu::TextureFormat,
        hdr_format: wgpu::TextureFormat,
        leave_out_enhanced: bool,
    ) -> Passes {
        let enhanced = !leave_out_enhanced;
        let reflections = enhanced && !GL_BACKEND.load(std::sync::atomic::Ordering::Relaxed);
        let mut jobs: Vec<Job<Made>> = Vec::new();
        self.pass(
            format,
            PassShaders {
                scene: "fs_main",
                corona: "fs_main",
                corona_blend: SCREEN,
                smoke: "fs_smoke",
                snow: "fs_snow",
                rain: "fs_rain",
                sky: "fs_main",
            },
            rt_gbuf(),
            &mut jobs,
        );
        if enhanced {
            jobs.push(Box::new(move || {
                Some(
                    self.sky
                        .pipeline(self.device, format, "fs_enhanced_mirror", self.msaa),
                )
            }));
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
                },
                rt_gbuf(),
                &mut jobs,
            );
        }
        if reflections {
            self.pass(
                hdr_format,
                PassShaders {
                    scene: "fs_vanilla_reflections",
                    corona: "fs_main",
                    corona_blend: SCREEN,
                    smoke: "fs_smoke",
                    snow: "fs_snow",
                    rain: "fs_rain",
                    sky: "fs_main",
                },
                rt_gbuf(),
                &mut jobs,
            );
        }
        let mut made = compile_all(self.device, jobs).into_iter();
        let pass = take(&mut made, true);
        let sky_mirror_pipeline = enhanced.then(|| one(&mut made));
        let hdr_pass = enhanced.then(|| take(&mut made, false));
        let hdr_eye_pass = None;
        let reflection_pass = reflections.then(|| take(&mut made, true));
        Passes {
            pass,
            hdr_pass,
            hdr_eye_pass,
            sky_mirror_pipeline,
            reflection_pass,
            leave_out_enhanced,
        }
    }
}

/// Cheap clones of existing resource handles; no pipeline compilation at desktop start.
pub(crate) struct EyePipelineKit {
    scene: SceneBase,
    coronas: Coronas,
    snow: Precip,
    rain: Precip,
    sky: SkyPipelineBase,
    msaa: u32,
}

impl EyePipelineKit {
    pub(crate) fn new(kit: &PassKit<'_>) -> Self {
        Self {
            scene: kit.scene.clone(),
            coronas: kit.coronas.clone(),
            snow: kit.snow.clone(),
            rain: kit.rain.clone(),
            sky: kit.sky.clone(),
            msaa: kit.msaa,
        }
    }

    pub(crate) fn build(self, device: &wgpu::Device) -> (PassPipelines, [wgpu::RenderPipeline; 6]) {
        let pass = PassKit {
            device,
            scene: &self.scene,
            coronas: &self.coronas,
            snow: &self.snow,
            rain: &self.rain,
            sky: &self.sky,
            msaa: self.msaa,
        }
        .build_eye();
        let prefill = super::scene::eye_prepass(device, &self.scene, self.msaa);
        (pass, prefill)
    }
}
