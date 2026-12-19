/// Share of texels past the alpha-test reference, for a cutout picture (nearly all texels
/// clear or solid, some of each); `None` for opaque, blended or empty ones.
pub fn cutout_coverage(rgba: &[u8]) -> Option<f32> {
    let (mut clear, mut solid, mut past) = (0usize, 0usize, 0usize);
    for p in rgba.chunks_exact(4) {
        match p[3] {
            0..=31 => clear += 1,
            224..=255 => solid += 1,
            _ => {}
        }
        past += (p[3] >= 129) as usize;
    }
    let n = rgba.len() / 4;
    (clear > 0 && solid > 0 && (clear + solid) * 10 >= n * 9).then(|| past as f32 / n as f32)
}

/// Raise the alpha of a mip until the share of texels past the alpha-test reference is
/// `target` again: averaging thins a leaf card out, and the trees sparkle as they shrink.
/// A mip that already has its share is left as it is.
pub fn keep_cutout_coverage(rgba: &mut [u8], target: f32) {
    let mut hist = [0usize; 256];
    for p in rgba.chunks_exact(4) {
        hist[p[3] as usize] += 1;
    }
    let want = (target * (rgba.len() / 4) as f32).ceil() as usize;
    if hist[129..].iter().sum::<usize>() >= want {
        return;
    }
    let (mut seen, mut level) = (0, 255usize);
    while level > 1 {
        seen += hist[level];
        if seen >= want {
            break;
        }
        level -= 1;
    }
    let scale = (128.5 / level as f32).min(4.0);
    for p in rgba.chunks_exact_mut(4) {
        p[3] = (p[3] as f32 * scale).ceil().min(255.0) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bc::downsample_alpha_weighted;

    #[test]
    fn cutout_mips_keep_their_coverage() {
        // a quarter of the texels solid, in columns: the plain mip averages them under the reference
        let (w, h) = (64u32, 64u32);
        let src: Vec<u8> = (0..w * h)
            .flat_map(|i| [0, 200, 0, if i % 4 == 0 { 255 } else { 0 }])
            .collect();
        let target = cutout_coverage(&src).unwrap();
        let (mut mip, _, _) = downsample_alpha_weighted(&src, w, h);
        let past = |m: &[u8]| {
            m.chunks_exact(4).filter(|p| p[3] >= 129).count() as f32 / (m.len() / 4) as f32
        };
        assert_eq!(past(&mip), 0.0);
        keep_cutout_coverage(&mut mip, target);
        assert!(past(&mip) >= target);
        assert!(cutout_coverage(&[0, 0, 0, 120, 0, 0, 0, 130]).is_none());
        let mut kept = vec![0, 0, 0, 255, 0, 0, 0, 0];
        keep_cutout_coverage(&mut kept, 0.5);
        assert_eq!(kept[3], 255);
    }
}
