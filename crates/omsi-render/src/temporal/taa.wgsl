// Temporal anti-aliasing: this frame, drawn a sub-pixel step aside (`temporal_jitter`), blended
// into the picture gathered from the last ones. After Karis, "High Quality Temporal
// Supersampling" (SIGGRAPH 2014): the frames brought back to one grid, the last picture fetched
// by the motion of the nearest surface and clipped to the colours round the pixel now.
//
// The colours are the tone-mapped, sRGB-encoded numbers the upscalers take too: no bright value
// outweighs the rest, and what differs here is about what the eye sees differ.

struct Params {
    // xy: the picture's size in pixels, zw: one pixel
    size: vec4<f32>,
    // xy: this frame's jitter in pixels (x right, y down), z: 1 with a last picture to go from
    frame: vec4<f32>,
    // from this frame's clip space to the last one's, for what stands still in the world
    to_last: mat4x4<f32>,
    // ... and back
    to_now: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var t_color: texture_2d<f32>;
@group(0) @binding(2) var t_depth: texture_depth_2d;
@group(0) @binding(3) var t_motion: texture_2d<f32>;
@group(0) @binding(4) var t_mask: texture_2d<f32>;
@group(0) @binding(5) var t_history: texture_2d<f32>;
@group(0) @binding(6) var s_history: sampler;
@group(0) @binding(7) var t_last_depth: texture_2d<f32>;

// This frame's share of the picture.
const BLEND: f32 = 0.1;
// ... of a pixel that moves by FAST pixels or more: every fetch between pixels softens the
// history a little, and what moves that fast is seen for a few frames only.
const BLEND_FAST: f32 = 0.25;
const FAST: f32 = 3.0;
// ... where the transparency mask is 1. Never all of it: the jitter would show.
const BLEND_MASKED: f32 = 0.5;
// How much of this frame's share is left where a still pixel's history lies on the edge of
// what is round it: a wire or a blade of grass the jitter missed this time (Karis' anti-flicker).
const BLEND_CLIPPED: f32 = 0.4;
// What is left after a frame of the contrast a pixel remembers (the history's alpha): the
// jitter goes round in eight frames, and shows a wire thinner than a pixel in some of them only.
const REMEMBERED: f32 = 0.9;
// The memory is lost where what was seen a frame ago has moved on by 1 / GONE of a pixel.
const GONE: f32 = 8.0;
// How much of what a moving history lost between pixels the picture shown gets back. The history
// itself is never sharpened: it would add up from frame to frame.
const SHARPEN: f32 = 1.0;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

fn to_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(c, vec3<f32>(0.25, 0.5, 0.25)),
        dot(c, vec3<f32>(0.5, 0.0, -0.5)),
        dot(c, vec3<f32>(-0.25, 0.5, -0.25)),
    );
}

fn to_rgb(c: vec3<f32>) -> vec3<f32> {
    let t = c.x - c.z;
    return vec3<f32>(t + c.y, c.x + c.z, t - c.y);
}

fn old(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(t_history, s_history, uv, 0.0).rgb;
}

// Catmull-Rom in five bilinear taps: the four corners of the nine weigh next to nothing.
fn history(uv: vec2<f32>) -> vec3<f32> {
    let pos = uv * p.size.xy;
    let t1 = floor(pos - 0.5) + 0.5;
    let f = pos - t1;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let p0 = (t1 - 1.0) * p.size.zw;
    let p3 = (t1 + 2.0) * p.size.zw;
    let p12 = (t1 + w2 / w12) * p.size.zw;
    let up = w12.x * w0.y;
    let left = w0.x * w12.y;
    let mid = w12.x * w12.y;
    let right = w3.x * w12.y;
    let down = w12.x * w3.y;
    let sum = old(vec2<f32>(p12.x, p0.y)) * up
        + old(vec2<f32>(p0.x, p12.y)) * left
        + old(p12) * mid
        + old(vec2<f32>(p3.x, p12.y)) * right
        + old(vec2<f32>(p12.x, p3.y)) * down;
    return max(sum / (up + left + mid + right + down), vec3<f32>(0.0));
}

// What stands out of the history round `uv`: the fine detail that is there to be sharpened.
fn detail(uv: vec2<f32>) -> vec3<f32> {
    let d = p.size.zw;
    let round = old(uv + vec2<f32>(d.x, 0.0)) + old(uv - vec2<f32>(d.x, 0.0))
        + old(uv + vec2<f32>(0.0, d.y)) + old(uv - vec2<f32>(0.0, d.y));
    return old(uv) - 0.25 * round;
}

// The history drawn towards the middle of the box until it lies in it: clamped channel by
// channel, the colours would gather in the box's corners.
fn clip_to(lo: vec3<f32>, hi: vec3<f32>, c: vec3<f32>) -> vec3<f32> {
    let mid = 0.5 * (lo + hi);
    let half = max(0.5 * (hi - lo), vec3<f32>(1e-4));
    let away = c - mid;
    let out = abs(away) / half;
    return mid + away / max(max(out.x, max(out.y, out.z)), 1.0);
}

// Where the view's own motion takes this pixel, in pixels: what stands in the world moves so.
fn view_motion(to: mat4x4<f32>, at: vec2<f32>, depth: f32) -> vec2<f32> {
    let ndc = (at * p.size.zw * 2.0 - 1.0) * vec2<f32>(1.0, -1.0);
    let was = to * vec4<f32>(ndc, depth, 1.0);
    if (was.w <= 1e-6) {
        return vec2<f32>(1e4);
    }
    return (was.xy / was.w - ndc) * vec2<f32>(0.5, -0.5) * p.size.xy;
}

struct Out {
    // the next frame's history, finer than the picture's 8 bits: rounded to those, a small
    // share of a small difference is lost, and faint trails would stay for good
    @location(0) history: vec4<f32>,
    @location(1) depth: f32,
    @location(2) picture: vec4<f32>,
};

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> Out {
    let px = vec2<i32>(at.xy);
    let last = vec2<i32>(p.size.xy) - 1;
    var sum = vec3<f32>(0.0);
    var weights = 0.0;
    var lo = vec3<f32>(1e9);
    var hi = vec3<f32>(-1e9);
    var plus_lo = lo;
    var plus_hi = hi;
    var nearest = -1.0;
    var nearest_at = px;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let q = clamp(px + vec2<i32>(x, y), vec2<i32>(0), last);
            let c = to_ycocg(textureLoad(t_color, q, 0).rgb);
            // (the jitter moved the scene by `frame.xy`: what this texel holds lies that much
            // before its middle. A Gaussian near Blackman-Harris' window, as Karis fits it)
            let d = vec2<f32>(f32(x), f32(y)) - p.frame.xy;
            let w = exp(-2.29 * dot(d, d));
            sum = sum + c * w;
            weights = weights + w;
            lo = min(lo, c);
            hi = max(hi, c);
            if (x == 0 || y == 0) {
                plus_lo = min(plus_lo, c);
                plus_hi = max(plus_hi, c);
            }
            // (reversed depth: the greatest is the nearest. A moving thing's smoothed edge lies
            // partly on pixels of what is behind it, and has to go along with the thing)
            let z = textureLoad(t_depth, q, 0);
            if (z > nearest) {
                nearest = z;
                nearest_at = q;
            }
        }
    }
    let now = sum / weights;
    let contrast = hi.x - lo.x;
    var remembered = 0.0;
    let motion = textureLoad(t_motion, nearest_at, 0).xy;
    let speed = length(motion);
    let mask = clamp(textureLoad(t_mask, px, 0).r, 0.0, 1.0);
    // how far a pixel may remember: what stands still, on the screen or in the world, does. A
    // vehicle neither leaves nor takes a memory, so nothing of it stays where it was, and no more
    // do panes and displays, whose picture changes without motion
    let still = 1.0 - clamp(speed, 0.0, 1.0);
    let own = length(motion - view_motion(p.to_last, vec2<f32>(nearest_at) + 0.5, nearest));
    let world = 1.0 - clamp(4.0 * own - 1.0, 0.0, 1.0);
    let settled = max(still, world) * (1.0 - mask);
    let uv = (at.xy + motion) * p.size.zw;
    var c = now;
    var shown = now;
    if (p.frame.z > 0.5 && all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0))) {
        // (the box of nine and the cross of five, half each: the nine's alone shows as squares)
        lo = 0.5 * (lo + plus_lo);
        hi = 0.5 * (hi + plus_hi);
        // (a wire missed by this frame's jitter is not gone: the box stays as wide as it was
        // with the wire in it)
        // (what was seen there, brought to this frame: here, the jitter only missed it. Elsewhere
        // it moved on and this is what it hid, which must not remember it)
        let came_from = at.xy + motion;
        let there = clamp(vec2<i32>(came_from), vec2<i32>(0), last);
        let memory = textureLoad(t_history, there, 0).a;
        let depth = textureLoad(t_last_depth, there, 0).r;
        let gone = length(motion + view_motion(p.to_now, came_from, depth));
        remembered = memory * settled * max(still * (1.0 - world), 1.0 - clamp(GONE * gone, 0.0, 1.0));
        let missed = max(remembered - contrast, 0.0);
        lo = lo - vec3<f32>(missed);
        hi = hi + vec3<f32>(missed);
        let was = clip_to(lo, hi, to_ycocg(history(uv)));
        var share = mix(BLEND, BLEND_FAST, clamp(speed / FAST, 0.0, 1.0));
        let room = min(was.x - lo.x, hi.x - was.x) / max(0.25 * (hi.x - lo.x), 1e-4);
        share = share * mix(1.0, mix(BLEND_CLIPPED, 1.0, clamp(room, 0.0, 1.0)), still);
        share = max(share, BLEND_MASKED * mask);
        c = mix(was, now, share);
        // (no brighter and no darker than what is round it: no halo)
        let sharper = c + to_ycocg(detail(uv)) * SHARPEN * clamp(speed, 0.0, 1.0) * (1.0 - mask);
        shown = clamp(sharper, min(lo, c), max(hi, c));
    }
    let rgb = clamp(to_rgb(c), vec3<f32>(0.0), vec3<f32>(1.0));
    var out: Out;
    out.history = vec4<f32>(rgb, max(contrast * settled, remembered * REMEMBERED));
    out.depth = nearest;
    out.picture = vec4<f32>(clamp(to_rgb(shown), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    return out;
}
