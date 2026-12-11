//! Loading visuals and their operation-scoped resources.

mod gpu;
#[cfg(any(windows, target_os = "linux", target_os = "android"))]
mod native;

use crate::{Backgrounds, Canvas, GraphicsBackend, LoadingVisualState, Phase, Progress};
use std::time::{Duration, Instant};

pub const FRAME_INTERVAL: Duration = Duration::from_nanos(33_333_334);

struct Active {
    visual: LoadingVisualState,
    start: Instant,
    last: Option<Instant>,
    canvas: Canvas,
    backgrounds: Option<Backgrounds>,
    background_offset: usize,
}

#[derive(Default)]
pub struct LoadingScreenController {
    active: Option<Active>,
    background_dir: Option<std::path::PathBuf>,
    next_background: usize,
    surface: Option<gpu::Presenter>,
    #[cfg(any(windows, target_os = "linux", target_os = "android"))]
    native: Option<native::Presenter>,
}

impl LoadingScreenController {
    pub fn new(background_dir: Option<std::path::PathBuf>) -> Self {
        let next_background = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        Self {
            background_dir,
            next_background,
            ..Self::default()
        }
    }

    pub fn update(
        &mut self,
        phase: Phase,
        status: impl Into<String>,
        detail: impl Into<String>,
        progress: Progress,
    ) {
        let visual = LoadingVisualState {
            phase,
            status: status.into(),
            detail: detail.into(),
            progress,
            backend: self
                .active
                .as_ref()
                .and_then(|active| active.visual.backend),
        };
        if let Some(active) = &mut self.active {
            active.visual = visual;
            return;
        }
        let background_offset = self.next_background;
        self.next_background = self.next_background.wrapping_add(1);
        self.active = Some(Active {
            visual,
            start: Instant::now(),
            last: None,
            canvas: Canvas::new(),
            backgrounds: None,
            background_offset,
        });
    }

    pub fn needs_backend(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.visual.backend.is_none())
    }

    pub fn set_backend(&mut self, backend: wgpu::Backend) {
        if let Some(active) = &mut self.active {
            active.visual.backend = Some(match backend {
                wgpu::Backend::Vulkan => GraphicsBackend::Vulkan,
                wgpu::Backend::Dx12 => GraphicsBackend::Dx12,
                wgpu::Backend::Metal => GraphicsBackend::Metal,
                wgpu::Backend::Gl => GraphicsBackend::Gl,
                _ => GraphicsBackend::Other,
            });
        }
    }

    pub fn next_frame(&self) -> Option<Instant> {
        self.active.as_ref().map(|active| {
            active
                .last
                .map_or(active.start, |last| last + FRAME_INTERVAL)
        })
    }

    pub fn finish(&mut self) {
        self.active = None;
        self.surface = None;
        #[cfg(any(windows, target_os = "linux", target_os = "android"))]
        {
            self.native = None;
        }
    }

    /// Release the software drawable before configuring the WGPU swap chain.
    pub fn release_native(&mut self) {
        #[cfg(any(windows, target_os = "linux", target_os = "android"))]
        {
            self.native = None;
        }
        if let Some(active) = &mut self.active {
            active.last = None;
        }
    }

    pub fn start_native(&mut self, window: std::sync::Arc<winit::window::Window>) -> bool {
        #[cfg(any(windows, target_os = "linux", target_os = "android"))]
        {
            let size = surface_size(&window);
            if size.width == 0
                || size.height == 0
                || u64::from(size.width) * u64::from(size.height) > 3840 * 2160
            {
                return false;
            }
            self.native = match native::Presenter::new(window) {
                Ok(presenter) => Some(presenter),
                Err(error) => {
                    log::debug!("loading screen: native drawable unavailable: {error}");
                    None
                }
            };
            self.native.is_some()
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
        {
            let _ = window;
            false
        }
    }

    pub fn present_native(&mut self, window: &winit::window::Window) -> bool {
        #[cfg(any(windows, target_os = "linux", target_os = "android"))]
        if let (Some(native), Some(active)) = (&mut self.native, &mut self.active) {
            if let Some(pixels) = active.frame(window, self.background_dir.as_ref()) {
                match native.present(pixels, window) {
                    Ok(drawn) => return drawn,
                    Err(error) => log::debug!("loading screen: native present: {error}"),
                }
            }
        }
        let _ = window;
        false
    }

    pub fn present(
        &mut self,
        surface: &mut omsi_render::SurfaceState<'_>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        window: &winit::window::Window,
    ) -> bool {
        let Some(active) = &mut self.active else {
            return false;
        };
        let Some(pixels) = active.frame(window, self.background_dir.as_ref()) else {
            return false;
        };
        self.surface
            .get_or_insert_with(|| gpu::Presenter::new(device, format))
            .present(surface, device, queue, window, pixels)
    }

    pub fn save_screenshot(&self, path: &std::path::Path) {
        if let Some(active) = &self.active {
            match active.canvas.save(path) {
                Ok(()) => log::info!("input script: loading screen written to {}", path.display()),
                Err(error) => log::warn!(
                    "input script: {} could not be written: {error}",
                    path.display()
                ),
            }
        }
    }

    pub fn reset_presenter(&mut self) {
        self.surface = None;
        if let Some(active) = &mut self.active {
            active.last = None;
        }
    }
}

impl Active {
    fn frame(
        &mut self,
        window: &winit::window::Window,
        backgrounds_dir: Option<&std::path::PathBuf>,
    ) -> Option<&image::RgbaImage> {
        let now = Instant::now();
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < FRAME_INTERVAL)
        {
            return None;
        }
        let size = surface_size(window);
        if size.width == 0 || size.height == 0 {
            self.last = Some(now);
            return None;
        }
        self.last = Some(now);
        let backgrounds = self.backgrounds.as_mut();
        let pixels = self.canvas.draw(
            size.width,
            size.height,
            window.fullscreen().is_some(),
            &self.visual,
            now.duration_since(self.start),
            now,
            backgrounds,
        );
        // The first frame starts with a solid background, then decoding begins off-thread.
        if self.backgrounds.is_none() {
            self.backgrounds = Some(Backgrounds::new(
                backgrounds_dir.cloned(),
                now,
                self.background_offset,
            ));
        }
        Some(pixels)
    }
}

fn surface_size(window: &winit::window::Window) -> winit::dpi::PhysicalSize<u32> {
    if cfg!(target_os = "ios") {
        window.outer_size()
    } else {
        window.inner_size()
    }
}
