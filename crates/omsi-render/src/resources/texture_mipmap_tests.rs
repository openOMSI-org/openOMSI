use super::*;

#[test]
fn dynamic_mips_keep_the_previous_texture_on_invalid_update() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        Default::default(),
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let id = renderer.add_blank_texture(&mut scene, 4, 4, true);
    let generation = scene.textures[id].generation;
    let mut img = omsi_texture::Image {
        width: 8,
        height: 8,
        rgba: vec![255; 8],
        has_alpha: true,
    };
    assert!(!renderer.update_texture_mips(&mut scene, id, &img));
    assert_eq!(scene.textures[id].size, (4, 4));
    assert_eq!(scene.textures[id].generation, generation);
    img.rgba.resize(8 * 8 * 4, 255);
    renderer.update_texture_mips_rebound(&mut scene, id, &img);
    assert_eq!(scene.textures[id].size, (8, 8));
    assert_ne!(scene.textures[id].generation, generation);
}

#[test]
fn rejects_short_rgba_mips_before_upload() {
    let mut data = omsi_texture::TextureData {
        width: 4,
        height: 4,
        format: omsi_texture::PixelFormat::Rgba8,
        levels: vec![vec![128; 64], vec![64; 15], vec![32; 4]],
        has_alpha: true,
        gpu_mips: false,
    };
    assert_eq!(first_short_mip(&data), Some((1, 15, 16)));
    data.levels[1].push(64);
    assert_eq!(first_short_mip(&data), None);
    data.levels[0].truncate(63);
    assert_eq!(first_short_mip(&data), Some((0, 63, 64)));
}

#[test]
fn compressed_levels_need_complete_blocks_even_below_four_texels() {
    let mut data = omsi_texture::TextureData {
        width: 8,
        height: 8,
        format: omsi_texture::PixelFormat::Bc1,
        levels: vec![vec![0; 32], vec![0; 8], vec![0; 7]],
        has_alpha: false,
        gpu_mips: false,
    };
    assert_eq!(first_short_mip(&data), Some((2, 7, 8)));
    data.levels[2].push(0);
    assert_eq!(first_short_mip(&data), None);
}

#[test]
fn mip_size_stays_at_one_pixel_for_long_chains() {
    let data = omsi_texture::TextureData {
        width: 1,
        height: 1,
        format: omsi_texture::PixelFormat::Rgba8,
        levels: vec![vec![0; 4]; 33],
        has_alpha: false,
        gpu_mips: false,
    };
    assert_eq!(first_short_mip(&data), None);
}
