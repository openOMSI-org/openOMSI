// Enhanced+ (experimental, `rt_gi`): the traced global illumination's denoiser (rt.rs `gi`),
// part of the reflections' denoiser module (rt_denoise.wgsl: its bindings, `vehicle_prev`,
// `oct_decode`, `luma`). Between the rays (rt_gi.wgsl `cs_gi`, one per GI_DIV x GI_DIV pixels,
// jittered across the cell each frame when history is active) and the main pass:
// - `cs_gi_temporal`: reprojects via prepass motion vectors when bound (`p.temporal.y`), else
//   via `prev_view_proj` and the player's vehicle transform; suppresses single-ray fireflies,
//   seeds newly disoccluded pixels from same-surface neighbours, tracks luminance moments,
//   mean hit distance and variance;
// - `cs_gi_atrous`: four SVGF-style 3 x 3 a-trous passes (steps 1, 2, 4, 8) with a 3 x 3
//   Gaussian variance pre-filter on pass 0, inverse-depth plane, normal, contact hit-distance
//   tightening and variance-guided luminance edge-stopping (sky visibility is filtered with its
//   own scalar weight);
// - `cs_gi_upsample`: up to the full picture using bilinear weights guarded by inverse-depth
//   plane distance and surface normal (falling back to the closest in-depth ray on thin bevels);
//   a = -1 where no surrounding ray matches the pixel's surface.
// The history's meta (t_out_m): x the view depth, y the frames in it, zw the normal.
// The moments (t_out_mom): x luma mean, y luma second moment, z mean hit distance, w variance.

@group(0) @binding(12) var t_prev_mom: texture_2d<f32>;
@group(0) @binding(13) var t_out_mom: texture_storage_2d<rgba16float, write>;
@group(0) @binding(14) var t_motion: texture_2d<f32>;

// (one ray per GI_DIV x GI_DIV pixels, rotating through the block: rt_gi.wgsl `gi_off_at`)
const GI_DIV: i32 = 4;
const GI_OFF: i32 = 2;

fn gi_off_at(frame_i: u32) -> vec2<i32> {
    let i = frame_i & 15u;
    let bx = (i & 1u) ^ ((i >> 1u) & 1u);
    let by = (i >> 1u) & 1u;
    let x = i32((bx << 1u) | (((i >> 2u) & 1u) ^ ((i >> 3u) & 1u)));
    let y = i32((by << 1u) | ((i >> 3u) & 1u));
    return vec2<i32>(x, y);
}

fn gi_cell_px(q: vec2<i32>, off: vec2<i32>) -> vec2<i32> {
    return min(q * GI_DIV + off, vec2<i32>(p.size.xy) - vec2<i32>(1));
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

fn gi_full_inv_z_grad(px: vec2<i32>, size: vec2<i32>, iz_c: f32) -> vec2<f32> {
    var gx = 0.0;
    var bx = 1e30;
    for (var sx = -1; sx <= 1; sx += 2) {
        let s = px + vec2<i32>(sx, 0);
        if (s.x >= 0 && s.x < size.x) {
            let ds = textureLoad(t_depth, s, 0);
            if (ds > 0.0) {
                let d = (1.0 / linear_depth(ds) - iz_c) * f32(sx);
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
        let s = px + vec2<i32>(0, sy);
        if (s.y >= 0 && s.y < size.y) {
            let ds = textureLoad(t_depth, s, 0);
            if (ds > 0.0) {
                let d = (1.0 / linear_depth(ds) - iz_c) * f32(sy);
                if (abs(d) < by) {
                    by = abs(d);
                    gy = d;
                }
            }
        }
    }
    return vec2<f32>(gx, gy);
}

fn gi_plane_dist(z_c: f32, z_s: f32, iz_c: f32, grad_iz: vec2<f32>, off: vec2<f32>) -> f32 {
    return abs(1.0 - z_s * (iz_c + dot(grad_iz, off))) * z_c;
}

@compute @workgroup_size(8, 8)
fn cs_gi_temporal(@builtin(global_invocation_id) gid: vec3<u32>) {
    let q = vec2<i32>(gid.xy);
    let size = vec2<i32>(textureDimensions(t_cur));
    if (any(q >= size)) {
        return;
    }
    let m = textureLoad(t_meta, q, 0);
    let cur = textureLoad(t_cur, q, 0);
    if (m.x <= 0.0) {
        textureStore(t_out, q, cur);
        textureStore(t_out_m, q, vec4<f32>(0.0));
        textureStore(t_out_mom, q, vec4<f32>(0.0));
        return;
    }
    let n = oct_decode(m.zw);
    let cur_off = select(vec2<i32>(GI_OFF), gi_off_at(u32(p.eye.w)), p.temporal.x > 0.5);
    let prev_off = gi_off_at((u32(p.eye.w) + 15u) & 15u);
    let px = gi_cell_px(q, cur_off);
    let depth = textureLoad(t_depth, px, 0);
    let pt = world_pos((vec2<f32>(px) + vec2<f32>(0.5)) * p.size.zw, depth);
    // --- same-surface 3 x 3 stats of this frame's rays for firefly damping, variance seeding
    // on disocclusion and wide anti-ghosting bounds
    let iz_c = 1.0 / max(m.x, 1e-4);
    let grad_iz = gi_inv_z_grad(q, size, iz_c);
    let plane_tol = 0.08 * m.x + 0.15;
    var s_sum = vec4<f32>(0.0);
    var lm1 = 0.0;
    var lm2 = 0.0;
    var cnt = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let s = q + vec2<i32>(i, j);
            if (any(s < vec2<i32>(0)) || any(s >= size)) {
                continue;
            }
            let ms = textureLoad(t_meta, s, 0);
            if (ms.x <= 0.0) {
                continue;
            }
            let ns = oct_decode(ms.zw);
            let pdist = gi_plane_dist(m.x, ms.x, iz_c, grad_iz, vec2<f32>(f32(i), f32(j)));
            if (pdist < plane_tol && dot(ns, n) > 0.7) {
                let cs = textureLoad(t_cur, s, 0);
                let l = luma(cs.rgb);
                s_sum += cs;
                lm1 += l;
                lm2 += l * l;
                cnt += 1.0;
            }
        }
    }
    var cur_clean = cur;
    var s_mean = cur;
    var spatial_var = 0.0;
    var lmean = luma(cur.rgb);
    if (cnt > 0.0) {
        s_mean = s_sum / cnt;
        lmean = lm1 / cnt;
        spatial_var = max(lm2 / cnt - lmean * lmean, 0.0);
        // Suppress isolated single-ray fireflies before they enter the temporal history or
        // inflate the second moment for the next 24 frames.
        if (cnt >= 4.0) {
            let cl = luma(cur.rgb);
            let cap = lmean + 3.5 * sqrt(spatial_var) + 0.15 * lmean + 0.02;
            if (cl > cap) {
                cur_clean = vec4<f32>(cur.rgb * (cap / max(cl, 1e-6)), cur.a);
            }
        }
    }
    // --- reprojection: prepass motion vectors handle AI cars, pedestrians and doors when the
    // temporal upscaler wrote them; otherwise static world + player vehicle transform
    let pc = p.prev_view_proj * vec4<f32>(vehicle_prev(pt), 1.0);
    var hist = vec4<f32>(0.0);
    var hist_mom = vec4<f32>(0.0);
    var count = 0.0;
    if (p.temporal.x > 0.5) {
        var have_uv = false;
        var puv = vec2<f32>(0.0);
        var ref_z = pc.w;
        var ptol = 0.03 * max(pc.w, 0.1) + 0.1;
        if (pc.w > 0.05) {
            puv = vec2<f32>(pc.x / pc.w * 0.5 + 0.5, 0.5 - pc.y / pc.w * 0.5);
            have_uv = true;
        }
        if (p.temporal.y > 0.5) {
            let mv = textureLoad(t_motion, px, 0).xy;
            let muv = (vec2<f32>(px) + vec2<f32>(0.5) + mv) * p.size.zw;
            if (!have_uv || length((muv - puv) * p.size.xy) > 1.5) {
                ref_z = m.x;
                ptol = 0.08 * m.x + 0.3;
            }
            puv = muv;
            have_uv = true;
        }
        if (have_uv && all(puv >= vec2<f32>(0.0)) && all(puv < vec2<f32>(1.0))) {
            // (last frame's rays sat at cell k * GI_DIV + prev_off)
            let f = (puv * p.size.xy - (vec2<f32>(prev_off) + vec2<f32>(0.5))) / f32(GI_DIV);
            let b = vec2<i32>(floor(f));
            let fr = f - floor(f);
            var wsum = 0.0;
            var csum = 0.0;
            for (var j = 0; j <= 1; j++) {
                for (var i = 0; i <= 1; i++) {
                    let s = b + vec2<i32>(i, j);
                    if (all(s >= vec2<i32>(0)) && all(s < size)) {
                        let pm = textureLoad(t_prev_m, s, 0);
                        let w = select(1.0 - fr.x, fr.x, i == 1) * select(1.0 - fr.y, fr.y, j == 1);
                        if (pm.x > 0.0 && abs(pm.x - ref_z) < ptol && dot(oct_decode(pm.zw), n) > 0.85 && w > 1e-3) {
                            hist += textureLoad(t_prev, s, 0) * w;
                            hist_mom += textureLoad(t_prev_mom, s, 0) * w;
                            csum += pm.y * w;
                            wsum += w;
                        }
                    }
                }
            }
            if (wsum > 0.05) {
                hist /= wsum;
                hist_mom /= wsum;
                count = csum / wsum;
            }
        }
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
    var lmom = vec2<f32>(cl, cl * cl);
    var hit_t = m.y;
    if (count < 0.5) {
        // Seed freshly disoccluded surfaces with same-surface neighbours to suppress 1-spp flash.
        c = select(cur_clean, mix(cur_clean, s_mean, 0.7), cnt >= 2.0);
        let sl = luma(c.rgb);
        lmom = vec2<f32>(sl, sl * sl + spatial_var * 0.5);
    } else {
        c = mix(hist, cur_clean, alpha);
        lmom = mix(hist_mom.xy, lmom, alpha);
        hit_t = mix(hist_mom.z, m.y, alpha);
    }
    let temporal_var = max(lmom.y - lmom.x * lmom.x, 0.0);
    let variance = mix(spatial_var, temporal_var, smoothstep(2.0, 6.0, total));
    textureStore(t_out, q, c);
    textureStore(t_out_m, q, vec4<f32>(m.x, total, m.zw));
    textureStore(t_out_mom, q, vec4<f32>(lmom, hit_t, variance));
}

// 3 x 3 Gaussian pre-filter of temporal variance (SVGF pass 0), kept on the same surface.
fn gi_filtered_variance(q: vec2<i32>, size: vec2<i32>, iz_c: f32, grad_iz: vec2<f32>, n: vec3<f32>, z: f32) -> f32 {
    let ptol = 0.05 * z + 0.08;
    var vsum = 0.0;
    var wsum = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let s = q + vec2<i32>(i, j);
            if (any(s < vec2<i32>(0)) || any(s >= size)) {
                continue;
            }
            let ms = textureLoad(t_meta, s, 0);
            if (ms.x <= 0.0) {
                continue;
            }
            let wk = select(0.5, 0.25, i != 0) * select(0.5, 0.25, j != 0);
            let pdist = gi_plane_dist(z, ms.x, iz_c, grad_iz, vec2<f32>(f32(i), f32(j)));
            let wg = select(0.0, 1.0, pdist < ptol && dot(oct_decode(ms.zw), n) > 0.75);
            let w = wk * select(wg, 1.0, i == 0 && j == 0);
            vsum += textureLoad(t_prev_mom, s, 0).w * w;
            wsum += w;
        }
    }
    return vsum / max(wsum, 1e-4);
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
    let mom_c = textureLoad(t_prev_mom, q, 0);
    if (m.x <= 0.0) {
        textureStore(t_out, q, c);
        textureStore(t_out_mom, q, mom_c);
        return;
    }
    let n = oct_decode(m.zw);
    let iz_c = 1.0 / max(m.x, 1e-4);
    let grad_iz = gi_inv_z_grad(q, size, iz_c);
    let step = max(i32(pass_step.x), 1);
    var var_c = mom_c.w;
    if (pass_step.y > 0.5) {
        var_c = gi_filtered_variance(q, size, iz_c, grad_iz, n, m.x);
    }
    let lc = luma(c.rgb);
    // Relative luminance floor preserves smooth sunlight gradients while variance controls noise.
    let phi_l = 4.0 * sqrt(max(var_c, 0.0)) + 0.04 * max(lc, 0.0) + 1e-3;
    let plane_tol = 0.02 * m.x + 0.04;
    let z_cut = 0.2 * m.x + 0.5;
    // Contact-preserving tightening (ReBLUR-style): crevices with short hit distance blur less.
    let hit_scale = select(1.0, clamp(mom_c.z / 1.5, 0.35, 1.0), step >= 4);
    let k = array<f32, 2>(0.5, 0.25);
    var rgb_sum = vec3<f32>(0.0);
    var wsum = 0.0;
    var vsum = 0.0;
    var sky_sum = 0.0;
    var sky_wsum = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let s = q + vec2<i32>(i, j) * step;
            if (any(s < vec2<i32>(0)) || any(s >= size)) {
                continue;
            }
            let ms = textureLoad(t_meta, s, 0);
            if (ms.x <= 0.0) {
                continue;
            }
            let cs = textureLoad(t_cur, s, 0);
            let vs = textureLoad(t_prev_mom, s, 0).w;
            let pdist = gi_plane_dist(m.x, ms.x, iz_c, grad_iz, vec2<f32>(f32(i * step), f32(j * step)));
            let w_plane = select(0.0, exp(-pdist / plane_tol), abs(ms.x - m.x) < z_cut);
            let w_normal = pow(max(dot(oct_decode(ms.zw), n), 0.0), 32.0);
            let r2 = f32(i * i + j * j);
            let w_contact = select(1.0, exp(-r2 * (1.0 - hit_scale) * 0.7), step >= 4);
            let w_space = k[abs(i)] * k[abs(j)] * w_contact;
            let w_geom = w_space * select(w_plane * w_normal, 1.0, i == 0 && j == 0);
            let w_luma = select(exp(-abs(luma(cs.rgb) - lc) / phi_l), 1.0, i == 0 && j == 0);
            let w = w_geom * w_luma;
            rgb_sum += cs.rgb * w;
            vsum += vs * w * w;
            wsum += w;
            // Filter sky visibility independently of bounced irradiance hue/brightness.
            let w_sky = w_geom * select(exp(-abs(cs.a - c.a) / 0.35), 1.0, i == 0 && j == 0);
            sky_sum += cs.a * w_sky;
            sky_wsum += w_sky;
        }
    }
    let out_rgb = rgb_sum / max(wsum, 1e-5);
    let out_sky = sky_sum / max(sky_wsum, 1e-5);
    let out_var = vsum / max(wsum * wsum, 1e-8);
    textureStore(t_out, q, vec4<f32>(out_rgb, out_sky));
    textureStore(t_out_mom, q, vec4<f32>(mom_c.xyz, out_var));
}

@compute @workgroup_size(8, 8)
fn cs_gi_upsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    let px = vec2<i32>(gid.xy);
    if (f32(px.x) >= p.size.x || f32(px.y) >= p.size.y) {
        return;
    }
    let depth = textureLoad(t_depth, px, 0);
    if (depth <= 0.0) {
        textureStore(t_out, px, vec4<f32>(0.0, 0.0, 0.0, -1.0));
        return;
    }
    let uv = (vec2<f32>(px) + vec2<f32>(0.5)) * p.size.zw;
    let world = world_pos(uv, depth);
    let n = depth_normal(px, world, depth);
    let z = linear_depth(depth);
    let iz_c = 1.0 / max(z, 1e-4);
    let grad_iz = gi_full_inv_z_grad(px, vec2<i32>(p.size.xy), iz_c);
    let size = vec2<i32>(textureDimensions(t_cur));
    let cur_off = select(vec2<i32>(GI_OFF), gi_off_at(u32(p.eye.w)), p.temporal.x > 0.5);
    let f = (vec2<f32>(px) - vec2<f32>(cur_off)) / f32(GI_DIV);
    let b = vec2<i32>(floor(f));
    let fr = f - floor(f);
    let tol = 0.02 * z + 0.04;
    let z_cut = 0.1 * z + 0.15;
    var sum = vec4<f32>(0.0);
    var wsum = 0.0;
    var best = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    var best_score = 0.0;
    // Four surrounding rays on this frame's grid, weighted by bilinear position, inverse-depth
    // plane distance and surface normal so bounced light does not bleed across 90-degree corners.
    for (var j = 0; j <= 1; j++) {
        for (var i = 0; i <= 1; i++) {
            let s = clamp(b + vec2<i32>(i, j), vec2<i32>(0), size - vec2<i32>(1));
            let ms = textureLoad(t_meta, s, 0);
            if (ms.x <= 0.0) {
                continue;
            }
            let dz = abs(ms.x - z);
            let ns = oct_decode(ms.zw);
            let nd = dot(ns, n);
            let c = textureLoad(t_cur, s, 0);
            // Prefer normal-aligned fallback rays, while allowing close-depth fallback on thin
            // bevels and poles where none of the 4 surrounding rays share the pixel's exact normal.
            if (dz < tol * 3.0) {
                let score = select(0.5 * exp(-dz / tol), 1.0 + nd * exp(-dz / tol), nd > 0.35);
                if (score > best_score) {
                    best_score = score;
                    best = c;
                }
            }
            if (dz > z_cut || nd <= 0.0) {
                continue;
            }
            let sp = gi_cell_px(s, cur_off);
            let pdist = gi_plane_dist(z, ms.x, iz_c, grad_iz, vec2<f32>(sp - px));
            let w_bilin = select(1.0 - fr.x, fr.x, i == 1) * select(1.0 - fr.y, fr.y, j == 1) + 1e-3;
            let w_plane = exp(-pdist / tol);
            let w_normal = pow(nd, 16.0);
            let w = w_bilin * w_plane * w_normal;
            sum += c * w;
            wsum += w;
        }
    }
    var out = best;
    if (wsum > 0.02) {
        out = sum / wsum;
    }
    textureStore(t_out, px, out);
}
