// How much of each lamp's corona the eye sees (Enhanced, *Glow of lights*): one texel per
// corona of the frame's list, read by `corona.wgsl` for the lamp's glare. The glare is the
// eye's and the lens's, not a thing standing in the air: it is drawn over the picture, and
// only whether the lamp itself is in sight decides how much of it shows. Tested against the
// depth prepass of the window's picture, a few taps round the lamp's centre, so that a lamp
// at the edge of a wall or behind a branch fades instead of snapping on and off.

struct GlareSightU {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    // xyz the eye (relative to the render origin), w the number of coronas
    eye: vec4<f32>,
}

// One corona as `GpuCorona` lays it out (80 bytes)
struct SightCorona {
    pos: vec3<f32>,
    size: f32,
    color: vec4<f32>,
    dir: vec4<f32>,
    up: vec4<f32>,
    extra: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: GlareSightU;
@group(0) @binding(1) var t_depth: texture_depth_2d;
@group(0) @binding(2) var<storage, read> coronas: array<SightCorona>;
// the parts the prepass left out, at a size of their own (sight_depth.rs), or the prepass again
@group(0) @binding(3) var t_cut: texture_depth_2d;

// the texels a row of the sight texture holds (`GLARE_SIGHT_ROW` in glare_sight.rs, and in
// corona.wgsl)
const ROW: u32 = 1024u;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

// 1 where the depth at `px` lies nearer than the lamp, by more than its housing (a lamp's
// light sits inside its lantern or its reflector, which the prepass draws: the slack keeps
// a lamp from hiding behind its own glass), 0 where the lamp is in front or there is sky
fn covered(px: vec2<i32>, size: vec2<i32>, lamp_dist: f32, slack: f32) -> f32 {
    let q = clamp(px, vec2<i32>(0), size - vec2<i32>(1));
    let q_cut = q * vec2<i32>(textureDimensions(t_cut)) / size;
    let d = max(textureLoad(t_depth, q, 0), textureLoad(t_cut, q_cut, 0));
    if (d <= 0.0) {
        return 0.0;
    }
    let uv = (vec2<f32>(q) + 0.5) / vec2<f32>(size);
    let w = u.inv_view_proj * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    let delta = w.xyz / w.w - u.eye.xyz;
    let limit = max(lamp_dist - slack, 0.0);
    return select(0.0, 1.0, dot(delta, delta) < limit * limit);
}

@fragment
fn fs_sight(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let i = u32(pos.y) * ROW + u32(pos.x);
    if (i >= u32(u.eye.w)) {
        return vec4<f32>(1.0);
    }
    let c = coronas[i];
    // Particles and beam/halo sprites never consume the lamp sight result.
    if (c.dir.w < -1.5 || c.extra.w > 0.5) {
        return vec4<f32>(1.0);
    }
    let clip = u.view_proj * vec4<f32>(c.pos, 1.0);
    if (clip.w <= 0.0) {
        return vec4<f32>(0.0);
    }
    // (off the screen: tested at the nearest pixel of the picture's edge, so that the glare
    // reaching in does not jump as the lamp crosses it)
    let ndc = clamp(clip.xy / clip.w, vec2<f32>(-1.0), vec2<f32>(1.0));
    let size = vec2<i32>(textureDimensions(t_depth));
    let px = vec2<i32>(vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * vec2<f32>(size));
    let lamp_dist = length(c.pos - u.eye.xyz);
    // Never let the housing tolerance grow to several metres at long distances.
    let vehicle_lamp = (u32(c.extra.z + 0.5) & 16u) != 0u;
    let housing = clamp(max(c.size * 0.5, c.extra.y), 0.05, 0.35);
    // (nor reach the steering wheel in front of a warning lamp on the dashboard, #5739; from
    // farther off there is none, and a headlight may sit deep behind its glass)
    let slack = min(select(clamp(max(c.size * 0.5, c.extra.y), 0.08, 0.75), housing, vehicle_lamp), max(lamp_dist * 0.12, 0.03) + max(lamp_dist - 1.2, 0.0) * 0.6);
    // Only sample around the actual emitter, not its enlarged screen-space glare.
    // A distant subpixel lamp must not borrow visibility from a neighbouring window.
    let row_x = vec3<f32>(u.view_proj[0].x, u.view_proj[1].x, u.view_proj[2].x);
    let row_y = vec3<f32>(u.view_proj[0].y, u.view_proj[1].y, u.view_proj[2].y);
    let radius = select(min(c.size, 1.5), min(c.size, 0.22), vehicle_lamp) * 0.5;
    let footprint = min(length(row_x) * f32(size.x), length(row_y) * f32(size.y)) * radius / max(2.0 * clip.w, 0.001);
    if (footprint < 1.0) {
        return vec4<f32>(1.0 - covered(px, size, lamp_dist, slack), 0.0, 0.0, 1.0);
    }
    let s = min(max(2, size.x / 400), i32(floor(footprint)));
    var taps = array<vec2<i32>, 5>(vec2<i32>(0, 0), vec2<i32>(s, 0), vec2<i32>(-s, 0), vec2<i32>(0, s), vec2<i32>(0, -s));
    var hidden = 0.0;
    for (var k = 0; k < 5; k++) {
        hidden += covered(px + taps[k], size, lamp_dist, slack);
    }
    return vec4<f32>(1.0 - hidden / 5.0, 0.0, 0.0, 1.0);
}
