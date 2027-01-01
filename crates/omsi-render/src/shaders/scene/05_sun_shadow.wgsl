// Depth bias of the sun shadow, in metres along the sun's ray. The maps' depth runs over
// the light box's 2199 m, and the comparison used to take off 0.0015 (near) and 0.004 (far)
// of that: 3.3 m and 8.8 m. Nothing closer to the ground than that along the ray cast a
// shadow - not a car (1.4 m), not a bus (3 m; only its roof's shadow at a low sun,
// which lay detached and offset from the bus) - and the grass and kerbs had none either.
// The receiver plane below takes care of what the big constant stood in for.
const SHADOW_DEPTH_RANGE: f32 = 2199.0;
const SHADOW_BIAS_NEAR: f32 = 0.06;
const SHADOW_BIAS_FAR: f32 = 0.3;
const SHADOW_BIAS_CLOSE: f32 = 0.025;

// How the receiver's depth in the shadow map changes across the map (per unit of uv), from
// its normal: the PCF taps around the pixel compare against the surface's own depth at the
// tap instead of the centre's, so a surface at a slant to the sun does not shadow itself
// within the filter radius (acne), which a big constant bias used to hide. `lvp` is the
// cascade's light matrix (orthographic, so the map from the world is affine).
fn shadow_receiver_slope(lvp: mat4x4<f32>, n: vec3<f32>) -> vec2<f32> {
    // Orthographic light-view-projection has mutually orthogonal rows (rx, ry, rz):
    // for any tangent t perp n, (2*du/|rx|^2)*n.rx + (-2*dv/|ry|^2)*n.ry + (dz/|rz|^2)*n.rz = 0.
    let rx = vec3<f32>(lvp[0][0], lvp[1][0], lvp[2][0]);
    let ry = vec3<f32>(lvp[0][1], lvp[1][1], lvp[2][1]);
    let rz = vec3<f32>(lvp[0][2], lvp[1][2], lvp[2][2]);
    let nz = dot(n, rz) / max(dot(rz, rz), 1e-12);
    if (abs(nz) < 1e-6) {
        return vec2<f32>(0.0);
    }
    let nx = dot(n, rx) / max(dot(rx, rx), 1e-12);
    let ny = dot(n, ry) / max(dot(ry, ry), 1e-12);
    let g = vec2<f32>(-2.0 * nx, 2.0 * ny) / nz;
    // a surface seen edge-on by the sun: keep the slope finite (it is in shadow of itself
    // there anyway, by its normal)
    return clamp(g, vec2<f32>(-2.0), vec2<f32>(2.0));
}

// The filter's half width in texels. A tent of 2 texels covers 4 x 4 texels, two filtered
// comparisons a side - four in all, fewer texture reads than the Poisson kernel's five (sixteen on an
// edge) - and spreads an edge about as the old kernel did in the near and close cascades
// (0.82 of a texel's standard deviation against 0.9 and 1.0; a fifth sharper in the far one).
const SHADOW_TENT: f32 = 2.0;
// Percentage-closer filtering with a tent of `SHADOW_TENT` texels, every texel of the map
// under it compared and weighted by the tent at its centre: four comparisons of 2 x 2 texels,
// the whole 4 x 4 footprint read. The sparse Poisson kernel this replaces (16 bilinear taps
// 1.6 to 2.2 texels apart, and only its 5 outermost-and-middle taps when those agreed)
// sampled the map coarser than its texels: a lit gap between leaves, a few texels wide, came
// out as a copy of the kernel - an X of five magnified texels - and a feature lying between
// the taps vanished and reappeared as the receiver moved by a texel, which made the shadows
// shimmer. Read in full, the result is a continuous function of the receiver's position.
// `widen` (Enhanced: a veil of high cloud enlarging the sun) spreads the four that
// many texels apart, a tent as much wider, without reading more.
// `uv`: the receiver in the cascade's own 0..1; `size`: the cascade's texels a side;
// `origin`: where its first texel lies in the texture; `slope`: its receiver plane (per uv).
// The shadow maps' size, texels a side, from the uniforms (`camera.shadow.y` is a texel): the
// near map an atlas of two cascades side by side, the far one taller by the lamps' tiles under
// it (`camera.lamp_atlas.z` is its texture's height). (Asked of the textures with
// textureDimensions in every inlined use of the sun's shadow, they brought Apple's M4 shader
// compiler down on every scene pipeline.)
fn shadow_map_size() -> f32 {
    return 1.0 / max(camera.shadow.y, 1e-6);
}

// The close map's size over the near map's.
fn shadow_close_share() -> f32 {
    return select(1.0, camera.post.w, camera.post.w > 0.0);
}

fn shadow_tent_place(uv: vec2<f32>, size: f32, widen: f32) -> vec4<f32> {
    let k = max(1.0, floor(widen + 0.5));
    // (texel i of the cascade has its centre at p = i; the first texel the tent reaches)
    let p = uv * size - vec2<f32>(0.5);
    let lo = floor(p - vec2<f32>(SHADOW_TENT * k)) + vec2<f32>(1.0);
    return vec4<f32>(p, lo);
}

// The tent over the two pairs of texels an axis reads, from the texels' places `t0` and the
// pairs' distance `d`: xy each pair's weight, zw where between its two texels the hardware's
// linear comparison gives them their shares. Four comparisons then are the sixteen texels'.
fn shadow_tent_axis(t0: f32, p: f32, r: f32, d: f32) -> vec4<f32> {
    let t = vec2<f32>(t0, t0 + d) - p;
    let a = max(vec2<f32>(0.0), vec2<f32>(1.0) - abs(t) / r);
    let b = max(vec2<f32>(0.0), vec2<f32>(1.0) - abs(t + vec2<f32>(1.0)) / r);
    let w = a + b;
    return vec4<f32>(w, b / max(w, vec2<f32>(1e-6)));
}

fn shadow_near_dims() -> vec2<f32> {
    return vec2<f32>(1.0 + shadow_close_share(), 1.0) * shadow_map_size();
}

fn shadow_tent_near(uv: vec2<f32>, size: f32, origin: vec2<f32>, z: f32, slope: vec2<f32>, widen: f32, bias: f32) -> f32 {
    let dims = shadow_near_dims();
    let k = max(1.0, floor(widen + 0.5));
    let pl = shadow_tent_place(uv, size, widen);
    let x = shadow_tent_axis(pl.z, pl.x, SHADOW_TENT * k, 2.0 * k);
    let y = shadow_tent_axis(pl.w, pl.y, SHADOW_TENT * k, 2.0 * k);
    let lo = origin + pl.zw + vec2<f32>(0.5);
    let apart = 2.0 * k;
    // (each quad compares at the receiver's depth in its middle)
    let ds = slope * apart / size;
    let z0 = z + dot(slope, (pl.zw + vec2<f32>(0.5) - pl.xy) / size) - bias;
    let s = x.x * y.x * textureSampleCompareLevel(t_shadow, s_shadow, (lo + vec2<f32>(x.z, y.z)) / dims, z0)
        + x.y * y.x * textureSampleCompareLevel(t_shadow, s_shadow, (lo + vec2<f32>(apart + x.w, y.z)) / dims, z0 + ds.x)
        + x.x * y.y * textureSampleCompareLevel(t_shadow, s_shadow, (lo + vec2<f32>(x.z, apart + y.w)) / dims, z0 + ds.y)
        + x.y * y.y * textureSampleCompareLevel(t_shadow, s_shadow, (lo + vec2<f32>(apart + x.w, apart + y.w)) / dims, z0 + ds.x + ds.y);
    return s / max((x.x + x.y) * (y.x + y.y), 1e-6);
}

fn shadow_tent_far(uv: vec2<f32>, size: f32, z: f32, slope: vec2<f32>, widen: f32, bias: f32) -> f32 {
    let dims = vec2<f32>(shadow_map_size(), camera.lamp_atlas.z);
    let k = max(1.0, floor(widen + 0.5));
    let pl = shadow_tent_place(uv, size, widen);
    let x = shadow_tent_axis(pl.z, pl.x, SHADOW_TENT * k, 2.0 * k);
    let y = shadow_tent_axis(pl.w, pl.y, SHADOW_TENT * k, 2.0 * k);
    let lo = pl.zw + vec2<f32>(0.5);
    let apart = 2.0 * k;
    // (each quad compares at the receiver's depth in its middle)
    let ds = slope * apart / size;
    let z0 = z + dot(slope, (pl.zw + vec2<f32>(0.5) - pl.xy) / size) - bias;
    let s = x.x * y.x * textureSampleCompareLevel(t_shadow_far, s_shadow, (lo + vec2<f32>(x.z, y.z)) / dims, z0)
        + x.y * y.x * textureSampleCompareLevel(t_shadow_far, s_shadow, (lo + vec2<f32>(apart + x.w, y.z)) / dims, z0 + ds.x)
        + x.x * y.y * textureSampleCompareLevel(t_shadow_far, s_shadow, (lo + vec2<f32>(x.z, apart + y.w)) / dims, z0 + ds.y)
        + x.y * y.y * textureSampleCompareLevel(t_shadow_far, s_shadow, (lo + vec2<f32>(apart + x.w, apart + y.w)) / dims, z0 + ds.x + ds.y);
    return s / max((x.x + x.y) * (y.x + y.y), 1e-6);
}

// The near map is an atlas of two cascades: the near one on the left, the close one
// (`camera.light_view_proj_close`) from the top right beside it, no bigger than 2048 texels
// (`SHADOW_CLOSE_MAX` in lib.rs). `widen`: how much wider than the
// cascade's own the filter is (Enhanced: a veil of high cloud enlarging the sun).
fn shadow_pcf_near(uv: vec2<f32>, z: f32, slope: vec2<f32>, widen: f32) -> f32 {
    let size = shadow_map_size();
    return shadow_tent_near(uv, size, vec2<f32>(0.0), z, slope, widen, SHADOW_BIAS_NEAR / SHADOW_DEPTH_RANGE);
}

fn shadow_pcf_close(uv: vec2<f32>, z: f32, slope: vec2<f32>) -> f32 {
    let near = shadow_map_size();
    let size = near * shadow_close_share();
    return shadow_tent_near(uv, size, vec2<f32>(near, 0.0), z, slope, 1.0, SHADOW_BIAS_CLOSE / SHADOW_DEPTH_RANGE);
}

fn shadow_push_close(n: vec3<f32>, ndl: f32) -> vec3<f32> {
    return n * (0.015 + 0.03 * (1.0 - ndl));
}

// The close cascade's value and weight at a point (weight 0 outside it): it fades into the
// near cascade between 60 and 90 % of its range from the camera.
fn shadow_close(world: vec3<f32>, n: vec3<f32>, ndl: f32, thin: bool) -> vec2<f32> {
    let range = camera.flags.w;
    if (range <= 0.0) {
        return vec2<f32>(1.0, 0.0);
    }
    let radial = distance(world, camera.cam_pos.xyz);
    let w = 1.0 - smoothstep(range * 0.6, range * 0.9, radial);
    if (w <= 0.001) {
        return vec2<f32>(1.0, 0.0);
    }
    let lp = camera.light_view_proj_close * vec4<f32>(world + shadow_push_close(n, ndl), 1.0);
    let uv = vec2<f32>(lp.x * 0.5 + 0.5, 0.5 - lp.y * 0.5);
    let edge = max(abs(uv.x - 0.5), abs(uv.y - 0.5));
    if (edge >= 0.48 || lp.z < 0.0 || lp.z > 1.0) {
        return vec2<f32>(1.0, 0.0);
    }
    let slope = select(shadow_receiver_slope(camera.light_view_proj_close, n), vec2<f32>(0.0), thin);
    return vec2<f32>(shadow_pcf_close(uv, lp.z, slope), w);
}

// The far map takes the top of its texture (its texels are the texture's first rows); the
// lamps' tiles lie under it (`LampAtlas` in lights.rs).
fn shadow_pcf_far(uv: vec2<f32>, z: f32, slope: vec2<f32>, widen: f32) -> f32 {
    let size = shadow_map_size();
    return shadow_tent_far(uv, size, z, slope, widen, SHADOW_BIAS_FAR / SHADOW_DEPTH_RANGE);
}

// The shadow lookup point: pushed off the surface along its normal by about a texel of the
// cascade (0.14 m near, 0.68 m far), more where the surface turns away from the sun.
fn shadow_push_near(n: vec3<f32>, ndl: f32) -> vec3<f32> {
    return n * (0.06 + 0.12 * (1.0 - ndl));
}

fn shadow_push_far(n: vec3<f32>, ndl: f32) -> vec3<f32> {
    return n * (0.3 + 0.6 * (1.0 - ndl));
}

// How much farther towards the sun a tree's tuft looks its shadow up (`tree_detail`).
var<private> crown_lift: f32;

// `thin`: an alpha-tested card (leaves, fences), whose normal says nothing about its plane
// (OMSI points a tree's normals up): no receiver plane, the lookup moves half a metre
// towards the sun instead, which keeps a crown from speckling itself.
fn sun_shadow(world_in: vec3<f32>, n: vec3<f32>, thin: bool) -> f32 {
    if (!SUN_SHADOWS || camera.shadow.x < 0.5) {
        return 1.0;
    }
    let world = world_in + select(vec3<f32>(0.0), camera.sun_dir.xyz * (0.5 + crown_lift), thin);
    let ndl = clamp(dot(n, camera.sun_dir.xyz), 0.0, 1.0);
    let close = shadow_close(world, n, ndl, thin);
    if (close.y >= 0.999) {
        return close.x;
    }
    let near_lp = camera.light_view_proj * vec4<f32>(world + shadow_push_near(n, ndl), 1.0);
    let near_uv = vec2<f32>(near_lp.x * 0.5 + 0.5, 0.5 - near_lp.y * 0.5);
    let inside = max(abs(near_uv.x - 0.5), abs(near_uv.y - 0.5));
    if (inside < 0.48 && near_lp.z >= 0.0 && near_lp.z <= 1.0) {
        let nv = shadow_pcf_near(near_uv, near_lp.z, select(shadow_receiver_slope(camera.light_view_proj, n), vec2<f32>(0.0), thin), 1.0);
        return mix(nv, close.x, close.y);
    }
    let lp = camera.light_view_proj_far * vec4<f32>(world + shadow_push_far(n, ndl), 1.0);
    let uv = vec2<f32>(lp.x * 0.5 + 0.5, 0.5 - lp.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || lp.z < 0.0 || lp.z > 1.0) {
        return 1.0;
    }
    let sum = shadow_pcf_far(uv, lp.z, select(shadow_receiver_slope(camera.light_view_proj_far, n), vec2<f32>(0.0), thin), 1.0);
    let edge = clamp((0.5 - max(abs(uv.x - 0.5), abs(uv.y - 0.5))) * 12.0, 0.0, 1.0);
    return mix(1.0, sum, edge);
}

