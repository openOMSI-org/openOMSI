// The collector drops of a rain film, splatted into their canvas on the GPU
// (`omsi_weather::window_drops`): one instanced capsule quad per stamp, the
// fragment stage repeating the CPU stamp's arithmetic - coverage over the
// water radius and the full track radius, the cap slope from the offset. The
// canvas is cleared to the CPU canvas's empty pixel and blended over: the
// coverage channel takes the maximum, as the CPU keeps it. The slope and the
// track blend straight over instead of keeping the strongest stamp's, so
// they are not the CPU canvas's values outside a stamp's water filament;
// nothing reads them today (the glass reads only the coverage, `.a`).

struct Params {
    // the pane's size in metres, and the canvas size in pixels
    size: vec2<f32>,
    map: vec2<f32>,
}

@group(0) @binding(0) var<uniform> params: Params;

struct StampIn {
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    // x: the stamp's radius (m), y: 1 for a trail segment, 0 for a head
    @location(2) radius_trail: vec2<f32>,
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) pos: vec2<f32>,
    @location(1) a: vec2<f32>,
    @location(2) b: vec2<f32>,
    @location(3) radius_trail: vec2<f32>,
}

@vertex
fn vs_main(in: StampIn, @builtin(vertex_index) vi: u32) -> VsOut {
    let aa = max(params.size.x, params.size.y) / params.map.x * 0.6;
    let reach = in.radius_trail.x + aa;
    let lo = min(in.a, in.b) - vec2<f32>(reach);
    let hi = max(in.a, in.b) + vec2<f32>(reach);
    var p = lo;
    if (vi == 1u || vi == 3u) { p.x = hi.x; }
    if (vi == 2u || vi == 5u) { p.y = hi.y; }
    if (vi == 4u) { p = hi; }
    let uv = p / params.size;
    // texture row 0 is pane-metre 0: the canvas is written top row first, so
    // metre y grows downward in clip space (as a write_texture upload lays it)
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    return VsOut(clip, p, in.a, in.b, in.radius_trail);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let aa = max(params.size.x, params.size.y) / params.map.x * 0.6;
    let radius = in.radius_trail.x;
    let trail = in.radius_trail.y > 0.5;
    let water_radius = select(radius, radius * 0.25, trail);
    let edge = in.b - in.a;
    let t = clamp(dot(in.pos - in.a, edge) / max(dot(edge, edge), 1e-10), 0.0, 1.0);
    let offset = in.pos - (in.a + edge * t);
    let distance = length(offset);
    if (distance >= radius + aa) {
        discard;
    }
    let coverage = clamp((radius + aa - distance) / (2.0 * aa), 0.0, 1.0)
        * min(radius / aa, 1.0);
    let track = select(0.0, coverage, trail);
    let alpha = clamp((water_radius + aa - distance) / (2.0 * aa), 0.0, 1.0)
        * min(water_radius / aa, 1.0);
    if (alpha <= 0.0 && track <= 0.0) {
        discard;
    }
    // the cap slope about its centre, as the CPU canvas stores it (128 centre)
    var slope = offset / max(water_radius, 1e-5);
    let len = length(slope);
    slope = slope * (0.5 / max(len, 1.0));
    let rgb = vec3<f32>(128.5 / 255.0) + vec3<f32>(slope.x, slope.y, 0.0) * (127.0 / 255.0);
    return vec4<f32>(rgb.r, rgb.g, track, alpha);
}
