//! Deterministic tests for RTGI directional L1-SH bounce modulation (`rt_gi.wgsl`,
//! `rt_gi_denoise.wgsl`, `04_shade.wgsl`), settling both the direction sign convention
//! (`d` points from the shaded surface toward the bounce hit = hemisphere light vector)
//! and reference-normal normalization (`ref_l`) on flat surfaces.

use glam::Vec3;

/// Exact Rust mirror of `rt_gi_denoise.wgsl::gi_pack_dir`.
fn gi_pack_dir(rgb: Vec3, dir_v: Vec3, n0: Vec3) -> [f32; 4] {
    let y0 = 0.2126 * rgb.x + 0.7152 * rgb.y + 0.0722 * rgb.z;
    if y0 <= 1e-5 {
        return [0.0; 4];
    }
    let mut l1 = dir_v / y0;
    let len = l1.length();
    if len > 1.0 {
        l1 /= len;
    }
    let ref_l = (0.5 + 0.5 * l1.dot(n0)).max(0.25);
    [l1.x, l1.y, l1.z, ref_l]
}

/// Exact Rust mirror of `04_shade.wgsl` directional bounce modulation `dir_k`.
fn gi_dir_modulation(packed: [f32; 4], n: Vec3) -> f32 {
    if packed[3] <= 0.0 {
        return 1.0;
    }
    let l1 = Vec3::new(packed[0], packed[1], packed[2]);
    ((0.5 + 0.5 * l1.dot(n)) / packed[3].max(0.25)).clamp(0.25, 2.0)
}

#[test]
fn directional_sh_shader_uses_outward_bounce_direction_and_reference_normal() {
    let rt_gi = include_str!("../rt_gi.wgsl");
    let denoise = include_str!("../rt_gi_denoise.wgsl");
    let shade = include_str!("../shaders/enhanced/04_shade.wgsl");

    assert!(
        rt_gi.contains("dir_sum += d * (lum * k_cap);"),
        "rt_gi.wgsl must accumulate outward ray direction d (surface -> bounce hit)"
    );
    assert!(
        denoise.contains("let ref_l = max(0.5 + 0.5 * dot(l1, n0), 0.25);"),
        "rt_gi_denoise.wgsl must compute reference-normal normalization ref_l with +dot(l1, n0)"
    );
    assert!(
        shade.contains(
            "clamp((0.5 + 0.5 * dot(gi_dir_val.xyz, n)) / max(gi_dir_val.w, 0.25), 0.25, 2.0)"
        ),
        "04_shade.wgsl must evaluate +dot(gi_dir_val.xyz, n) normalized by ref_l"
    );
}

#[test]
fn directional_sh_brightens_facing_normal_darkens_away_and_preserves_flat() {
    let n0 = Vec3::Z;
    // Ray leaves a horizontal floor (n0 = +Z) toward a bright sunlit wall on +X.
    // Standard cosine-hemisphere ray direction d has dot(d, n0) > 0 and points toward +X.
    let d_wall = Vec3::new(0.85, 0.0, 0.526_782_7).normalize();
    let d_dark = Vec3::new(-0.85, 0.0, 0.526_782_7).normalize();
    let lum_wall = 1.0_f32;
    let lum_dark = 0.05_f32;

    let mean_rgb = Vec3::splat((lum_wall + lum_dark) * 0.5 * std::f32::consts::PI);
    let mean_dir = (d_wall * lum_wall + d_dark * lum_dark) * 0.5 * std::f32::consts::PI;

    let packed = gi_pack_dir(mean_rgb, mean_dir, n0);
    assert!(
        packed[0] > 0.5,
        "dominant L1 direction must point toward +X bounce source: {:?}",
        packed
    );

    // 1. Flat surface (n == n0): reference-normal normalization keeps modulation strictly 1.0.
    let k_flat = gi_dir_modulation(packed, n0);
    assert!(
        (k_flat - 1.0).abs() < 1e-6,
        "flat surface must stay energy-neutral (1.0), got {k_flat}"
    );

    // 2. Normal tilted toward the bright +X wall receives more bounce light than flat.
    let n_toward = Vec3::new(0.8, 0.0, 0.6).normalize();
    let k_toward = gi_dir_modulation(packed, n_toward);
    assert!(
        k_toward > 1.2,
        "normal facing the +X bounce must brighten (> 1.2), got {k_toward}"
    );

    // 3. Normal tilted away (-X) from the bright +X wall receives less bounce light than flat.
    let n_away = Vec3::new(-0.8, 0.0, 0.6).normalize();
    let k_away = gi_dir_modulation(packed, n_away);
    assert!(
        k_away < 0.75,
        "normal facing away from the +X bounce must darken (< 0.75), got {k_away}"
    );
    assert!(k_toward > k_flat && k_flat > k_away);

    // 4. Negating the stored direction would invert the shading (facing becomes darker than away).
    let packed_neg = gi_pack_dir(mean_rgb, -mean_dir, n0);
    assert!(
        gi_dir_modulation(packed_neg, n_toward) < gi_dir_modulation(packed_neg, n_away),
        "negating d must invert facing vs away modulation"
    );

    // 5. Zero-irradiance fallback returns neutral 1.0.
    let packed_zero = gi_pack_dir(Vec3::ZERO, Vec3::ZERO, n0);
    assert_eq!(gi_dir_modulation(packed_zero, n_toward), 1.0);
}
