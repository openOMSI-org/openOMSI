use super::*;

/// One native compiler operation per process: a stack overflow cannot hide the next case.
#[test]
#[ignore = "requires Windows DX12 WARP and optimized FXC"]
fn fxc_dirt_control_flow_probe() {
    let case = std::env::var("FXC_DIRT_CASE").expect("FXC dirt probe case");
    let rich = case.ends_with("-rich");
    let operation = case.strip_suffix("-rich").unwrap_or(&case);
    let mut source = shaders::scene_shader_dx12(ArrayPath::Storage).replace("\r\n", "\n");
    let start = source.find("fn road_dirt_of(").expect("road dirt helper");
    let end = start + source[start..].find("\n}").expect("road dirt body") + 2;
    let original = &source[start..end];
    let body = match operation {
        "original" | "without-dirt" | "full" | "without-parallax" | "without-film"
        | "without-snow" | "without-pbr" | "without-spec" | "inline-fragment" => {
            original.to_string()
        }
        "stub" => {
            let signature = original.split_once('{').unwrap().0;
            format!("{signature}{{ return vec4<f32>(0.0); }}")
        }
        "break" | "bounded" => {
            let mut body = original.replace(
                "if (i >= count) {\n            continue;",
                "if (i >= count) {\n            break;",
            );
            assert_ne!(body, original, "ascending mask exit");
            if operation == "bounded" {
                body = body.replacen(
                    "    loop {",
                    "    for (var visited = 0; visited < count; visited = visited + 1) {",
                    1,
                );
            }
            body
        }
        _ => panic!("unknown dirt probe: {case}"),
    };
    source.replace_range(start..end, &body);
    match operation {
        "without-parallax" => stub_function(&mut source, "parallax_uv", "return uv;"),
        "without-film" => {
            stub_function(&mut source, "glass_film_classic", "return vec4<f32>(0.0);")
        }
        "without-snow" => stub_function(&mut source, "glass_snow_with", "return vec4<f32>(0.0);"),
        "without-pbr" => stub_function(
            &mut source,
            "plain_pbr",
            "return PlainPbr(geo_n, 0.8, 0.0, 1.0, 0.0);",
        ),
        "without-spec" => {
            stub_function(&mut source, "plain_pbr_specular", "return vec3<f32>(0.0);")
        }
        "original" => {
            let original = include_str!("../../shaders/scene/09_vanilla.wgsl");
            let original = original.replace("\r\n", "\n");
            // The source file also contains the module-level PBR constant.
            // Restore only the entry point; otherwise the probe duplicates it.
            let marker = "@fragment\nfn fs_main(";
            let original = &original[original.find(marker).unwrap()..];
            let original = original.split_once("\n}").unwrap().0;
            let start = source.find(marker).unwrap();
            let end = start + source[start..].find("\n}").unwrap();
            source.replace_range(start..end, original);
        }
        _ => {}
    }
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::DX12;
    descriptor.flags = wgpu::InstanceFlags::empty();
    descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: true,
        ..Default::default()
    }))
    .expect("FXC WARP adapter");
    let (device, _) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("FXC probe device");
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("FXC dirt control flow probe"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
    let buffers = [wgpu::VertexBufferLayout {
        array_stride: 32,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &attributes,
    }];
    let mut constants = vec![
        ("ALPHA_TEST", 0.0),
        ("ALPHA_TO_COVERAGE", 0.0),
        ("TERRAIN_PAINT", 0.0),
        ("OPAQUE_SCENE", 1.0),
    ];
    if !rich {
        constants.push(("RICH", 0.0));
    }
    if operation == "without-dirt" {
        constants.push(("DIRT", 0.0));
    }
    let started = std::time::Instant::now();
    eprintln!(
        "FXC dirt probe {case}: compiling fs_main, DIRT={}",
        operation != "without-dirt"
    );
    let _pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("FXC classic dirt probe"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &buffers,
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            },
        }),
        multiview_mask: None,
        cache: None,
    });
    eprintln!("FXC dirt probe {case}: compiled in {:?}", started.elapsed());
}

/// Diagnostic substitutions only; no production shader is modified by these probes.
fn stub_function(source: &mut String, name: &str, body: &str) {
    let start = source.find(&format!("fn {name}(")).expect("probe helper");
    let end = start + source[start..].find("\n}").expect("probe body") + 2;
    let signature = source[start..end].split_once('{').unwrap().0;
    let replacement = format!("{signature}{{ {body} }}");
    source.replace_range(start..end, &replacement);
}
