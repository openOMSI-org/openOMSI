//! GPU array path selection for downlevel/ANGLE devices during renderer creation.
use super::{ARRAY_PATH, ArrayPath, camera_layout_entries, material_layout_entries};

pub(super) fn select_array_path(
    adapter: &wgpu::Adapter,
    limits: &wgpu::Limits,
    info: &wgpu::AdapterInfo,
) {
    // the per-draw arrays as storage buffers where the device reads them in a vertex
    // shader (three there, two lights arrays in a fragment shader), else as textures;
    // OMSI_GPU_ARRAYS=textures|nostorage|lighttextures takes those paths on any device
    let downlevel = adapter.get_downlevel_capabilities();
    let path = match omsi_cfg::flags::OMSI_GPU_ARRAYS.var() {
        Some("textures") => ArrayPath::VertexTextures,
        Some("nostorage") => ArrayPath::NoStorage,
        Some("lighttextures") => ArrayPath::LightTextures,
        _ => device_path(&downlevel, limits),
    };
    ARRAY_PATH.store(path as u8, std::sync::atomic::Ordering::Relaxed);
    match path {
        ArrayPath::Storage => {}
        ArrayPath::VertexTextures => log::warn!(
            "{}: no storage buffers in vertex shaders; the scene's arrays are read from textures",
            info.name
        ),
        ArrayPath::NoStorage => log::warn!(
            "{}: no storage buffers; the scene's arrays are read from textures and the lamps light no pixels of their own",
            info.name
        ),
        ArrayPath::LightTextures => log::info!(
            "{}: no storage buffers; the scene's arrays and its lamps are read from textures",
            info.name
        ),
    }
}

fn device_path(downlevel: &wgpu::DownlevelCapabilities, limits: &wgpu::Limits) -> ArrayPath {
    use wgpu::DownlevelFlags as Has;
    let storage = limits.max_storage_buffers_per_shader_stage;
    let has = |flag| downlevel.flags.contains(flag);
    // (the draw list and the lamps' grid are arrays of u32, 4 bytes, which ANGLE on Vulkan
    // cannot bind as storage buffers in any stage: an Exynos' Xclipse #1857, a Mali #5283)
    if !has(Has::FRAGMENT_STORAGE) || !has(Has::BUFFER_BINDINGS_NOT_16_BYTE_ALIGNED) || storage < 2
    {
        without_storage(&downlevel.limits, limits)
    } else if !has(Has::VERTEX_STORAGE) || storage < 3 {
        ArrayPath::VertexTextures
    } else {
        ArrayPath::Storage
    }
}

fn without_storage(downlevel: &wgpu::DownlevelLimits, limits: &wgpu::Limits) -> ArrayPath {
    if !cfg!(target_os = "android") && lamps_fit(downlevel, limits) {
        ArrayPath::LightTextures
    } else {
        ArrayPath::NoStorage
    }
}

pub(crate) fn lamps_fit(downlevel: &wgpu::DownlevelLimits, limits: &wgpu::Limits) -> bool {
    let entries = [
        camera_layout_entries(ArrayPath::LightTextures, true),
        material_layout_entries(),
    ]
    .concat();
    let textures = |stage: Option<wgpu::ShaderStages>| {
        entries
            .iter()
            .filter(|e| {
                matches!(e.ty, wgpu::BindingType::Texture { .. })
                    && stage.is_none_or(|s| e.visibility.contains(s))
            })
            .count() as u32
    };
    textures(None) <= downlevel.max_sampled_textures_per_pipeline_layout
        && textures(Some(wgpu::ShaderStages::VERTEX))
            <= limits.max_sampled_textures_per_shader_stage
        && textures(Some(wgpu::ShaderStages::FRAGMENT))
            <= limits.max_sampled_textures_per_shader_stage
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::DownlevelFlags as Has;

    fn path_without(missing: Has) -> ArrayPath {
        let downlevel = wgpu::DownlevelCapabilities {
            flags: Has::all() - missing,
            ..Default::default()
        };
        device_path(&downlevel, &wgpu::Limits::default())
    }

    #[test]
    fn a_device_that_binds_no_4_byte_arrays_gets_no_storage_buffers_in_any_stage() {
        let unaligned = Has::BUFFER_BINDINGS_NOT_16_BYTE_ALIGNED;
        assert!(path_without(unaligned).no_storage(), "Xclipse on ANGLE");
        assert!(
            path_without(unaligned | Has::VERTEX_STORAGE).no_storage(),
            "Mali on ANGLE"
        );
    }

    #[test]
    fn other_devices_keep_the_storage_buffers_they_have() {
        assert!(path_without(Has::empty()) == ArrayPath::Storage);
        assert!(path_without(Has::VERTEX_STORAGE) == ArrayPath::VertexTextures);
        assert!(path_without(Has::FRAGMENT_STORAGE).no_storage());
    }
}
