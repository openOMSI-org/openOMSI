// The FidelityFX API structures, constants and identifiers below follow AMD's FidelityFX SDK
// headers (https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK, v2.4.0:
// `ffx_api.h`, `ffx_api_types.h`, `dx12/ffx_api_dx12.h`, `vk/ffx_api_vk.h`, `ffx_upscale.h`), which come under this
// licence:
//
// Copyright (C) 2026 Advanced Micro Devices, Inc.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files(the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and /or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions :
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

//! AMD FSR 3 and 4 by way of AMD's FidelityFX API, DirectX 12 or Vulkan: the same inputs as DLSS
//! (`super::Inputs`), and the same sRGB-encoded picture back.

use super::d3d12::{ListRing, game_dir, wide};
use super::vulkan::{VkGpu, VkRing};
use super::{FrameConstants, Inputs};
use anyhow::{Context, Result, anyhow, bail};
use ash::vk;
use omsi_cfg::upscaler_files::Api as Gpu;
use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    LoadLibraryExW,
};
use windows::core::{Interface, PCSTR, PCWSTR};

pub(super) type FfxContext = *mut c_void;

#[repr(C)]
pub(super) struct Header {
    pub(super) kind: u64,
    pub(super) next: *const Header,
}

impl Header {
    pub(super) const fn new(kind: u64) -> Header {
        Header {
            kind,
            next: std::ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Dimensions {
    pub(super) width: u32,
    pub(super) height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Coords {
    pub(super) x: f32,
    pub(super) y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct ResourceDescription {
    kind: u32,
    format: u32,
    width: u32,
    height: u32,
    depth: u32,
    mip_count: u32,
    flags: u32,
    usage: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Resource {
    resource: *mut c_void,
    description: ResourceDescription,
    state: u32,
}

impl Resource {
    pub(super) const NONE: Resource = Resource {
        resource: std::ptr::null_mut(),
        description: ResourceDescription {
            kind: 0,
            format: 0,
            width: 0,
            height: 0,
            depth: 0,
            mip_count: 0,
            flags: 0,
            usage: 0,
        },
        state: 0,
    };
}

#[repr(C)]
pub(super) struct CreateBackendDx12 {
    pub(super) header: Header,
    pub(super) device: *mut c_void,
}

#[repr(C)]
struct CreateBackendVk {
    header: Header,
    device: vk::Device,
    physical_device: vk::PhysicalDevice,
    get_device_proc_addr: vk::PFN_vkGetDeviceProcAddr,
}

#[repr(C)]
pub(super) struct CreateVersion {
    pub(super) header: Header,
    pub(super) version: u32,
}

#[repr(C)]
struct OverrideVersion {
    header: Header,
    version: u64,
}

#[repr(C)]
struct QueryVersions {
    header: Header,
    create_kind: u64,
    device: *const c_void,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const c_char,
}

#[repr(C)]
struct QueryProviderVersion {
    header: Header,
    id: u64,
    name: *const c_char,
}

#[repr(C)]
struct QueryResourceRequirements {
    header: Header,
    required: u64,
    optional: u64,
}

#[repr(C)]
struct VkDeviceContext {
    device: vk::Device,
    physical_device: vk::PhysicalDevice,
    get_device_proc_addr: vk::PFN_vkGetDeviceProcAddr,
}

#[repr(C)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render_size: Dimensions,
    max_upscale_size: Dimensions,
    message: *const c_void,
}

#[repr(C)]
struct DispatchUpscale {
    header: Header,
    command_list: *mut c_void,
    color: Resource,
    depth: Resource,
    motion_vectors: Resource,
    exposure: Resource,
    reactive: Resource,
    transparency_and_composition: Resource,
    output: Resource,
    jitter_offset: Coords,
    motion_vector_scale: Coords,
    render_size: Dimensions,
    upscale_size: Dimensions,
    enable_sharpening: bool,
    sharpness: f32,
    frame_time_delta: f32,
    pre_exposure: f32,
    reset: bool,
    camera_near: f32,
    camera_far: f32,
    camera_fov_vertical: f32,
    view_space_to_meters: f32,
    flags: u32,
}

// (sizes the SDK's headers give on x64: a field out of place fails the build here)
const _: () = {
    assert!(std::mem::size_of::<Resource>() == 48);
    assert!(std::mem::size_of::<CreateVersion>() == 24);
    assert!(std::mem::size_of::<CreateBackendVk>() == 40);
    assert!(std::mem::size_of::<OverrideVersion>() == 24);
    assert!(std::mem::size_of::<QueryVersions>() == 56);
    assert!(std::mem::size_of::<QueryProviderVersion>() == 32);
    assert!(std::mem::size_of::<QueryResourceRequirements>() == 32);
    assert!(std::mem::size_of::<CreateUpscale>() == 48);
    assert!(std::mem::size_of::<DispatchUpscale>() == 432);
    assert!(std::mem::offset_of!(DispatchUpscale, output) == 312);
    assert!(std::mem::offset_of!(DispatchUpscale, flags) == 428);
};

pub(super) const CREATE_BACKEND_DX12: u64 = 0x0000_0002;
const CREATE_BACKEND_VK: u64 = 0x0100_0003;
const QUERY_VERSIONS: u64 = 4;
const OVERRIDE_VERSION: u64 = 5;
const QUERY_PROVIDER_VERSION: u64 = 6;
const CREATE_UPSCALE: u64 = 0x0001_0000;
const DISPATCH_UPSCALE: u64 = 0x0001_0001;
const QUERY_RESOURCE_REQUIREMENTS: u64 = 0x0001_000a;
const INPUT_REACTIVE_MASK: u64 = 1 << 4;
const CREATE_UPSCALE_VERSION: u64 = 0x0001_000b;
const UPSCALER_VERSION: u32 = (4 << 22) | (1 << 12) | 2;
const UPSCALE_DEPTH_INVERTED: u32 = 1 << 3;
const UPSCALE_DYNAMIC_RESOLUTION: u32 = 1 << 6;
const UPSCALE_NON_LINEAR_COLORSPACE: u32 = 1 << 8;
const FORMAT_UNKNOWN: u32 = 0;
const FORMAT_R16G16_FLOAT: u32 = 18;
const FORMAT_R8G8B8A8_UNORM: u32 = 10;
const FORMAT_R8G8B8A8_SRGB: u32 = 12;
const FORMAT_B8G8R8A8_UNORM: u32 = 14;
const FORMAT_B8G8R8A8_SRGB: u32 = 15;
const FORMAT_R32_FLOAT: u32 = 28;
const FORMAT_R16G16B16A16_FLOAT: u32 = 4;
const FORMAT_R10G10B10A2_UNORM: u32 = 17;
const FORMAT_R16_FLOAT: u32 = 21;
pub(super) const STATE_RENDER_TARGET: u32 = 1 << 8;
pub(super) const STATE_DEPTH_ATTACHMENT: u32 = 1 << 9;
const USAGE_UAV: u32 = 1 << 1;
const USAGE_DEPTHTARGET: u32 = 1 << 2;
const TYPE_TEXTURE2D: u32 = 2;

type FnCreateContext = unsafe extern "C" fn(*mut FfxContext, *const Header, *const c_void) -> u32;
type FnDestroyContext = unsafe extern "C" fn(*mut FfxContext, *const c_void) -> u32;
type FnDispatch = unsafe extern "C" fn(*mut FfxContext, *const Header) -> u32;
type FnConfigure = unsafe extern "C" fn(*mut FfxContext, *const Header) -> u32;
type FnQuery = unsafe extern "C" fn(*mut FfxContext, *mut Header) -> u32;

pub(super) struct Api {
    _module: HMODULE,
    pub(super) create_context: FnCreateContext,
    pub(super) destroy_context: FnDestroyContext,
    pub(super) dispatch: FnDispatch,
    pub(super) configure: FnConfigure,
    pub(super) query: FnQuery,
}

// (function pointers into a DLL loaded for the process's lifetime)
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API_DX12: OnceLock<Option<Api>> = OnceLock::new();
static API_VK: OnceLock<Option<Api>> = OnceLock::new();

fn loader_name(gpu: Gpu) -> &'static str {
    match gpu {
        Gpu::Dx12 => "amd_fidelityfx_loader_dx12.dll",
        Gpu::Vulkan => "amd_fidelityfx_loader_vk.dll",
    }
}

fn load_api(gpu: Gpu) -> Result<Api> {
    let loader = game_dir().join(loader_name(gpu));
    let path = wide(&loader);
    let module = unsafe {
        LoadLibraryExW(
            PCWSTR(path.as_ptr()),
            None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
    }
    .with_context(|| format!("opening {}", loader.display()))?;
    fn get<T: Copy>(module: HMODULE, name: &CStr) -> Result<T> {
        let f =
            unsafe { GetProcAddress(module, PCSTR(name.as_ptr().cast())) }.ok_or_else(|| {
                anyhow!(
                    "{} is not exported by AMD's loader DLL",
                    name.to_string_lossy()
                )
            })?;
        Ok(unsafe { std::mem::transmute_copy::<_, T>(&f) })
    }
    Ok(Api {
        create_context: get(module, c"ffxCreateContext")?,
        destroy_context: get(module, c"ffxDestroyContext")?,
        dispatch: get(module, c"ffxDispatch")?,
        configure: get(module, c"ffxConfigure")?,
        query: get(module, c"ffxQuery")?,
        _module: module,
    })
}

pub(super) fn api(gpu: Gpu) -> Result<&'static Api> {
    let cell = match gpu {
        Gpu::Dx12 => &API_DX12,
        Gpu::Vulkan => &API_VK,
    };
    cell.get_or_init(|| match load_api(gpu) {
        Ok(a) => Some(a),
        Err(e) => {
            log::warn!("AMD FidelityFX is not available: {e:#}");
            None
        }
    })
    .as_ref()
    .ok_or_else(|| {
        anyhow!(
            "AMD's FidelityFX loader DLL ({}) could not be opened",
            loader_name(gpu)
        )
    })
}

pub(super) fn check(what: &str, r: u32) -> Result<()> {
    // (FfxApiReturnCodes; newer DLLs may return codes the headers do not list yet)
    const NAMES: [&str; 8] = [
        "ok",
        "error",
        "unknown description type",
        "runtime error",
        "no provider",
        "out of memory",
        "invalid parameter",
        "not supported by this provider",
    ];
    if r == 0 {
        Ok(())
    } else {
        Err(anyhow!(
            "{what}: {} ({r})",
            NAMES.get(r as usize).copied().unwrap_or("unknown code")
        ))
    }
}

fn ffx_format(f: DXGI_FORMAT) -> u32 {
    match f {
        DXGI_FORMAT_B8G8R8A8_UNORM => FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => FORMAT_B8G8R8A8_SRGB,
        DXGI_FORMAT_R8G8B8A8_UNORM => FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => FORMAT_R8G8B8A8_SRGB,
        DXGI_FORMAT_R16G16_FLOAT => FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R16_FLOAT => FORMAT_R16_FLOAT,
        DXGI_FORMAT_D32_FLOAT | DXGI_FORMAT_R32_FLOAT | DXGI_FORMAT_R32_TYPELESS => {
            FORMAT_R32_FLOAT
        }
        _ => FORMAT_UNKNOWN,
    }
}

fn ffx_format_of(f: wgpu::TextureFormat) -> u32 {
    use wgpu::TextureFormat as Tf;
    match f {
        Tf::Bgra8Unorm => FORMAT_B8G8R8A8_UNORM,
        Tf::Bgra8UnormSrgb => FORMAT_B8G8R8A8_SRGB,
        Tf::Rgba8Unorm => FORMAT_R8G8B8A8_UNORM,
        Tf::Rgba8UnormSrgb => FORMAT_R8G8B8A8_SRGB,
        Tf::Rgba16Float => FORMAT_R16G16B16A16_FLOAT,
        Tf::Rgb10a2Unorm => FORMAT_R10G10B10A2_UNORM,
        Tf::Rg16Float => FORMAT_R16G16_FLOAT,
        Tf::R16Float => FORMAT_R16_FLOAT,
        Tf::Depth32Float => FORMAT_R32_FLOAT,
        _ => FORMAT_UNKNOWN,
    }
}

fn resource_vk(t: &wgpu::Texture, state: u32) -> Result<Resource> {
    let image = super::vulkan::image(t)?;
    let depth = t.format().is_depth_stencil_format();
    let mut usage = if depth { USAGE_DEPTHTARGET } else { 0 };
    if t.usage().contains(wgpu::TextureUsages::STORAGE_BINDING) {
        usage |= USAGE_UAV;
    }
    let size = t.size();
    Ok(Resource {
        resource: vk::Handle::as_raw(image) as *mut c_void,
        description: ResourceDescription {
            kind: TYPE_TEXTURE2D,
            format: ffx_format_of(t.format()),
            width: size.width,
            height: size.height,
            depth: size.depth_or_array_layers,
            mip_count: t.mip_level_count(),
            flags: 0,
            usage,
        },
        state,
    })
}

fn resource_on(gpu: Gpu, t: &wgpu::Texture, state: u32) -> Result<Resource> {
    match gpu {
        Gpu::Dx12 => resource(t, state),
        Gpu::Vulkan => resource_vk(t, state),
    }
}

pub(super) fn resource(t: &wgpu::Texture, state: u32) -> Result<Resource> {
    let hal = unsafe { t.as_hal::<wgpu_hal::api::Dx12>() }
        .ok_or_else(|| anyhow!("no Direct3D 12 resource under an FSR texture"))?;
    let raw = unsafe { hal.raw_resource() }.clone();
    drop(hal);
    let desc = unsafe { raw.GetDesc() };
    let mut usage = if matches!(desc.Format, DXGI_FORMAT_D32_FLOAT | DXGI_FORMAT_D16_UNORM) {
        USAGE_DEPTHTARGET
    } else {
        0
    };
    if (desc.Flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS).0 != 0 {
        usage |= USAGE_UAV;
    }
    let resource = raw.as_raw();
    drop(raw);
    Ok(Resource {
        resource,
        description: ResourceDescription {
            kind: TYPE_TEXTURE2D,
            format: ffx_format(desc.Format),
            width: desc.Width as u32,
            height: desc.Height,
            depth: desc.DepthOrArraySize as u32,
            mip_count: desc.MipLevels as u32,
            flags: 0,
            usage,
        },
        state,
    })
}

/// AMD's context for one window size, and what it was created from (AMD may keep pointers into
/// it).
struct UpscaleContext {
    context: Box<FfxContext>,
    display: (u32, u32),
    reactive: bool,
    create: Box<(CreateUpscale, CreateVersion, OverrideVersion)>,
    _backend: BackendDesc,
}

impl UpscaleContext {
    fn fits(&self, display: (u32, u32), render: (u32, u32)) -> bool {
        let max = self.create.0.max_render_size;
        self.display == display && render.0 <= max.width && render.1 <= max.height
    }
}

enum BackendDesc {
    Dx12(Box<CreateBackendDx12>),
    Vulkan(Box<CreateBackendVk>),
}

enum Backend {
    Dx12 {
        device: ID3D12Device,
        ring: ListRing,
    },
    Vulkan {
        gpu: VkGpu,
        ring: VkRing,
    },
}

impl Backend {
    fn gpu(&self) -> Gpu {
        match self {
            Backend::Dx12 { .. } => Gpu::Dx12,
            Backend::Vulkan { .. } => Gpu::Vulkan,
        }
    }

    fn wait(&mut self) {
        match self {
            Backend::Dx12 { ring, .. } => ring.wait(),
            Backend::Vulkan { ring, .. } => ring.wait(),
        }
    }
}

pub struct Upscaler {
    backend: Backend,
    context: Option<UpscaleContext>,
    /// FSR 4 where the card runs it (AMD's own choice of version), else FSR 3 on every card.
    newest: bool,
    label: Option<&'static str>,
}

/// The first number of a version's name: AMD writes `4.1.2`, and `FSR 4.1.2 *` for a driver's.
fn major(name: &str) -> Option<u32> {
    let digits = name.trim_start_matches(|c: char| !c.is_ascii_digit());
    digits
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

fn name_of(name: *const c_char) -> String {
    if name.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned()
}

// (used from the render thread only)
unsafe impl Send for Upscaler {}

impl Upscaler {
    pub(crate) fn wait(&mut self) {
        self.backend.wait();
    }

    pub(crate) fn newest(&self) -> bool {
        self.newest
    }

    /// The FSR that AMD's runtime started, once it has.
    pub(crate) fn label(&self) -> Option<&'static str> {
        self.label
    }

    /// Until the actual provider is known, draw the mask for a possible FSR 3 fallback.
    pub(crate) fn uses_reactive(&self, display: (u32, u32), render: (u32, u32)) -> bool {
        self.context
            .as_ref()
            .is_none_or(|c| !c.fits(display, render) || c.reactive)
    }

    /// The versions AMD's runtime has for this device, newest first.
    fn versions(&self) -> Result<Vec<(u64, String)>> {
        let api = api(self.backend.gpu())?;
        let vulkan = match &self.backend {
            Backend::Vulkan { gpu, .. } => Some(VkDeviceContext {
                device: gpu.device.handle(),
                physical_device: gpu.physical,
                get_device_proc_addr: gpu.get_device_proc_addr,
            }),
            Backend::Dx12 { .. } => None,
        };
        let device = match (&self.backend, &vulkan) {
            (Backend::Dx12 { device, .. }, _) => device.as_raw() as *const c_void,
            (_, Some(v)) => std::ptr::from_ref(v).cast(),
            (_, None) => std::ptr::null(),
        };
        let (mut ids, mut names) = ([0u64; 16], [std::ptr::null(); 16]);
        let mut count = ids.len() as u64;
        let mut query = QueryVersions {
            header: Header::new(QUERY_VERSIONS),
            create_kind: CREATE_UPSCALE,
            device,
            count: &mut count,
            ids: ids.as_mut_ptr(),
            names: names.as_mut_ptr(),
        };
        check("asking for the FSR versions", unsafe {
            (api.query)(std::ptr::null_mut(), &mut query.header)
        })?;
        Ok((ids.into_iter().zip(names))
            .take(count as usize)
            .map(|(id, name)| (id, name_of(name)))
            .collect())
    }

    pub fn load(device: &wgpu::Device, newest: bool) -> Result<Upscaler> {
        let dir = game_dir();
        let backend = if let Some(hal) = unsafe { device.as_hal::<wgpu_hal::api::Dx12>() } {
            let raw = hal.raw_device().clone();
            drop(hal);
            Backend::Dx12 {
                ring: ListRing::new(&raw).context("FSR's command lists")?,
                device: raw,
            }
        } else if let Some(gpu) = VkGpu::of(device) {
            Backend::Vulkan {
                ring: VkRing::new(&gpu).context("FSR's command buffers")?,
                gpu,
            }
        } else {
            bail!("the game is not running on DirectX 12 or Vulkan (Settings: Graphics API)");
        };
        let gpu = backend.gpu();
        let missing = omsi_cfg::upscaler_files::missing(&dir, "fsr3", gpu);
        if !missing.is_empty() {
            bail!(
                "{} not found in {} (they come with AMD's FidelityFX SDK, Kits/FidelityFX/signedbin)",
                missing.join(", "),
                dir.display()
            );
        }
        api(gpu)?;
        log::info!(
            "FSR upscaling: AMD FidelityFX for {gpu:?} loaded from {}",
            dir.display()
        );
        Ok(Upscaler {
            backend,
            context: None,
            newest,
            label: None,
        })
    }

    fn context_for(&mut self, display: (u32, u32), render: (u32, u32)) -> Result<*mut FfxContext> {
        let api = api(self.backend.gpu())?;
        if self
            .context
            .as_ref()
            .is_some_and(|c| !c.fits(display, render))
        {
            self.backend.wait();
            if let Some(mut c) = self.context.take() {
                unsafe { (api.destroy_context)(&mut *c.context, std::ptr::null()) };
            }
        }
        if self.context.is_none() {
            let size = Dimensions {
                width: display.0,
                height: display.1,
            };
            let mut create = Box::new((
                CreateUpscale {
                    header: Header::new(CREATE_UPSCALE),
                    flags: UPSCALE_DEPTH_INVERTED
                        | UPSCALE_NON_LINEAR_COLORSPACE
                        | UPSCALE_DYNAMIC_RESOLUTION,
                    // A lower preset can reuse the context. Reserve only the highest input
                    // resolution seen for this window, even at 4K.
                    max_render_size: Dimensions {
                        width: render.0,
                        height: render.1,
                    },
                    max_upscale_size: size,
                    message: std::ptr::null(),
                },
                CreateVersion {
                    header: Header::new(CREATE_UPSCALE_VERSION),
                    version: UPSCALER_VERSION,
                },
                OverrideVersion {
                    header: Header::new(OVERRIDE_VERSION),
                    version: 0,
                },
            ));
            let backend = match &self.backend {
                Backend::Dx12 { device, .. } => BackendDesc::Dx12(Box::new(CreateBackendDx12 {
                    header: Header::new(CREATE_BACKEND_DX12),
                    device: device.as_raw(),
                })),
                Backend::Vulkan { gpu, .. } => BackendDesc::Vulkan(Box::new(CreateBackendVk {
                    header: Header::new(CREATE_BACKEND_VK),
                    device: gpu.device.handle(),
                    physical_device: gpu.physical,
                    get_device_proc_addr: gpu.get_device_proc_addr,
                })),
            };
            create.1.header.next = match &backend {
                BackendDesc::Dx12(b) => &b.header,
                BackendDesc::Vulkan(b) => &b.header,
            };
            if !self.newest {
                let versions = self.versions()?;
                let (id, _) = (versions.iter())
                    .find(|(_, name)| major(name) == Some(3))
                    .ok_or_else(|| anyhow!("no FSR 3 in AMD's runtime, only {versions:?}"))?;
                create.2.version = *id;
                create.2.header.next = create.1.header.next;
                create.1.header.next = &create.2.header;
            }
            create.0.header.next = &create.1.header;
            let mut context: Box<FfxContext> = Box::new(std::ptr::null_mut());
            check("creating the FSR upscaling context", unsafe {
                (api.create_context)(&mut *context, &create.0.header, std::ptr::null())
            })?;
            let mut running = QueryProviderVersion {
                header: Header::new(QUERY_PROVIDER_VERSION),
                id: 0,
                name: std::ptr::null(),
            };
            let asked = unsafe { (api.query)(&mut *context, &mut running.header) };
            let version = check("asking for the FSR version", asked)
                .map(|()| name_of(running.name))
                .unwrap_or_else(|e| format!("version unknown, {e:#}"));
            self.label = match major(&version).filter(|_| asked == 0) {
                Some(4) => Some("FSR 4"),
                Some(3) => Some("FSR 3"),
                _ => Some("FSR"),
            };
            log::info!("FSR upscaling: {version} for {}x{}", display.0, display.1);
            if self.newest && self.label == Some("FSR 3") {
                log::warn!("FSR 4 does not run on this card and driver: FSR 3 takes its place");
            }
            // Query once per context. Keep the mask for older providers, failures and
            // providers which consume it even as an optional input.
            let mut resources = QueryResourceRequirements {
                header: Header::new(QUERY_RESOURCE_REQUIREMENTS),
                required: 0,
                optional: 0,
            };
            let reactive = self.label != Some("FSR 4")
                || unsafe { (api.query)(&mut *context, &mut resources.header) } != 0
                || (resources.required | resources.optional) & INPUT_REACTIVE_MASK != 0;
            log::info!(
                "FSR upscaling: reactive mask {reactive}, input up to {}x{}",
                render.0,
                render.1
            );
            self.context = Some(UpscaleContext {
                context,
                reactive,
                display,
                create,
                _backend: backend,
            });
        }
        Ok(&mut *self.context.as_mut().expect("made above").context)
    }

    pub fn upscale(
        &mut self,
        queue: &wgpu::Queue,
        inputs: &Inputs,
        c: &FrameConstants,
    ) -> Result<()> {
        let gpu = self.backend.gpu();
        let api = api(gpu)?;
        let context = self.context_for(inputs.output_size, inputs.render_size)?;
        let mut color = resource_on(gpu, inputs.color, STATE_RENDER_TARGET)?;
        color.description.format = match inputs.color.format().remove_srgb_suffix() {
            wgpu::TextureFormat::Bgra8Unorm => FORMAT_B8G8R8A8_UNORM,
            wgpu::TextureFormat::Rgba8Unorm => FORMAT_R8G8B8A8_UNORM,
            f => bail!("FSR upscaling does not take a picture in {f:?}"),
        };
        let depth = resource_on(gpu, inputs.depth, STATE_DEPTH_ATTACHMENT)?;
        let motion_vectors = resource_on(gpu, inputs.motion, STATE_RENDER_TARGET)?;
        let reactive = if self.uses_reactive(inputs.output_size, inputs.render_size) {
            resource_on(gpu, inputs.mask, STATE_RENDER_TARGET)?
        } else {
            Resource::NONE
        };
        let output = resource_on(gpu, inputs.output, STATE_RENDER_TARGET)?;
        let dispatch = |command_list: *mut c_void| {
            let desc = DispatchUpscale {
                header: Header::new(DISPATCH_UPSCALE),
                command_list,
                color,
                depth,
                motion_vectors,
                exposure: Resource::NONE,
                reactive,
                transparency_and_composition: Resource::NONE,
                output,
                jitter_offset: Coords {
                    x: c.jitter[0],
                    y: c.jitter[1],
                },
                motion_vector_scale: Coords { x: 1.0, y: 1.0 },
                render_size: Dimensions {
                    width: inputs.render_size.0,
                    height: inputs.render_size.1,
                },
                upscale_size: Dimensions {
                    width: inputs.output_size.0,
                    height: inputs.output_size.1,
                },
                enable_sharpening: inputs.render_size != inputs.output_size,
                sharpness: 0.3,
                frame_time_delta: c.frame_ms,
                pre_exposure: 1.0,
                reset: c.reset,
                camera_near: c.near,
                camera_far: c.far,
                camera_fov_vertical: c.fov,
                view_space_to_meters: 1.0,
                // (not NON_LINEAR_COLOR_SRGB: with it FSR takes the input to linear and hands it
                // back linear, which is then shown as if it were sRGB, the whole picture too dark)
                flags: 0,
            };
            check("FSR upscaling", unsafe {
                (api.dispatch)(context, &desc.header)
            })
        };
        match &mut self.backend {
            Backend::Dx12 { ring, .. } => {
                let queue_hal = unsafe { queue.as_hal::<wgpu_hal::api::Dx12>() }
                    .ok_or_else(|| anyhow!("no Direct3D 12 queue under wgpu's"))?;
                let raw_queue = queue_hal.as_raw().clone();
                drop(queue_hal);
                let list = ring.begin()?;
                let recorded = dispatch(list.as_raw());
                ring.submit(&raw_queue)?;
                recorded
            }
            Backend::Vulkan { ring, .. } => {
                let raw_queue = super::vulkan::queue(queue)?;
                let buffer = ring.begin()?;
                let recorded = dispatch(vk::Handle::as_raw(buffer) as *mut c_void);
                ring.submit(raw_queue)?;
                recorded
            }
        }
    }
}

impl Drop for Upscaler {
    fn drop(&mut self) {
        self.backend.wait();
        let api = match self.backend.gpu() {
            Gpu::Dx12 => &API_DX12,
            Gpu::Vulkan => &API_VK,
        };
        if let (Some(api), Some(mut c)) = (api.get().and_then(|a| a.as_ref()), self.context.take())
        {
            unsafe { (api.destroy_context)(&mut *c.context, std::ptr::null()) };
        }
    }
}

#[test]
fn a_versions_name_tells_its_number() {
    assert_eq!(major("4.1.2"), Some(4));
    assert_eq!(major("FSR 4.1.2 *"), Some(4));
    assert_eq!(major("3.1.6"), Some(3));
    assert_eq!(major(""), None);
}
