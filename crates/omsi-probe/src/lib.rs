use serde_json::{Value, json};
use std::time::{Duration, Instant};

const SIZE: (u32, u32) = (1280, 720);
const BATCH: Duration = Duration::from_millis(40);
const BATCHES: usize = 7;
const MOST_LAYERS: u32 = 4096;

/// `openomsi --probe`: what this computer has and how fast it is, as one JSON line.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn run(instance: &wgpu::Instance) -> anyhow::Result<()> {
    let mut found = measure(instance);
    found["screen"] = screen::primary().unwrap_or(Value::Null);
    println!("{found}");
    Ok(())
}

pub fn measure(instance: &wgpu::Instance) -> Value {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut found = json!({
        "cores": cores,
        "cpu_speed": cpu_speed(),
        "ram_mb": omsi_platform::memory::physical_memory().map(|b| b >> 20),
    });
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let asked = omsi_cfg::flags::OMSI_ADAPTER.var().map(str::to_lowercase);
    let best = adapters.into_iter().min_by_key(|a| {
        let info = a.get_info();
        let other = asked
            .as_ref()
            .is_some_and(|n| !info.name.to_lowercase().contains(n));
        (other, rank(info.device_type))
    });
    if let Some(adapter) = best {
        let info = adapter.get_info();
        found["gpu"] = json!(info.name);
        found["gpu_kind"] = json!(kind(info.device_type));
        found["backend"] = json!(info.backend.to_str());
        found["vram_mb"] = json!(omsi_render::card_vram_mb(&adapter));
        found["ray_tracing"] = json!(
            adapter
                .features()
                .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
        );
        found["gpu_speed"] = json!(pollster::block_on(gpu_speed(&adapter)));
    }
    found
}

fn rank(t: wgpu::DeviceType) -> u8 {
    match t {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::Cpu => 3,
    }
}

fn kind(t: wgpu::DeviceType) -> &'static str {
    match t {
        wgpu::DeviceType::DiscreteGpu => "discrete",
        wgpu::DeviceType::IntegratedGpu => "integrated",
        wgpu::DeviceType::Cpu => "software",
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => "other",
    }
}

/// Rounds of table look-ups and float work one core does in a millisecond.
fn cpu_speed() -> f64 {
    const ROUNDS: u32 = 400_000;
    let table: Vec<f32> = (0..1u32 << 20).map(|i| (i as f32).sin()).collect();
    let once = || {
        let t = Instant::now();
        let (mut at, mut sum) = (1usize, 0.0f32);
        for i in 0..ROUNDS {
            let x = table[at & (table.len() - 1)];
            sum = (sum + x * x.abs().sqrt()).rem_euclid(97.0);
            at = at
                .wrapping_mul(0x5DEE_CE66)
                .wrapping_add(sum.to_bits() as usize ^ i as usize);
        }
        std::hint::black_box(sum);
        ROUNDS as f64 / (t.elapsed().as_secs_f64() * 1e3)
    };
    let _ = once();
    (0..9).map(|_| once()).fold(0.0, f64::max)
}

/// Millions of lit, textured pixels the graphics card shades in a millisecond; None when it
/// refuses the work.
async fn gpu_speed(adapter: &wgpu::Adapter) -> Option<f64> {
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .ok()?;
    let failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = failed.clone();
    device.on_uncaptured_error(std::sync::Arc::new(move |e| {
        log::warn!("measuring the graphics card: {e}");
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }));
    let draw = Drawing::new(&device, &queue);
    let time = |layers: u32| {
        let t = Instant::now();
        let at = draw.submit(&device, &queue, layers);
        omsi_render::wait_gpu(&device, Some(at)).ok()?;
        (!failed.load(std::sync::atomic::Ordering::Relaxed)).then(|| t.elapsed())
    };
    let layer = f64::from(SIZE.0 * SIZE.1) / 1e6;
    let first = time(1)?;
    if first > 4 * BATCH {
        return Some(layer / first.as_secs_f64() / 1e3);
    }
    let mut layers = 1;
    while time(layers)? < BATCH && layers < MOST_LAYERS {
        layers *= 2;
    }
    // (the fastest batch: whatever else the computer does only ever slows one down)
    let mut best = Duration::MAX;
    for _ in 0..BATCHES {
        best = best.min(time(layers)?);
    }
    Some(layer * f64::from(layers) / best.as_secs_f64() / 1e3)
}

struct Drawing {
    target: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
}

impl Drawing {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Drawing {
        let texture = |size: (u32, u32), mips, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("probe"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = wgpu::TextureFormat::Rgba8Unorm;
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let target = view(&texture(
            SIZE,
            1,
            color,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        ));
        let noise = texture(
            (1024, 1024),
            11,
            color,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let mut seed = 1u32;
        for mip in 0..11 {
            let side = 1024u32 >> mip;
            let texels: Vec<u8> = (0..side * side * 4)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 24) as u8
                })
                .collect();
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &noise,
                    mip_level: mip,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &texels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
            );
        }
        let shadow = view(&texture(
            (1024, 1024),
            1,
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        ));
        let linear = wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("probe"),
            source: wgpu::ShaderSource::Wgsl(include_str!("probe.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("probe"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("probe"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                entry(0, wgpu::BindingResource::TextureView(&view(&noise))),
                entry(
                    1,
                    wgpu::BindingResource::Sampler(&device.create_sampler(
                        &wgpu::SamplerDescriptor {
                            anisotropy_clamp: 8,
                            ..linear.clone()
                        },
                    )),
                ),
                entry(2, wgpu::BindingResource::TextureView(&shadow)),
                entry(
                    3,
                    wgpu::BindingResource::Sampler(&device.create_sampler(
                        &wgpu::SamplerDescriptor {
                            compare: Some(wgpu::CompareFunction::LessEqual),
                            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                            ..linear
                        },
                    )),
                ),
            ],
        });
        Drawing {
            target,
            pipeline,
            group,
        }
    }

    fn submit(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layers: u32,
    ) -> wgpu::SubmissionIndex {
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("probe"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..3, 0..layers);
        }
        queue.submit([encoder.finish()])
    }
}

pub fn screen_of(m: &winit::monitor::MonitorHandle) -> Value {
    json!({
        "width": m.size().width,
        "height": m.size().height,
        "refresh": m.refresh_rate_millihertz().map(|r| (f64::from(r) / 1e3).round()),
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod screen {
    use super::*;
    use winit::event_loop::{ActiveEventLoop, EventLoop};

    #[derive(Default)]
    struct Look(Option<Value>);

    impl winit::application::ApplicationHandler for Look {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            let monitor = el
                .primary_monitor()
                .or_else(|| el.available_monitors().next());
            self.0 = monitor.map(|m| screen_of(&m));
            el.exit();
        }

        fn window_event(
            &mut self,
            _: &ActiveEventLoop,
            _: winit::window::WindowId,
            _: winit::event::WindowEvent,
        ) {
        }
    }

    pub(super) fn primary() -> Option<Value> {
        #[cfg(target_os = "macos")]
        let el = {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            EventLoop::builder()
                .with_activation_policy(ActivationPolicy::Prohibited)
                .build()
        };
        #[cfg(not(target_os = "macos"))]
        let el = EventLoop::new();
        let mut look = Look::default();
        el.ok()?.run_app(&mut look).ok()?;
        look.0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_processor_has_a_speed() {
        assert!(super::cpu_speed() > 0.0);
    }

    #[test]
    fn the_shader_is_valid() {
        let module = wgpu::naga::front::wgsl::parse_str(include_str!("probe.wgsl")).unwrap();
        wgpu::naga::valid::Validator::new(Default::default(), Default::default())
            .validate(&module)
            .unwrap();
    }
}
