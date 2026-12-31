fn bc3_block_is_solid(blk: &[u8]) -> bool {
    let (a0, a1) = (blk[0], blk[1]);
    let bits = u64::from_le_bytes(blk[..8].try_into().unwrap()) >> 16;
    if bits == 0 {
        return a0 == 255;
    }
    if bits == (1 << 48) - 1 && a0 <= a1 {
        return true;
    }
    (0..16).all(|i| match (bits >> (3 * i)) & 7 {
        0 => a0 == 255,
        1 => a1 == 255,
        7 if a0 <= a1 => true,
        6 if a0 <= a1 => false,
        _ => a0 == 255 && a1 == 255,
    })
}

/// BC2 (`explicit`) or BC3 blocks as BC1 with the same texels, None when a texel is not solid.
pub(crate) fn solid_to_bc1(data: &[u8], explicit: bool) -> Option<Vec<u8>> {
    let solid = |blk: &[u8]| {
        if explicit {
            blk[..8].iter().all(|&b| b == 255)
        } else {
            bc3_block_is_solid(blk)
        }
    };
    let mut out = Vec::with_capacity(data.len() / 2);
    for blk in data.chunks_exact(16) {
        if !solid(blk) {
            return None;
        }
        let c0 = u16::from_le_bytes([blk[8], blk[9]]);
        let c1 = u16::from_le_bytes([blk[10], blk[11]]);
        let bits = u32::from_le_bytes(blk[12..16].try_into().unwrap());
        // BC1 only has four colours while c0 > c1
        let (c0, c1, bits) = match c0.cmp(&c1) {
            std::cmp::Ordering::Greater => (c0, c1, bits),
            std::cmp::Ordering::Less => (c1, c0, bits ^ 0x5555_5555),
            std::cmp::Ordering::Equal => (c0, c1, 0),
        };
        out.extend_from_slice(&c0.to_le_bytes());
        out.extend_from_slice(&c1.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
    }
    Some(out)
}
