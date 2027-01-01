//! The pipelines made beside the scene's (`passes`), one by one.

use super::passes::{PassKit, leave_out_enhanced, only_the_sky, reflections_wanted};
use super::{defaults, enhanced, mip, overlays, post, scene, sky, ssao, temporal, upscale};
use crate::*;

pub(crate) struct Others {
    pub overlays: overlays::Overlays,
    pub ssao: ssao::Ssao,
    pub fog_lamps: Option<ssao::FogLamps>,
    pub prepass: scene::Prepass,
    pub temporal_pipes: Option<TemporalPipelines>,
    pub ground_pipelines: Option<[wgpu::RenderPipeline; 8]>,
    pub mip: mip::Mip,
    pub post: post::Post,
    pub enhanced: enhanced::Enhanced,
    pub dashboard: Vec<wgpu::RenderPipeline>,
    pub overlay_pipeline_1x: wgpu::RenderPipeline,
    pub xr_ui_pipeline: wgpu::RenderPipeline,
    pub upscale: upscale::Upscale,
    pub puddles: Option<puddles::Pipelines>,
}

pub(crate) fn build(
    kit: &PassKit<'_>,
    queue: &wgpu::Queue,
    sky: &sky::SkyBase,
    defaults: &defaults::Defaults,
    options: &RenderOptions,
    format: wgpu::TextureFormat,
    hdr_format: wgpu::TextureFormat,
) -> Others {
    let (device, scene, msaa) = (kit.device, kit.scene, kit.msaa);
    let enhanced_on = !leave_out_enhanced(options, "");
    let no_picture = !enhanced_on || only_the_sky(options);
    let picture = if no_picture { format } else { hdr_format };
    let gl = gl_backend();
    let overlays = overlays::Overlays::new(device, format, msaa);
    let ssao = ssao::ssao(device, !gl && options.ssao, enhanced_on);
    let fog_lamps = ssao::fog_lamps(device, scene, hdr_format, gl || no_picture);
    let prepass = scene::prepass(device, scene, msaa, enhanced_on, picture);
    // (the prepass with motion vectors: only when temporal upscaling is asked for)
    let temporal_pipes = temporal::build(device, scene, options.temporal.map(|t| t.upscaler));
    let ground_pipelines = (!gl && enhanced_on && !sixteen_texture_units())
        .then(|| std::array::from_fn(|i| scene.ground_pipeline_at(device, i)));
    let mip = mip::build(device);
    let post = post::build(
        device,
        format,
        hdr_format,
        &defaults.white_texture,
        enhanced_on,
    );
    let enhanced = enhanced::build(
        device,
        queue,
        hdr_format,
        &defaults.camera_buf,
        sky,
        enhanced_on,
    );
    let dashboard = scene.dashboard_pipelines(device, format, true);
    let (overlay_pipeline_1x, xr_ui_pipeline) = overlays.single_sampled(device, format);
    let upscale = upscale::build(
        device,
        format,
        options.fsr1 || crate::fsr1_enabled(),
        options.light,
    );
    // GLES cannot reliably read the depth buffer (the same limitation as SSAO).
    let puddles = puddle_pipelines(device, scene, options, enhanced_on);
    Others {
        overlays,
        ssao,
        fog_lamps,
        prepass,
        temporal_pipes,
        ground_pipelines,
        mip,
        post,
        enhanced,
        dashboard,
        overlay_pipeline_1x,
        xr_ui_pipeline,
        upscale,
        puddles,
    }
}

fn puddle_pipelines(
    device: &wgpu::Device,
    scene: &scene::SceneBase,
    options: &RenderOptions,
    enhanced: bool,
) -> Option<puddles::Pipelines> {
    reflections_wanted(options).then(|| {
        puddles::Pipelines::new(
            device,
            &scene.shader,
            &scene.camera_layout,
            &scene.material_layout,
            enhanced,
        )
    })
}
