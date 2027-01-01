// Current-frame puddle reflections. Rays are capped at quality.y screen-space steps and
// quality.x m (48 and 100 m high, 24 and 40 m low);
// only wet pixels run them. Misses leave the main shader's sky reflection untouched.
struct PuddleVehicleBox { a: vec4<f32>, b: vec4<f32>, c: vec4<f32> };
struct PuddleParams {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    eye_time: vec4<f32>,
    // xy: floating origin modulo 1000 m, z: rain without snow, w: probe mip count
    origin_rain: vec4<f32>,
    // rgb: the main shader's horizon surround, w: probe scale (both pre-exposed)
    sky: vec4<f32>,
    // xy: projection z coefficients, z: diagnostic view (0 normally), w: hit thickness
    projection_trace: vec4<f32>,
    vehicle_plane: vec4<f32>,
    // xyz: capture count and scene size; w: -1 Vanilla+, 0 Vanilla, 1 Enhanced
    vehicle_info: vec4<f32>,
    vehicle_parts: array<PuddleVehicleBox, 4>,
    // x: the farthest wet pixel traced (m), y: the most steps a ray takes, z: the picture
    // pixels one ray stands for, each way
    quality: vec4<f32>,
    // the last frame's camera, against this frame's render origin
    prev_view_proj: mat4x4<f32>,
    prev_inv_view_proj: mat4x4<f32>,
    // x: 1 when the last frame's reflections may be carried on, y: how much of them is kept,
    // z: the frame's number, which moves the rays' steps on
    history: vec4<f32>,
};
@group(0) @binding(0) var<uniform> p: PuddleParams;
@group(0) @binding(1) var t_scene: texture_2d<f32>;
@group(0) @binding(2) var t_mask: texture_2d<f32>;
@group(0) @binding(3) var t_depth: texture_depth_2d;
@group(0) @binding(4) var t_trace: texture_2d<f32>;
@group(0) @binding(5) var s_linear: sampler;
@group(0) @binding(6) var t_probe: texture_cube<f32>;
// Opaque scene depth plus reflective windows; receiver reconstruction uses t_depth.
@group(0) @binding(7) var t_hit_depth: texture_depth_2d;
@group(0) @binding(8) var t_vehicle: texture_2d<f32>;
// The reflections kept from the last frames (`fs_accumulate`), at the rays' size: rgb the
// change of light, a the depth of the water it lies on (as the rays' own).
@group(0) @binding(9) var t_history: texture_2d<f32>;

struct PuddleVertex {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> PuddleVertex {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    return PuddleVertex(vec4<f32>(x, y, 0.0, 1.0), vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5));
}

fn scene_pixel(uv: vec2<f32>) -> vec2<i32> {
    let size = vec2<i32>(textureDimensions(t_scene));
    return clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - vec2<i32>(1));
}
fn world_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let h = p.inv_view_proj * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    return h.xyz / h.w;
}
fn linear_depth(depth: f32) -> f32 {
    return p.projection_trace.y / max(depth + p.projection_trace.x, 1e-7);
}
fn clip_uv(c: vec4<f32>) -> vec2<f32> {
    return vec2<f32>(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5);
}
fn finite_colour(c: vec3<f32>) -> vec3<f32> {
    let exponent = bitcast<vec3<u32>>(c) & vec3<u32>(0x7f800000u);
    return select(vec3<f32>(0.0), clamp(c, vec3<f32>(0.0), vec3<f32>(65000.0)), all(exponent != vec3<u32>(0x7f800000u)));
}
fn reflection_colour(c: vec3<f32>) -> vec3<f32> {
    return select(c, srgb_encode(c), abs(p.vehicle_info.w) < 0.5);
}
fn scene_colour(c: vec3<f32>) -> vec3<f32> {
    return select(c, srgb_decode(c), abs(p.vehicle_info.w) < 0.5);
}
fn trace_miss(depth: f32) -> vec4<f32> {
    return vec4<f32>(select(vec3<f32>(0.0), vec3<f32>(1.0, 0.0, 0.0), p.projection_trace.z == 2.0), depth);
}
fn fallback_light(direction: vec3<f32>, px: vec2<i32>) -> vec3<f32> {
    if (p.vehicle_info.w < 0.5) { return p.sky.rgb; }
    let lod = 0.03 * (p.origin_rain.w - 1.0);
    let sky = finite_colour(textureSampleLevel(t_probe, s_linear, direction.xzy, lod).rgb * p.sky.w);
    let open = smoothstep(-0.05, 0.35, direction.z);
    let fallback = mix(p.sky.rgb, sky, mix(open, 1.0, 0.25));
    let mask = textureLoad(t_mask, px, 0);
    // Sky ambient occlusion removes sky light; a local scene hit already contains its
    // own lighting and must not be suppressed by the receiver's ambient occlusion.
    return fallback * clamp(mask.g / max(mask.b * 0.49, 1e-6), 0.0, 1.0);
}
fn player_surface(world: vec3<f32>) -> bool {
    for (var i = 0u; i < u32(p.vehicle_info.x); i++) {
        let box = p.vehicle_parts[i];
        let d = world - box.a.xyz;
        let local = vec3<f32>(d.x * box.b.x - d.y * box.a.w,
            d.x * box.a.w + d.y * box.b.x, d.z) - box.c.xyz;
        if (all(abs(local) < box.b.yzw + vec3<f32>(0.35))) { return true; }
    }
    return false;
}

fn local_vehicle_plane(world: vec3<f32>) -> bool {
    return p.vehicle_info.x > 0.5 && abs(dot(p.vehicle_plane.xyz, world) - p.vehicle_plane.w) < 0.04;
}

// Reconstruct the receiver's geometric normal for roads on other grades. Use the
// nearer neighbor on each axis so a foreground bus or kerb does not tilt the water.
fn receiver_normal(px: vec2<i32>, uv: vec2<f32>, world: vec3<f32>, depth: f32) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(t_depth));
    var axes: array<vec3<f32>, 2>;
    for (var i = 0; i < 2; i++) {
        let axis = select(vec2<i32>(1, 0), vec2<i32>(0, 1), i == 1);
        let plus = clamp(px + axis, vec2<i32>(0), size - vec2<i32>(1));
        let minus = clamp(px - axis, vec2<i32>(0), size - vec2<i32>(1));
        let dp = textureLoad(t_depth, plus, 0);
        let dm = textureLoad(t_depth, minus, 0);
        let forward = dp > 0.0 && (dm <= 0.0 || abs(dp - depth) < abs(dm - depth));
        let q = select(minus, plus, forward);
        let d = select(dm, dp, forward);
        axes[i] = (world_pos((vec2<f32>(q) + vec2<f32>(0.5)) / vec2<f32>(size), d) - world)
            * select(-1.0, 1.0, forward);
    }
    let n = cross(axes[0], axes[1]);
    if (dot(n, n) < 1e-12) { return vec3<f32>(0.0, 0.0, 1.0); }
    return normalize(n * select(-1.0, 1.0, n.z > 0.0));
}

// How far from `world` the view ray through `uv` meets the water's plane there (normal
// `n`): a ray's footprint on it, one way (m).
fn ray_footprint(uv: vec2<f32>, world: vec3<f32>, n: vec3<f32>) -> f32 {
    let r = normalize(world_pos(uv, 0.5) - p.eye_time.xyz);
    let den = dot(r, n);
    if (abs(den) < 1e-3) { return 1.0; }
    let t = dot(world - p.eye_time.xyz, n) / den;
    if (t <= 0.0) { return 1.0; }
    return min(length(p.eye_time.xyz + r * t - world), 1.0);
}

fn inv_vp_row2() -> vec4<f32> {
    return vec4<f32>(p.inv_view_proj[0].z, p.inv_view_proj[1].z, p.inv_view_proj[2].z, p.inv_view_proj[3].z);
}
fn inv_vp_row3() -> vec4<f32> {
    return vec4<f32>(p.inv_view_proj[0].w, p.inv_view_proj[1].w, p.inv_view_proj[2].w, p.inv_view_proj[3].w);
}

// Whether the trace's texel at `q` (its depth `d`) holds water of the same surface as the
// point at height `world_z` (Enhanced): uses only the z and w rows of `inv_view_proj` and
// a loop-invariant distance tolerance `tol`.
fn same_water_z(
    q: vec2<i32>,
    d: f32,
    world_z: f32,
    tol: f32,
    inv_size: vec2<f32>,
    row2: vec4<f32>,
    row3: vec4<f32>,
) -> f32 {
    let uv = (vec2<f32>(q) + vec2<f32>(0.5)) * inv_size;
    let v = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    let wz = dot(row2, v) / dot(row3, v);
    return 1.0 - smoothstep(tol, 2.0 * tol, abs(wz - world_z));
}

@fragment
fn fs_trace(in: PuddleVertex) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_scene));
    let centre = vec2<i32>(in.uv * vec2<f32>(size));
    // Pick a wet sample among the pixels this ray stands for (2x2 at half size, 4x4 on Low or
    // past the ray budget), so a small pool off its centre still gets a ray: at most 3x3
    // looks, spread over them (2x2, the same pixels, at half size) - the looks per ray do not
    // grow with the picture. The full-size resolve reapplies the exact mask.
    var px = clamp(centre, vec2<i32>(0), size - vec2<i32>(1));
    var weight = 0.0;
    let span = clamp(i32(p.quality.z), 1, 8);
    // At half-res (span == 2) on even framebuffers, in.uv sits at the exact centre of the 2x2
    // texel block, so a single bilinear fetch < 0.001 guarantees all 4 texels are < 0.004.
    if (span == 2 && (size.x & 1) == 0 && (size.y & 1) == 0) {
        if (textureSampleLevel(t_mask, s_linear, in.uv, 0.0).b < 0.001) {
            return vec4<f32>(0.0);
        }
    }
    let half = span / 2;
    let taps = min(span, 3);
    for (var y = 0; y < taps; y++) {
        for (var x = 0; x < taps; x++) {
            let at = (vec2<i32>(2 * x + 1, 2 * y + 1) * span) / (2 * taps) - vec2<i32>(half);
            let q = clamp(centre + at, vec2<i32>(0), size - vec2<i32>(1));
            let w = textureLoad(t_mask, q, 0).b;
            if (w > weight) { weight = w; px = q; }
        }
    }
    if (weight < 0.004) { return vec4<f32>(0.0); }
    let depth = textureLoad(t_depth, px, 0);
    if (depth <= 0.0) { return vec4<f32>(0.0); }
    let uv = (vec2<f32>(px) + vec2<f32>(0.5)) / vec2<f32>(size);
    let world = world_pos(uv, depth);
    let distance = length(world - p.eye_time.xyz);
    if (distance > p.quality.x) { return vec4<f32>(0.0); }
    var surface_normal = p.vehicle_plane.xyz;
    if (!local_vehicle_plane(world)) { surface_normal = receiver_normal(px, uv, world, depth); }
    // (Enhanced's rain rings, as fine as the ray's footprint on the water lets it see them;
    // Vanilla+'s own; both are zero when no rain is falling)
    var ripple = vec3<f32>(0.0);
    if (p.origin_rain.z > 0.001) {
        if (p.vehicle_info.w > 0.5) {
            let span = f32(clamp(i32(p.quality.z), 1, 8));
            let fp = max(ray_footprint(uv + vec2<f32>(span / f32(size.x), 0.0), world, surface_normal),
                ray_footprint(uv + vec2<f32>(0.0, span / f32(size.y)), world, surface_normal));
            ripple = puddle_ripple_seen(world.xy + p.origin_rain.xy, p.eye_time.w, p.origin_rain.z, 1.0, fp);
        } else {
            ripple = puddle_ripple_classic(world.xy + p.origin_rain.xy, p.eye_time.w, p.origin_rain.z, 1.0);
        }
    }
    // The discrete screen-space hit must stay on the same ray as the ripple
    // moves. Keep the rain distortion in the filtered planar sample below.
    let normal = select(normalize(surface_normal + vec3<f32>(ripple.xy, 0.0)), surface_normal, p.vehicle_info.w > 0.5);
    let direction = reflect(normalize(world - p.eye_time.xyz), normal);
    if (local_vehicle_plane(world)) {
        let distortion = select(0.006, 0.0015, p.vehicle_info.w > 0.5);
        let vehicle = textureSampleLevel(t_vehicle, s_linear, uv + ripple.xy * distortion, 0.0);
        if (vehicle.a > 0.01) {
            if (p.projection_trace.z == 2.0) { return vec4<f32>(0.0, 1.0, 0.0, depth); }
            if (p.projection_trace.z == 3.0) { return vec4<f32>(finite_colour(vehicle.rgb), depth); }
            return vec4<f32>((reflection_colour(finite_colour(vehicle.rgb / max(vehicle.a, 1e-5))) - fallback_light(direction, px)) * vehicle.a, depth);
        }
    }
    let start = world + normal * 0.025 + direction * 0.08;
    let c0 = p.view_proj * vec4<f32>(start, 1.0);
    let cd = p.view_proj * vec4<f32>(direction, 0.0);
    var ray_length = 80.0;
    // A steep downward camera reflects towards the near plane. Clip before projecting;
    // projecting an endpoint behind the eye would turn the ray inside out.
    if (cd.w < 0.0) { ray_length = min(ray_length, max(0.0, (c0.w - 0.1) / -cd.w)); }
    if (ray_length < 0.1 || c0.w <= 0.0) { return trace_miss(depth); }
    let c1 = c0 + cd * ray_length;
    let uv0 = clip_uv(c0);
    let uv1 = clip_uv(c1);
    let duv = uv1 - uv0;
    var end = 1.0;
    // Trim to the screen rather than spending the rest of the budget outside it.
    for (var axis = 0; axis < 2; axis++) {
        if (abs(duv[axis]) > 1e-6) {
            let edge = select(0.002, 0.998, duv[axis] > 0.0);
            end = min(end, max(0.0, (edge - uv0[axis]) / duv[axis]));
        }
    }
    let pixels = length(duv * end * vec2<f32>(size));
    if (pixels < 2.0) { return trace_miss(depth); }
    let steps = i32(clamp(ceil(pixels / 8.0), 8.0, p.quality.y));
    let z0 = c0.z / c0.w;
    let z1 = c1.z / c1.w;
    let dz = z1 - z0;
    var previous = 0.0;
    var previous_front = true;
    // The steps start at another point of the first one each frame (an interleaved gradient
    // moved on by the golden ratio). At the same places every frame, a thin pole, a branch or
    // a gap in the leaves was met or stepped over as the view moved, all at once, and the
    // reflection flickered between the two; moved on, a ray meets it in a share of the frames
    // and the history (`fs_accumulate`) averages that out.
    let ign = fract(52.9829189 * fract(dot(floor(in.clip.xy), vec2<f32>(0.06711056, 0.00583715))));
    let shift = fract(ign + p.history.z * 0.61803399);
    let dt = end / f32(steps);
    let dat = duv * dt;
    let dz_step = dz * dt;
    var t = shift * dt;
    var at = uv0 + duv * t;
    var z_ray = z0 + dz * t;
    let fsize = vec2<f32>(size);
    let max_px = size - vec2<i32>(1);
    for (var i = 1; i <= steps; i++) {
        let seen = textureLoad(t_hit_depth, clamp(vec2<i32>(at * fsize), vec2<i32>(0), max_px), 0);
        // Reversed-Z: linear_depth(z_ray) >= linear_depth(seen) iff z_ray <= seen (for seen > 0).
        let behind = seen > 0.0 && z_ray <= seen;
        if (behind) {
            var lo = previous;
            var hi = t;
            // Refine a crossing; checking thickness afterwards rejects silhouettes with
            // empty space behind them instead of stretching the object's edge into water.
            if (previous_front) {
                for (var j = 0; j < 5; j++) {
                    let mid = (lo + hi) * 0.5;
                    let mid_uv = uv0 + duv * mid;
                    let md = textureLoad(t_hit_depth, clamp(vec2<i32>(mid_uv * fsize), vec2<i32>(0), max_px), 0);
                    if (md > 0.0 && (z0 + dz * mid) <= md) { hi = mid; }
                    else { lo = mid; }
                }
            }
            let hit_uv = uv0 + duv * hi;
            let hit_depth = textureLoad(t_hit_depth, clamp(vec2<i32>(hit_uv * fsize), vec2<i32>(0), max_px), 0);
            let hit_linear = linear_depth(hit_depth);
            let gap = linear_depth(z0 + dz * hi) - hit_linear;
            let hit_world = world_pos(hit_uv, hit_depth);
            // The player vehicle has one consistent planar projection. A screen-space
            // hit outside that silhouette would create a second, offset bumper/window.
            if (player_surface(hit_world) && local_vehicle_plane(world)) { return trace_miss(depth); }
            if (hit_depth > 0.0 && gap >= 0.0 && gap < p.projection_trace.w + hit_linear * 0.015
                && dot(hit_world - world, normal) > 0.05) {
                let border = min(min(hit_uv.x, hit_uv.y), min(1.0 - hit_uv.x, 1.0 - hit_uv.y));
                let confidence = smoothstep(0.0, 0.04, border) * (1.0 - smoothstep(p.quality.x * 0.35, p.quality.x, distance));
                let colour = finite_colour(textureSampleLevel(t_scene, s_linear, hit_uv, 0.0).rgb);
                if (p.projection_trace.z == 2.0) { return vec4<f32>(0.0, 1.0, 0.0, depth); }
                if (p.projection_trace.z == 3.0) { return vec4<f32>(colour, depth); }
                // Replace the reflected sky light rather than adding a second reflection.
                return vec4<f32>((reflection_colour(colour) - fallback_light(direction, px)) * confidence, depth);
            }
        }
        previous = t;
        previous_front = !behind;
        t += dt;
        at += dat;
        z_ray += dz_step;
    }
    return trace_miss(depth);
}

// Separable blur at the bounded trace resolution. Filter the
// signed lighting change, including misses, to soften silhouettes and isolated gaps.
// Receiver depth prevents mixing water on opposite sides of a kerb or foreground mesh.
fn filter_reflection(px: vec2<i32>, axis: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_trace));
    let centre = textureLoad(t_trace, px, 0);
    if (centre.a <= 0.0) { return vec4<f32>(0.0); }
    let kernel = array<f32, 5>(1.0, 4.0, 6.0, 4.0, 1.0);
    // Enhanced keeps the wider blur, but weights all three texel phases equally.
    // Sparse taps at a stride of three left those phases isolated in both passes.
    let enhanced_kernel = array<f32, 13>(
        1.0, 2.0, 4.0, 6.0, 8.0, 10.0, 10.0, 10.0, 8.0, 6.0, 4.0, 2.0, 1.0,
    );
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    let enhanced = p.vehicle_info.w > 0.5;
    let radius = select(2, 6, enhanced);
    let inv_size = vec2<f32>(1.0) / vec2<f32>(size);
    let row2 = inv_vp_row2();
    let row3 = inv_vp_row3();
    var here_z = 0.0;
    var tol = 0.05;
    var base2 = 0.0;
    var base3 = 0.0;
    var step2 = 0.0;
    var step3 = 0.0;
    let is_x = axis.x != 0;
    if (enhanced) {
        let uv0 = (vec2<f32>(px) + vec2<f32>(0.5)) * inv_size;
        let here = world_pos(uv0, centre.a);
        here_z = here.z;
        tol = 0.05 + 0.004 * length(here - p.eye_time.xyz);
        if (is_x) {
            let ndc_y = 1.0 - uv0.y * 2.0;
            base2 = row2.y * ndc_y + row2.w - row2.x;
            base3 = row3.y * ndc_y + row3.w - row3.x;
            step2 = row2.x * 2.0 * inv_size.x;
            step3 = row3.x * 2.0 * inv_size.x;
        } else {
            let ndc_x = uv0.x * 2.0 - 1.0;
            base2 = row2.x * ndc_x + row2.w + row2.y;
            base3 = row3.x * ndc_x + row3.w + row3.y;
            step2 = -row2.y * 2.0 * inv_size.y;
            step3 = -row3.y * 2.0 * inv_size.y;
        }
    }
    let max_px = size - vec2<i32>(1);
    for (var i = -radius; i <= radius; i++) {
        let q = clamp(px + axis * i, vec2<i32>(0), max_px);
        let r = textureLoad(t_trace, q, 0);
        if (r.a <= 0.0) { continue; }
        var same: f32;
        if (enhanced) {
            let coord = f32(select(q.y, q.x, is_x)) + 0.5;
            let wz = (base2 + step2 * coord + row2.z * r.a) / (base3 + step3 * coord + row3.z * r.a);
            same = 1.0 - smoothstep(tol, 2.0 * tol, abs(wz - here_z));
        } else {
            let difference = abs(r.a - centre.a) / max(centre.a, 1e-6);
            same = 1.0 - smoothstep(0.015, 0.06, difference);
        }
        var tap = enhanced_kernel[u32(i + 6)];
        if (!enhanced) { tap = kernel[u32(i + 2)]; }
        let w = tap * same;
        sum += r.rgb * w;
        total += w;
    }
    return vec4<f32>(sum / max(total, 1e-5), centre.a);
}
@fragment
fn fs_blur_x(in: PuddleVertex) -> @location(0) vec4<f32> {
    return filter_reflection(vec2<i32>(in.clip.xy), vec2<i32>(1, 0));
}
@fragment
fn fs_blur_y(in: PuddleVertex) -> @location(0) vec4<f32> {
    return filter_reflection(vec2<i32>(in.clip.xy), vec2<i32>(0, 1));
}

// The filtered rays (t_trace) carried on from frame to frame. A ray meets or misses a thin
// pole, a branch or a gap in a tree's leaves anew every frame, as its steps happen to fall
// on the screen, and alone every frame's reflection was a little different: on the move they
// shimmered. Here each texel's water is found where the last frame saw it, that frame's
// reflection there is taken (only from texels of the same water), held within what this
// frame's rays see round the texel - so that nothing stale trails behind - and most of it
// kept.
@fragment
fn fs_accumulate(in: PuddleVertex) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_trace));
    let px = vec2<i32>(in.clip.xy);
    let current = textureLoad(t_trace, px, 0);
    if (current.a <= 0.0 || p.history.x < 0.5) { return current; }
    let fsize = vec2<f32>(size);
    let world = world_pos((vec2<f32>(px) + vec2<f32>(0.5)) / fsize, current.a);
    let before = p.prev_view_proj * vec4<f32>(world, 1.0);
    if (before.w <= 0.0) { return current; }
    let uv = clip_uv(before);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) { return current; }
    // what this frame's rays see round the texel, on the same water
    let distance = length(world - p.eye_time.xyz);
    let tol = 0.05 + 0.004 * distance;
    let inv_size = vec2<f32>(1.0) / fsize;
    let row2 = inv_vp_row2();
    let row3 = inv_vp_row3();
    var lo = current.rgb;
    var hi = current.rgb;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            if (x == 0 && y == 0) { continue; }
            let q = clamp(px + vec2<i32>(x, y), vec2<i32>(0), size - vec2<i32>(1));
            let r = textureLoad(t_trace, q, 0);
            if (r.a > 0.0 && same_water_z(q, r.a, world.z, tol, inv_size, row2, row3) > 0.5) {
                lo = min(lo, r.rgb);
                hi = max(hi, r.rgb);
            }
        }
    }
    // the last frame's reflection where it saw this water (bilinear, its own water only)
    let q = uv * fsize - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(q));
    let fraction = fract(q);
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            let c = clamp(origin + vec2<i32>(x, y), vec2<i32>(0), size - vec2<i32>(1));
            let h = textureLoad(t_history, c, 0);
            if (h.a <= 0.0) { continue; }
            let ndc = (vec2<f32>(c) + vec2<f32>(0.5)) / fsize;
            let hw = p.prev_inv_view_proj * vec4<f32>(ndc.x * 2.0 - 1.0, 1.0 - ndc.y * 2.0, h.a, 1.0);
            let then = hw.xyz / hw.w;
            // (the same water: at the same height, and near along the road - a texel of road
            // seen at a slant spans metres)
            let same = (1.0 - smoothstep(tol, 2.0 * tol, abs(then.z - world.z)))
                * (1.0 - smoothstep(0.5 + 0.03 * distance, 1.0 + 0.06 * distance, length(then.xy - world.xy)));
            let f = select(vec2<f32>(1.0) - fraction, fraction, vec2<bool>(x == 1, y == 1));
            let w = f.x * f.y * same;
            sum += h.rgb * w;
            total += w;
        }
    }
    if (total < 0.05) { return current; }
    // (a little beyond what the rays see round it: held to exactly that, the box moved with
    // every frame's own flicker, and the flicker came through)
    let grow = (hi - lo) * 0.5 + vec3<f32>(0.002);
    let kept = clamp(sum / total, lo - grow, hi + grow);
    return vec4<f32>(mix(current.rgb, kept, p.history.y * min(total * 1.25, 1.0)), current.a);
}

@fragment
fn fs_resolve(in: PuddleVertex) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.clip.xy);
    let base = textureLoad(t_scene, px, 0);
    let weight = textureLoad(t_mask, px, 0).b;
    if (p.projection_trace.z == 1.0) { return vec4<f32>(vec3<f32>(weight * 4.0), 1.0); }
    if (weight < 0.004) { return base; }
    let depth = textureLoad(t_depth, px, 0);
    let size = vec2<i32>(textureDimensions(t_trace));
    if (p.projection_trace.z == 4.0) {
        let world = world_pos(in.uv, depth);
        return vec4<f32>(vec3<f32>(0.5 + (dot(p.vehicle_plane.xyz, world) - p.vehicle_plane.w) * 2.0), 1.0);
    }
    let q = in.uv * vec2<f32>(size) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(q));
    let fraction = fract(q);
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    let enhanced = p.vehicle_info.w > 0.5;
    let inv_size = vec2<f32>(1.0) / vec2<f32>(size);
    let row2 = inv_vp_row2();
    let row3 = inv_vp_row3();
    var here_z = 0.0;
    var tol = 0.05;
    if (enhanced) {
        let here = world_pos(in.uv, depth);
        here_z = here.z;
        tol = 0.05 + 0.004 * length(here - p.eye_time.xyz);
    }
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            let c = clamp(origin + vec2<i32>(x, y), vec2<i32>(0), size - vec2<i32>(1));
            let r = textureLoad(t_trace, c, 0);
            if (r.a <= 0.0) { continue; }
            let f = select(vec2<f32>(1.0) - fraction, fraction, vec2<bool>(x == 1, y == 1));
            // Bilateral upsampling keeps a half-size ray on its receiver. The full-size
            // material mask keeps reflections off kerbs, bus bodies and dry patches.
            var same: f32;
            if (enhanced) {
                same = same_water_z(c, r.a, here_z, tol, inv_size, row2, row3);
            } else {
                let difference = abs(r.a - depth) / max(depth, 1e-6);
                same = 1.0 - smoothstep(0.01, 0.04, difference);
            }
            let w = f.x * f.y * same;
            sum += r.rgb * w;
            total += w;
        }
    }
    if (p.projection_trace.z > 1.0) { return vec4<f32>(max(sum / max(total, 1e-5), vec3<f32>(0.0)), 1.0); }
    return vec4<f32>(scene_colour(max(reflection_colour(base.rgb) + sum / max(total, 1e-5) * weight, vec3<f32>(0.0))), base.a);
}
