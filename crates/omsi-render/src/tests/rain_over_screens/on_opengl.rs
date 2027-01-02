use super::*;

/// The rain films have slots of their own there (`film_slots`), in the window and in the mirrors.
#[test]
#[ignore = "requires an OpenGL adapter; run with --ignored on a GPU host"]
fn opengl_draws_the_rain_on_a_pane_and_in_a_mirror() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::GL;
    let instance = wgpu::Instance::new(descriptor);
    if pollster::block_on(instance.enumerate_adapters(wgpu::Backends::GL)).is_empty() {
        eprintln!("no OpenGL adapter: nothing tested");
        return;
    }
    for mirror in [false, true] {
        let (on_screen, beside) = changed_by_rain_on(&instance, 1, false, 1.0, mirror);
        assert!(film_slots());
        // (a film drawn as a plain quad changes all of it)
        let all = SIZE * SIZE - 121 * 121;
        eprintln!("mirror {mirror}: {beside} of {all} changed");
        assert!(
            (100..all / 2).contains(&beside),
            "mirror {mirror}: {beside}"
        );
        assert_eq!(on_screen, 0, "mirror {mirror}");
    }
}
