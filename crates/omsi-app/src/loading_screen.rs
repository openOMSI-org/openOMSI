//! Loading visuals and their operation-scoped resources.

mod background;
mod canvas;
mod gpu;
#[cfg(any(windows, target_os = "linux", target_os = "android"))]
mod native;

use std::time::{Duration, Instant};

pub(crate) const FRAME_INTERVAL: Duration = Duration::from_nanos(33_333_334);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    Indeterminate,
    Measured { done: u32, total: u32 },
}

impl Progress {
    pub(crate) fn count(done: usize, total: usize) -> Self {
        canvas::fitted_progress(
            done.min(u32::MAX as usize) as u32,
            total.min(u32::MAX as usize) as u32,
        )
    }

    fn bar(self, elapsed: Duration) -> (f32, f32) {
        match self {
            Self::Indeterminate => {
                let position = (elapsed.as_secs_f32() % 2.0) / 2.0;
                let left = position * 1.22 - 0.22;
                (left.max(0.0), (left + 0.22).min(1.0) - left.max(0.0))
            }
            Self::Measured { done, total } => (0.0, done as f32 / total as f32),
        }
    }

    fn label(self) -> String {
        match self {
            Self::Indeterminate => "—".into(),
            Self::Measured { done, total } => {
                format!("{}%", u64::from(done) * 100 / u64::from(total))
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Phase {
    Bootstrap,
    Shaders,
    Map,
    Session,
    Graphics,
    Room,
}

impl Phase {
    fn caption(self) -> &'static str {
        match self {
            Self::Bootstrap => "BOOTSTRAP",
            Self::Shaders => "SHADER COMPILATION",
            Self::Map => "MAP LOADING",
            Self::Session => "GAME RESOURCES",
            Self::Graphics => "GRAPHICS SETTINGS",
            Self::Room => "MULTIPLAYER",
        }
    }
}

pub(crate) struct LoadingVisualState {
    pub(crate) phase: Phase,
    pub(crate) status: String,
    pub(crate) detail: String,
    pub(crate) progress: Progress,
    pub(crate) backend: Option<wgpu::Backend>,
}

struct Active {
    visual: LoadingVisualState,
    start: Instant,
    last: Option<Instant>,
    canvas: canvas::Canvas,
    backgrounds: Option<background::Backgrounds>,
}

#[derive(Default)]
pub(crate) struct LoadingScreenController {
    active: Option<Active>,
    surface: Option<gpu::Presenter>,
    #[cfg(any(windows, target_os = "linux", target_os = "android"))]
    native: Option<native::Presenter>,
}

impl LoadingScreenController {
    pub(crate) fn update(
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
        self.active = Some(Active {
            visual,
            start: Instant::now(),
            last: None,
            canvas: canvas::Canvas::new(),
            backgrounds: None,
        });
    }

    pub(crate) fn needs_backend(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.visual.backend.is_none())
    }

    pub(crate) fn set_backend(&mut self, backend: wgpu::Backend) {
        if let Some(active) = &mut self.active {
            active.visual.backend = Some(backend);
        }
    }

    pub(crate) fn next_frame(&self) -> Option<Instant> {
        self.active.as_ref().map(|active| {
            active
                .last
                .map_or(active.start, |last| last + FRAME_INTERVAL)
        })
    }

    pub(crate) fn finish(&mut self) {
        *self = Self::default();
    }

    /// Release the software drawable before configuring the WGPU swap chain.
    pub(crate) fn release_native(&mut self) {
        #[cfg(any(windows, target_os = "linux", target_os = "android"))]
        {
            self.native = None;
        }
        if let Some(active) = &mut self.active {
            active.last = None;
        }
    }

    pub(crate) fn start_native(&mut self, window: std::sync::Arc<winit::window::Window>) -> bool {
        #[cfg(any(windows, target_os = "linux", target_os = "android"))]
        {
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

    pub(crate) fn present_native(&mut self, window: &winit::window::Window) -> bool {
        #[cfg(any(windows, target_os = "linux", target_os = "android"))]
        if let (Some(native), Some(active)) = (&mut self.native, &mut self.active) {
            if let Some(pixels) = active.frame(window) {
                match native.present(pixels, window) {
                    Ok(drawn) => return drawn,
                    Err(error) => log::debug!("loading screen: native present: {error}"),
                }
            }
        }
        let _ = window;
        false
    }

    pub(crate) fn present(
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
        let Some(pixels) = active.frame(window) else {
            return false;
        };
        self.surface
            .get_or_insert_with(|| gpu::Presenter::new(device, format))
            .present(surface, device, queue, window, pixels)
    }

    pub(crate) fn save_screenshot(&self, path: &std::path::Path) {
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

    pub(crate) fn reset_presenter(&mut self) {
        self.surface = None;
        if let Some(active) = &mut self.active {
            active.last = None;
        }
    }
}

impl Active {
    fn frame(&mut self, window: &winit::window::Window) -> Option<&image::RgbaImage> {
        let now = Instant::now();
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < FRAME_INTERVAL)
        {
            return None;
        }
        let size = crate::platform::surface_size(window);
        if size.width == 0 || size.height == 0 {
            self.last = Some(now);
            return None;
        }
        self.last = Some(now);
        let backgrounds = self.backgrounds.as_mut();
        let pixels = self.canvas.draw(
            size.width,
            size.height,
            &self.visual,
            now.duration_since(self.start),
            now,
            backgrounds,
        );
        // The first frame starts with a solid background, then decoding begins off-thread.
        if self.backgrounds.is_none() {
            self.backgrounds = Some(background::Backgrounds::new(
                omsi_cfg::folders::user_dir().map(|root| root.join("LoadingBackgrounds")),
                now,
            ));
        }
        Some(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_countable_work_can_show_a_percentage() {
        assert_eq!(Progress::count(0, 0), Progress::Indeterminate);
        assert_eq!(Progress::count(1, 4).label(), "25%");
        assert_eq!(Progress::count(5, 4).label(), "100%");
        assert_eq!(Progress::Indeterminate.label(), "—");
    }
}
