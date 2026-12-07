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
