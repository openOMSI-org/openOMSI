// Enhanced+: ray-traced lighting with hardware ray queries (rt.rs).
//
// Per pixel of the depth prepass, at full size:
// - the sun's shadow: one ray towards a point of the sun's disc (its true size, widened by a
//   veil of high cloud: rt.rs), stratified over a 4 x 4 Hammersley pattern (rotated each
//   frame by an R2 sequence when temporal history is usable);
// - ambient occlusion: one ray over the surface's hemisphere from the same stratified 4 x 4
//   pattern in a Z-up continuous tangent frame (no discontinuity at n.z = 0 on vertical walls,
//   kerbs and pedestrians).
//
// `cs_denoise` filters the 5 x 5 neighbourhood using a perspective-correct 1 / z plane-slope
// bilateral kernel in a compact workgroup tile, and fuses temporal reprojection (with optional
// prepass motion vectors + sub-pixel jitter delta for DLSS/FSR 3) with variance-guided
// anti-ghosting clamping.

// the filter's inputs: this frame's rays, last frame's denoised history, and prepass motion vectors
@group(0) @binding(5) var t_in: texture_2d<f32>;
@group(0) @binding(6) var t_raw: texture_2d<f32>;
@group(0) @binding(7) var t_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(9) var t_motion: texture_2d<f32>;

// Maximum effective frames accumulated for RT sun shadows and RTAO.
const RT_LIGHT_HIST_MAX: f32 = 8.0;

// 8 x 8 toroidal void-and-cluster blue-noise rank paired with R2 temporal progression so
// neighbouring pixels spread evenly over the sun disc and AO hemisphere without a repeating
// 4 x 4 screen-aligned tile pattern on depth silhouettes.
const RT_BN_TABLE: array<u32, 64> = array<u32, 64>(
    0u, 51u, 11u, 60u, 2u, 49u, 8u, 62u,
    24u, 36u, 20u, 40u, 27u, 38u, 22u, 42u,
    15u, 58u, 4u, 52u, 13u, 57u, 6u, 54u,
    16u, 44u, 30u, 34u, 18u, 46u, 29u, 32u,
    3u, 48u, 9u, 63u, 1u, 50u, 10u, 61u,
    26u, 39u, 23u, 43u, 25u, 37u, 21u, 41u,
    12u, 56u, 7u, 55u, 14u, 59u, 5u, 53u,
    19u, 47u, 28u, 33u, 17u, 45u, 31u, 35u,
);

fn rt_bn_rank(px: vec2<i32>) -> f32 {
    let x = u32(px.x) & 7u;
    let y = u32(px.y) & 7u;
    return (f32(RT_BN_TABLE[y * 8u + x]) + 0.5) / 64.0;
}

// Orthonormal tangent basis whose single branch cut sits at n.z = -0.9 (steep downward
// overhangs) rather than n.z = 0. In a Z-up world, vertical walls, kerbs, bus sides and
// standing pedestrians hover right around n.z = 0; Duff's n.z >= 0 cut flipped the tangent
// frame 180 degrees from pixel to pixel there and broke the 4 x 4 Hammersley stratification.
fn surface_basis(n: vec3<f32>) -> mat3x3<f32> {
    let s = select(-1.0, 1.0, n.z >= -0.9);
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    let t = vec3<f32>(1.0 + s * n.x * n.x * a, s * b, -s * n.x);
    let bt = vec3<f32>(b, s + n.y * n.y * a, -n.y);
    return mat3x3<f32>(t, bt, n);
}

// A point on the player's vehicle where it was a frame ago (keeps history locked to the bus
// interior and body while the world slides past).
fn rt_vehicle_prev(pt: vec3<f32>) -> vec3<f32> {
    if (p.vehicle_box.w < 0.5) {
        return pt;
    }
    let d = pt - p.vehicle_now.xyz;
    let cn = cos(p.vehicle_now.w);
    let sn = sin(p.vehicle_now.w);
    let local = vec3<f32>(d.x * cn + d.y * sn, -d.x * sn + d.y * cn, d.z) - p.vehicle_centre.xyz;
    if (any(abs(local) > p.vehicle_box.xyz + vec3<f32>(0.3))) {
        return pt;
    }
    let l = local + p.vehicle_centre.xyz;
    let cp = cos(p.vehicle_prev.w);
    let sp = sin(p.vehicle_prev.w);
    return p.vehicle_prev.xyz + vec3<f32>(l.x * cp - l.y * sp, l.x * sp + l.y * cp, l.z);
}

@compute @workgroup_size(8, 8)
fn cs_trace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let px = vec2<i32>(gid.xy);
    if (f32(px.x) >= p.size.x || f32(px.y) >= p.size.y) {
        return;
    }
    let depth = textureLoad(t_depth, px, 0);
    if (depth <= 0.0) {
        // the sky: nothing to shade
        textureStore(t_out, px, vec4<f32>(1.0, 0.0, 1.0, 0.0));
        return;
    }
    let uv = (vec2<f32>(px) + vec2<f32>(0.5)) * p.size.zw;
    let world = world_pos(uv, depth);
    let lin = linear_depth(depth);
    let dist = length(world - p.eye.xyz);
    if (dist > p.proj.z) {
        // beyond the traced range: the shadow map (b < 0) and no occlusion
        textureStore(t_out, px, vec4<f32>(1.0, lin, -1.0, 0.0));
        return;
    }
    let n = depth_normal(px, world, depth);
    // (off the surface by more than its depth's precision and the normal's error)
    let o = world + n * (0.03 + dist * 0.002);
    // --- the sun (solid casters only: the cut-out ones are in the shadow map, see the main
    // pass)
    let cell = u32(px.x & 7) + u32(px.y & 7) * 8u;
    let temporal_on = p.temporal.x > 0.5 && p.temporal.z != 7.0;
    let frame_k = select(0u, u32(p.eye.w) & 63u, temporal_on);
    let r2 = select(vec2<f32>(0.0), fract(vec2<f32>(0.75487766, 0.56984029) * f32(frame_k)), temporal_on);
    let base_u = vec2<f32>(rt_bn_rank(px), rt_bn_rank(px + vec2<i32>(3, 5)));
    var vis = 1.0;
    if (p.sun.w > 0.0) {
        // (towards a blue-noise stratified point of the sun's disc, rotated across frames by
        // R2 so soft penumbrae converge without a fixed 4 x 4 screen checker)
        let su = fract(base_u + r2);
        let sb = basis(p.sun.xyz);
        let sr = sqrt(su.x) * p.sun.w;
        let sd = normalize(p.sun.xyz + sb[0] * cos(6.2831853 * su.y) * sr + sb[1] * sin(6.2831853 * su.y) * sr);
        // (a ray that leaves the surface at a slant runs along it for a while: the faceted
        // ground, a road's camber and the steps' edges rise a few centimetres into its way
        // and laid stripes of shadow over every surface the sun grazes. It starts where it
        // has risen 2 cm above the surface: a few decimetres at the lowest suns, where a
        // caster that close throws a shadow longer than the gap anyway)
        let rise = max(dot(n, sd), 0.04);
        let t0 = min(0.02 / rise, 0.5);
        vis = select(1.0, 0.0, ray_hit(RT_FORCE_OPAQUE | RT_FIRST_HIT, MASK_SHADOW, t0, 2000.0, o, sd).kind != RAY_QUERY_INTERSECTION_NONE);
        if (vis > 0.0 && dist < 80.0) {
            // through a nearby bus's or car's window: tinted glass lets only part of it in
            vis = select(1.0, 0.45, ray_hit(RT_FORCE_OPAQUE | RT_FIRST_HIT, MASK_GLASS, t0, 50.0, o, sd).kind != RAY_QUERY_INTERSECTION_NONE);
        }
    }
    // --- the sky's occlusion
    let b = surface_basis(n);
    var ao = 0.0;
    // (one ray a pixel: the 4 x 4 cells' sixteen directions are averaged by the spatial filter
    // and rotated each frame by R2 for temporal convergence)
    for (var j = 0u; j < 1u; j++) {
        let u = fract(base_u + vec2<f32>(0.5, 0.37) + r2);
        let rr = sqrt(u.x);
        let phi = 2.0 * PI * u.y;
        let d = b * vec3<f32>(rr * cos(phi), rr * sin(phi), sqrt(max(1.0 - u.x, 0.0)));
        let h = trace(o, d, p.proj.w, MASK_SEEN, vec3<u32>(cell, frame_k, 7u), false);
        // (a hit at the far end of the radius takes away less than one right beside it)
        ao += select(1.0, mix(0.35, 1.0, smoothstep(0.0, 1.0, h.t / p.proj.w)), h.t >= 0.0);
    }
    textureStore(t_out, px, vec4<f32>(ao, lin, vis, 1.0));
}

// Compact 12 x 12 workgroup tile (1152 B total, half of a vec4<f32> tile):
// `tile_iz` holds 1 / linear_depth (0 for sky or beyond RT_RANGE), `tile_av` packs (ao, vis).
var<workgroup> tile_iz: array<f32, 144>;
var<workgroup> tile_av: array<u32, 144>;

// Minimum-magnitude valid one-sided slope of 1 / z: stays on the surface's interior at depth
// silhouettes (kerb edges, poles, pedestrian limbs) instead of tilting across discontinuities.
fn min_slope_1d(c: f32, p1: f32, m1: f32) -> f32 {
    let vp = p1 > 0.0;
    let vm = m1 > 0.0;
    let dp = p1 - c;
    let dm = c - m1;
    if (vp && vm) {
        return select(dm, dp, abs(dp) < abs(dm));
    }
    if (vp) {
        return dp;
    }
    if (vm) {
        return dm;
    }
    return 0.0;
}

// Spatial 5 x 5 plane-slope bilateral over the 4 x 4 stratified pattern (outer row/column
// weighted 0.5 so every cell of the 4 x 4 pattern counts once), fused with depth-validated
// temporal reprojection and variance-guided anti-ghosting clamping.
@compute @workgroup_size(8, 8)
fn cs_denoise(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    let origin = vec2<i32>(wid.xy) * 8 - vec2<i32>(2);
    let size = vec2<i32>(p.size.xy);
    for (var k = i32(li); k < 144; k += 64) {
        let q = origin + vec2<i32>(k % 12, k / 12);
        let v = textureLoad(t_in, clamp(q, vec2<i32>(0), size - vec2<i32>(1)), 0);
        let ok = v.g > 0.0 && v.b >= 0.0;
        tile_iz[k] = select(0.0, 1.0 / v.g, ok);
        tile_av[k] = pack2x16float(vec2<f32>(v.r, max(v.b, 0.0)));
    }
    workgroupBarrier();

    let px = vec2<i32>(gid.xy);
    if (f32(px.x) >= p.size.x || f32(px.y) >= p.size.y) {
        return;
    }
    let lp = px - origin;
    let idx = lp.y * 12 + lp.x;
    let iz_c = tile_iz[idx];
    if (iz_c <= 0.0 || p.temporal.z == 7.0) {
        textureStore(t_out, px, textureLoad(t_in, px, 0));
        return;
    }

    let gx = min_slope_1d(iz_c, tile_iz[idx + 1], tile_iz[idx - 1]);
    let gy = min_slope_1d(iz_c, tile_iz[idx + 12], tile_iz[idx - 12]);
    // Scale-invariant 1 / z plane tolerance (~0.8% relative depth + 1.5 cm world offset).
    let inv_tol = 1.0 / (0.008 * iz_c + 0.015 * iz_c * iz_c);

    var acc = vec2<f32>(0.0);
    var acc2 = vec2<f32>(0.0);
    var wsum = 0.0;
    for (var j = -2; j <= 2; j++) {
        let wy = select(1.0, 0.5, abs(j) == 2);
        let row = (lp.y + j) * 12;
        let pred_y = iz_c + gy * f32(j);
        for (var i = -2; i <= 2; i++) {
            let si = row + lp.x + i;
            let iz_s = tile_iz[si];
            if (iz_s > 0.0) {
                let u = abs(iz_s - (pred_y + gx * f32(i))) * inv_tol;
                let u2 = u * u;
                // Detect 90-degree concave/convex creases (wall meeting pavement, kerb faces)
                // on the inner 3 x 3 ring via one-step 1 / z continuation in shared memory:
                // zero on flat planes, sharp jump where the surface bends across a corner,
                // ignored across silhouette depth jumps.
                var kink = 0.0;
                if (abs(i) <= 1 && abs(j) <= 1 && (i != 0 || j != 0)) {
                    var dk = 0.0;
                    if (i != 0) {
                        let iz_nx = tile_iz[si + i];
                        let dnx = iz_nx - iz_s;
                        if (iz_nx > 0.0 && abs(dnx) * inv_tol < 4.0) {
                            dk += abs(dnx - gx * f32(i));
                        }
                    }
                    if (j != 0) {
                        let iz_ny = tile_iz[si + j * 12];
                        let dny = iz_ny - iz_s;
                        if (iz_ny > 0.0 && abs(dny) * inv_tol < 4.0) {
                            dk += abs(dny - gy * f32(j));
                        }
                    }
                    let ks = dk * inv_tol * 0.5;
                    kink = ks * ks;
                }
                let w = select(wy, wy * 0.5, abs(i) == 2) / (1.0 + u2 * u2 + kink);
                let av = unpack2x16float(tile_av[si]);
                acc += av * w;
                acc2 += av * av * w;
                wsum += w;
            }
        }
    }
    let inv_w = 1.0 / max(wsum, 1e-4);
    let sp = acc * inv_w;
    let lin_c = 1.0 / iz_c;
    var res = sp;
    var count = 1.0;

    if (p.temporal.x > 0.5) {
        // Recover raw reversed-Z depth algebraically from 1 / linear_depth (no extra t_depth read).
        let depth_c = p.proj.y * iz_c - p.proj.x;
        let uv = (vec2<f32>(px) + vec2<f32>(0.5)) * p.size.zw;
        let pt = world_pos(uv, depth_c);
        let pc = p.prev_view_proj * vec4<f32>(rt_vehicle_prev(pt), 1.0);
        if (pc.w > 0.05) {
            let static_px = vec2<f32>(pc.x / pc.w * 0.5 + 0.5, 0.5 - pc.y / pc.w * 0.5) * p.size.xy;
            var prev_px = static_px;
            var ptol = 0.03 * pc.w + 0.08;
            if (p.temporal.y > 0.5) {
                // Prepass motion vectors are unjittered; add (prev_jitter - cur_jitter) to land
                // in the previous frame's jittered pixel grid (DLSS / FSR 3).
                let mv = textureLoad(t_motion, px, 0).xy;
                prev_px = vec2<f32>(px) + vec2<f32>(0.5) + mv + p.jitter.xy;
                let diff = prev_px - static_px;
                if (dot(diff, diff) > 0.25) {
                    // Moving pedestrian / AI vehicle: relax static-depth gate slightly.
                    ptol = 0.05 * pc.w + 0.25;
                }
            }
            if (all(prev_px >= vec2<f32>(0.5)) && all(prev_px <= p.size.xy - vec2<f32>(0.5))) {
                let f = prev_px - vec2<f32>(0.5);
                let b = vec2<i32>(floor(f));
                let fr = f - floor(f);
                var h_av = vec2<f32>(0.0);
                var h_cnt = 0.0;
                var hw = 0.0;
                for (var j = 0; j <= 1; j++) {
                    let wy = select(1.0 - fr.y, fr.y, j == 1);
                    for (var i = 0; i <= 1; i++) {
                        let s = b + vec2<i32>(i, j);
                        if (all(s >= vec2<i32>(0)) && all(s < size)) {
                            let h = textureLoad(t_raw, s, 0);
                            let w = select(1.0 - fr.x, fr.x, i == 1) * wy;
                            if (h.g > 0.0 && h.b >= 0.0 && abs(h.g - pc.w) < ptol && w > 1e-3) {
                                h_av += vec2<f32>(h.r, h.b) * w;
                                h_cnt += max(h.a, 1.0) * w;
                                hw += w;
                            }
                        }
                    }
                }
                if (hw > 0.05) {
                    let hist_av = h_av / hw;
                    let hist_n = h_cnt / hw;
                    let sp_sig = sqrt(max(acc2 * inv_w - sp * sp, vec2<f32>(0.0)));
                    // Keep history inside the current same-surface spatial spread so moving
                    // shadows and walking pedestrians never leave ghost trails.
                    let ext = max(sp_sig * 1.5, vec2<f32>(0.04, 0.05));
                    let held = clamp(hist_av, sp - ext, sp + ext);
                    let clamped = any(abs(hist_av - held) > vec2<f32>(0.02));
                    count = min(select(hist_n, min(hist_n, 2.0), clamped) + 1.0, RT_LIGHT_HIST_MAX);
                    res = mix(held, sp, 1.0 / count);
                }
            }
        }
    }

    textureStore(t_out, px, vec4<f32>(res.x, lin_c, res.y, count));
}
