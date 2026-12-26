//! The device as temporal upscaling needs it (`crate::temporal`): which upscaler this adapter
//! can run, and on Vulkan, the device extensions DLSS and FSR 4 need added to wgpu's own.

use crate::RenderOptions;
use crate::temporal::{Temporal, TemporalUpscaler};
use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Whether the Vulkan device was made with what FSR 4 needs: chosen during a drive, it waits for
/// the next start.
static VULKAN_FOR_FSR4: AtomicBool = AtomicBool::new(false);

pub(crate) fn runs_fsr4(device: &wgpu::Device) -> bool {
    device.adapter_info().backend != wgpu::Backend::Vulkan || VULKAN_FOR_FSR4.load(Relaxed)
}

pub(super) fn usable(asked: Option<Temporal>, info: &wgpu::AdapterInfo) -> Option<Temporal> {
    let t = asked?;
    let windows =
        cfg!(windows) && matches!(info.backend, wgpu::Backend::Dx12 | wgpu::Backend::Vulkan);
    let (can, needed) = match t.upscaler {
        TemporalUpscaler::Dlss | TemporalUpscaler::Fsr3 | TemporalUpscaler::Fsr4 => {
            (windows, "DirectX 12 or Vulkan on Windows is needed")
        }
        TemporalUpscaler::MetalFx => (
            cfg!(target_os = "macos") && info.backend == wgpu::Backend::Metal,
            "Metal on a Mac is needed",
        ),
    };
    if can {
        return Some(t);
    }
    log::warn!(
        "{} upscaling asked for, but {} on {:?} cannot do it ({needed}); drawing without it",
        t.upscaler.as_str(),
        info.name,
        info.backend
    );
    None
}

/// What FSR 4's shaders use on Vulkan beside wgpu's own, as AMD's sample turns it on. AMD's
/// runtime goes by what the card has, not by what the device was made with.
const FSR4_EXTENSIONS: [&CStr; 5] = [
    STORAGE_8BIT,
    DEMOTE_TO_HELPER,
    COMPUTE_DERIVATIVES,
    SYNCHRONIZATION_2,
    SHADER_FLOAT8,
];
const STORAGE_8BIT: &CStr = c"VK_KHR_8bit_storage";
const DEMOTE_TO_HELPER: &CStr = c"VK_EXT_shader_demote_to_helper_invocation";
const COMPUTE_DERIVATIVES: &CStr = c"VK_KHR_compute_shader_derivatives";
const SYNCHRONIZATION_2: &CStr = c"VK_KHR_synchronization2";
const SHADER_FLOAT8: &CStr = c"VK_EXT_shader_float8";

pub(super) fn vulkan_extensions(
    temporal: Option<Temporal>,
    adapter: &wgpu::Adapter,
    info: &wgpu::AdapterInfo,
    has_surface: bool,
) -> (Option<Temporal>, Option<Vec<&'static CStr>>) {
    let fsr4 = info.backend == wgpu::Backend::Vulkan
        && temporal.is_some_and(|t| t.upscaler == TemporalUpscaler::Fsr4);
    if !fsr4 {
        return dlss_vulkan(temporal, adapter, info, has_surface);
    }
    let have = adapter_extensions(adapter).unwrap_or_default();
    let wanted = (FSR4_EXTENSIONS.into_iter())
        .filter(|w| have.iter().any(|h| h.as_c_str() == *w))
        .collect();
    log::info!("FSR 4 on Vulkan: the device is made with {wanted:?}");
    VULKAN_FOR_FSR4.store(true, Relaxed);
    (temporal, Some(wanted))
}

fn dlss_vulkan(
    temporal: Option<Temporal>,
    adapter: &wgpu::Adapter,
    info: &wgpu::AdapterInfo,
    has_surface: bool,
) -> (Option<Temporal>, Option<Vec<&'static CStr>>) {
    let Some(t) = temporal
        .filter(|t| t.upscaler == TemporalUpscaler::Dlss && info.backend == wgpu::Backend::Vulkan)
    else {
        return (temporal, None);
    };
    if !has_surface {
        log::warn!("dlss upscaling is off on Vulkan without a presentation surface");
        return (None, None);
    }
    let wanted = match crate::temporal::dlss_vulkan_extensions() {
        Ok(e) => e,
        Err(e) => {
            log::warn!("dlss upscaling is off on Vulkan: {e:#}");
            return (None, None);
        }
    };
    let missing: Vec<String> = match adapter_extensions(adapter) {
        Some(have) => wanted
            .iter()
            .filter(|w| !have.iter().any(|h| h.as_c_str() == **w))
            .map(|w| w.to_string_lossy().into_owned())
            .collect(),
        None => vec!["(the adapter's extension list)".into()],
    };
    if !missing.is_empty() {
        crate::temporal::dlss_vulkan_abandon();
        log::warn!(
            "dlss upscaling is off: {} lacks the Vulkan extensions DLSS needs ({}); a newer driver, or DirectX 12, may have them",
            info.name,
            missing.join(", ")
        );
        return (None, None);
    }
    log::info!(
        "DLSS on Vulkan: the device is made with {}",
        wanted
            .iter()
            .map(|w| w.to_string_lossy())
            .collect::<Vec<_>>()
            .join(", ")
    );
    (Some(t), Some(wanted))
}

/// The device as wgpu makes it, when the driver refuses the upscaler's extensions: FSR 3 for
/// FSR 4, and no DLSS rather than no picture.
pub(super) fn without_extensions(options: RenderOptions, e: &anyhow::Error) -> RenderOptions {
    if let Some(t) = options.temporal.filter(|t| t.upscaler.is_fsr()) {
        log::warn!("FSR 4 is off, FSR 3 takes its place: {e:#}");
        VULKAN_FOR_FSR4.store(false, Relaxed);
        return RenderOptions {
            temporal: Some(Temporal {
                upscaler: TemporalUpscaler::Fsr3,
                ..t
            }),
            ..options
        };
    }
    crate::temporal::dlss_vulkan_abandon();
    log::warn!("dlss upscaling is off: {e:#}");
    RenderOptions {
        temporal: None,
        msaa: options.msaa_fallback.max(1),
        ..options
    }
}

#[cfg(windows)]
fn adapter_extensions(adapter: &wgpu::Adapter) -> Option<Vec<std::ffi::CString>> {
    let hal = unsafe { adapter.as_hal::<wgpu_hal::api::Vulkan>() }?;
    let instance = hal.shared_instance().raw_instance();
    let props =
        unsafe { instance.enumerate_device_extension_properties(hal.raw_physical_device()) }
            .ok()?;
    Some(
        props
            .iter()
            .filter_map(|p| p.extension_name_as_c_str().ok().map(CStr::to_owned))
            .collect(),
    )
}

#[cfg(not(windows))]
fn adapter_extensions(_adapter: &wgpu::Adapter) -> Option<Vec<std::ffi::CString>> {
    None
}

/// `VkPhysicalDeviceShaderFloat8FeaturesEXT`, newer than ash 0.38.
#[cfg(windows)]
#[repr(C)]
struct ShaderFloat8Features {
    s_type: ash::vk::StructureType,
    p_next: *mut std::ffi::c_void,
    shader_float8: ash::vk::Bool32,
    shader_float8_cooperative_matrix: ash::vk::Bool32,
}

#[cfg(windows)]
impl Default for ShaderFloat8Features {
    fn default() -> Self {
        ShaderFloat8Features {
            s_type: ash::vk::StructureType::from_raw(1_000_567_000),
            p_next: std::ptr::null_mut(),
            shader_float8: ash::vk::FALSE,
            shader_float8_cooperative_matrix: ash::vk::FALSE,
        }
    }
}

#[cfg(windows)]
unsafe impl ash::vk::ExtendsPhysicalDeviceFeatures2 for ShaderFloat8Features {}
#[cfg(windows)]
unsafe impl ash::vk::ExtendsDeviceCreateInfo for ShaderFloat8Features {}

/// What the card has of one extension's features, to be turned on as it is (made once a run).
#[cfg(windows)]
fn supported<T: Default + ash::vk::ExtendsPhysicalDeviceFeatures2 + 'static>(
    instance: &ash::Instance,
    gpu: ash::vk::PhysicalDevice,
    wanted: bool,
) -> Option<&'static mut T> {
    wanted.then(|| {
        let features = Box::into_raw(Box::new(T::default()));
        let mut all = ash::vk::PhysicalDeviceFeatures2::default();
        unsafe {
            all = all.push_next(&mut *features);
            instance.get_physical_device_features2(gpu, &mut all);
            &mut *features
        }
    })
}

#[cfg(windows)]
pub(super) fn open_with(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
    extensions: Vec<&'static CStr>,
) -> anyhow::Result<(wgpu::Device, wgpu::Queue)> {
    use anyhow::{Context, anyhow};
    let hal = unsafe { adapter.as_hal::<wgpu_hal::api::Vulkan>() }
        .ok_or_else(|| anyhow!("not a Vulkan adapter"))?;
    // (DLSS's and FSR 4's Vulkan 1.2 features, `streamline::VULKAN_FEATURES`: timeline semaphores wgpu
    // turns on itself; descriptor indexing and buffer device addresses chained here, as far as
    // the adapter has them, unless wgpu chains its own for features of its - made once a run)
    use ash::vk;
    let instance = hal.shared_instance().raw_instance();
    let mut indexing = vk::PhysicalDeviceDescriptorIndexingFeatures::default();
    let mut addresses = vk::PhysicalDeviceBufferDeviceAddressFeatures::default();
    {
        let mut all = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut indexing)
            .push_next(&mut addresses);
        unsafe { instance.get_physical_device_features2(hal.raw_physical_device(), &mut all) };
    }
    let wgpu_indexing = desc.required_features.intersects(
        wgpu::Features::TEXTURE_BINDING_ARRAY
            | wgpu::Features::BUFFER_BINDING_ARRAY
            | wgpu::Features::STORAGE_RESOURCE_BINDING_ARRAY
            | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
            | wgpu::Features::STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING
            | wgpu::Features::UNIFORM_BUFFER_BINDING_ARRAYS
            | wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY,
    );
    let wgpu_addresses = desc
        .required_features
        .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY);
    let indexing: Option<&'static mut vk::PhysicalDeviceDescriptorIndexingFeatures<'static>> =
        (!wgpu_indexing).then(|| {
            indexing.p_next = std::ptr::null_mut();
            Box::leak(Box::new(indexing))
        });
    let addresses: Option<&'static mut vk::PhysicalDeviceBufferDeviceAddressFeatures<'static>> =
        (!wgpu_addresses && addresses.buffer_device_address == vk::TRUE).then(|| {
            Box::leak(Box::new(
                vk::PhysicalDeviceBufferDeviceAddressFeatures::default()
                    .buffer_device_address(true),
            ))
        });
    let (all, gpu) = (instance, hal.raw_physical_device());
    let has = |name: &CStr| extensions.contains(&name);
    let bytes = supported::<vk::PhysicalDevice8BitStorageFeatures>(all, gpu, has(STORAGE_8BIT));
    let demote = supported::<vk::PhysicalDeviceShaderDemoteToHelperInvocationFeatures>(
        all,
        gpu,
        has(DEMOTE_TO_HELPER),
    );
    // (the KHR structure is NVIDIA's, promoted: the same type number and fields)
    let derivatives = supported::<vk::PhysicalDeviceComputeShaderDerivativesFeaturesNV>(
        all,
        gpu,
        has(COMPUTE_DERIVATIVES),
    );
    let sync2 =
        supported::<vk::PhysicalDeviceSynchronization2Features>(all, gpu, has(SYNCHRONIZATION_2));
    let float8 = supported::<ShaderFloat8Features>(all, gpu, has(SHADER_FLOAT8));
    let add = move |args: wgpu_hal::vulkan::CreateDeviceCallbackArgs<'_, '_, '_>| {
        for e in &extensions {
            if !args.extensions.contains(e) {
                args.extensions.push(e);
            }
        }
        macro_rules! chain {
            ($($features:ident),*) => {$(
                if let Some(f) = $features {
                    *args.create_info = std::mem::take(args.create_info).push_next(f);
                }
            )*};
        }
        chain!(
            indexing,
            addresses,
            bytes,
            demote,
            derivatives,
            sync2,
            float8
        );
    };
    let open = unsafe {
        hal.open_with_callback(
            desc.required_features,
            &desc.required_limits,
            &desc.memory_hints,
            Some(Box::new(add)),
        )
    }
    .map_err(|e| anyhow!("{e}"))
    .context("opening the Vulkan device with the upscaler's extensions")?;
    drop(hal);
    unsafe { adapter.create_device_from_hal(open, desc) }
        .context("request_device (Vulkan, with the upscaler's extensions)")
}

#[cfg(not(windows))]
pub(super) fn open_with(
    _adapter: &wgpu::Adapter,
    _desc: &wgpu::DeviceDescriptor<'_>,
    _extensions: Vec<&'static CStr>,
) -> anyhow::Result<(wgpu::Device, wgpu::Queue)> {
    anyhow::bail!("DLSS and FSR are Windows-only")
}
