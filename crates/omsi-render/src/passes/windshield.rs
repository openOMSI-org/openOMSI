pub(crate) const PATTERN_ROWS: usize = 16;

fn rain_hash4(x: f32, y: f32) -> [f32; 4] {
    let (x, y) = (x.floor() as i32 as u32, y.floor() as i32 as u32);
    let mut a = x.wrapping_mul(0x9e37_79b9) ^ y.wrapping_mul(0x85eb_ca6b);
    a = (a ^ (a >> 16)).wrapping_mul(0x7feb_352d);
    a = (a ^ (a >> 15)).wrapping_mul(0x846c_a68b);
    a ^= a >> 16;
    let mut b = (a ^ 0x68bc_21eb).wrapping_mul(0x7feb_352d);
    b ^= b >> 15;
    [a & 0xffff, a >> 16, b & 0xffff, b >> 16].map(|v| v as f32 / 65536.0)
}

/// What `glass_imperfections_at` (08_rain_glass.wgsl) draws, in metres across and up from the
/// middle of the vehicle's glass: 5 crack legs (from, to), the box round them (min, max),
/// 3 stone chips (place, radius, seed), 4 scratches (from, to), 2 wiper arcs (pivot, radius,
/// first angle) and their last angles.
pub(crate) fn windshield_pattern(raw: f32, inside_b: [f32; 4]) -> [[f32; 4]; PATTERN_ROWS] {
    let mut rows = [[0.0; 4]; PATTERN_ROWS];
    if raw <= 0.5 {
        return rows;
    }
    let seed = (raw - 0.5).floor();
    let half_w = inside_b[1].max(0.8);
    let half_h = (inside_b[3] * 0.65).max(0.6);
    let [r0, r1, r2, r3] = [1.0, 2.0, 3.0, 4.0].map(|k| rain_hash4(seed, k));
    let sx = if r0[0] > 0.5 { 1.0 } else { -1.0 };
    let c0 = [sx * half_w * 0.94, (-0.38 + 0.52 * r0[1]) * half_h];
    let c1 = [
        sx * half_w * (0.48 + 0.14 * r0[2]),
        c0[1] + (0.08 + 0.2 * r0[3]) * half_h,
    ];
    let c2 = [
        sx * half_w * (0.12 + 0.16 * r1[0]),
        c1[1] + (-0.06 + 0.22 * r1[1]) * half_h,
    ];
    let c3 = [
        c2[0] - sx * (0.14 + 0.14 * r1[2]) * half_w,
        c2[1] + (0.05 + 0.16 * r1[3]) * half_h,
    ];
    let fork = [
        c1[0] - sx * (0.1 + 0.12 * r2[0]) * half_w,
        c1[1] + (-0.16 - 0.12 * r2[1]) * half_h,
    ];
    let u0 = [
        -sx * half_w * (0.35 + 0.35 * r2[2]),
        (0.18 + 0.3 * r2[3]) * half_h,
    ];
    let u1 = [
        u0[0] + sx * (0.22 + 0.16 * r3[0]) * half_w,
        u0[1] + (-0.08 + 0.16 * r3[1]) * half_h,
    ];
    let legs = [(c0, c1), (c1, c2), (c2, c3), (c1, fork), (u0, u1)];
    let mut around = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (row, (a, b)) in rows.iter_mut().zip(legs) {
        *row = [a[0], a[1], b[0], b[1]];
        for p in [a, b] {
            around[0] = around[0].min(p[0]);
            around[1] = around[1].min(p[1]);
            around[2] = around[2].max(p[0]);
            around[3] = around[3].max(p[1]);
        }
    }
    rows[5] = around;
    for (i, row) in rows[6..9].iter_mut().enumerate() {
        let i = i as f32;
        let h = rain_hash4(seed + i * 13.0, 10.0 + i);
        *row = [
            (-0.72 + 1.44 * h[0]) * half_w,
            (-0.42 + 0.87 * h[1]) * half_h,
            0.0045 + 0.003 * h[2],
            seed + i * 7.3 + h[3] * 5.0,
        ];
    }
    for (j, row) in rows[9..13].iter_mut().enumerate() {
        let j = j as f32;
        let h = rain_hash4(seed + j * 19.0, 20.0 + j);
        let a = [(-0.8 + 1.6 * h[0]) * half_w, (-0.5 + h[1]) * half_h];
        let (sin, cos) = (h[2] * std::f32::consts::PI).sin_cos();
        let len = 0.12 + 0.2 * h[3];
        *row = [a[0], a[1], a[0] + cos * len, a[1] + sin * len];
    }
    for k in 0..2 {
        let at = k as f32;
        let h = rain_hash4(seed + at * 23.0, 30.0 + at);
        let from = 0.65 + 0.6 * h[2];
        rows[13 + k] = [
            (-0.55 + 1.1 * at + (h[0] - 0.5) * 0.2) * half_w,
            -half_h * 0.92,
            (0.62 + 0.3 * h[1]) * half_h,
            from,
        ];
        rows[15][k] = from + 0.45 + 0.4 * h[3];
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANE: [f32; 4] = [1.0, 1.25, 6.0, 1.5];

    #[test]
    fn a_bus_keeps_its_pattern_and_another_has_its_own() {
        assert_eq!(windshield_pattern(0.0, PANE), [[0.0; 4]; PATTERN_ROWS]);
        assert_eq!(
            windshield_pattern(43.0, PANE),
            windshield_pattern(43.0, PANE)
        );
        assert_ne!(
            windshield_pattern(43.0, PANE),
            windshield_pattern(44.0, PANE)
        );
    }

    #[test]
    fn the_box_holds_every_crack() {
        for raw in 1..=1024 {
            let rows = windshield_pattern(raw as f32, PANE);
            let [x0, y0, x1, y1] = rows[5];
            for leg in &rows[..5] {
                for [x, y] in [[leg[0], leg[1]], [leg[2], leg[3]]] {
                    assert!(x >= x0 && x <= x1 && y >= y0 && y <= y1, "seed {raw}");
                }
            }
        }
    }
}
