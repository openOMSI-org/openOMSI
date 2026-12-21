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
