//! Checked transient GPU allocations for captures and readbacks.

use crate::Renderer;

impl Renderer {
    /// Do not draw with an invalid render target if the GPU ran out of memory.
    /// Checked texture creation also reports OOM to the normal recovery path.
    pub fn try_create_transient_texture(
        &self,
        desc: &wgpu::TextureDescriptor<'_>,
    ) -> Option<wgpu::Texture> {
        crate::resources::try_create_texture(&self.device, desc)
    }

    /// Readback buffers need the same error handling as scene mesh buffers.
    pub fn try_create_transient_buffer(
        &self,
        desc: &wgpu::BufferDescriptor<'_>,
    ) -> Option<wgpu::Buffer> {
        crate::resources::try_create_buffer(&self.device, desc)
    }
}

pub(crate) fn half_to_f32(b: u16) -> f32 {
    let sign = if b & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = ((b >> 10) & 0x1f) as i32;
    let m = (b & 0x3ff) as f32;
    match e {
        0 => sign * m / 1024.0 * 2f32.powi(-14),
        31 => sign * f32::INFINITY,
        _ => sign * (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}
