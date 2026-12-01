use super::*;

fn renderer() -> Renderer {
    let instance = mx::Instance::new();
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(mx::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_ground_picture_the_device_cannot_make_leaves_the_terrain_without_it() {
    let mut r = renderer();
    let too_wide = r.device.limits().max_texture_dimension_2d + 1;
    assert!(r.ensure_ground(too_wide, 8, true));
    assert!(r.targets.ground.is_none());
    // (not tried again every frame at that size)
    assert!(!r.ensure_ground(too_wide, 8, true));
    assert!(r.ensure_ground(64, 32, true));
    assert_eq!(r.targets.ground.as_ref().map(|g| g.0), Some((64, 32)));
    assert_eq!(r.targets.ground_failed, None);
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_plainly_shaded_mirror_frame_leaves_the_window_ground_picture_alone() {
    let mut r = renderer();
    r.keep_ground(64, 32, true, true, true);
    assert_eq!(r.targets.ground.as_ref().map(|g| g.0), Some((64, 32)));
    // a mirror's frame: not the window's, no Enhanced shading, no ground pass
    r.keep_ground(16, 16, false, false, false);
    assert_eq!(r.targets.ground.as_ref().map(|g| g.0), Some((64, 32)));
    // the window's frame without Enhanced lets it go
    r.keep_ground(64, 32, false, false, true);
    assert!(r.targets.ground.is_none());
}
