//! The sun's (and the street lamps') shadow maps and the pipelines drawing into them.

use super::common::*;
use super::scene::SceneBase;
use crate::*;

pub(crate) struct Shadows {
    pub size: u32,
    /// The sun's shadow map array as the shaders read it (`t_shadow`): layer 0 the near
    /// cascade, 1 the close one, `MOVING_LAYER` the near cascade's moving casters,
    /// `LAMP_LAYER` the lamps' tiles (when there are any).
    pub view: wgpu::TextureView,
    /// Its layers one by one, as the passes draw into them.
    pub layers: Vec<wgpu::TextureView>,
    pub view_far: wgpu::TextureView,
    /// Where the lamps' tiles lie in their layer.
    pub lamp_atlas: LampAtlas,
    pub sampler: wgpu::Sampler,
    pub clear_pipeline: wgpu::RenderPipeline,
    pub pipelines: Vec<wgpu::RenderPipeline>,
}

/// The next size tried when the graphics card has no memory left for shadow maps of `size`
/// texels: half of it, down to 512 - None for the last size tried.
fn smaller_shadow_size(size: u32) -> Option<u32> {
    (size > 512).then_some(size / 2)
}

/// `lamps`: the picture is an Enhanced one, which looks the lamps' shadows up (the plain ones
/// have no tiles under the far map, nor pipelines to draw them).
pub(crate) fn build(
    device: &wgpu::Device,
    scene: &SceneBase,
    shadow_size: u32,
    lamps: bool,
    cube: bool,
) -> Shadows {
    let depth_map = |label: &str, side: u32, layers: u32| {
        device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    };
    let mut size = shadow_size;
    let (lamp_atlas, shadow_tex, shadow_tex_far) = loop {
        // (the lamps' tiles are left out where their pipelines are: see `basic_pipelines`)
        let lamp_atlas = LampAtlas::new(size, lamps && !basic_pipelines(), cube);
        // (the smallest size is made outside the scope: a card with no room even for it fails
        // the renderer's build in the caller's scope - see `build_with_fallbacks` - instead of
        // drawing every frame with invalid shadow maps)
        let smaller = smaller_shadow_size(size);
        let scope = smaller.map(|_| device.push_error_scope(wgpu::ErrorFilter::OutOfMemory));
        // The near cascade, the close one and the lamps' tiles, each a layer of its own: a
        // render pass loads and stores its whole attachment (on a tiled GPU the viewport does
        // not narrow that), and as one atlas texture the near cascade and the lamps' tiles
        // went through memory every frame for the close cascade's sake (128 MB each way at
        // the 4096 setting), and the whole far map for every redrawn lamp tile.
        let near = depth_map("shadow map", size, lamp_atlas.layers());
        let far = depth_map("shadow map far", size, 1);
        match (scope.map(|scope| pollster::block_on(scope.pop())), smaller) {
            (Some(Some(_)), Some(smaller)) => {
                log::warn!(
                    "renderer: no graphics memory left for a shadow map of {size} texels: trying {smaller}"
                );
                size = smaller;
            }
            _ => break (lamp_atlas, near, far),
        }
    };
    if lamp_atlas.rows == 0 && lamps && !basic_pipelines() {
        log::warn!(
            "renderer: no room for the lamps' shadow tiles in a shadow map of {size} texels: the lamps cast no shadows"
        );
    }
    let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor {
        label: Some("shadow map layers"),
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let layers = (0..lamp_atlas.layers())
        .map(|layer| {
            shadow_tex.create_view(&wgpu::TextureViewDescriptor {
                label: Some("shadow map layer"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        })
        .collect();
    let shadow_view_far = shadow_tex_far.create_view(&Default::default());
    let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        compare: Some(wgpu::CompareFunction::LessEqual),
        ..Default::default()
    });
    let shadow_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("shadow"),
        bind_group_layouts: &[Some(&scene.shadow_layout), Some(&scene.material_layout)],
        immediate_size: 0,
    });
    let make_shadow = |kind: u8, cascade: u8| {
        compile_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("shadow"),
                layout: Some(&shadow_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &scene.shader,
                    entry_point: Some(match cascade {
                        0 => "vs_shadow",
                        1 => "vs_shadow_far",
                        2 => "vs_shadow_close",
                        _ => "vs_shadow_lamp",
                    }),
                    buffers: &[scene.vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    front_face: wgpu::FrontFace::Cw,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    // The sun's cascades take a small slope bias only: their lookup has a
                    // receiver plane, a normal offset and a bias in metres against acne
                    // (`shaders/scene/05_sun_shadow.wgsl`), and the 3.0 of before pushed a
                    // caster's level faces back by 3 texels x cot(the sun's height) on top of
                    // that - at a 30 degree sun 0.7 m in the near cascade and 3.5 m in the far
                    // one, so shadows started off the foot of walls and wheels and a car's roof
                    // cast none in the far cascade. The lamps' tiles (perspective, looked up
                    // without a receiver plane) keep theirs.
                    bias: wgpu::DepthBiasState {
                        constant: 4,
                        slope_scale: if cascade < 3 { 1.0 } else { 3.0 },
                        clamp: 0.0,
                    },
                }),
                multisample: Default::default(),
                fragment: (kind == PIPE_ALPHA_TEST).then(|| wgpu::FragmentState {
                    module: &scene.shader,
                    entry_point: Some("fs_shadow_test"),
                    targets: &[],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: crate::pipeline_cache::get(device).as_ref(),
            },
        )
    };
    let shadow_clear_pipeline = clear_pipeline(device);
    let mut shadow_pipelines = vec![
        make_shadow(PIPE_OPAQUE, 0),
        make_shadow(PIPE_ALPHA_TEST, 0),
        make_shadow(PIPE_OPAQUE, 1),
        make_shadow(PIPE_ALPHA_TEST, 1),
        make_shadow(PIPE_OPAQUE, 2),
        make_shadow(PIPE_ALPHA_TEST, 2),
    ];
    if lamp_atlas.rows > 0 {
        // (the lamps' tiles, 6 + kind: one vertex shader draws every tile, reading its matrix
        // by the tile named in the draw list's entries; only where there are tiles)
        log::info!("renderer: compiling the lamps' shadow shaders");
        // (left out alone where the driver fails on them: the lamps then cast no shadows,
        // `shadow_pipelines.len() > 6`)
        let tile_pipelines = optional_pipeline(device, "the lamps' shadows", || {
            vec![make_shadow(PIPE_OPAQUE, 3), make_shadow(PIPE_ALPHA_TEST, 3)]
        });
        shadow_pipelines.extend(tile_pipelines.into_iter().flatten());
    }
    Shadows {
        size,
        view: shadow_view,
        layers,
        view_far: shadow_view_far,
        lamp_atlas,
        sampler: shadow_sampler,
        clear_pipeline: shadow_clear_pipeline,
        pipelines: shadow_pipelines,
    }
}

fn clear_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    log::info!("renderer: compiling the shadow clear shader");
    let module = compile_shader(
        device,
        wgpu::ShaderModuleDescriptor {
            label: Some("shadow clear"),
            source: wgpu::ShaderSource::Wgsl(
                "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
                        let x = f32(i32(i & 1u) * 4 - 1);
                        let y = f32(i32(i >> 1u) * 4 - 1);
                        return vec4<f32>(x, y, 1.0, 1.0);
                    }"
                .into(),
            ),
        },
    );
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("shadow clear"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    compile_pipeline(
        device,
        &wgpu::RenderPipelineDescriptor {
            label: Some("shadow clear"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: crate::pipeline_cache::get(device).as_ref(),
        },
    )
}

#[cfg(test)]
mod fallback_tests {
    use super::smaller_shadow_size;

    #[test]
    fn shadow_maps_halve_down_to_512_then_stop() {
        let mut tried = vec![4096];
        while let Some(next) = smaller_shadow_size(*tried.last().unwrap()) {
            tried.push(next);
        }
        assert_eq!(tried, [4096, 2048, 1024, 512]);
        // (the last size has no fallback, so it is made outside the out-of-memory scope and a
        // failure there reaches the renderer's build instead of leaving invalid textures)
        assert_eq!(smaller_shadow_size(512), None);
        assert_eq!(smaller_shadow_size(256), None);
        assert_eq!(smaller_shadow_size(768), Some(384));
    }
}
