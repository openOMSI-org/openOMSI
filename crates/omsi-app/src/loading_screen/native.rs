//! Software presentation before WGPU owns the window's drawable.

use image::RgbaImage;
use std::{num::NonZeroU32, sync::Arc};
use winit::window::Window;

pub(super) struct Presenter(softbuffer::Surface<Arc<Window>, Arc<Window>>);

impl Presenter {
    pub(super) fn new(window: Arc<Window>) -> Result<Self, softbuffer::SoftBufferError> {
        let context = softbuffer::Context::new(window.clone())?;
        softbuffer::Surface::new(&context, window).map(Self)
    }

    pub(super) fn present(
        &mut self,
        pixels: &RgbaImage,
        window: &Window,
    ) -> Result<bool, softbuffer::SoftBufferError> {
        let size = crate::platform::surface_size(window);
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(false);
        };
        // A triple-monitor or massive virtual desktop must not reserve an unbounded
        // software swap chain. The WGPU presenter can still present once a device opens.
        if u64::from(size.width) * u64::from(size.height) > 3840 * 2160 {
            return Ok(false);
        }
        self.0.resize(w, h)?;
        // Convert directly into the platform buffer without a second window-sized allocation.
        let mut output = self.0.buffer_mut()?;
        let (sw, sh, width, height) = (
            pixels.width() as usize,
            pixels.height() as usize,
            size.width as usize,
            size.height as usize,
        );
        let source = pixels.as_raw();
        let columns: Vec<_> = (0..width).map(|x| x * sw / width * 4).collect();
        let mut previous = None;
        for y in 0..height {
            let source_row = y * sh / height * sw * 4;
            let start = y * width;
            if Some(source_row) == previous {
                output.copy_within(start - width..start, start);
            } else {
                for (pixel, x) in output[start..start + width].iter_mut().zip(&columns) {
                    let offset = source_row + x;
                    *pixel = u32::from_be_bytes([
                        0,
                        source[offset],
                        source[offset + 1],
                        source[offset + 2],
                    ]);
                }
                previous = Some(source_row);
            }
        }
        window.pre_present_notify();
        output.present()?;
        Ok(true)
    }
}
