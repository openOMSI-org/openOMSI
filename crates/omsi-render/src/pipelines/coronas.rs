//! The lamps' coronas and the smoke puffs: sprites drawn over the scene; and the snowfall.

use super::common::*;
use super::scene::SceneBase;
use crate::*;

pub(crate) const ADDITIVE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::REPLACE,
};
// Omsi's lamp sprites: SRCBLEND ONE, DESTBLEND INVSRCCOLOR (src + dst * (1 - src)),
// which keeps a coloured sprite's hue over a lit background instead of washing it to white
pub(crate) const SCREEN: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrc,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::REPLACE,
};
pub(crate) const ALPHA_BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::REPLACE,
};

const CORONA_ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4];

#[derive(Clone)]
pub(crate) struct Coronas {
    pub sampler: wgpu::Sampler,
    pub bind_group: wgpu::BindGroup,
    pub smoke_bind_group: wgpu::BindGroup,
    /// Group 2 of the corona pipelines: how much of each lamp is in sight (`GlareSight`),
    /// and the stand-in for a picture without that test (one texel: the shader keeps the
    /// glare's depth test then).
    pub sight_layout: wgpu::BindGroupLayout,
    pub sight_none: wgpu::BindGroup,
    shader: wgpu::ShaderModule,
    pl: wgpu::PipelineLayout,
}

impl Coronas {
    /// The coronas' and the smoke's bind groups and shader, and the corona sprite (its
    /// bind group holds it).
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &SceneBase,
        stand_in: &GpuTexture,
    ) -> (Coronas, GpuTexture) {
        // corona sprite: soft radial falloff
        let cs = 64u32;
        let mut corona_img = omsi_texture::Image {
            width: cs,
            height: cs,
            rgba: vec![0; (cs * cs * 4) as usize],
            has_alpha: false,
        };
        for y in 0..cs {
            for x in 0..cs {
                let dx = (x as f32 + 0.5) / cs as f32 * 2.0 - 1.0;
                let dy = (y as f32 + 0.5) / cs as f32 * 2.0 - 1.0;
                let r = (dx * dx + dy * dy).sqrt();
                let v = ((1.0 - r).max(0.0)).powf(1.6) * 255.0;
                let o = ((y * cs + x) * 4) as usize;
                corona_img.rgba[o..o + 4].copy_from_slice(&[v as u8, v as u8, v as u8, 255]);
            }
        }
        let fallback =
            || GpuTexture::showing(stand_in.texture.clone(), stand_in.view.clone(), (1, 1));
        let corona_texture =
            upload_texture(device, queue, &corona_img, false).unwrap_or_else(&fallback);
        let corona_sampler = clamped_linear_sampler(device);
        let corona_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("corona"),
            layout: &scene.corona_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&corona_texture.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&corona_sampler),
                },
            ],
        });
        // a soft grey puff until the app hands over the game's own `Texture/rauch.tga`
        let mut puff = omsi_texture::Image {
            width: cs,
            height: cs,
            rgba: vec![0; (cs * cs * 4) as usize],
            has_alpha: true,
        };
        for y in 0..cs {
            for x in 0..cs {
                let dx = (x as f32 + 0.5) / cs as f32 * 2.0 - 1.0;
                let dy = (y as f32 + 0.5) / cs as f32 * 2.0 - 1.0;
                let a = (1.0 - (dx * dx + dy * dy).sqrt()).max(0.0).powf(1.2) * 255.0;
                let o = ((y * cs + x) * 4) as usize;
                puff.rgba[o..o + 4].copy_from_slice(&[255, 255, 255, a as u8]);
            }
        }
        let puff_texture = upload_texture(device, queue, &puff, false).unwrap_or_else(fallback);
        let smoke_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("smoke"),
            layout: &scene.corona_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&puff_texture.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&corona_sampler),
                },
            ],
        });
        drop(puff_texture);
        log::info!("renderer: compiling the coronas shaders");
        let corona_shader = compile_shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("corona"),
                source: wgpu::ShaderSource::Wgsl(corona_shader_source().into()),
            },
        );
        let sight_layout = glare_sight_layout(device);
        let none = device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("glare sight (none)"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let sight_none = glare_sight_group(
            device,
            &sight_layout,
            &none.create_view(&Default::default()),
        );
        let corona_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("corona"),
            bind_group_layouts: &[
                Some(&scene.camera_layout),
                Some(&scene.corona_layout),
                Some(&sight_layout),
            ],
            immediate_size: 0,
        });
        let coronas = Coronas {
            sampler: corona_sampler,
            bind_group: corona_bind_group,
            smoke_bind_group,
            sight_layout,
            sight_none,
            shader: corona_shader,
            pl: corona_pl,
        };
        (coronas, corona_texture)
    }
}

/// The corona pipelines' group 2: the sight texture, read by the vertex shader.
pub(crate) fn glare_sight_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("glare sight"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

pub(crate) fn glare_sight_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glare sight"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(view),
        }],
    })
}

impl Coronas {
    pub(crate) fn pipeline_for(
        &self,
        device: &wgpu::Device,
        f: wgpu::TextureFormat,
        fs: &str,
        blend: wgpu::BlendState,
        msaa: u32,
        surfaces: bool,
    ) -> wgpu::RenderPipeline {
        let corona_vertex = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuCorona>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &CORONA_ATTRIBUTES,
        };
        compile_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("corona"),
                layout: Some(&self.pl),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some(if fs == "fs_enhanced" {
                        "vs_enhanced"
                    } else {
                        "vs_main"
                    }),
                    buffers: &[corona_vertex],
                    compilation_options: Default::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    front_face: wgpu::FrontFace::Ccw,
                    ..Default::default()
                },
                depth_stencil: Some(depth_test(wgpu::CompareFunction::GreaterEqual)),
                multisample: wgpu::MultisampleState {
                    count: msaa,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some(fs),
                    targets: &color_targets_for(
                        f,
                        Some(blend),
                        wgpu::ColorWrites::COLOR,
                        false,
                        false,
                        surfaces,
                    ),
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: crate::pipeline_cache::get(device).as_ref(),
            },
        )
    }
}

/// The snowfall (snow.wgsl) or the rainfall (rain.wgsl): the camera group and its own
/// parameters, no vertices.
#[derive(Clone)]
pub(crate) struct Precip {
    shader: wgpu::ShaderModule,
    pub buf: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    pl: wgpu::PipelineLayout,
    label: &'static str,
    vs: &'static str,
    /// The enhanced picture's vertex shader (with its own fragment shaders: the flakes'
    /// and the drops' shapes, the splashes, the far veil).
    vs_enhanced: &'static str,
    /// Its quads are strips of four vertices (the rain's), not lists of six.
    strip: bool,
}

const PREMULTIPLIED_SNOW: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::REPLACE,
};

impl Precip {
    pub(crate) fn snow(
        device: &wgpu::Device,
        camera_layout: &wgpu::BindGroupLayout,
        roof: &wgpu::TextureView,
        flakes: &crate::precip::FlakeAtlas,
    ) -> Precip {
        Precip::new(
            device,
            camera_layout,
            roof,
            flakes,
            "snow",
            ["vs_snow", "vs_snow_enhanced"],
            snow_shader_source(),
            std::mem::size_of::<SnowUniform>(),
            false,
        )
    }

    pub(crate) fn rain(
        device: &wgpu::Device,
        camera_layout: &wgpu::BindGroupLayout,
        roof: &wgpu::TextureView,
        flakes: &crate::precip::FlakeAtlas,
    ) -> Precip {
        Precip::new(
            device,
            camera_layout,
            roof,
            flakes,
            "rain",
            ["vs_rain", "vs_rain_enhanced"],
            rain_shader_source(),
            std::mem::size_of::<RainUniform>(),
            true,
        )
    }

    /// (`roof`: the precipitation's roof map, `passes::precip_map`; `flakes`: the enhanced
    /// snowfall's crystals, `precip::FlakeAtlas`, in the rain's group as well - one layout)
    #[allow(clippy::too_many_arguments)]
    fn new(
        device: &wgpu::Device,
        camera_layout: &wgpu::BindGroupLayout,
        roof: &wgpu::TextureView,
        flakes: &crate::precip::FlakeAtlas,
        label: &'static str,
        vs: [&'static str; 2],
        source: String,
        size: usize,
        strip: bool,
    ) -> Precip {
        let shader = compile_shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            },
        );
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Texture {
                        sample_type: if crate::gl_backend() {
                            wgpu::TextureSampleType::Float { filterable: false }
                        } else {
                            wgpu::TextureSampleType::Depth
                        },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                float_texture_entry(2),
                sampler_entry(3),
            ],
        });
        let buf = uniform_buffer(device, label, size as u64);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(roof),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&flakes.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&flakes.sampler),
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(camera_layout), Some(&layout)],
            immediate_size: 0,
        });
        Precip {
            shader,
            buf,
            bind_group,
            pl,
            label,
            vs: vs[0],
            vs_enhanced: vs[1],
            strip,
        }
    }

    pub(crate) fn pipeline_for(
        &self,
        device: &wgpu::Device,
        f: wgpu::TextureFormat,
        fs: &str,
        msaa: u32,
        surfaces: bool,
    ) -> wgpu::RenderPipeline {
        log::info!("renderer: compiling the {} shader ({fs})", self.label);
        let targets = color_targets_for(
            f,
            Some(PREMULTIPLIED_SNOW),
            wgpu::ColorWrites::COLOR,
            false,
            false,
            surfaces,
        );
        // (the enhanced picture's fragment shaders take the enhanced vertex shader's output)
        let vs = if fs.ends_with("_enhanced") {
            self.vs_enhanced
        } else {
            self.vs
        };
        no_vertex_pipeline(self.label, &self.pl, &self.shader, fs, &targets)
            .vs(vs)
            .strip(self.strip)
            .depth(depth_test(wgpu::CompareFunction::GreaterEqual))
            .samples(msaa)
            .create(device)
    }
}
