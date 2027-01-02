//! The controls in the pictures of an input script.

use super::*;

impl Touch {
    /// The controls painted last as an RGBA picture (premultiplied) of `w` x `h`, for the
    /// `shot` pictures of an input script.
    pub(crate) fn picture(&mut self, r: &Renderer, w: u32, h: u32) -> Option<Vec<u8>> {
        if !self.enabled || self.painter.is_empty() {
            return None;
        }
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let size = self.atlas.size;
        let gpu = self
            .shot_gpu
            .get_or_insert_with(|| Gpu::new(&r.device, format, 1, size));
        gpu.upload(&r.device, &r.queue, 0, &self.painter.verts);
        self.atlas.mark_all_dirty();
        gpu.upload_atlas(&r.queue, &mut self.atlas);
        // (the window's pipeline has the atlas sent again next frame)
        self.atlas.mark_all_dirty();
        let tex = r.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("touch shot"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let layers = [Layer::flat([0.0, 0.0, w as f32, h as f32], 0.0, 1.0)];
        let draws = [Draw {
            buffer: 0,
            range: 0..self.painter.len(),
            layer: 0,
            texture: 0,
        }];
        let mut enc = r.device.create_command_encoder(&Default::default());
        gpu.render(
            &r.device,
            &r.queue,
            &mut enc,
            &view,
            (w, h),
            Some(wgpu::Color::TRANSPARENT),
            &layers,
            &draws,
        );
        let stride = (w * 4).div_ceil(256) * 256;
        let buf = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        r.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        omsi_render::wait_gpu(&r.device, None).ok()?;
        let data = omsi_render::mapped(buf.slice(..))?;
        let mut out = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            let row = &data[y * stride as usize..y * stride as usize + w as usize * 4];
            out[y * w as usize * 4..(y + 1) * w as usize * 4].copy_from_slice(row);
        }
        Some(out)
    }
}

/// `over` (premultiplied RGBA) laid over `base` (RGBA), for a picture with the controls.
pub(crate) fn composite(base: &mut [u8], over: &[u8]) {
    // (blended as the screen does, in linear light: in the sRGB numbers the see-through
    // controls came out far lighter and more solid in the pictures than on the phone)
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let srgb = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        let e = if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (e * 255.0).round() as u8
    };
    for (b, o) in base.chunks_exact_mut(4).zip(over.chunks_exact(4)) {
        let a = o[3] as f32 / 255.0;
        if a <= 0.0 {
            continue;
        }
        for c in 0..3 {
            b[c] = srgb(lin(o[c]) + lin(b[c]) * (1.0 - a));
        }
    }
}
