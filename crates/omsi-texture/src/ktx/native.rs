use super::{KTX1, KTX2, u32_at, u64_at};
use crate::blocks::{self, Block};
use crate::gpu::{GpuOptions, PixelFormat, TextureData, mip_count};

const ASTC_SIZES: [(u8, u8); 14] = [
    (4, 4),
    (5, 4),
    (5, 5),
    (6, 5),
    (6, 6),
    (8, 5),
    (8, 6),
    (8, 8),
    (10, 5),
    (10, 6),
    (10, 8),
    (10, 10),
    (12, 10),
    (12, 12),
];

fn srgb_format(code: u32, ktx2: bool) -> Option<PixelFormat> {
    // vkFormat alternates UNORM then SRGB; GL uses separate ASTC ranges.
    // Only the explicitly sRGB colour variants can reuse our sRGB texture views.
    Some(match (ktx2, code) {
        (true, 148) | (false, 0x9275) => PixelFormat::Etc2Rgb,
        (true, 150) | (false, 0x9277) => PixelFormat::Etc2Rgba1,
        (true, 152) | (false, 0x9279) => PixelFormat::Etc2Rgba8,
        (true, 158..=184) if code % 2 == 0 => {
            let (w, h) = ASTC_SIZES[((code - 158) / 2) as usize];
            PixelFormat::Astc(w, h)
        }
        (false, 0x93d0..=0x93dd) => {
            let (w, h) = ASTC_SIZES[(code - 0x93d0) as usize];
            PixelFormat::Astc(w, h)
        }
        _ => return None,
    })
}

pub(crate) fn has_mobile_colour_format(bytes: &[u8]) -> bool {
    if bytes.starts_with(KTX2) {
        matches!(u32_at(bytes, 12), Ok(147..=152 | 157..=184))
    } else if bytes.starts_with(KTX1) {
        matches!(
            u32_at(bytes, 28),
            Ok(0x9274..=0x9279 | 0x93b0..=0x93bd | 0x93d0..=0x93dd)
        )
    } else {
        false
    }
}

fn parse_header(bytes: &[u8], ktx2: bool) -> Option<(PixelFormat, u32, u32, u32)> {
    let read = |at| u32_at(bytes, at).ok();
    if ktx2 {
        // Only unsupercompressed, non-array 2D images with one face.
        if read(16)? != 1 || read(28)? != 0 || read(32)? != 0 || read(36)? != 1 || read(44)? != 0 {
            return None;
        }
        Some((
            srgb_format(read(12)?, true)?,
            read(20)?,
            read(24)?,
            read(40)?,
        ))
    } else {
        if read(12)? != 0x0403_0201
            || read(16)? != 0
            || read(20)? != 1
            || read(24)? != 0
            || read(44)? != 0
            || read(48)? != 0
            || read(52)? != 1
        {
            return None;
        }
        Some((
            srgb_format(read(28)?, false)?,
            read(36)?,
            read(40)?,
            read(56)?,
        ))
    }
}

fn levels(
    bytes: &[u8],
    ktx2: bool,
    count: usize,
    block: Block,
    w: u32,
    h: u32,
) -> Option<Vec<&[u8]>> {
    let mut slices = Vec::with_capacity(count);
    // KTX2 indexes may refer to levels in reverse order; check ranges independently.
    let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(count);
    let index_end = 80 + count * 24;
    let mut sequential = if ktx2 {
        0
    } else {
        64usize.checked_add(u32_at(bytes, 60).ok()? as usize)?
    };
    for level in 0..count {
        let width = (w >> level).max(1) as usize;
        let height = (h >> level).max(1) as usize;
        let expected = block.level_bytes(width, height);
        let (start, length) = if ktx2 {
            let entry = 80 + level * 24;
            let offset = usize::try_from(u64_at(bytes, entry).ok()?).ok()?;
            let len = u64_at(bytes, entry + 8).ok()?;
            if offset < index_end || len != u64_at(bytes, entry + 16).ok()? {
                return None;
            }
            (offset, usize::try_from(len).ok()?)
        } else {
            let len = u32_at(bytes, sequential).ok()? as usize;
            (sequential.checked_add(4)?, len)
        };
        if length != expected {
            return None;
        }
        let end = start.checked_add(length)?;
        if ranges.iter().any(|&(lo, hi)| start < hi && lo < end) {
            return None;
        }
        slices.push(bytes.get(start..end)?);
        ranges.push((start, end));
        sequential = end;
    }
    Some(slices)
}

/// Keep validated, authored KTX mips in their GPU block format on supporting devices.
pub(crate) fn native_texture(bytes: &[u8], options: GpuOptions) -> Option<TextureData> {
    if !options.astc && !options.etc2 {
        return None;
    }
    let ktx2 = bytes.starts_with(KTX2);
    if !ktx2 && !bytes.starts_with(KTX1) {
        return None;
    }
    let (format, width, height, count) = parse_header(bytes, ktx2)?;
    if !options.takes_mobile(format)
        || width == 0
        || height == 0
        || width as usize > crate::MAX_DIMENSION
        || height as usize > crate::MAX_DIMENSION
        || !format.block_aligned(width, height)
        || count != mip_count(width, height)
    {
        return None;
    }
    let block = format.mobile_block()?;
    let levels = levels(bytes, ktx2, count as usize, block, width, height)?;
    // The scene uses actual alpha (not just the presence of an alpha channel) to route
    // opaque materials. Keep that classification identical to the decoded path.
    let has_alpha = if format == PixelFormat::Etc2Rgb {
        false
    } else {
        blocks::decode(block, levels[0], width as usize, height as usize)
            .ok()?
            .has_alpha
    };
    Some(TextureData {
        width,
        height,
        format,
        levels: levels.into_iter().map(<[u8]>::to_vec).collect(),
        has_alpha,
        gpu_mips: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_u32(bytes: &mut [u8], at: usize, v: u32) {
        bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn set_u64(bytes: &mut [u8], at: usize, v: u64) {
        bytes[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn header2(format: u32, size: u32, count: u32) -> Vec<u8> {
        let mut b = vec![0; 80 + 24 * count as usize];
        b[..12].copy_from_slice(KTX2);
        for (at, value) in [
            (12, format),
            (16, 1),
            (20, size),
            (24, size),
            (36, 1),
            (40, count),
        ] {
            set_u32(&mut b, at, value);
        }
        b
    }

    fn level2(b: &mut Vec<u8>, level: usize, data: &[u8]) {
        let index = 80 + 24 * level;
        let offset = b.len() as u64;
        set_u64(b, index, offset);
        set_u64(b, index + 8, data.len() as u64);
        set_u64(b, index + 16, data.len() as u64);
        b.extend_from_slice(data);
    }

    #[test]
    fn astc_ktx2_keeps_the_full_chain_and_alpha_matches_rgba() {
        // One LDR ASTC void-extent block with constant RGBA.
        let block = [
            0xfc, 0xfd, 255, 255, 255, 255, 255, 255, 64, 64, 96, 96, 128, 128, 128, 128,
        ];
        let mut bytes = header2(166, 12, 4); // ASTC 6x6 sRGB
        level2(&mut bytes, 0, &block.repeat(4));
        for l in 1..4 {
            level2(&mut bytes, l, &block);
        }
        let caps = GpuOptions {
            astc: true,
            ..GpuOptions::default()
        };
        let native = native_texture(&bytes, caps).unwrap();
        assert_eq!(native.format, PixelFormat::Astc(6, 6));
        assert_eq!(
            (native.width, native.height, native.levels.len()),
            (12, 12, 4)
        );
        assert_eq!(native.gpu_bytes(), 112);
        let fallback = crate::gpu::load_gpu_bytes(
            &bytes,
            std::path::Path::new("fixture.ktx2"),
            GpuOptions::default(),
        )
        .unwrap()
        .0;
        assert_eq!(fallback.format, PixelFormat::Rgba8);
        assert_eq!(native.has_alpha, fallback.has_alpha);
        assert_eq!(
            native.format.decode_level(&native.levels[0], 12, 12, true),
            fallback.levels[0]
        );
        let truncated = &bytes[..bytes.len() - 1];
        assert!(native_texture(truncated, caps).is_none());
        assert_eq!(
            crate::gpu::load_gpu_bytes(truncated, std::path::Path::new("fixture.ktx2"), caps)
                .unwrap()
                .0
                .format,
            PixelFormat::Rgba8,
        );
        let mut linear = bytes.clone();
        set_u32(&mut linear, 12, 165);
        assert!(native_texture(&linear, caps).is_none());
    }

    #[test]
    fn etc2_ktx1_keeps_blocks_only_for_supported_complete_images() {
        let mut bytes = vec![0; 64];
        bytes[..12].copy_from_slice(KTX1);
        for (at, value) in [
            (12, 0x0403_0201),
            (20, 1),
            (28, 0x9275),
            (36, 8),
            (40, 8),
            (52, 1),
            (56, 4),
        ] {
            set_u32(&mut bytes, at, value);
        }
        for length in [32u32, 8, 8, 8] {
            bytes.extend_from_slice(&length.to_le_bytes());
            bytes.resize(bytes.len() + length as usize, 0);
        }
        let caps = GpuOptions {
            etc2: true,
            ..GpuOptions::default()
        };
        let native = native_texture(&bytes, caps).unwrap();
        assert_eq!(native.format, PixelFormat::Etc2Rgb);
        assert_eq!(
            native.levels.iter().map(Vec::len).collect::<Vec<_>>(),
            [32, 8, 8, 8]
        );
        assert!(!native.has_alpha);
        assert!(native_texture(&bytes, GpuOptions::default()).is_none());
        for (at, v) in [(36, 7), (48, 1), (52, 6), (56, 3), (56, u32::MAX)] {
            let mut malformed = bytes.clone();
            set_u32(&mut malformed, at, v);
            assert!(native_texture(&malformed, caps).is_none());
        }
    }
}
