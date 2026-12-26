//! Native Streamline backends and the common-plugin hooks for Vulkan presentation.

use anyhow::{Context, Result, bail};
use ash::vk;
use windows::Win32::Foundation::HMODULE;

use super::{ListRing, Runtime, VkRing, feature_fn};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain;

pub(super) enum Backend {
    Dx12 {
        ring: ListRing,
        pacer: Option<IDXGISwapChain>,
    },
    Vulkan {
        ring: VkRing,
        present: Hooks,
    },
}

impl Backend {
    pub(super) fn wait(&mut self) {
        match self {
            Backend::Dx12 { ring, .. } => ring.wait(),
            Backend::Vulkan { ring, .. } => ring.wait(),
        }
    }
}

const FEATURE_COMMON: u32 = u32::MAX;
type BeforePresent =
    unsafe extern "C" fn(vk::Queue, *const vk::PresentInfoKHR<'_>, *mut bool) -> vk::Result;
type AfterPresent = unsafe extern "C" fn() -> vk::Result;

pub(super) struct Hooks {
    before: BeforePresent,
    after: AfterPresent,
}

impl Hooks {
    pub(super) fn load(module: HMODULE) -> Result<Self> {
        // Streamline 2.14.1's sl.common exports these through slGetFeatureFunction.
        let before = feature_fn(module, FEATURE_COMMON, c"slHookVkPresent")?;
        let after = feature_fn(module, FEATURE_COMMON, c"slHookVkAfterPresent")?;
        Ok(Self {
            // SAFETY: The named sl.common hooks use these signatures (see sl_hooks.h).
            before: unsafe { std::mem::transmute::<_, BeforePresent>(before) },
            after: unsafe { std::mem::transmute::<_, AfterPresent>(after) },
        })
    }

    fn begin(&self, surface: &wgpu::Surface<'_>, queue: &wgpu::Queue) -> Result<bool> {
        let queue = super::super::vulkan::queue(queue)?;
        // The frame is already acquired. Release the HAL guard before wgpu presents it.
        let swapchain = unsafe { surface.as_hal::<wgpu_hal::api::Vulkan>() }
            .and_then(|hal| hal.raw_native_swapchain())
            .context("the window has no native Vulkan swap chain")?;
        let swapchains = [swapchain];
        let info = vk::PresentInfoKHR::default().swapchains(&swapchains);
        let mut skip = false;
        // sl.common reads only the swap-chain handle from PresentInfo. The real present
        // info, including image index and wait semaphores, belongs to wgpu.
        let status = unsafe { (self.before)(queue, &info, &mut skip) };
        if status != vk::Result::SUCCESS {
            bail!("slHookVkPresent returned {status:?}");
        }
        Ok(skip)
    }
}

impl Runtime {
    pub(crate) fn present(
        &self,
        surface: &wgpu::Surface<'_>,
        queue: &wgpu::Queue,
        frame: wgpu::SurfaceTexture,
    ) -> Result<()> {
        let Backend::Vulkan { present, .. } = &self.backend else {
            frame.present();
            return Ok(());
        };
        let before = present.begin(surface, queue);
        if matches!(before, Ok(true)) {
            bail!("Streamline declined the Vulkan presentation");
        }
        frame.present();
        before?;
        let status = unsafe { (present.after)() };
        if status != vk::Result::SUCCESS {
            bail!("slHookVkAfterPresent returned {status:?}");
        }
        Ok(())
    }
}
