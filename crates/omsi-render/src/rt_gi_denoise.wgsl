// Enhanced+ (experimental, `rt_gi`): the traced global illumination's denoiser (rt.rs `gi`),
// part of the reflections' denoiser module (rt_denoise.wgsl: its bindings, `vehicle_prev`,
// `oct_decode`, `luma`). Between the rays (rt_gi.wgsl `cs_gi`, one per GI_DIV x GI_DIV pixels)
// and the main pass:
// - `cs_gi_temporal`: reprojects via prepass motion vectors when bound (`p.temporal.y`), else
//   via `prev_view_proj` and the player's vehicle transform; suppresses single-ray fireflies,
//   seeds newly disoccluded pixels from same-surface neighbours, tracks luminance moments,
//   mean hit distance and variance;
// - `cs_gi_atrous`: four SVGF-style 3 x 3 a-trous passes (steps 1, 2, 4, 8) with inverse-depth
//   plane, normal, contact hit-distance tightening and variance-guided luminance edge-stopping
//   (sky visibility uses the pure geometric plane + normal weight);
// - `cs_gi_upsample`: up to the full picture using a hardware `textureGather` depth/plane
//   fast-path and bilinear `t_cur` sample, falling back to depth-weighted bilinear (and
//   nearest in-depth ray on thin bevels); a = -1 where no surrounding ray matches the pixel.
// The history's meta (t_out_m): x the view depth, y the frames in it, zw the normal.
// The moments (t_out_mom): x luma mean, y luma second moment, z mean hit distance, w variance.

@group(0) @binding(12) var t_prev_mom: texture_2d<f32>;
@group(0) @binding(13) var t_out_mom: texture_storage_2d<rgba16float, write>;
@group(0) @binding(15) var s_gi_lin: sampler;
@group(0) @binding(17) var t_dir_cur: texture_2d<f32>;
@group(0) @binding(18) var t_dir_prev: texture_2d<f32>;
@group(0) @binding(19) var t_dir_out: texture_storage_2d<rgba16float, write>;

// (one ray per GI_DIV x GI_DIV pixels at the cell's fixed centre: rt_gi.wgsl `GI_OFF`)
const GI_DIV: i32 = 4;
const GI_OFF: i32 = 2;

fn gi_cell_px(q: vec2<i32>) -> vec2<i32> {
    return min(q * GI_DIV + vec2<i32>(GI_OFF), vec2<i32>(p.size.xy) - vec2<i32>(1));
}

// Screen-space gradient of 1 / clip_w at `q`, picking the smaller-slope side on each axis so
// depth edges do not tilt the plane estimate. Since 1 / clip_w is exact-affine on any 3D plane
// in perspective projection, `gi_plane_dist` stays ~0 on flat walls, ceilings and roads even at
// steep grazing angles and large a-trous steps, with zero depth reads or matrix multiplies.
fn gi_inv_z_grad(q: vec2<i32>, size: vec2<i32>, iz_c: f32) -> vec2<f32> {
    var gx = 0.0;
    var bx = 1e30;
    for (var sx = -1; sx <= 1; sx += 2) {
        let s = q + vec2<i32>(sx, 0);
        if (s.x >= 0 && s.x < size.x) {
            let ms = textureLoad(t_meta, s, 0).x;
            if (ms > 0.0) {
                let d = (1.0 / ms - iz_c) * f32(sx);
                if (abs(d) < bx) {
                    bx = abs(d);
                    gx = d;
                }
            }
        }
    }
    var gy = 0.0;
    var by = 1e30;
    for (var sy = -1; sy <= 1; sy += 2) {
        let s = q + vec2<i32>(0, sy);
        if (s.y >= 0 && s.y < size.y) {
            let ms = textureLoad(t_meta, s, 0).x;
            if (ms > 0.0) {
                let d = (1.0 / ms - iz_c) * f32(sy);
                if (abs(d) < by) {
                    by = abs(d);
                    gy = d;
                }
            }
        }
    }
    return vec2<f32>(gx, gy);
}

fn gi_pow16(x: f32) -> f32 {
    let x2 = x * x;
    let x4 = x2 * x2;
    let x8 = x4 * x4;
    return x8 * x8;
}

fn gi_oct_encode(n: vec3<f32>) -> vec2<f32> {
    let q = n.xy / max(abs(n.x) + abs(n.y) + abs(n.z), 1e-6);
    if (n.z >= 0.0) {
        return q;
    }
    return (vec2<f32>(1.0) - abs(q.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), q >= vec2<f32>(0.0));
}

fn gi_plane_dist(z_c: f32, z_s: f32, iz_c: f32, grad_iz: vec2<f32>, off: vec2<f32>) -> f32 {
    return abs(1.0 - z_s * (iz_c + dot(grad_iz, off))) * z_c;
}

// Compact 10 x 10 workgroup tile for `cs_gi_temporal`'s 3 x 3 neighbourhood stats, cutting
// redundant global texture reads across overlapping workgroup threads.
var<workgroup> gi_tile_m: array<vec4<f32>, 100>;
var<workgroup> gi_tile_c: array<vec4<f32>, 100>;
var<workgroup> gi_tile_d: array<vec3<f32>, 100>;

@compute @workgroup_size(8, 8)
fn cs_gi_temporal(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    let size = vec2<i32>(textureDimensions(t_cur));
    let origin = vec2<i32>(wid.xy) * 8 - vec2<i32>(1);
    for (var k = i32(li); k < 100; k += 64) {
        let s = origin + vec2<i32>(k % 10, k / 10);
        if (all(s >= vec2<i32>(0)) && all(s < size)) {
            gi_tile_m[k] = textureLoad(t_meta, s, 0);
            gi_tile_c[k] = textureLoad(t_cur, s, 0);
            gi_tile_d[k] = textureLoad(t_dir_cur, s, 0).xyz;
        } else {
            gi_tile_m[k] = vec4<f32>(0.0);
            gi_tile_c[k] = vec4<f32>(0.0);
            gi_tile_d[k] = vec3<f32>(0.0);
        }
    }
    workgroupBarrier();

    let q = vec2<i32>(gid.xy);
    if (any(q >= size)) {
        return;
    }
    let lp = q - origin;
    let cidx = lp.y * 10 + lp.x;
    let m = gi_tile_m[cidx];
    let cur = gi_tile_c[cidx];
    let cur_dir = gi_tile_d[cidx];
    if (m.x <= 0.0) {
        textureStore(t_out, q, cur);
        textureStore(t_out_m, q, vec4<f32>(0.0));
        textureStore(t_out_mom, q, vec4<f32>(0.0));
        textureStore(t_dir_out, q, vec4<f32>(0.0));
        return;
    }
    let n = oct_decode(m.zw);
    let px = gi_cell_px(q);
    let depth = textureLoad(t_depth, px, 0);
    let pt = world_pos((vec2<f32>(px) + vec2<f32>(0.5)) * p.size.zw, depth);
    // --- same-surface 3 x 3 stats of this frame's rays for firefly damping, variance seeding
    // on disocclusion and wide anti-ghosting bounds (plus a depth-only fallback for isolated
    // 1-cell thin edges / noisy foliage normals where no normal-matching neighbour exists)
    let d_tol = 0.08 * m.x + 0.15;
    let l_cur = luma(cur.rgb);
    var s_sum = cur;
    var s_dir_sum = cur_dir;
    var lm1 = l_cur;
    var lm2 = l_cur * l_cur;
    var cnt = 1.0;
    var d_sum = cur;
    var d_dir_sum = cur_dir;
    var d_cnt = 1.0;
    for (var j = -1; j <= 1; j++) {
        let row = (lp.y + j) * 10;
        for (var i = -1; i <= 1; i++) {
            if (i == 0 && j == 0) {
                continue;
            }
            let si = row + lp.x + i;
            let ms = gi_tile_m[si];
            if (ms.x <= 0.0 || abs(ms.x - m.x) >= d_tol) {
                continue;
            }
            let cs = gi_tile_c[si];
            let ds = gi_tile_d[si];
            d_sum += cs;
            d_dir_sum += ds;
            d_cnt += 1.0;
            if (dot(oct_decode(ms.zw), n) > 0.7) {
                let l = luma(cs.rgb);
                s_sum += cs;
                s_dir_sum += ds;
                lm1 += l;
                lm2 += l * l;
                cnt += 1.0;
            }
        }
    }
    var cur_clean = cur;
    var cur_dir_clean = cur_dir;
    var s_mean = cur;
    var s_dir_mean = cur_dir;
    var spatial_var = 0.0;
    var lmean = luma(cur.rgb);
    if (cnt > 0.0) {
        s_mean = s_sum / cnt;
        s_dir_mean = s_dir_sum / cnt;
        lmean = lm1 / cnt;
        spatial_var = max(lm2 / cnt - lmean * lmean, 0.0);
        // Suppress isolated single-ray fireflies before they enter the temporal history or
        // inflate the second moment for the next 24 frames.
        if (cnt >= 4.0) {
            let cl = luma(cur.rgb);
            let cap = lmean + 3.5 * sqrt(spatial_var) + 0.15 * lmean + 0.02;
            if (cl > cap) {
                let k_ff = cap / max(cl, 1e-6);
                cur_clean = vec4<f32>(cur.rgb * k_ff, cur.a);
                cur_dir_clean = cur_dir * k_ff;
            }
        } else if (d_cnt >= 3.0) {
            let dm = d_sum / d_cnt;
            let cl = luma(cur.rgb);
            let dlm = luma(dm.rgb);
            let cap = max(dlm * 2.5 + 0.05, lmean * 2.0 + 0.05);
            let k_ff = select(1.0, cap / max(cl, 1e-6), cl > cap);
            // Cap single-ray clear-sky horizon spikes (up to 3.0) on isolated 1-cell edges.
            let sky_c = min(cur.a, max(dm.a * 1.5, 1.5));
            cur_clean = vec4<f32>(cur.rgb * k_ff, sky_c);
            cur_dir_clean = cur_dir * k_ff;
        }
    }
    // --- reprojection: keep jitter-matched `prev_view_proj` on static world & player vehicle,
    // switching to prepass motion vectors only where dynamic objects (AI cars, pedestrians,
    // doors) diverge from static reprojection
    let pc = p.prev_view_proj * vec4<f32>(vehicle_prev_pos(pt), 1.0);
    // Min-slope screen-space 1/z gradient from the 10 x 10 tile (0 extra texture reads) so
    // grazing-angle roads, sidewalks and walls keep reprojection intact during bus motion.
    let iz_cur = 1.0 / max(m.x, 1e-4);
    var gx_iz = 0.0;
    var bx_iz = 1e30;
    let ml = gi_tile_m[cidx - 1].x;
    if (ml > 0.0) {
        let d = (iz_cur - 1.0 / ml);
        if (abs(d) < bx_iz) { bx_iz = abs(d); gx_iz = d; }
    }
    let mr = gi_tile_m[cidx + 1].x;
    if (mr > 0.0) {
        let d = (1.0 / mr - iz_cur);
        if (abs(d) < bx_iz) { bx_iz = abs(d); gx_iz = d; }
    }
    var gy_iz = 0.0;
    var by_iz = 1e30;
    let mu = gi_tile_m[cidx - 10].x;
    if (mu > 0.0) {
        let d = (iz_cur - 1.0 / mu);
        if (abs(d) < by_iz) { by_iz = abs(d); gy_iz = d; }
    }
    let md = gi_tile_m[cidx + 10].x;
    if (md > 0.0) {
        let d = (1.0 / md - iz_cur);
        if (abs(d) < by_iz) { by_iz = abs(d); gy_iz = d; }
    }
    let grad_iz_t = vec2<f32>(gx_iz, gy_iz);

    var hist = vec4<f32>(0.0);
    var hist_dir = vec3<f32>(0.0);
    var hist_mom = vec4<f32>(0.0);
    var count = 0.0;
    var d_hist = vec4<f32>(0.0);
    var d_hist_dir = vec3<f32>(0.0);
    var d_hist_mom = vec4<f32>(0.0);
    var d_csum = 0.0;
    var d_nsum = vec3<f32>(0.0);
    var d_wsum = 0.0;
    var wsum_n = 0.0;
    let gi_hist_ok = p.temporal.x > 0.5 && p.gi.w >= 1.5;
    if (gi_hist_ok) {
        var have_uv = false;
        var puv = vec2<f32>(0.0);
        var ref_z = pc.w;
        var ptol = 0.03 * max(pc.w, 0.1) + 0.1;
        if (pc.w > 0.05) {
            puv = vec2<f32>(pc.x / pc.w * 0.5 + 0.5, 0.5 - pc.y / pc.w * 0.5);
            have_uv = true;
        }
        if (p.temporal.y > 0.5) {
            // Prepass motion vectors are unjittered; add (prev_jitter - cur_jitter) to land in
            // the previous frame's jittered pixel grid (DLSS / FSR 3 / MetalFX).
            let mv = textureLoad(t_motion, px, 0).xy;
            let muv = (vec2<f32>(px) + vec2<f32>(0.5) + mv + p.jitter.xy) * p.size.zw;
            let diff = (muv - puv) * p.size.xy;
            if (!have_uv || dot(diff, diff) > 0.25) {
                ref_z = m.x;
                ptol = 0.08 * m.x + 0.3;
                puv = muv;
                have_uv = true;
            }
        }
        if (have_uv && all(puv >= vec2<f32>(0.0)) && all(puv < vec2<f32>(1.0))) {
            // (last frame's rays sat at cell k * GI_DIV + GI_OFF)
            let f = (puv * p.size.xy - vec2<f32>(f32(GI_OFF) + 0.5)) / f32(GI_DIV);
            let b = vec2<i32>(floor(f));
            let fr = f - floor(f);
            let iz_ref = 1.0 / max(ref_z, 1e-4);
            let z_cap = 0.25 * max(ref_z, 0.1) + 0.5;
            var wsum = 0.0;
            var csum = 0.0;
            for (var j = 0; j <= 1; j++) {
                for (var i = 0; i <= 1; i++) {
                    let s = b + vec2<i32>(i, j);
                    if (all(s >= vec2<i32>(0)) && all(s < size)) {
                        let pm = textureLoad(t_prev_m, s, 0);
                        let w = select(1.0 - fr.x, fr.x, i == 1) * select(1.0 - fr.y, fr.y, j == 1);
                        if (pm.x > 0.0 && w > 1e-3 && abs(pm.x - ref_z) < z_cap) {
                            let pdist = min(
                                gi_plane_dist(ref_z, pm.x, iz_ref, grad_iz_t, vec2<f32>(s) - f),
                                abs(pm.x - ref_z),
                            );
                            if (pdist < ptol) {
                                let prev_c = textureLoad(t_prev, s, 0);
                                let prev_d = textureLoad(t_dir_prev, s, 0).xyz;
                                let prev_mm = textureLoad(t_prev_mom, s, 0);
                                let pn = oct_decode(pm.zw);
                                d_hist += prev_c * w;
                                d_hist_dir += prev_d * w;
                                d_hist_mom += prev_mm * w;
                                d_csum += pm.y * w;
                                d_nsum += pn * w;
                                d_wsum += w;
                                if (dot(pn, n) > 0.5) {
                                    hist += prev_c * w;
                                    hist_dir += prev_d * w;
                                    hist_mom += prev_mm * w;
                                    csum += pm.y * w;
                                    wsum += w;
                                }
                            }
                        }
                    }
                }
            }
            wsum_n = wsum;
            if (wsum > 0.05) {
                hist /= wsum;
                hist_dir /= wsum;
                hist_mom /= wsum;
                count = csum / wsum;
            }
            // If 2 x 2 reprojection missed by depth (moving past poles/wipers/fences or
            // sub-pixel depth jumps in grass/branches), search 3 x 3 in converged previous
            // history: same-depth for thin edges/foliage (cnt < 4), or strict same-plane +
            // same-normal (dot > 0.7) for flat surfaces disoccluding behind thin occluders.
            if (count < 0.5 && d_wsum <= 0.05) {
                let pc_cell = clamp(vec2<i32>(round(f)), vec2<i32>(0), size - vec2<i32>(1));
                let s_tol = min(d_tol, 0.06 * max(ref_z, 0.1) + 0.15);
                var r_hist = vec4<f32>(0.0);
                var r_hist_dir = vec3<f32>(0.0);
                var r_hist_mom = vec4<f32>(0.0);
                var sw_n = 0.0;
                var sc_n = 0.0;
                for (var jj = -1; jj <= 1; jj++) {
                    for (var ii = -1; ii <= 1; ii++) {
                        let s = pc_cell + vec2<i32>(ii, jj);
                        if (all(s >= vec2<i32>(0)) && all(s < size)) {
                            let pm = textureLoad(t_prev_m, s, 0);
                            if (pm.x > 0.0 && pm.y > 1.5 && abs(pm.x - ref_z) < z_cap) {
                                let pdist = min(
                                    gi_plane_dist(ref_z, pm.x, iz_ref, grad_iz_t, vec2<f32>(s) - f),
                                    abs(pm.x - ref_z),
                                );
                                if (pdist < s_tol) {
                                    let w = 1.0 / (1.0 + f32(ii * ii + jj * jj));
                                    let pn = oct_decode(pm.zw);
                                    if (cnt < 4.0) {
                                        d_hist += textureLoad(t_prev, s, 0) * w;
                                        d_hist_dir += textureLoad(t_dir_prev, s, 0).xyz * w;
                                        d_hist_mom += textureLoad(t_prev_mom, s, 0) * w;
                                        d_csum += pm.y * w;
                                        d_nsum += pn * w;
                                        d_wsum += w;
                                    } else if (dot(pn, n) > 0.7) {
                                        r_hist += textureLoad(t_prev, s, 0) * w;
                                        r_hist_dir += textureLoad(t_dir_prev, s, 0).xyz * w;
                                        r_hist_mom += textureLoad(t_prev_mom, s, 0) * w;
                                        sc_n += pm.y * w;
                                        sw_n += w;
                                    }
                                }
                            }
                        }
                    }
                }
                if (cnt >= 4.0 && sw_n > 0.05) {
                    hist = r_hist / sw_n;
                    hist_dir = r_hist_dir / sw_n;
                    hist_mom = r_hist_mom / sw_n;
                    // Cap rescued disocclusion age so real shadows behind thick occluders still converge quickly.
                    count = min(sc_n / sw_n * 0.5, 6.0);
                }
            }
        }
    }
    // An isolated sub-grid 1-spp sliver (zero temporal history even by 3 x 3 depth, and zero
    // depth-matching neighbours in 3 x 3 — e.g. a 1-frame jittered gap between grass blades)
    // cannot be denoised and would splat a raw black/bright block across 4 x 4..12 x 12 pixels;
    // leave it uncovered so the main pass falls back cleanly to analytical sky + AO.
    if (gi_hist_ok && count < 0.5 && d_wsum <= 0.05 && d_cnt < 2.0) {
        textureStore(t_out, q, vec4<f32>(0.0));
        textureStore(t_out_m, q, vec4<f32>(0.0));
        textureStore(t_out_mom, q, vec4<f32>(0.0));
        textureStore(t_dir_out, q, vec4<f32>(0.0));
        return;
    }
    var total = min(count + 1.0, p.temporal.w);
    // Wide anti-ghost clamp only when a surface's illumination shifted dramatically (doors,
    // interior lamps, entering a tunnel), leaving steady 1-spp diffuse convergence intact.
    if (count > 4.0 && cnt >= 4.0) {
        let hl = luma(hist.rgb);
        let sigma = sqrt(spatial_var);
        let band = max(5.0 * sigma, 0.5 * max(hl, lmean) + 0.05);
        if (abs(hl - lmean) > band) {
            total = min(total, 6.0);
        }
    }
    let alpha = 1.0 / total;
    let cl = luma(cur_clean.rgb);
    var c = cur_clean;
    var dir_out = cur_dir_clean;
    var lmom = vec2<f32>(cl, cl * cl);
    var hit_t = m.y;
    var out_n_enc = m.zw;
    let d_count = select(0.0, d_csum / d_wsum, d_wsum > 0.05);
    let dn_len = length(d_nsum);
    let dn = select(n, d_nsum / max(dn_len, 1e-4), dn_len > 1e-4);
    // On thin edges/foliage/dashboard trim (cnt < 4) where depth_normal tilted this frame or
    // moved onto a fresh cell, keep converged depth-matched history, sample count and a
    // stabilized normal so cs_gi_atrous does not isolate raw 1-spp blocks under motion or
    // temporal upscaling. Real multi-cell walls/floors have cnt >= 4 and keep sharp 90-deg corners.
    let thin_tilt = cnt < 4.0 && d_wsum > 0.05 && (count < 0.5 || dot(dn, n) < 0.88 || count < 0.5 * d_count || (wsum_n < 0.5 * d_wsum && count < 0.6 * d_count));
    if (thin_tilt) {
        let dh = d_hist / d_wsum;
        let dhd = d_hist_dir / d_wsum;
        let dhm = d_hist_mom / d_wsum;
        total = min(d_count + 1.0, p.temporal.w);
        let d_alpha = min(1.0 / total, 0.03);
        c = mix(dh, cur_clean, d_alpha);
        dir_out = mix(dhd, cur_dir_clean, d_alpha);
        lmom = mix(dhm.xy, lmom, d_alpha);
        hit_t = mix(dhm.z, m.y, d_alpha);
        let blended_n = mix(dn, n, 0.06);
        let bn_len = length(blended_n);
        out_n_enc = select(m.zw, gi_oct_encode(blended_n / bn_len), bn_len > 1e-4);
    } else if (count < 0.5) {
        if (cnt >= 2.0) {
            c = mix(cur_clean, s_mean, 0.7);
            dir_out = mix(cur_dir_clean, s_dir_mean, 0.7);
            let sl = luma(c.rgb);
            lmom = vec2<f32>(sl, sl * sl + spatial_var * 0.5);
        } else if (d_cnt >= 2.0) {
            c = mix(cur_clean, d_sum / d_cnt, 0.85);
            dir_out = mix(cur_dir_clean, d_dir_sum / d_cnt, 0.85);
            let sl = luma(c.rgb);
            lmom = vec2<f32>(sl, sl * sl + spatial_var * 0.5);
        }
    } else {
        c = mix(hist, cur_clean, alpha);
        dir_out = mix(hist_dir, cur_dir_clean, alpha);
        lmom = mix(hist_mom.xy, lmom, alpha);
        hit_t = mix(hist_mom.z, m.y, alpha);
    }
    let temporal_var = max(lmom.y - lmom.x * lmom.x, 0.0);
    let variance = mix(spatial_var, temporal_var, smoothstep(2.0, 6.0, total));
    textureStore(t_out, q, c);
    textureStore(t_out_m, q, vec4<f32>(m.x, total, out_n_enc));
    textureStore(t_out_mom, q, vec4<f32>(lmom, hit_t, variance));
    textureStore(t_dir_out, q, vec4<f32>(dir_out, 0.0));
}

@compute @workgroup_size(8, 8)
fn cs_gi_atrous(@builtin(global_invocation_id) gid: vec3<u32>) {
    let q = vec2<i32>(gid.xy);
    let size = vec2<i32>(textureDimensions(t_cur));
    if (any(q >= size)) {
        return;
    }
    let m = textureLoad(t_meta, q, 0);
    let c = textureLoad(t_cur, q, 0);
    let d_c = textureLoad(t_dir_cur, q, 0).xyz;
    if (m.x <= 0.0) {
        textureStore(t_out, q, c);
        textureStore(t_dir_out, q, vec4<f32>(0.0));
        return;
    }
    let mom_c = textureLoad(t_prev_mom, q, 0);
    let n = oct_decode(m.zw);
    let iz_c = 1.0 / max(m.x, 1e-4);
    let grad_iz = gi_inv_z_grad(q, size, iz_c);
    let step = max(i32(pass_step.x), 1);
    let lc = luma(c.rgb);
    let young = 1.0 + 2.0 * (1.0 - smoothstep(2.0, 10.0, m.y));
    // Analytic variance decay across passes (1 / sqrt(step)) removes per-tap moment reads and
    // per-pass moment stores while preserving variance-guided edge stopping; fresh pixels
    // relax luminance stopping so an isolated dark 1-spp sample cannot lock itself in.
    let fresh_l = 0.35 * (1.0 - smoothstep(1.0, 4.0, m.y));
    let phi_l = (4.0 / sqrt(f32(step))) * sqrt(max(mom_c.w, 0.0)) + 0.04 * max(lc, 0.0) + fresh_l + 1e-3;
    let inv_phi_l = -1.0 / phi_l;
    let inv_ptol = -1.0 / ((0.02 * m.x + 0.05) * young);
    let z_cut = (0.2 * m.x + 0.5) * young;
    // Contact-preserving tightening (ReBLUR-style): crevices with short hit distance blur less.
    let contact_k = select(0.0, -(1.0 - clamp(mom_c.z / 1.5, 0.35, 1.0)) * 0.7, step >= 4);
    let k = array<f32, 2>(0.5, 0.25);
    var rgb_sum = c.rgb * 0.25;
    var dir_sum = d_c * 0.25;
    var wsum = 0.25;
    var sky_sum = c.a * 0.25;
    var sky_wsum = 0.25;
    // Soft non-orthogonal depth fallback for isolated 1-cell thin bevels/curbs/poles/foliage
    // where gi_pow16(nd) rejects all surrounding neighbours (leaving sky_wsum near 0.25).
    // Flat surfaces and 90-degree corners always have >= 3 same-normal taps (sky_wsum >= 0.56),
    // keeping smoothstep == 1.0 (zero fallback, crisp 90-degree corner separation).
    var fb_rgb = c.rgb * 0.25;
    var fb_dir = d_c * 0.25;
    var fb_w = 0.25;
    var fb_sky = c.a * 0.25;
    var fb_sw = 0.25;
    for (var j = -1; j <= 1; j++) {
        let kj = k[abs(j)];
        for (var i = -1; i <= 1; i++) {
            if (i == 0 && j == 0) {
                continue;
            }
            let s = q + vec2<i32>(i, j) * step;
            if (any(s < vec2<i32>(0)) || any(s >= size)) {
                continue;
            }
            let ms = textureLoad(t_meta, s, 0);
            if (ms.x <= 0.0 || abs(ms.x - m.x) >= z_cut) {
                continue;
            }
            let nd = dot(oct_decode(ms.zw), n);
            if (nd <= 0.15) {
                continue;
            }
            let cs = textureLoad(t_cur, s, 0);
            let ds = textureLoad(t_dir_cur, s, 0).xyz;
            // Cap plane extrapolation by raw depth difference so noisy 1-cell slopes on grass,
            // foliage and curb edges do not reject same-depth neighbours at larger steps.
            let pdist = min(
                gi_plane_dist(m.x, ms.x, iz_c, grad_iz, vec2<f32>(f32(i * step), f32(j * step))),
                abs(ms.x - m.x),
            );
            let r2 = f32(i * i + j * j);
            let w_geo = k[abs(i)] * kj * exp(pdist * inv_ptol);
            let dl = abs(luma(cs.rgb) - lc) * inv_phi_l;
            if (nd > 0.25) {
                // Sky visibility uses pure geometric (plane + normal) weight so single-ray dark
                // outliers on curved trims and cockpit buttons smooth cleanly instead of locking in.
                let w_sky = w_geo * gi_pow16(nd);
                let w = w_sky * exp(r2 * contact_k + dl);
                rgb_sum += cs.rgb * w;
                dir_sum += ds * w;
                wsum += w;
                sky_sum += cs.a * w_sky;
                sky_wsum += w_sky;
            }
            let w_fb_s = w_geo * (nd * nd);
            let w_fb = w_fb_s * exp(r2 * contact_k + dl * 0.25);
            fb_rgb += cs.rgb * w_fb;
            fb_dir += ds * w_fb;
            fb_w += w_fb;
            fb_sky += cs.a * w_fb_s;
            fb_sw += w_fb_s;
        }
    }
    let inv_w = 1.0 / max(wsum, 1e-5);
    let inv_fb_w = 1.0 / max(fb_w, 1e-5);
    let w_blend = smoothstep(0.28, 0.54, wsum);
    let out_rgb = mix(fb_rgb * inv_fb_w, rgb_sum * inv_w, w_blend);
    let out_dir = mix(fb_dir * inv_fb_w, dir_sum * inv_w, w_blend);
    let out_sky = mix(
        fb_sky / max(fb_sw, 1e-5),
        sky_sum / max(sky_wsum, 1e-5),
        smoothstep(0.28, 0.54, sky_wsum),
    );
    textureStore(t_out, q, vec4<f32>(out_rgb, out_sky));
    textureStore(t_dir_out, q, vec4<f32>(out_dir, 0.0));
}

fn gi_pack_dir(rgb: vec3<f32>, dir_v: vec3<f32>, n0: vec3<f32>) -> vec4<f32> {
    let y0 = luma(rgb);
    if (y0 <= 1e-5) {
        return vec4<f32>(0.0);
    }
    var l1 = dir_v / y0;
    let len = length(l1);
    if (len > 1.0) {
        l1 = l1 / len;
    }
    let ref_l = max(0.5 + 0.5 * dot(l1, n0), 0.25);
    return vec4<f32>(l1, ref_l);
}

@compute @workgroup_size(8, 8)
fn cs_gi_upsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    let px = vec2<i32>(gid.xy);
    let full_size = vec2<i32>(p.size.xy);
    if (px.x >= full_size.x || px.y >= full_size.y) {
        return;
    }
    let px_dir = px + vec2<i32>(0, full_size.y);
    let depth = textureLoad(t_depth, px, 0);
    if (depth <= 0.0) {
        textureStore(t_out, px, vec4<f32>(0.0, 0.0, 0.0, -1.0));
        textureStore(t_out, px_dir, vec4<f32>(0.0));
        return;
    }
    let z = linear_depth(depth);
    let size = vec2<i32>(textureDimensions(t_cur));
    let inv_size = 1.0 / vec2<f32>(size);
    let f = (vec2<f32>(px) - vec2<f32>(f32(GI_OFF))) / f32(GI_DIV);
    let b = vec2<i32>(floor(f));
    let fr = f - floor(f);
    let tol = 0.02 * z + 0.05;
    let n_cell = clamp(vec2<i32>(round(f)), vec2<i32>(0), size - vec2<i32>(1));
    let n0 = oct_decode(textureLoad(t_meta, n_cell, 0).zw);
    // Fast path: gather the four surrounding ray depths in one op and sample `t_cur` and
    // `t_dir_cur` with hardware bilinear fetches when all four match the pixel's depth or 1/z plane.
    if (b.x >= 0 && b.y >= 0 && b.x + 1 < size.x && b.y + 1 < size.y) {
        let uv_g = (vec2<f32>(b) + vec2<f32>(1.0)) * inv_size;
        let zs = textureGather(0, t_meta, s_gi_lin, uv_g); // w=00, z=10, x=01, y=11
        let d_vec = vec4<f32>(zs.w, zs.z, zs.x, zs.y);
        let valid = d_vec > vec4<f32>(0.0);
        if (all(valid)) {
            let max_dz = max(max(abs(d_vec.x - z), abs(d_vec.y - z)), max(abs(d_vec.z - z), abs(d_vec.w - z)));
            var flat = max_dz < tol;
            if (!flat && max_dz < 0.25 * z + 0.4) {
                let iz_top = mix(1.0 / d_vec.x, 1.0 / d_vec.y, fr.x);
                let iz_bot = mix(1.0 / d_vec.z, 1.0 / d_vec.w, fr.x);
                flat = abs(1.0 - z * mix(iz_top, iz_bot, fr.y)) * z < tol;
            }
            if (flat) {
                let uv_c = (f + vec2<f32>(0.5)) * inv_size;
                let out_c = textureSampleLevel(t_cur, s_gi_lin, uv_c, 0.0);
                let out_d = textureSampleLevel(t_dir_cur, s_gi_lin, uv_c, 0.0).xyz;
                textureStore(t_out, px, out_c);
                textureStore(t_out, px_dir, gi_pack_dir(out_c.rgb, out_d, n0));
                return;
            }
        }
        let dz = abs(d_vec - vec4<f32>(z));
        let wb = vec4<f32>(
            (1.0 - fr.x) * (1.0 - fr.y),
            fr.x * (1.0 - fr.y),
            (1.0 - fr.x) * fr.y,
            fr.x * fr.y,
        ) + vec4<f32>(1e-3);
        let wd = wb
            * (vec4<f32>(1.0) - smoothstep(vec4<f32>(0.0), vec4<f32>(tol), dz))
            * select(vec4<f32>(0.0), vec4<f32>(1.0), valid);
        let wsum = wd.x + wd.y + wd.z + wd.w;
        var out = vec4<f32>(0.0, 0.0, 0.0, -1.0);
        var out_d = vec3<f32>(0.0);
        if (wsum > 0.02) {
            var acc = vec4<f32>(0.0);
            var acc_d = vec3<f32>(0.0);
            if (wd.x > 1e-4) {
                acc += textureLoad(t_cur, b, 0) * wd.x;
                acc_d += textureLoad(t_dir_cur, b, 0).xyz * wd.x;
            }
            if (wd.y > 1e-4) {
                acc += textureLoad(t_cur, b + vec2<i32>(1, 0), 0) * wd.y;
                acc_d += textureLoad(t_dir_cur, b + vec2<i32>(1, 0), 0).xyz * wd.y;
            }
            if (wd.z > 1e-4) {
                acc += textureLoad(t_cur, b + vec2<i32>(0, 1), 0) * wd.z;
                acc_d += textureLoad(t_dir_cur, b + vec2<i32>(0, 1), 0).xyz * wd.z;
            }
            if (wd.w > 1e-4) {
                acc += textureLoad(t_cur, b + vec2<i32>(1, 1), 0) * wd.w;
                acc_d += textureLoad(t_dir_cur, b + vec2<i32>(1, 1), 0).xyz * wd.w;
            }
            out = acc / wsum;
            out_d = acc_d / wsum;
        } else {
            let err = select(vec4<f32>(1e9), dz, valid);
            let m0 = min(err.x, err.y);
            let m1 = min(err.z, err.w);
            if (min(m0, m1) < tol * 3.0) {
                let off = select(
                    select(vec2<i32>(0, 1), vec2<i32>(1, 1), err.w <= err.z),
                    select(vec2<i32>(0, 0), vec2<i32>(1, 0), err.y <= err.x),
                    m0 <= m1,
                );
                out = textureLoad(t_cur, b + off, 0);
                out_d = textureLoad(t_dir_cur, b + off, 0).xyz;
            }
        }
        textureStore(t_out, px, out);
        textureStore(t_out, px_dir, select(vec4<f32>(0.0), gi_pack_dir(out.rgb, out_d, n0), out.a >= 0.0));
        return;
    }
    var sum = vec4<f32>(0.0);
    var dsum = vec3<f32>(0.0);
    var wsum = 0.0;
    var best = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    var best_dir = vec3<f32>(0.0);
    var best_d = tol * 3.0;
    for (var j = 0; j <= 1; j++) {
        for (var i = 0; i <= 1; i++) {
            let s = clamp(b + vec2<i32>(i, j), vec2<i32>(0), size - vec2<i32>(1));
            let ms = textureLoad(t_meta, s, 0);
            if (ms.x <= 0.0) {
                continue;
            }
            let dz = abs(ms.x - z);
            if (dz >= best_d && dz >= tol) {
                continue;
            }
            let c = textureLoad(t_cur, s, 0);
            let cd = textureLoad(t_dir_cur, s, 0).xyz;
            if (dz < best_d) {
                best_d = dz;
                best = c;
                best_dir = cd;
            }
            let w = (select(1.0 - fr.x, fr.x, i == 1) * select(1.0 - fr.y, fr.y, j == 1) + 1e-3) * (1.0 - smoothstep(0.0, tol, dz));
            sum += c * w;
            dsum += cd * w;
            wsum += w;
        }
    }
    let out_c = select(best, sum / wsum, wsum > 0.02);
    let out_d = select(best_dir, dsum / wsum, wsum > 0.02);
    textureStore(t_out, px, out_c);
    textureStore(t_out, px_dir, select(vec4<f32>(0.0), gi_pack_dir(out_c.rgb, out_d, n0), out_c.a >= 0.0));
}
