use omsi_texture::PixelFormat;
use wgpu::{AstcBlock, AstcChannel, Features, TextureFormat};

/// All colour textures in this path, including the decoded KTX fallback, are sRGB.
pub(super) fn wgpu_format(format: PixelFormat) -> Option<TextureFormat> {
    Some(match format {
        PixelFormat::Rgba8 => TextureFormat::Rgba8UnormSrgb,
        PixelFormat::Bc1 => TextureFormat::Bc1RgbaUnormSrgb,
        PixelFormat::Bc2 => TextureFormat::Bc2RgbaUnormSrgb,
        PixelFormat::Bc3 => TextureFormat::Bc3RgbaUnormSrgb,
        PixelFormat::Bc7 => TextureFormat::Bc7RgbaUnormSrgb,
        PixelFormat::Etc2Rgb => TextureFormat::Etc2Rgb8UnormSrgb,
        PixelFormat::Etc2Rgba1 => TextureFormat::Etc2Rgb8A1UnormSrgb,
        PixelFormat::Etc2Rgba8 => TextureFormat::Etc2Rgba8UnormSrgb,
        PixelFormat::Astc(w, h) => TextureFormat::Astc {
            block: match (w, h) {
                (4, 4) => AstcBlock::B4x4,
                (5, 4) => AstcBlock::B5x4,
                (5, 5) => AstcBlock::B5x5,
                (6, 5) => AstcBlock::B6x5,
                (6, 6) => AstcBlock::B6x6,
                (8, 5) => AstcBlock::B8x5,
                (8, 6) => AstcBlock::B8x6,
                (8, 8) => AstcBlock::B8x8,
                (10, 5) => AstcBlock::B10x5,
                (10, 6) => AstcBlock::B10x6,
                (10, 8) => AstcBlock::B10x8,
                (10, 10) => AstcBlock::B10x10,
                (12, 10) => AstcBlock::B12x10,
                (12, 12) => AstcBlock::B12x12,
                _ => return None,
            },
            channel: AstcChannel::UnormSrgb,
        },
    })
}

fn feature(format: PixelFormat) -> Features {
    match format {
        PixelFormat::Rgba8 => Features::empty(),
        PixelFormat::Astc(..) => Features::TEXTURE_COMPRESSION_ASTC,
        PixelFormat::Etc2Rgb | PixelFormat::Etc2Rgba1 | PixelFormat::Etc2Rgba8 => {
            Features::TEXTURE_COMPRESSION_ETC2
        }
        _ => Features::TEXTURE_COMPRESSION_BC,
    }
}

pub(super) fn blocks_taken(device: &wgpu::Device, format: PixelFormat, w: u32, h: u32) -> bool {
    device.features().contains(feature(format)) && format.block_aligned(w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_upload_formats_match_device_features_and_block_dimensions() {
        for (format, dimensions, required) in [
            (PixelFormat::Rgba8, (1, 1), Features::empty()),
            (PixelFormat::Bc7, (4, 4), Features::TEXTURE_COMPRESSION_BC),
            (
                PixelFormat::Astc(6, 6),
                (6, 6),
                Features::TEXTURE_COMPRESSION_ASTC,
            ),
            (
                PixelFormat::Etc2Rgba1,
                (4, 4),
                Features::TEXTURE_COMPRESSION_ETC2,
            ),
        ] {
            let gpu_format = wgpu_format(format).unwrap();
            assert!(gpu_format.is_srgb());
            assert_eq!(gpu_format.block_dimensions(), dimensions);
            assert_eq!(feature(format), required);
            assert_eq!(format.block_size(), dimensions);
        }
        assert!(wgpu_format(PixelFormat::Astc(1, 1)).is_none());
    }
}
