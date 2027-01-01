//! The scene shader, its bind group layouts and the main pass's mesh pipelines; the depth
//! prepass drawn with the same vertex shader.

use super::common::*;
use crate::*;

/// The scene shader and what every pipeline drawing meshes with it shares.
#[derive(Clone)]
pub(crate) struct SceneBase {
    pub shader: wgpu::ShaderModule,
    pub shadow_layout: wgpu::BindGroupLayout,
    pub camera_layout: wgpu::BindGroupLayout,
    pub lm_atlas: wgpu::Texture,
    pub lm_uniform: wgpu::Buffer,
    pub snow_track: wgpu::Buffer,
    pub snow_track_uniform: wgpu::Buffer,
    pub material_layout: wgpu::BindGroupLayout,
    pub corona_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    pub vertex_layout: wgpu::VertexBufferLayout<'static>,
    bias: i32,
    /// The mip bias a road surface samples its texture with, from the player's anisotropic
    /// setting (`road_mip_bias`).
    road_mip_bias: f64,
    light: bool,
    debug_enhanced: bool,
    /// Night frame without sun irradiance or moon shadows (`DAYLIGHT` off).
    pub(crate) night: bool,
    ao: bool,
    /// The shading without the weather's code (`DRY`, see `dry.rs`).
    pub(crate) dry: Option<super::dry::Look>,
    /// The shading of a rainy frame without snow (`SNOW` off).
    pub(crate) rain: Option<super::dry::Look>,
    /// The shading of a snowy frame without rain (`WET` off).
    pub(crate) snow: Option<super::dry::Look>,
    /// The shading of simple draws (`SIMPLE`, `unlit_draw`).
    pub(crate) simple: bool,
    pub(crate) trees: &'static [(&'static str, f64)],
}

/// The mip bias a road surface samples its texture with, from the player's anisotropic
/// setting: 0 at 16x, one level sharper for each halving, held at two levels (4x). Thin lane
/// paint in a road's texture is what a low setting mips into the asphalt first (see
/// `road_mip_bias` in `shaders/scene/02_bindings.wgsl`); the sharper level stands in for the
/// anisotropic taps the hardware would take at 16x. 16x itself is left alone.
pub(crate) fn road_mip_bias(anisotropy: u16) -> f64 {
    let missing = 16.0f64 / f64::from(anisotropy.clamp(1, 16));
    -(missing.log2().min(2.0))
}

/// The ground albedo picture's format (see `fs_ground`): sRGB, so that the layers blend as light.
pub(crate) const GROUND_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];

/// GL's program key includes the override map's iteration order. Defaults need no
/// entry at all: fewer entries avoid recompiling equivalent ANGLE programs.
fn compact_gl_constants(constants: &mut Vec<(&str, f64)>) {
    constants.retain(|(name, value)| match *name {
        "ALPHA_TEST" => *value != 1.0,
        "ALPHA_TO_COVERAGE" | "TERRAIN_PAINT" => *value != 0.0,
        _ => true,
    });
}

/// The enhanced lamp and sky terms without their per-pixel early-outs, for A/B runs
/// (`OMSI_SCENE_BRANCH_MODE=conservative`). The image is the same: what an early-out skipped
/// now adds zero. It does more work wherever a branch was taken (a light grid cell without
/// lamps, a lamp lighting nothing, night, thin foliage), so it is never chosen by itself.
/// Returns the source and how many of its patterns were found.
fn conservative_scene_branches(source: String) -> (String, usize) {
    // (a Windows checkout gives the WGSL files CRLF line ends; the patterns are LF)
    let mut source = source.replace("\r\n", "\n");
    let mut applied = 0;
    let patterns = [
        (
            r#"    if (grid[base] == 0xffffffffu) {
        return sum;
    }
    let seen ="#,
            r#"    let seen ="#,
        ),
        (
            r#"        if (!direct_needed && !ground_needed) {
            continue;
        }
        let l_color = lights[li].color;"#,
            r#"        let l_color = lights[li].color;"#,
        ),
        (
            r#"        if (ground_needed) {
            ground_e = ground_e + irr * ld.z;
        }"#,
            r#"        ground_e = ground_e + select(vec3<f32>(0.0), irr * ld.z, ground_needed);"#,
        ),
        (
            r#"            if (visibility == 0.0) {
                continue;
            }
            irr = irr * visibility;"#,
            r#"            irr = irr * visibility;"#,
        ),
        (
            r#"    var cloud = 1.0;
    if (enh.lights.w > 0.0 && ((max(enh.sun.r, enh.sun.g) > 1e-5 && (nl > 0.0 || thin)) || beam < 0.999)) {
        cloud = cloud_shadow_ratio(in.world);
    }"#,
            r#"    let cloud = select(1.0, cloud_shadow_ratio(in.world), enh.lights.w > 0.0 && ((max(enh.sun.r, enh.sun.g) > 1e-5 && (nl > 0.0 || thin)) || beam < 0.999));"#,
        ),
        (
            r#"        var env = vec3<f32>(0.0);
        if (refl_rough >= 0.88 && metal < 0.05) {
            env = sh_irradiance(r) / PI;
        } else {
            env = textureSampleLevel(t_probe, s_lin, to_cube(r), lod).rgb * enh.fog_color.w;
        }"#,
            r#"        var env = select(textureSampleLevel(t_probe, s_lin, to_cube(r), lod).rgb * enh.fog_color.w, sh_irradiance(r) / PI, refl_rough >= 0.88 && metal < 0.05);"#,
        ),
    ];
    for (from, to) in patterns {
        if source.contains(from) {
            source = source.replace(from, to);
            applied += 1;
        }
    }
    (source, applied)
}

const CONSERVATIVE_PATTERNS: usize = 6;

/// Do the pipelines carry the trees' detail? OpenGL's leave it out (`without_tree_fade`).
pub(crate) fn details_trees(options: &RenderOptions) -> bool {
    options.detailed_trees && !GL_BACKEND.load(std::sync::atomic::Ordering::Relaxed)
}

/// The scene shader as this backend takes it. `wide`: room for the classic varyings unpacked.
fn scene_source(adapter_name: &str, wide: bool) -> String {
    // DX12 expands the shared vertex helper while retaining the packed interface.
    if adapter_name.ends_with(" (Dx12)") {
        log::info!("renderer: DX12 direct optimized scene vertex path");
        scene_shader_dx12(array_path())
    } else if adapter_name.ends_with(" (Vulkan)") && wide {
        // Packing unrelated classic varyings is a suspected Vulkan regression.
        // Restore the previous interface; retain the optimized Enhanced path.
        log::info!("renderer: Vulkan original classic varying interface");
        classic_unpacked_varyings(scene_shader_for(false, array_path()))
    } else {
        scene_shader_source(GL_BACKEND.load(std::sync::atomic::Ordering::Relaxed))
    }
}

impl SceneBase {
    /// `omit_enhanced`: the camera group without the enhanced path's textures (see
    /// `camera_layout_entries`).
    pub(crate) fn new(
        device: &wgpu::Device,
        omit_enhanced: bool,
        adapter_name: &str,
        options: &RenderOptions,
    ) -> SceneBase {
        log::info!("renderer: compiling the scene shaders");
        let wide = device.limits().max_inter_stage_shader_variables >= 10;
        let source = scene_source(adapter_name, wide);
        // No architecture picks the conservative form by itself: it has not been measured
        // faster anywhere, and it does more work in the common case.
        let conservative = matches!(
            omsi_cfg::flags::OMSI_SCENE_BRANCH_MODE.var(),
            Some("conservative")
        ) && !crate::gl_backend();
        let source = if conservative {
            let (source, applied) = conservative_scene_branches(source);
            if applied == CONSERVATIVE_PATTERNS {
                log::info!(
                    "renderer: conservative enhanced scene branches (OMSI_SCENE_BRANCH_MODE)"
                );
            } else {
                log::warn!(
                    "renderer: conservative enhanced scene branches: {applied} of {CONSERVATIVE_PATTERNS} found, the A/B comparison is not clean"
                );
            }
            source
        } else {
            source
        };
        let source = if options.classic_only {
            source.replace(
                "const CLASSIC_PBR_ENABLED: bool = true;",
                "const CLASSIC_PBR_ENABLED: bool = false;",
            )
        } else {
            source
        };
        let dashboard = options.light && !crate::gl_backend();
        let source = if dashboard {
            source
                + &crate::shaders::hot_wgsl(
                    include_str!("../shaders/scene/10_dashboard.wgsl"),
                    "shaders/scene/10_dashboard.wgsl",
                )
        } else {
            source
        };
        let shader = compile_shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("omsi"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            },
        );
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow camera"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                array_layout_entry(1, wgpu::ShaderStages::VERTEX, true),
                array_layout_entry(2, wgpu::ShaderStages::VERTEX, true),
                array_layout_entry(10, wgpu::ShaderStages::VERTEX, false),
            ],
        });
        let mut camera_entries = camera_layout_entries(array_path(), omit_enhanced);
        if dashboard {
            // (its lamps are worked out at the vertices)
            for e in camera_entries
                .iter_mut()
                .filter(|e| matches!(e.binding, 3 | 4))
            {
                e.visibility |= wgpu::ShaderStages::VERTEX;
            }
        }
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera"),
            entries: &camera_entries,
        });
        let lm_atlas = device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("light map atlas"),
            size: wgpu::Extent3d {
                width: LM_ATLAS_TILES * LM_TILE_PX,
                height: LM_ATLAS_TILES * LM_TILE_PX,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let lm_uniform = uniform_buffer(device, "light map atlas place", 16);
        let snow_track = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("snow track field"),
            // (a token until the roads' snow first sends it ruts or tracks: the 16 MB field is
            // made then, see `set_snow_track_rows` - not in a session without snow, nor where
            // the device does not draw it)
            size: SNOW_TRACK_TOKEN,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let snow_track_uniform = uniform_buffer(device, "snow track field place", 32);
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &material_layout_entries(),
        });
        // coronas: camera group + a corona texture group
        let corona_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("corona"),
            entries: &[float_texture_entry(0), sampler_entry(1)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("omsi"),
            bind_group_layouts: &[Some(&camera_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        };
        let bias: i32 = omsi_cfg::flags::OMSI_SURFACE_BIAS.parse().unwrap_or(-24);
        SceneBase {
            shader,
            shadow_layout,
            camera_layout,
            lm_atlas,
            lm_uniform,
            snow_track,
            snow_track_uniform,
            material_layout,
            corona_layout,
            layout,
            vertex_layout,
            bias,
            road_mip_bias: road_mip_bias(options.anisotropy),
            light: options.light,
            debug_enhanced: crate::lighting::debug_view() > 0.5,
            night: false,
            ao: options.ssao,
            dry: options.studio.then_some(if options.classic_only {
                super::dry::Look::Classic
            } else {
                super::dry::Look::Plain
            }),
            rain: None,
            snow: None,
            simple: false,
            trees: if details_trees(options) {
                &[("DETAILED_TREES", 1.0)]
            } else {
                &[]
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pipeline(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        fs: &str,
        blend: Option<wgpu::BlendState>,
        depth_write: bool,
        cull: bool,
        bias: i32,
        alpha_to_coverage: bool,
        terrain_paint: bool,
        pbr: bool,
        dirt: bool,
        samples: u32,
        surfaces: bool,
        film: bool,
        weather_glass: bool,
    ) -> wgpu::RenderPipeline {
        let use_alpha_to_coverage = alpha_to_coverage && samples > 1;
        let opaque = blend.is_none()
            && !alpha_to_coverage
            && fs != "fs_surface_depth"
            && !crate::gl_backend();
        // (the full Enhanced shading keeps the whole code: the later sets are held against it)
        let own_panes = !fs.starts_with("fs_enhanced")
            || self.dry.is_some()
            || self.rain.is_some()
            || self.snow.is_some();
        let mut constants: Vec<(&str, f64)> = [
            ("ALPHA_TEST", if alpha_to_coverage { 1.0 } else { 0.0 }),
            (
                "ALPHA_TO_COVERAGE",
                if use_alpha_to_coverage { 1.0 } else { 0.0 },
            ),
            ("TERRAIN_PAINT", if terrain_paint { 1.0 } else { 0.0 }),
            ("ROAD_MIP_BIAS", self.road_mip_bias),
        ]
        .into_iter()
        // only when off (they default to on): wgpu's GL program cache keys on the constants in
        // HashMap order, so each extra one made ANGLE recompile identical programs (#4580)
        .chain((!pbr).then_some(("RICH", 0.0)))
        .chain((!dirt).then_some(("DIRT", 0.0)))
        .chain(film.then_some(("FILM", 1.0)))
        .chain(opaque.then_some(("OPAQUE_SCENE", 1.0)))
        // (not on GL: its opaque and blended pipelines share one program there, see above)
        .chain(
            (blend.is_none() && !GL_BACKEND.load(std::sync::atomic::Ordering::Relaxed))
                .then_some(("GLASS", 0.0)),
        )
        .chain((!weather_glass).then_some(("WEATHER_GLASS", 0.0)))
        .chain((!weather_glass && own_panes).then_some(("PANE", 1.0)))
        .chain(self.dry.map(|_| ("DRY", 1.0)))
        .chain(self.rain.map(|_| ("SNOW", 0.0)))
        .chain(self.snow.map(|_| ("WET", 0.0)))
        .chain(
            [self.dry, self.rain]
                .contains(&Some(super::dry::Look::Classic))
                .then_some(("CLASSIC", 1.0)),
        )
        .chain(
            [self.dry, self.rain, self.snow]
                .contains(&Some(super::dry::Look::Unlit))
                .then_some(("LAMPS", 0.0)),
        )
        .chain(
            (self.debug_enhanced && fs.starts_with("fs_enhanced"))
                .then_some(("DEBUG_ENHANCED", 1.0)),
        )
        .chain((surfaces && fs.starts_with("fs_enhanced")).then_some(("RT_ON", 1.0)))
        .chain((self.night && fs.starts_with("fs_enhanced")).then_some(("DAYLIGHT", 0.0)))
        .chain((self.night && fs.starts_with("fs_enhanced")).then_some(("HAS_COOKIES", 0.0)))
        .chain((self.light && !crate::gl_backend()).then_some(("SUN_SHADOWS", 0.0)))
        .chain((!self.ao && !crate::gl_backend()).then_some(("AO", 0.0)))
        .chain(self.simple.then_some(("SIMPLE", 1.0)))
        .chain(self.trees.iter().copied())
        .collect();
        if crate::gl_backend() {
            compact_gl_constants(&mut constants);
        }
        compile_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("omsi"),
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some(if fs == "fs_surface_depth" {
                        "vs_depth"
                    } else if fs.starts_with("fs_enhanced") {
                        "vs_enhanced_main"
                    } else {
                        "vs_main"
                    }),
                    buffers: &[self.vertex_layout.clone()],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: self.trees,
                        ..Default::default()
                    },
                },
                primitive: one_sided_primitive(cull),
                // Reversed Z: the near plane is 1 and the far plane 0, so nearer means
                // greater. The depth bias keeps its meaning (negative = towards the viewer)
                // only if its sign is turned around with the axis.
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState {
                        constant: -bias,
                        slope_scale: if bias != 0 {
                            -bias.signum() as f32 * 2.0
                        } else {
                            0.0
                        },
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: use_alpha_to_coverage,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some(fs),
                    targets: &color_targets_for(
                        format,
                        blend,
                        if fs == "fs_surface_depth" {
                            wgpu::ColorWrites::empty()
                        } else {
                            wgpu::ColorWrites::ALL
                        },
                        fs != "fs_surface_depth",
                        fs == "fs_enhanced",
                        surfaces,
                    ),
                    // Only cutouts and painted terrain keep their discard; opaque and blended
                    // materials retain early depth testing. (A blend that writes depth writes it
                    // where it is invisible too: Omsi.exe draws `[matl_alpha] 2` with the alpha
                    // test off, and content hides things under invisible covers, #2059.)
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                }),
                multiview_mask: None,
                cache: crate::pipeline_cache::get(device).as_ref(),
            },
        )
    }

    /// The inside of the bus (10_dashboard.wgsl) by `dashboard_pipe`; none outside the light mode.
    /// Without `lights` only those that draw colours, `CAB_LIGHTS` left out.
    pub(crate) fn dashboard_pipelines(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        lights: bool,
    ) -> Vec<wgpu::RenderPipeline> {
        if !self.light || crate::gl_backend() {
            return Vec::new();
        }
        (0..if lights { 24u8 } else { 16 })
            .map(|i| {
                let (cull, surface, depth_only) = (i & 2 != 0, i & 1 != 0, i >= 16);
                let kind = i % 16 / 4;
                let bias = if surface { self.bias } else { 0 };
                let flag = |on: bool| if on { 1.0 } else { 0.0 };
                compile_pipeline(
                    device,
                    &wgpu::RenderPipelineDescriptor {
                        label: Some("dashboard"),
                        layout: Some(&self.layout),
                        vertex: wgpu::VertexState {
                            module: &self.shader,
                            entry_point: Some("vs_dashboard"),
                            buffers: &[self.vertex_layout.clone()],
                            compilation_options: Default::default(),
                        },
                        primitive: one_sided_primitive(cull),
                        depth_stencil: Some(wgpu::DepthStencilState {
                            depth_write_enabled: Some(kind != PIPE_BLEND_NO_WRITE),
                            bias: wgpu::DepthBiasState {
                                constant: -bias,
                                slope_scale: -bias.signum() as f32 * 2.0,
                                clamp: 0.0,
                            },
                            ..depth_test(wgpu::CompareFunction::GreaterEqual)
                        }),
                        multisample: Default::default(),
                        fragment: Some(wgpu::FragmentState {
                            module: &self.shader,
                            entry_point: Some(if depth_only && kind == PIPE_OPAQUE {
                                "fs_dashboard_depth"
                            } else {
                                "fs_dashboard"
                            }),
                            targets: &[Some(wgpu::ColorTargetState {
                                format,
                                blend: (kind >= PIPE_BLEND)
                                    .then_some(wgpu::BlendState::ALPHA_BLENDING),
                                write_mask: if depth_only {
                                    wgpu::ColorWrites::empty()
                                } else {
                                    wgpu::ColorWrites::ALL
                                },
                            })],
                            compilation_options: wgpu::PipelineCompilationOptions {
                                constants: &[
                                    ("ALPHA_TEST", flag(kind == PIPE_ALPHA_TEST)),
                                    ("OPAQUE_SCENE", flag(kind == PIPE_OPAQUE)),
                                    ("CAB_LIGHTS", flag(lights)),
                                ],
                                ..Default::default()
                            },
                        }),
                        multiview_mask: None,
                        cache: crate::pipeline_cache::get(device).as_ref(),
                    },
                )
            })
            .collect()
    }

    pub(crate) const PIPELINES: usize = PIPE_KINDS as usize * 16;

    /// Whether the pipeline at `index` is compiled with its own shader: the one with the PBR
    /// code and the road dirt always; those without the PBR code (see `pipe_code`), with and
    /// without the road dirt, only where `plain` (not on GL, see `plain_variants`) and the
    /// kind shades (not the depth-only surface kind). The other slots share
    /// their `twin_of`.
    pub(crate) fn compiled_at(index: usize, plain: bool) -> bool {
        let pipe = index as u8;
        let bits = pipe & (PIPE_PLAIN | PIPE_DIRT);
        bits == PIPE_DIRT || (plain && pipe_kind(pipe) != PIPE_SURFACE_DEPTH && bits != 0)
    }

    pub(crate) fn twin_of(index: usize) -> usize {
        index & !(PIPE_PLAIN as usize) | PIPE_DIRT as usize
    }

    /// The ground albedo pass's pipelines (`fs_ground`): the terrain's opaque base (0 to 3:
    /// two-sided or culled, without or with the surface bias) and its paint layers blended
    /// over it (4 to 7). Depth is only tested, against the depth prepass's.
    pub(crate) fn ground_pipeline_at(
        &self,
        device: &wgpu::Device,
        index: usize,
    ) -> wgpu::RenderPipeline {
        let paint = index >= 4;
        let (cull, surface) = (index & 2 != 0, index & 1 != 0);
        let bias = if surface { self.bias } else { 0 };
        let blend = paint.then_some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            // (the alpha channel stays as the base wrote it)
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        });
        compile_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("ground albedo"),
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    // The albedo pass only needs position, UV and instance coverage.
                    entry_point: Some("vs_depth"),
                    buffers: &[self.vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                primitive: one_sided_primitive(cull),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState {
                        constant: -bias,
                        slope_scale: if bias != 0 {
                            -bias.signum() as f32 * 2.0
                        } else {
                            0.0
                        },
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("fs_ground"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: GROUND_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("TERRAIN_PAINT", if paint { 1.0 } else { 0.0 })],
                        ..Default::default()
                    },
                }),
                multiview_mask: None,
                cache: crate::pipeline_cache::get(device).as_ref(),
            },
        )
    }

    /// The pipeline at `index` of the ones per `pipe_code` (kind, then road dirt, plain, culled,
    /// then surface bias): the kind decides blending and the depth write.
    pub(crate) fn pipeline_at_for(
        &self,
        device: &wgpu::Device,
        f: wgpu::TextureFormat,
        fs: &str,
        samples: u32,
        index: usize,
        surfaces: bool,
        film: bool,
    ) -> wgpu::RenderPipeline {
        let kind = pipe_kind(index as u8);
        let dry = dry_glass_slot(index as u8);
        let (no_pbr, dirt, cull, surface) = (
            index & PIPE_PLAIN as usize != 0,
            index & PIPE_DIRT as usize != 0 || dry,
            index & 2 != 0,
            index & 1 != 0,
        );
        let blend = matches!(kind, PIPE_BLEND | PIPE_BLEND_NO_WRITE | PIPE_TERRAIN_PAINT)
            .then_some(wgpu::BlendState::ALPHA_BLENDING);
        let depth_write = kind != PIPE_BLEND_NO_WRITE && kind != PIPE_TERRAIN_PAINT;
        self.pipeline(
            device,
            f,
            if kind == PIPE_SURFACE_DEPTH {
                "fs_surface_depth"
            } else if kind == PIPE_BLEND_NO_WRITE && fs == "fs_main" && self.light && !dry {
                "fs_cheap_blend"
            } else {
                fs
            },
            blend,
            depth_write,
            cull,
            if surface { self.bias } else { 0 },
            kind == PIPE_ALPHA_TEST,
            kind == PIPE_TERRAIN_PAINT && fs != "fs_surface_depth",
            !no_pbr,
            dirt,
            samples,
            surfaces,
            film,
            !dry,
        )
    }
}

/// The depth-only pass's pipelines and depth prefilling inside the main pass.
pub(crate) struct Prepass {
    pub pipelines: [wgpu::RenderPipeline; 6],
    pub solid: [wgpu::RenderPipeline; 2],
    /// (drawn in the enhanced main pass, see `encode_prefill`)
    pub msaa_pipelines: Option<[wgpu::RenderPipeline; 6]>,
    pub eye_pipelines: Option<[wgpu::RenderPipeline; 6]>,
    pub pane_mask: Option<PaneMaskPipelines>,
}

pub(crate) const PANE_MASK_TEXTURES: u32 = 17;

/// The masked prefill layout uses the camera and material groups plus one pane depth texture.
/// Traced GI adds binding 22 to the camera group (`gi_binding`), so the same layout then needs
/// one more sampled texture in the fragment stage (#4329).
pub(crate) fn pane_mask_textures(gi_binding: bool) -> u32 {
    PANE_MASK_TEXTURES + u32::from(gi_binding)
}

pub(crate) struct PaneMaskPipelines {
    pub layout: wgpu::BindGroupLayout,
    pub panes: [wgpu::RenderPipeline; 4],
    pub prefill: [wgpu::RenderPipeline; 2],
}

const PREPASS_SOLID: u8 = 3;

/// Whether the plain pictures lay their depth first (Apple's own hidden-surface removal does it
/// better).
pub(crate) fn plain_prefill() -> bool {
    cfg!(any(test, not(target_vendor = "apple"))) || omsi_cfg::flags::OMSI_PLAIN_PREPASS.is_set()
}

pub(crate) fn prepass(
    device: &wgpu::Device,
    scene: &SceneBase,
    msaa: u32,
    enhanced: bool,
    picture: wgpu::TextureFormat,
) -> Prepass {
    let make_prepass_samples = prepass_builder(device, scene);
    let make_prepass = |kind: u8, cull: bool| make_prepass_samples(kind, cull, 1, None, false);
    let pipelines = [
        make_prepass(0, false),
        make_prepass(0, true),
        make_prepass(1, false),
        make_prepass(1, true),
        make_prepass(2, false),
        make_prepass(2, true),
    ];
    let solid = [
        make_prepass(PREPASS_SOLID, false),
        make_prepass(PREPASS_SOLID, true),
    ];
    // Apple views with cutout/blended draws also need these pipelines: their
    // visibility depends on shading, unlike opaque hidden-surface removal.
    // Purely opaque Apple views still skip the prefill to avoid its cost.
    // (Only these: the prefill is drawn inside the main pass, with its colour targets.)
    // Excavations need a depth refill even at 1x, after their floors and covers.
    // The depth-only pass's pipelines cannot bind the main pass's colour targets.
    let msaa_pipelines =
        (msaa > 1 || enhanced || plain_prefill()).then(|| prefill(device, scene, msaa, picture));
    let eye_pipelines = None;
    let need = pane_mask_textures(crate::gi_binding());
    let pane_mask = (msaa > 1
        && enhanced
        && MULTISAMPLED_SHADING.load(std::sync::atomic::Ordering::Relaxed)
        && device.limits().max_sampled_textures_per_shader_stage >= need)
        .then(|| pane_mask(device, scene, msaa));
    Prepass {
        pipelines,
        solid,
        msaa_pipelines,
        eye_pipelines,
        pane_mask,
    }
}

/// The depth laid inside a main pass that draws into `picture`.
pub(crate) fn prefill(
    device: &wgpu::Device,
    scene: &SceneBase,
    msaa: u32,
    picture: wgpu::TextureFormat,
) -> [wgpu::RenderPipeline; 6] {
    prefill_into(device, scene, msaa, picture, rt_gbuf())
}

fn prefill_into(
    device: &wgpu::Device,
    scene: &SceneBase,
    msaa: u32,
    picture: wgpu::TextureFormat,
    surfaces: bool,
) -> [wgpu::RenderPipeline; 6] {
    let make = prepass_builder(device, scene);
    [
        (0, false),
        (0, true),
        (1, false),
        (1, true),
        (2, false),
        (2, true),
    ]
    .map(|(kind, cull)| make(kind, cull, msaa, Some(picture), surfaces))
}

fn pane_mask(device: &wgpu::Device, scene: &SceneBase, msaa: u32) -> PaneMaskPipelines {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("pane depth"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });
    let pane_layout = pane_pl(device, scene);
    let panes = [
        (false, 0),
        (true, 0),
        (false, scene.bias),
        (true, scene.bias),
    ]
    .map(|(cull, bias)| {
        depth_pipeline(
            device,
            scene,
            &pane_layout,
            "fs_depth",
            cull,
            1,
            None,
            false,
            bias,
        )
    });
    let masked_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("masked prefill"),
        bind_group_layouts: &[
            Some(&scene.camera_layout),
            Some(&scene.material_layout),
            None,
            Some(&layout),
        ],
        immediate_size: 0,
    });
    let prefill = [false, true].map(|cull| {
        depth_pipeline(
            device,
            scene,
            &masked_pl,
            "fs_depth_masked",
            cull,
            msaa,
            Some(HDR_FORMAT),
            rt_gbuf(),
            0,
        )
    });
    PaneMaskPipelines {
        layout,
        panes,
        prefill,
    }
}

pub(crate) fn eye_prepass(
    device: &wgpu::Device,
    scene: &SceneBase,
    msaa: u32,
) -> [wgpu::RenderPipeline; 6] {
    prefill_into(device, scene, msaa, HDR_FORMAT, false)
}

fn prepass_builder<'a>(
    device: &'a wgpu::Device,
    scene: &'a SceneBase,
) -> impl Fn(u8, bool, u32, Option<wgpu::TextureFormat>, bool) -> wgpu::RenderPipeline + 'a {
    let prepass_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("prepass"),
        bind_group_layouts: &[Some(&scene.camera_layout), Some(&scene.material_layout)],
        immediate_size: 0,
    });
    // the prepass culls exactly as the main pass does: a back face that wrote depth
    // here would hide what the main pass then draws behind it
    move |kind: u8,
          cull: bool,
          samples: u32,
          in_main: Option<wgpu::TextureFormat>,
          surfaces: bool| {
        let fragment = match kind {
            0 => "fs_depth",
            // (the multisampled prefill in the main pass: only what alpha-to-coverage will
            // cover in full, see `fs_depth_cover`)
            1 if in_main.is_some() && samples > 1 => "fs_depth_cover",
            1 => "fs_depth_test",
            2 => "fs_depth_transmap",
            PREPASS_SOLID => "fs_depth_solid",
            _ => unreachable!(),
        };
        depth_pipeline(
            device,
            scene,
            &prepass_pl,
            fragment,
            cull,
            samples,
            in_main,
            surfaces,
            0,
        )
    }
}

fn pane_pl(device: &wgpu::Device, scene: &SceneBase) -> wgpu::PipelineLayout {
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("pane depth"),
        bind_group_layouts: &[Some(&scene.camera_layout), Some(&scene.material_layout)],
        immediate_size: 0,
    })
}

#[allow(clippy::too_many_arguments)]
fn depth_pipeline(
    device: &wgpu::Device,
    scene: &SceneBase,
    layout: &wgpu::PipelineLayout,
    fragment: &str,
    cull: bool,
    samples: u32,
    in_main: Option<wgpu::TextureFormat>,
    surfaces: bool,
    bias: i32,
) -> wgpu::RenderPipeline {
    compile_pipeline(
        device,
        &wgpu::RenderPipelineDescriptor {
            label: Some("depth prepass"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &scene.shader,
                // (the place and the cut-out's coverage only: see `vs_depth`)
                entry_point: Some("vs_depth"),
                buffers: &[scene.vertex_layout.clone()],
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: scene.trees,
                    ..Default::default()
                },
            },
            primitive: one_sided_primitive(cull),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: -bias,
                    slope_scale: if bias != 0 {
                        -bias.signum() as f32 * 2.0
                    } else {
                        0.0
                    },
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene.shader,
                entry_point: Some(fragment),
                targets: &if let Some(format) = in_main {
                    color_targets_for(
                        format,
                        None,
                        wgpu::ColorWrites::empty(),
                        false,
                        false,
                        surfaces,
                    )
                } else {
                    Vec::new()
                },
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: scene.trees,
                    ..Default::default()
                },
            }),
            multiview_mask: None,
            cache: crate::pipeline_cache::get(device).as_ref(),
        },
    )
}

#[cfg(test)]
#[path = "scene_constants_tests.rs"]
mod tests;

#[cfg(test)]
mod road_mip_bias_tests {
    /// A road's thin lane paint is what a low anisotropic setting mips into the asphalt first:
    /// the surface shader samples one mip level sharper for each halving of the setting, held
    /// at two, and nothing at 16x (where the hardware's own taps keep the paint).
    #[test]
    fn the_missing_anisotropic_taps_are_replaced_by_two_mip_levels_at_most() {
        use super::road_mip_bias;
        assert_eq!(road_mip_bias(16), 0.0);
        assert_eq!(road_mip_bias(8), -1.0);
        assert_eq!(road_mip_bias(4), -2.0);
        assert_eq!(road_mip_bias(2), -2.0);
        assert_eq!(road_mip_bias(1), -2.0);
        // (a value outside the setting's range is held to it, never sharpened past 4x)
        assert_eq!(road_mip_bias(32), 0.0);
        assert_eq!(road_mip_bias(0), -2.0);
    }
}
