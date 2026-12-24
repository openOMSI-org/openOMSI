//! Level-zero copies shared by immediate and read-ahead RGBA uploads.
use super::*;

/// A level-zero upload for a picture that will need GPU-generated mips.
/// It is not a PreparedTexture until all the lower levels have been drawn.
pub struct PendingMipUpload {
    device: wgpu::Device,
    texture: wgpu::Texture,
}

impl PendingMipUpload {
    /// Queue the large copy on a worker without submitting unrelated writes.
    /// Only speculate within the caller's remaining GPU budget. On any
    /// failure the caller keeps the original pixels for the usual upload.
    pub fn try_new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        img: &omsi_texture::Image,
        budget: &mut u64,
    ) -> Option<Self> {
        let (w, h) = (img.width, img.height);
        if w.min(h) <= 1
            || w.max(h) > device.limits().max_texture_dimension_2d
            || img.rgba.len() as u64 != u64::from(w) * u64::from(h) * 4
        {
            return None;
        }
        let levels = 32 - w.max(h).leading_zeros();
        let bytes = texture_bytes(wgpu::TextureFormat::Rgba8UnormSrgb, w, h, levels);
        let remaining = budget.checked_sub(bytes)?;
        let texture = upload_mip_base(device, queue, w, h, &img.rgba).ok()?;
        *budget = remaining;
        Some(Self {
            device: device.clone(),
            texture,
        })
    }

    /// Finish only after the script selects the picture and the caller
    /// validates its source. Never insert a texture from a previous device.
    pub fn finish(self, renderer: &Renderer) -> Option<PreparedTexture> {
        (self.device == renderer.device).then(|| {
            PreparedTexture(renderer.finish_mip_upload(self.texture, MipAverage::ByCoverage))
        })
    }
}

pub(super) fn upload_mip_base(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<wgpu::Texture, TextureCreationError> {
    let img = RgbaRef {
        width,
        height,
        rgba,
    };
    let mip_count = (32 - img.width.max(img.height).leading_zeros()).max(1);
    let size = wgpu::Extent3d {
        width: img.width,
        height: img.height,
        depth_or_array_layers: 1,
    };
    let texture = create_texture_checked(
        device,
        &wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        },
    )?;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        img.rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(img.width * 4),
            rows_per_image: Some(img.height),
        },
        size,
    );
    Ok(texture)
}
