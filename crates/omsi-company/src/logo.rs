//! A company's logo: a small PNG. The launcher's page shrinks the player's picture to this
//! size before it is sent; a file from elsewhere (an imported company) is held to the same
//! limits, the lists of other windows read it.

use super::base64;
use anyhow::{Result, bail};
use std::io::Cursor;

/// The most bytes of the PNG itself (the same as the public server list's icons, doubled).
pub const LOGO_MAX_BYTES: usize = 32 * 1024;
/// The most pixels of a side.
pub const LOGO_MAX_SIDE: u32 = 256;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Whether `b64` is the base64 of a PNG within the limits; its width and height.
pub fn check_logo(b64: &str) -> Result<(u32, u32)> {
    // (the text is a third bigger than the bytes: look at its size first)
    if b64.len() > LOGO_MAX_BYTES.div_ceil(3) * 4 {
        bail!("The logo is too big");
    }
    let Some(png) = base64::decode(b64) else {
        bail!("The logo is not a PNG picture");
    };
    if png.len() > LOGO_MAX_BYTES {
        bail!("The logo is too big");
    }
    // 8 bytes of signature, then the IHDR chunk: length (4), "IHDR" (4), width (4), height (4)
    if png.len() < 24 || png[..8] != SIGNATURE || &png[12..16] != b"IHDR" {
        bail!("The logo is not a PNG picture");
    }
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    if w == 0 || h == 0 || w > LOGO_MAX_SIDE || h > LOGO_MAX_SIDE {
        bail!("The logo is too big");
    }
    // Decode the complete image. Checking only IHDR accepts fabricated headers with no
    // image data; the decoder also checks the PNG chunk structure and image stream.
    let decoder = png::Decoder::new(Cursor::new(&png));
    let mut reader = decoder
        .read_info()
        .map_err(|_| anyhow::anyhow!("The logo is not a PNG picture"))?;
    let buffer_size = reader
        .output_buffer_size()
        .ok_or_else(|| anyhow::anyhow!("The logo is not a PNG picture"))?;
    let mut pixels = vec![0; buffer_size];
    let info = reader
        .next_frame(&mut pixels)
        .map_err(|_| anyhow::anyhow!("The logo is not a PNG picture"))?;
    if info.width != w || info.height != h {
        bail!("The logo is not a PNG picture");
    }
    Ok((w, h))
}
