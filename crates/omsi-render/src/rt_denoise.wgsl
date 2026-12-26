// Enhanced+: the traced reflections' denoiser (rt.rs), between the rays (rt_reflect.wgsl
// `cs_reflect`) and the composite.
//
// A glossy surface's rays follow its lobe, a new direction every frame: one ray is noise, the
// lobe's average is the reflection. That average is gathered
// - over the frames (`cs_temporal`): each pixel's history is found where its surface was a
//   frame ago - or, for a smooth one, where the mirror image of what it reflects was, which
//   moves with the reflected scene and not with the mirror - and kept as long as the same
//   surface lies there; it is held inside the spread of this frame's rays round the pixel,
//   so that nothing that has moved leaves a trail. A mirror keeps no history: its one ray is
//   exact. The luminance's first two moments are kept along, for how noisy the pixel still is;
// - over the pixels round it (`cs_atrous`, three passes of a 3 x 3 a-trous wavelet 1, 2 and 4
//   pixels apart): only from those on the same surface (distance, normal, roughness), as far
//   round as its lobe spreads the reflection on the screen, and less from those whose colour
//   differs by more than the pixel's own noise (its variance) explains.

@group(0) @binding(5) var t_meta: texture_2d<f32>;
@group(0) @binding(6) var t_cur: texture_2d<f32>;
// the temporal pass: last frame's history and its moments; the a-trous passes: this frame's
// rays (their reach in a) and moments (the first pass's variance in w)
@group(0) @binding(7) var t_prev: texture_2d<f32>;
@group(0) @binding(8) var t_prev_m: texture_2d<f32>;
@group(0) @binding(9) var t_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(10) var t_out_m: texture_storage_2d<rgba16float, write>;
// x the a-trous step (pixels), y 1 when the variance is the moments' (the first pass)
@group(0) @binding(11) var<uniform> pass_step: vec4<f32>;
@group(0) @binding(14) var t_motion: texture_2d<f32>;
// temporal pass: previous frame's surface meta (dist, rough, oct normal); a-trous passes:
// this frame's temporal output (frame age in .a) so fresh_l stays active across all steps.
@group(0) @binding(16) var t_prev_meta: texture_2d<f32>;

// The rays' grid: one per REFL_DIV x REFL_DIV pixels.
override REFL_DIV: i32 = 1;

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn to_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(0.25 * c.r + 0.5 * c.g + 0.25 * c.b, 0.5 * c.r - 0.5 * c.b, -0.25 * c.r + 0.5 * c.g - 0.25 * c.b);
}

fn from_ycocg(c: vec3<f32>) -> vec3<f32> {
    return max(vec3<f32>(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z), vec3<f32>(0.0));
}

fn oct_decode(e: vec2<f32>) -> vec3<f32> {
    var n = vec3<f32>(e, 1.0 - abs(e.x) - abs(e.y));
    let t = max(-n.z, 0.0);
    n = vec3<f32>(n.xy + select(vec2<f32>(t), vec2<f32>(-t), n.xy >= vec2<f32>(0.0)), n.z);
    return normalize(n);
}

fn pow32(x: f32) -> f32 {
    let x2 = x * x;
    let x4 = x2 * x2;
    let x8 = x4 * x4;
    let x16 = x8 * x8;
    return x16 * x16;
}

// Unpack roughness and picked sub-pixel offset encoded in `t_meta.y` by `cs_reflect`.
fn refl_unpack_rough(my: f32) -> f32 {
    let a = select(my, -my - 1.0, my < 0.0);
    return select(a, a - 2.0, a > 1.5);
}

fn refl_unpack_sub(my: f32) -> vec2<i32> {
    let iy = my < 0.0;
    let a = select(my, -my - 1.0, iy);
    return vec2<i32>(select(0, 1, a > 1.5), select(0, 1, iy));
}

// The place on the screen a ray's grid cell stands for (uv of its middle).
fn cell_uv(q: vec2<i32>) -> vec2<f32> {
    return (vec2<f32>(q * REFL_DIV) + vec2<f32>(0.5 * f32(REFL_DIV))) * p.size.zw;
}

// A point on the player's vehicle where it was a frame ago (the vehicle moves under the
// camera: its own surfaces stay put on the screen while the world slides past).
fn vehicle_prev(pt: vec3<f32>) -> vec3<f32> {
    if (p.vehicle_box.w < 0.5) {
        return pt;
    }
    let d = pt - p.vehicle_now.xyz;
    let cn = cos(p.vehicle_now.w);
    let sn = sin(p.vehicle_now.w);
    // (into the vehicle's frame: its heading turned back)
    let local = vec3<f32>(d.x * cn + d.y * sn, -d.x * sn + d.y * cn, d.z) - p.vehicle_centre.xyz;
    if (any(abs(local) > p.vehicle_box.xyz + vec3<f32>(0.3))) {
        return pt;
    }
    let l = local + p.vehicle_centre.xyz;
    let cp = cos(p.vehicle_prev.w);
    let sp = sin(p.vehicle_prev.w);
    return p.vehicle_prev.xyz + vec3<f32>(l.x * cp - l.y * sp, l.x * sp + l.y * cp, l.z);
}

// How far round (in rays) a surface's reflection is spread on the screen: the lobe's angle
// (about alpha) over what it reflects `reach` metres behind it, seen from `dist` - nothing for
// a mirror, more for a rougher surface and for what it reflects from further away (a
// reflection touching its object stays sharp where it meets it).
fn lobe_radius(uv: vec2<f32>, rough: f32, reach: f32, dist: f32) -> f32 {
    let a = rough * rough;
    let angle = a * reach / (dist + reach);
    // (the angle one ray's cell spans: shift NDC y directly instead of a second mat4 multiply)
    let h0 = p.inv_view_proj * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.001, 1.0);
    let h1 = h0 + p.inv_view_proj[1] * (-2.0 * p.size.w * f32(REFL_DIV));
    let v0 = normalize(h0.xyz / h0.w - p.eye.xyz);
    let v1 = normalize(h1.xyz / h1.w - p.eye.xyz);
    let cell = max(length(v1 - v0), 1e-6);
    return min(angle / cell, 24.0);
}

// Screen-space gradient of 1 / dist at `q`, picking the smaller-slope side on each axis so
// depth edges do not tilt the plane estimate. Over a 3 x 3 a-trous footprint `1 / dist` stays
// nearly exact-affine on flat roads and walls, removing per-tap G-buffer and matrix lookups.
fn refl_inv_z_grad(q: vec2<i32>, size: vec2<i32>, iz_c: f32) -> vec2<f32> {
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

fn refl_plane_dist(dist: f32, ms_x: f32, iz_c: f32, grad_iz: vec2<f32>, off: vec2<f32>) -> f32 {
    // Cap plane extrapolation by raw distance difference so noisy 1-cell slopes on curved
    // trim, bumpers and wet kerbs do not reject same-surface neighbours at larger steps.
    return min(abs(1.0 - ms_x * (iz_c + dot(grad_iz, off))) * dist, abs(ms_x - dist));
}

// 3 x 3 Gaussian pre-filter of temporal variance (SVGF pass 0), kept on the same surface.
fn refl_filtered_variance(q: vec2<i32>, size: vec2<i32>, iz_c: f32, grad_iz: vec2<f32>, n: vec3<f32>, dist: f32, rough: f32) -> f32 {
    let ptol = 0.04 * dist + 0.08;
    let z_cut = 0.15 * dist + 0.3;
    var vsum = 0.0;
    var wsum = 0.0;
    for (var j = -1; j <= 1; j++) {
        let wk_y = select(0.5, 0.25, j != 0);
        for (var i = -1; i <= 1; i++) {
            let s = q + vec2<i32>(i, j);
            if (any(s < vec2<i32>(0)) || any(s >= size)) {
                continue;
            }
            let ms = textureLoad(t_meta, s, 0);
            if (ms.x <= 0.0) {
                continue;
            }
            let wk = select(0.5, 0.25, i != 0) * wk_y;
            var wg = 1.0;
            if (i != 0 || j != 0) {
                let pdist = refl_plane_dist(dist, ms.x, iz_c, grad_iz, vec2<f32>(f32(i), f32(j)));
                let ok = abs(ms.x - dist) < z_cut
                    && pdist < ptol
                    && abs(refl_unpack_rough(ms.y) - rough) < 0.25
                    && dot(oct_decode(ms.zw), n) > 0.75;
                wg = select(0.0, 1.0, ok);
            }
            let w = wk * wg;
            vsum += textureLoad(t_prev_m, s, 0).w * w;
            wsum += w;
        }
    }
    return vsum / max(wsum, 1e-4);
}

@compute @workgroup_size(8, 8)
fn cs_temporal(@builtin(global_invocation_id) gid: vec3<u32>) {
    let q = vec2<i32>(gid.xy);
    let size = vec2<i32>(textureDimensions(t_cur));
    if (any(q >= size)) {
        return;
    }
    let m = textureLoad(t_meta, q, 0);
    if (m.x <= 0.0) {
        textureStore(t_out, q, vec4<f32>(0.0));
        textureStore(t_out_m, q, vec4<f32>(0.0));
        return;
    }
    let cur = textureLoad(t_cur, q, 0);
    let dist = m.x;
    let rough = refl_unpack_rough(m.y);
    let n = oct_decode(m.zw);
    let px = min(q * REFL_DIV + refl_unpack_sub(m.y), vec2<i32>(p.size.xy) - vec2<i32>(1));
    let uv = (vec2<f32>(px) + vec2<f32>(0.5)) * p.size.zw;
    let view = normalize(world_pos(uv, 0.001) - p.eye.xyz);
    let pt = p.eye.xyz + view * dist;
    let clip_w = (p.view_proj * vec4<f32>(pt, 1.0)).w;
    // --- this frame's rays round the pixel, on its own surface (depth, normal and roughness):
    // their mean and spread (in YCoCg, where a box round them holds the colours better)
    let tol = 0.03 * dist + 0.1;
    var m1 = vec3<f32>(0.0);
    var m2 = vec3<f32>(0.0);
    var lm1 = 0.0;
    var lm2 = 0.0;
    var cnt = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let s = clamp(q + vec2<i32>(i, j), vec2<i32>(0), size - vec2<i32>(1));
            let is_center = i == 0 && j == 0;
            var same = is_center;
            if (!is_center) {
                let ms = textureLoad(t_meta, s, 0);
                same = ms.x > 0.0
                    && abs(ms.x - dist) < tol
                    && abs(refl_unpack_rough(ms.y) - rough) < 0.25
                    && dot(oct_decode(ms.zw), n) > 0.7;
            }
            if (same) {
                let c = select(textureLoad(t_cur, s, 0).rgb, cur.rgb, is_center);
                let y = to_ycocg(c);
                m1 += y;
                m2 += y * y;
                let l = luma(c);
                lm1 += l;
                lm2 += l * l;
                cnt += 1.0;
            }
        }
    }
    m1 /= cnt;
    let sigma = sqrt(max(m2 / cnt - m1 * m1, vec3<f32>(0.0)));
    let lmean = lm1 / cnt;
    let spatial_var = max(lm2 / cnt - lmean * lmean, 0.0);
    // Soft firefly suppression on glossy 1-spp rays before updating temporal moments.
    let glossy_k = smoothstep(0.20, 0.32, rough);
    var cur_rgb = cur.rgb;
    if (glossy_k > 0.0 && cnt >= 4.0) {
        let cl = luma(cur_rgb);
        let cap = lmean + 3.5 * sqrt(spatial_var) + 0.2 * lmean + 0.03;
        if (cl > cap) {
            cur_rgb = cur_rgb * (cap / max(cl, 1e-6));
        }
    }
    // --- where the history is: prepass motion vectors when bound (dynamic AI traffic, doors),
    // otherwise the surface a frame ago and, for a smooth static one, the mirror image of what
    // it reflects (as far behind the surface as the ray went)
    let prev_pt = vehicle_prev(pt);
    let on_vehicle = any(prev_pt != pt);
    let pc = p.prev_view_proj * vec4<f32>(prev_pt, 1.0);
    var hist = vec4<f32>(0.0);
    var hist_m = vec2<f32>(0.0);
    var found = 0.0;
    if (p.temporal.x > 0.5) {
        var have_uv = false;
        var puv = vec2<f32>(0.0);
        var ref_z = pc.w;
        var ptol = 0.04 * max(pc.w, 0.1) + 0.15;
        var moving = false;
        if (pc.w > 0.05) {
            puv = vec2<f32>(pc.x / pc.w * 0.5 + 0.5, 0.5 - pc.y / pc.w * 0.5);
            have_uv = true;
        }
        if (p.temporal.y > 0.5) {
            let mv = textureLoad(t_motion, px, 0).xy;
            let muv = (vec2<f32>(px) + vec2<f32>(0.5) + mv) * p.size.zw;
            if (!have_uv || length((muv - puv) * p.size.xy) > 1.5) {
                moving = true;
                ref_z = clip_w;
                ptol = 0.08 * clip_w + 0.25;
                puv = muv;
                have_uv = true;
            }
        }
        if (have_uv) {
            let mirror = (1.0 - smoothstep(0.1, 0.35, rough)) * select(1.0, 0.0, on_vehicle || moving);
            if (mirror > 0.0) {
                let vc = p.prev_view_proj * vec4<f32>(p.eye.xyz + view * (dist + min(cur.a, 2000.0)), 1.0);
                if (vc.w > 0.05) {
                    let vuv = vec2<f32>(vc.x / vc.w * 0.5 + 0.5, 0.5 - vc.y / vc.w * 0.5);
                    puv = mix(puv, vuv, mirror);
                }
            }
            // (bilinear over the four cells round it, each only where the same surface was)
            let f = puv * vec2<f32>(size) - vec2<f32>(0.5);
            let b = vec2<i32>(floor(f));
            let fr = f - floor(f);
            var wsum = 0.0;
            for (var j = 0; j <= 1; j++) {
                for (var i = 0; i <= 1; i++) {
                    let s = b + vec2<i32>(i, j);
                    if (all(s >= vec2<i32>(0)) && all(s < size)) {
                        let pm = textureLoad(t_prev_m, s, 0);
                        let pmeta = textureLoad(t_prev_meta, s, 0);
                        let w = select(1.0 - fr.x, fr.x, i == 1) * select(1.0 - fr.y, fr.y, j == 1);
                        if (pm.z > 0.0
                            && pmeta.x > 0.0
                            && abs(pm.z - ref_z) < ptol
                            && dot(oct_decode(pmeta.zw), n) > 0.75
                            && abs(refl_unpack_rough(pmeta.y) - rough) < 0.25
                            && w > 1e-3)
                        {
                            hist += textureLoad(t_prev, s, 0) * w;
                            hist_m += pm.xy * w;
                            wsum += w;
                        }
                    }
                }
            }
            if (wsum > 0.05) {
                hist /= wsum;
                hist_m /= wsum;
                found = 1.0;
            }
        }
    }
    // --- the blend: smooth ramp across 0.20..0.32 from mirror (1 frame) to stochastic GGX
    // (12..32 frames), avoiding any hard noise cliff on drying roads or PBR roughness maps.
    let most = mix(1.0, mix(12.0, 32.0, smoothstep(0.25, 0.55, rough)), glossy_k);
    let count = min(select(0.0, hist.a, found > 0.5) + 1.0, most);
    let alpha = 1.0 / count;
    var c = cur_rgb;
    let cur_l = luma(cur_rgb);
    var lmom = vec2<f32>(cur_l, cur_l * cur_l);
    if (found > 0.5 && count > 1.0) {
        let gamma = 1.0 + 2.0 * smoothstep(0.1, 0.6, rough);
        let hy = to_ycocg(hist.rgb);
        // (clipped towards the box's middle, not clamped per channel: no colour shift)
        let dir = hy - m1;
        // (not narrower than a few per cent of the brightness: a grey reflection's chroma
        // hardly spreads, and a box that thin snapped every history back to the noisy mean)
        let ext = max(sigma * gamma, vec3<f32>(0.03 * max(m1.x, 0.0) + 1e-3));
        let t = max(abs(dir.x) / ext.x, max(abs(dir.y) / ext.y, abs(dir.z) / ext.z));
        var held = hy;
        if (t > 1.0) {
            held = m1 + dir / t;
        }
        c = mix(from_ycocg(held), cur_rgb, alpha);
        lmom = mix(hist_m, lmom, alpha);
    }
    // (the noise left: the moments' once a few frames are in, before that the spread of the
    // rays round it)
    let temporal_var = max(lmom.y - lmom.x * lmom.x, 0.0);
    let variance = mix(spatial_var, temporal_var, smoothstep(2.0, 6.0, count));
    textureStore(t_out, q, vec4<f32>(c, count));
    textureStore(t_out_m, q, vec4<f32>(lmom, clip_w, variance));
}

// One pass of the a-trous wavelet (3 x 3 B-spline taps, `pass_step.x` rays apart: 27 taps
// across 3 passes vs 75 for 5 x 5, folding space, plane, roughness and luma into one `exp`).
@compute @workgroup_size(8, 8)
fn cs_atrous(@builtin(global_invocation_id) gid: vec3<u32>) {
    let q = vec2<i32>(gid.xy);
    let size = vec2<i32>(textureDimensions(t_cur));
    if (any(q >= size)) {
        return;
    }
    let m = textureLoad(t_meta, q, 0);
    if (m.x <= 0.0) {
        textureStore(t_out, q, vec4<f32>(0.0));
        return;
    }
    let c = textureLoad(t_cur, q, 0);
    let dist = m.x;
    let rough = refl_unpack_rough(m.y);
    let pass0 = pass_step.y > 0.5;
    let step = max(i32(pass_step.x), 1);
    // (a mirror, or a lobe narrower than this pass's step: the pixel as it is)
    if (rough < 0.03) {
        let vc = select(c.a, textureLoad(t_prev_m, q, 0).w, pass0);
        textureStore(t_out, q, vec4<f32>(c.rgb, vc));
        return;
    }
    let radius = lobe_radius(cell_uv(q), rough, max(textureLoad(t_prev, q, 0).a, 0.0), dist);
    if (radius < 0.5 * f32(step)) {
        let vc = select(c.a, textureLoad(t_prev_m, q, 0).w, pass0);
        textureStore(t_out, q, vec4<f32>(c.rgb, vc));
        return;
    }
    let n = oct_decode(m.zw);
    let iz_c = 1.0 / max(dist, 1e-4);
    let grad_iz = refl_inv_z_grad(q, size, iz_c);
    var var_c = c.a;
    if (pass0) {
        var_c = refl_filtered_variance(q, size, iz_c, grad_iz, n, dist, rough);
    }
    let lc = luma(c.rgb);
    let age = select(textureLoad(t_prev_meta, q, 0).a, c.a, pass0);
    let fresh_l = (0.35 / sqrt(f32(step))) * (1.0 - smoothstep(1.0, 4.0, age));
    let inv_sigma_l = -1.0 / (4.0 * sqrt(max(var_c, 0.0)) + 0.04 * max(lc, 0.0) + fresh_l + 1e-3);
    let inv_ptol = -1.0 / (0.015 * dist + 0.04);
    let inv_2r2 = -0.5 / (radius * radius);
    let step2 = f32(step * step);
    let z_cut = 0.2 * dist + 0.5;
    let glossy_k = smoothstep(0.20, 0.32, rough);
    let k = array<f32, 2>(0.5, 0.25);
    var sum = vec3<f32>(0.0);
    var vsum = 0.0;
    var wsum = 0.0;
    for (var j = -1; j <= 1; j++) {
        let kj = k[abs(j)];
        for (var i = -1; i <= 1; i++) {
            let s = q + vec2<i32>(i, j) * step;
            if (any(s < vec2<i32>(0)) || any(s >= size)) {
                continue;
            }
            let ms = textureLoad(t_meta, s, 0);
            if (ms.x <= 0.0 || abs(ms.x - dist) >= z_cut) {
                continue;
            }
            let nd = dot(oct_decode(ms.zw), n);
            if (nd <= 0.25) {
                continue;
            }
            let cs = textureLoad(t_cur, s, 0);
            let vs = select(cs.a, textureLoad(t_prev_m, s, 0).w, pass0);
            let is_center = i == 0 && j == 0;
            let pdist = select(refl_plane_dist(dist, ms.x, iz_c, grad_iz, vec2<f32>(f32(i * step), f32(j * step))), 0.0, is_center);
            let r2 = f32(i * i + j * j) * step2;
            var ex = r2 * inv_2r2 + pdist * inv_ptol + abs(refl_unpack_rough(ms.y) - rough) * (-12.0);
            if (!is_center && glossy_k > 0.0) {
                ex += abs(luma(cs.rgb) - lc) * inv_sigma_l * glossy_k;
            }
            let w = k[abs(i)] * kj * pow32(nd) * exp(ex);
            sum += cs.rgb * w;
            vsum += vs * w * w;
            wsum += w;
        }
    }
    let out = sum / max(wsum, 1e-5);
    textureStore(t_out, q, vec4<f32>(out, vsum / max(wsum * wsum, 1e-8)));
}
