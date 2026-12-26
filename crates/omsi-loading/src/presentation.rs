//! Loading visuals and their operation-scoped resources.

mod gpu;
// Android's software drawing can keep its native window connected to the CPU producer
// after softbuffer is dropped. Let WGPU own the window from its first frame there.
#[cfg(any(windows, target_os = "linux"))]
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
    /// The loading map's folder and its own pictures, once the map is known (#4813).
    map_dir: Option<std::path::PathBuf>,
    map_pictures: Vec<std::path::PathBuf>,
}

#[derive(Default)]
pub struct LoadingScreenController {
    active: Option<Active>,
    user_dir: Option<std::path::PathBuf>,
    /// The cache folder chosen for this installation (#2906), when it is not
    /// `<user_dir>/cache`.
    cache_dir: Option<std::path::PathBuf>,
    tip_translator: Option<fn(&str) -> String>,
    surface: Option<gpu::Presenter>,
    #[cfg(any(windows, target_os = "linux"))]
    native: Option<native::Presenter>,
}

impl LoadingScreenController {
    pub fn new(user_dir: Option<std::path::PathBuf>) -> Self {
        Self {
            user_dir,
            ..Self::default()
        }
    }

    /// Keep the downloaded loading pictures in this cache folder rather than in
    /// `<user_dir>/cache` (#2906).
    pub fn with_cache_dir(mut self, cache_dir: Option<std::path::PathBuf>) -> Self {
        self.cache_dir = cache_dir;
        self
    }

    pub fn with_tip_translator(mut self, translate: fn(&str) -> String) -> Self {
        self.tip_translator = Some(translate);
        self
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
        self.active = Some(Active {
            visual,
            start: Instant::now(),
            last: None,
            canvas: Canvas::with_tip_translator(self.tip_translator.unwrap_or(str::to_owned)),
            backgrounds: None,
            map_dir: None,
            map_pictures: Vec::new(),
        });
    }

    /// The map being loaded: its own `loading*.png` pictures, if it has any, replace the
    /// photos from the next frame on (#4813).
    pub fn set_map_dir(&mut self, map_dir: &std::path::Path) {
        let Some(active) = &mut self.active else {
            return;
        };
        if active.map_dir.as_deref() == Some(map_dir) {
            return;
        }
        active.map_dir = Some(map_dir.to_path_buf());
        let pictures = crate::background::map_pictures(map_dir);
        // (a map without pictures after one with them: the photos again; the same pictures
        // under another spelling of the folder: no new start)
        if pictures != active.map_pictures {
            active.map_pictures = pictures;
            active.backgrounds = None;
        }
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
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.native = None;
        }
    }

    /// Release the software drawable before configuring the WGPU swap chain.
    pub fn release_native(&mut self) {
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.native = None;
        }
        if let Some(active) = &mut self.active {
            active.last = None;
        }
    }

    pub fn start_native(&mut self, window: std::sync::Arc<winit::window::Window>) -> bool {
        #[cfg(any(windows, target_os = "linux"))]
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
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = window;
            false
        }
    }

    pub fn present_native(&mut self, window: &winit::window::Window) -> bool {
        #[cfg(any(windows, target_os = "linux"))]
        if let (Some(native), Some(active)) = (&mut self.native, &mut self.active) {
            if let Some(pixels) =
                active.frame(window, self.user_dir.as_ref(), self.cache_dir.as_ref())
            {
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
        let Some(pixels) = active.frame(window, self.user_dir.as_ref(), self.cache_dir.as_ref())
        else {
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
        user_dir: Option<&std::path::PathBuf>,
        cache_dir: Option<&std::path::PathBuf>,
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
                user_dir.cloned(),
                cache_dir.cloned(),
                self.map_pictures.clone(),
                now,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::map_pictures;

    fn temp_map(name: &str, pictures: &[&str]) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("omsi-loading-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for picture in pictures {
            std::fs::write(dir.join(picture), b"x").unwrap();
        }
        dir
    }

    /// A map without pictures after one with them shows the photos again: the
    /// picture list resets (and any started backgrounds with it), while the same
    /// map named again starts nothing anew (#4813).
    #[test]
    fn switching_from_a_pictured_map_to_an_empty_one_starts_the_photos_again() {
        let pictured = temp_map("pictured", &["loading.png"]);
        let empty = temp_map("empty", &[]);
        let mut controller = LoadingScreenController::new(None);
        controller.update(Phase::Map, "Opening map", "", Progress::Indeterminate);

        controller.set_map_dir(&pictured);
        let active = controller.active.as_ref().unwrap();
        assert_eq!(active.map_pictures, map_pictures(&pictured));
        assert_eq!(active.map_pictures.len(), 1);

        // the first frame has started the backgrounds off the map's list
        controller.active.as_mut().unwrap().backgrounds = Some(Backgrounds::new(
            None,
            None,
            active_pictures(&controller),
            Instant::now(),
        ));
        controller.set_map_dir(&pictured);
        assert!(controller.active.as_ref().unwrap().backgrounds.is_some());

        controller.set_map_dir(&empty);
        let active = controller.active.as_ref().unwrap();
        assert!(active.map_pictures.is_empty(), "stale pictures kept");
        assert!(active.backgrounds.is_none(), "the photos must start again");

        controller.set_map_dir(&pictured);
        assert_eq!(controller.active.as_ref().unwrap().map_pictures.len(), 1);
        let _ = std::fs::remove_dir_all(&pictured);
        let _ = std::fs::remove_dir_all(&empty);
    }

    fn active_pictures(controller: &LoadingScreenController) -> Vec<std::path::PathBuf> {
        controller.active.as_ref().unwrap().map_pictures.clone()
    }
}
