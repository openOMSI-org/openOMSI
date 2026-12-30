use super::*;

#[test]
fn adaptive_modes_defer_enhanced_resources_and_keep_plain_ao() {
    for (ssao, reflections) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let instance = wgpu::Instance::new(descriptor);
        let renderer = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 1,
                no_enhanced: true,
                ssao,
                reflections,
                ..Default::default()
            },
        ))
        .unwrap();
        assert!(renderer.hdr_pass.is_none());
        assert!(renderer.tone.post.is_none());
        assert_eq!(renderer.reflection_pass.is_some(), reflections);
        assert_eq!(renderer.puddles.is_some(), reflections);
        assert!(renderer.tone.probe.is_none());
        assert!(renderer.sky.cloud_shape_cpu.is_empty());
        assert!(renderer.ssao_pipeline.is_none());
        assert_eq!(renderer.plain_ssao_pipeline.is_some(), ssao);
        assert!(renderer.lights.fog_lamps.is_none());
    }
}

#[test]
fn adaptive_modes_classic_reflections_do_not_read_enhanced_textures() {
    let module = naga::front::wgsl::parse_str(&scene_shader_text(false)).unwrap();
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap();
    for name in [
        "fs_vanilla_reflections",
        "vs_puddle_vehicle",
        "fs_puddle_vehicle_vanilla",
        "fs_puddle_chassis",
    ] {
        let index = module
            .entry_points
            .iter()
            .position(|e| e.name == name)
            .unwrap();
        let used = info.get_entry_point(index);
        for (handle, global) in module.global_variables.iter() {
            if global
                .binding
                .as_ref()
                .is_some_and(|b| b.group == 0 && ENHANCED_CAMERA_TEXTURES.contains(&b.binding))
            {
                assert!(
                    used[handle].is_empty(),
                    "{name} reads Enhanced texture {:?}",
                    global.binding
                );
            }
        }
    }
}

#[test]
fn a_picture_without_ray_tracing_leaves_its_code_out() {
    let text = crate::shaders::without_traced(
        [
            crate::shaders::scene_part(),
            crate::shaders::enhanced_part(),
        ]
        .join("\n"),
    );
    assert!(
        text.contains("camera.clouds.w <= 1.5"),
        "Apple's compiler crashes on the cut-outs without the film's test"
    );
    for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
        for test in line.split("camera.clouds.w ").skip(1) {
            assert!(
                ["> 0.5", "< 0.5", "> 1.1", "<= 1.5"]
                    .iter()
                    .any(|o| test.starts_with(o)),
                "a traced frame's test is left: {line}"
            );
        }
    }
}

/// The studio (`RenderOptions::studio`) compiles one shader a slot and nothing later, and draws
/// both graphics with what it has.
#[test]
fn the_studio_makes_few_pipelines_and_none_behind_the_picture() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    for enhanced in [false, true] {
        let mut renderer = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 4,
                preview_only: !enhanced,
                no_enhanced: !enhanced,
                studio: true,
                ..Default::default()
            },
        ))
        .unwrap();
        assert!(renderer.dry_shading.is_none() && renderer.reflection_pass.is_none());
        let set = renderer.hdr_pass.as_ref().unwrap_or(&renderer.pass);
        assert_eq!(renderer.hdr_pass.is_some(), enhanced);
        assert!(set.snow_pipeline.is_none() && set.rain_fall_pipeline.is_none());
        let mut own: Vec<&wgpu::RenderPipeline> = Vec::new();
        for p in &set.pipelines {
            let p: &wgpu::RenderPipeline = p;
            if !own.contains(&p) {
                own.push(p);
            }
        }
        assert_eq!(own.len(), 20);
        let mut scene = renderer.new_scene();
        let camera = Camera {
            position: DVec3::new(0.0, -35.0, 30.0),
            yaw: 0.0,
            pitch: -40.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 1000.0,
        };
        let light = Lighting {
            enhanced,
            ..Default::default()
        };
        renderer
            .render_to_image(&mut scene, 16, 16, &camera, &light)
            .unwrap();
    }
}
