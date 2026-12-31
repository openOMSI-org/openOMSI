// Sky dome: the envir.cfg gradient textures (day / twilight / night), u = azimuth relative
// to the sun, v = elevation (0 zenith … 1 horizon), blended by the sun altitude.
struct Camera {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    // Kept in lockstep with `CameraUniform` in lib.rs.  The sky does not use the
    // floating-origin reconstruction itself, but omitting this member shifts every
    // following field one vec4 earlier: vanilla then reads the light-grid as `sky`
    // weights (usually all zero) and clears/draws a black sky.
    world_origin: vec4<f32>,
    sun_dir: vec4<f32>,
    ambient: vec4<f32>,
    fog: vec4<f32>,
    sun_color: vec4<f32>,
    sky_color: vec4<f32>,
    light_grid: vec4<f32>,
    sky: vec4<f32>,          // x sun azimuth (rad), y day weight, z twilight weight, w night weight
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    clouds: vec4<f32>,       // x density 0..1, yz texture offset (wind drift)
    light_view_proj: mat4x4<f32>,
    light_view_proj_far: mat4x4<f32>,
    shadow: vec4<f32>,
    post: vec4<f32>,         // x enhanced, y time
    inside_a: vec4<f32>,
    inside_b: vec4<f32>,
    inside_c: vec4<f32>,
    flags: vec4<f32>,
    light_view_proj_close: mat4x4<f32>,
    wind: vec4<f32>,
    // Enhanced: the lamps' shadow maps (the tiles under the far map; zero where nothing is
    // drawn) and where the tiles lie: x a tile's side, y tiles to a row, z the far map's
    // texture height, w the number of tiles (`LampAtlas::uniform`)
    lamp_view_proj: array<mat4x4<f32>, 56>,
    lamp_atlas: vec4<f32>,
    tree_wind: vec4<f32>,
    inside2_a: vec4<f32>,
    inside2_b: vec4<f32>,
    inside2_c: vec4<f32>,
    cookies: array<vec4<f32>, 8>,
    cabin_lamps: array<vec4<f32>, 4>,
    // x: the textures' mip bias (FSR 1: negative, see `CameraUniform::lod`)
    lod: vec4<f32>,
    // x frost on the player's bus's panes, y how far its defroster has cleared the windscreen
    glass: vec4<f32>,
    // (the classic picture's headlight, `CameraUniform::spot`: unread here)
    spot: array<vec4<f32>, 4>,
    // (the `ground_bump` option: unread here; kept so this copy stays the full layout)
    ground: vec4<f32>,
    // (the tunnel tubes about, `CameraUniform::tunnels`: read by the scene shader only)
    tunnels: array<vec4<f32>, 64>,
};

// A hash of a lattice point, from its integer bits.
//
// It was the old `fract(sin(dot(q, k)) * 43758)` trick, and that is what put flat slabs across
// the top of the sky. `cloud_fbm` below walks `q` up by 2.1 an octave from a world coordinate
// that is kilometres wide, and once the argument of the `sin` reaches a few times 1e5 a
// 32-bit float can no longer say where the fractional part of it lands: the hash comes out
// constant over a whole lattice cell, so the noise reads as flat squares with hard edges in a
// grid that turns with the camera - and only where the layer is thin enough to see through,
// which is why it showed as a "seam" in the sky "only when there are clouds": the high thin
// layer is the only thing up there in a clear sky, and it is faint. Integer bits do not lose
// precision with distance.
fn hash2(q: vec2<f32>) -> f32 {
    let x = bitcast<u32>(i32(floor(q.x)));
    let y = bitcast<u32>(i32(floor(q.y)));
    // (integer arithmetic in WGSL wraps, so these multiplications are modular already)
    var h = (x * 0x8da6b343u) ^ (y * 0xd8163841u);
    h = h ^ (h >> 13u);
    h = h * 0x5bd1e995u;
    h = h ^ (h >> 15u);
    return f32(h & 0xffffu) / 65535.0;
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), u.x), mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}

// Cloud density field: the map's cloud texture as the large shape, fractal noise as the
// small one, two layers at different heights drifting at different speeds.
fn cloud_fbm(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 4; i = i + 1) {
        v = v + a * vnoise(q);
        q = q * 2.1 + vec2<f32>(17.0, 9.0);
        a = a * 0.5;
    }
    return v;
}
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var t_day: texture_2d<f32>;
@group(1) @binding(1) var t_twilight: texture_2d<f32>;
@group(1) @binding(2) var t_night: texture_2d<f32>;
@group(1) @binding(3) var s_sky: sampler;
@group(1) @binding(4) var t_clouds: texture_2d<f32>;
@group(1) @binding(5) var s_repeat: sampler;

/// How far the cloud field reaches before it repeats (m): a cumulus is then half a
/// kilometre to two across.
const CLOUD_FIELD_TILE: f32 = 14000.0;

// The ground point under the sky at distance `t` along the view ray `d`, in the clouds' own
// frame (world coordinates modulo 70 km, lib.rs `CLOUD_ORIGIN_PERIOD`), so that the cloud
// field stays where it is when the floating render origin moves on.
fn cloud_ground(d: vec3<f32>, t: f32) -> vec2<f32> {
    return camera.cam_pos.xy + camera.world_origin.zw + d.xy * t;
}

// The cloud cover over ground point p (x, 0..1, its edges frayed by the billows), how tall
// the cloud there grows (y, 0..1) and the cover without the billows (z: the enhanced sky
// raises its rounded tops on that, the billows would stand on them as spikes). From the
// cloud field: its equalised shape (G) cut at 1 - the cover, the weather's own picture (R)
// nudging where the clouds gather, billows (B) fraying the edges near by.
fn cloud_cover_at(p: vec2<f32>, lod: f32) -> vec3<f32> {
    let uv = p / CLOUD_FIELD_TILE + camera.clouds.yz * (2500.0 / CLOUD_FIELD_TILE);
    let t = textureSampleLevel(t_clouds, s_repeat, uv, lod);
    let thr = 1.0 - clamp(camera.clouds.x, 0.0, 1.0);
    let smooth_shape = t.g + (t.r - 0.5) * 0.15;
    var shape = smooth_shape;
    // the billows only where they are big enough to see
    let fray = 1.0 - smoothstep(2.0, 5.0, lod);
    if (fray > 0.0) {
        let detail = textureSampleLevel(t_clouds, s_repeat, uv * 3.7 + vec2<f32>(0.31, 0.73), lod + 1.9).b;
        shape = shape + (detail - 0.5) * 0.2 * fray;
    }
    return vec3<f32>(clamp((shape - thr) / 0.14, 0.0, 1.0), t.a, clamp((smooth_shape - thr) / 0.14, 0.0, 1.0));
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) dir: vec3<f32>,
};

@vertex
fn vs_main(@location(0) pos: vec3<f32>) -> VsOut {
    var out: VsOut;
    // the dome rides with the camera; pushed onto the far plane (0 with reversed Z), the
    // depth the pass starts from: its depth test (equal or nearer than that) keeps it to the
    // pixels nothing was drawn into, when it is drawn after the scenery's depth was laid
    // (main_pass.rs `encode_sky`)
    let wp = camera.cam_pos.xyz + pos * 4000.0;
    var clip = camera.view_proj * vec4<f32>(wp, 1.0);
    clip.z = 0.0;
    out.clip = clip;
    out.dir = pos;
    return out;
}

// The classic sky's weather (lib.rs `VanillaSky`): the cloud type's own texture and
// cloud: x height H (m over the map's zero), y the type's size (m a tile; 0: no clouds),
// zw the wind's drift (m); haze: x the weather's fog range (m), y the visibility (m),
// z 1 for an overcast type, w the render origin's height; and the moon.
struct VanillaSkyUniform {
    cloud: vec4<f32>,
    haze: vec4<f32>,
    // xyz towards the moon, w its angular radius
    moon: vec4<f32>,
};
@group(1) @binding(9) var t_vclouds: texture_2d<f32>;
@group(1) @binding(10) var<uniform> vsky: VanillaSkyUniform;
@group(1) @binding(11) var t_sun: texture_2d<f32>;
// The moon's near side as seen from the Earth, north up (grey, `moon_map`; made from
// NASA's Scientific Visualization Studio's CGI Moon Kit, LRO's LROC colour map).
@group(1) @binding(13) var t_moon: texture_2d<f32>;

// The moon of both skies towards d: a sphere of angular radius r towards m with the real
// face on it, lit from the sun's side - its phase is what the sun's direction makes of it.
// x how bright the pixel's point of it is (about 1 on the full moon's highlands), y how
// much of the pixel (`pix` across, rad) the disc covers.
fn moon_face(d: vec3<f32>, m: vec3<f32>, r: f32, sun: vec3<f32>, pix: f32) -> vec2<f32> {
    if (r <= 0.0 || dot(d, m) <= cos(r * 1.5)) {
        return vec2<f32>(0.0);
    }
    // the point on the moon's sphere seen in direction d
    let right = normalize(cross(m, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-5, 0.0, 0.0));
    let up = cross(right, m);
    let q = vec2<f32>(dot(d, right), dot(d, up)) / r;
    let q2 = dot(q, q);
    // a pixel in disc radii: the limb's edge and the map's level
    let px = max(pix * 0.6 / r, 1e-4);
    let covered = 1.0 - smoothstep(1.0 - px, 1.0 + px, sqrt(q2));
    let nz = sqrt(max(1.0 - q2, 0.0));
    let n = normalize(right * q.x + up * q.y - m * nz);
    // the dust's reflection (Lommel-Seeliger): a full moon is as bright at the limb as in
    // the middle, and the light fades out towards the terminator
    let mu0 = dot(n, sun);
    let lit = 2.0 * max(mu0, 0.0) / (max(mu0, 0.0) + max(nz, 0.05)) * smoothstep(-0.02, 0.1, mu0);
    let level = log2(max(px * f32(textureDimensions(t_moon).x) * 0.5, 1.0));
    let map = textureSampleLevel(t_moon, s_sky, vec2<f32>(0.5 + 0.5 * q.x, 0.5 - 0.5 * q.y), level).r;
    // (about 1 on the highlands, a third of it in the darkest seas)
    let albedo = pow(map * 1.75, 1.35);
    // (the dark part keeps a trace of earthshine, more of it by a thin crescent)
    let dark = 0.5 - 0.5 * dot(-m, sun);
    return vec2<f32>((lit + 0.004 + 0.02 * dark * dark) * albedo, covered);
}

// The moon on the classic sky (`base` in sRGB terms), laid over it as light is: bright at
// night, pale on a day's blue sky; the haze and the clouds cover it as the sky. A low moon
// is warmer.
fn vanilla_moon(base: vec3<f32>, d: vec3<f32>, pix: f32) -> vec3<f32> {
    let m = vsky.moon.xyz;
    let f = moon_face(d, m, vsky.moon.w, normalize(camera.sun_dir.xyz), pix);
    if (f.y <= 0.0) {
        return base;
    }
    let shown = f.y * smoothstep(-0.01, 0.02, d.z);
    let tint = mix(vec3<f32>(1.0, 0.82, 0.62), vec3<f32>(1.0, 0.98, 0.95), smoothstep(0.0, 0.3, m.z));
    // (against a day's sky it is pale, and its earthshine not seen at all)
    let day = smoothstep(-0.12, 0.1, camera.sun_dir.z);
    let light = max(f.x * 0.5 - 0.012 * day, 0.0) * mix(1.0, 0.5, day);
    let face = srgb_encode(clamp(tint * light, vec3<f32>(0.0), vec3<f32>(1.0)));
    return base + face * (vec3<f32>(1.0) - base) * shown;
}

fn vanilla_sun(d: vec3<f32>) -> vec3<f32> {
    let s = normalize(camera.sun_dir.xyz);
    let c = dot(d, s);
    // (the picture's corner is 2.2 degrees from the sun)
    if (c < 0.999) {
        return vec3<f32>(0.0);
    }
    let right = normalize(select(vec3<f32>(s.y, -s.x, 0.0), vec3<f32>(1.0, 0.0, 0.0), length(s.xy) < 1e-4));
    let up = cross(right, s);
    let p = d * (3.0 / max(c, 1e-4));
    let uv = vec2<f32>((dot(p, right) + 0.0803) / 0.1606, (0.0821 - dot(p, up)) / 0.1606);
    let t = srgb_encode(textureSampleLevel(t_sun, s_sky, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb);
    let inside = c > 0.0 && all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
    return select(vec3<f32>(0.0), t * vec3<f32>(1.0, 1.0, 0.0), inside);
}

// The night's stars (in sRGB terms): one in some of the cells of a grid on the sphere.
fn vanilla_stars(d: vec3<f32>, pix: f32) -> vec3<f32> {
    let night = smoothstep(0.5, 1.0, camera.sky.w) * smoothstep(0.03, 0.3, d.z);
    if (night <= 0.0) {
        return vec3<f32>(0.0);
    }
    let cells = 150.0;
    let c = floor(d * cells);
    var h = (bitcast<u32>(i32(c.x)) * 0x8da6b343u) ^ (bitcast<u32>(i32(c.y)) * 0xd8163841u) ^ (bitcast<u32>(i32(c.z)) * 0xcb1ab31fu);
    h = (h ^ (h >> 13u)) * 0x5bd1e995u;
    h = h ^ (h >> 15u);
    let pick = f32(h & 0xfffu) / 4096.0;
    if (pick > 0.045) {
        return vec3<f32>(0.0);
    }
    let at = vec3<f32>(f32((h >> 12u) & 63u), f32((h >> 18u) & 63u), f32((h >> 24u) & 63u)) / 63.0;
    let s = normalize(c + vec3<f32>(0.25) + 0.5 * at);
    // (one whose point on the sphere is at the rim of its cell would be cut off there)
    let rim = abs(s * cells - c - vec3<f32>(0.5));
    let bright = pow(1.0 - pick / 0.045, 3.0);
    let size = clamp(pix * (0.5 + 0.4 * bright), 1e-5, 0.004);
    let off = distance(d, s);
    // (a mirror's coarse pixel holds more sky: the same star is paler in it, not bigger)
    let fine = min(0.0025 / max(pix, 1e-5), 1.0);
    if (off > 2.5 * size || max(rim.x, max(rim.y, rim.z)) > 0.38) {
        return vec3<f32>(0.0);
    }
    return mix(vec3<f32>(1.0, 0.85, 0.7), vec3<f32>(0.8, 0.9, 1.0), at.x) * ((0.2 + 0.8 * bright) * exp(-off * off / (size * size)) * fine * fine * night);
}

// The v of the sky textures towards elevation `e` (rad), as Omsi.exe's dome
// (helper\skybox.x) has it: rings at the horizon, at 45 degrees and at the zenith with v
// 0.9833, 0.4868 and 0.0236, flat bands between them along which v runs linearly - along
// the chord, not with the angle - and the horizon's v all the way down below it.
// `up` and `level`: the sine and the cosine of e.
fn dome_v(up: f32, level: f32) -> f32 {
    if (up <= 0.0) {
        return 0.9833;
    }
    // (how far along the chord from one ring to the next the ray at e meets it)
    if (up > level) {
        return mix(0.4868, 0.0236, clamp((up - level) / (0.41421356 * level + up), 0.0, 1.0));
    }
    return mix(0.9833, 0.4868, clamp(up / (0.70710678 * level + 0.29289322 * up), 0.0, 1.0));
}

// The haze Omsi.exe lays over its sky (0x5d8e98): the dome again with Texture\nebel.tga,
// white with an alpha running linearly over its 32 rows from 0 at the zenith to 1 at the
// horizon, in the fog colour, its alpha moved by the fog range f and the cloud height H:
// down by 1 - 4 asin(H/f)/pi where f > H sqrt 2 (no haze at all under a clear sky, H 0),
// up by 1 - 4 acos(H/f)/pi below that, and the whole sky fog where f <= H.
fn vanilla_haze(v: f32) -> f32 {
    let f = vsky.haze.x;
    let h = vsky.cloud.x;
    if (f <= 0.0) {
        return 0.0;
    }
    if (f <= h) {
        return 1.0;
    }
    let tex_a = clamp((v * 32.0 - 0.5) / 31.0, 0.0, 1.0);
    let q = h / f;
    if (q < 0.70710678) {
        return clamp(tex_a - (1.0 - 4.0 * asin(q) / 3.14159265), 0.0, 1.0);
    }
    return clamp(tex_a + (1.0 - 4.0 * acos(q) / 3.14159265), 0.0, 1.0);
}

// The classic layer with a body (Vanilla and Vanilla+). Omsi.exe's cone is a flat sheet: the
// texture slides over it as one evenly lit picture, it does not curve down to the horizon,
// and the sun has no part in it. Here the same picture lies on a shell of the earth's
// (exaggerated) curvature - from the ground it reaches about as far as the cone's rim, and
// the far clouds crowd down to the horizon as a real layer does - and is lit as a body: the
// picture's alpha is taken for how thick the cloud is there, so a heap's thick middle is
// dark underneath and its thin edges let the light through; the sun is followed a little
// way through the picture towards it (a cloud with more cloud on its sunward side lies in
// that one's shade); and near the sun the thin edges glow (the droplets' forward
// scattering). Its colours stay the weather's - the picture times the fog colour, as
// Omsi.exe's, only shaded - and its cover is the picture's own.
const VCLOUD_EARTH: f32 = 60000.0;

// The distance along d from the ground under the camera to the shell h over it (-1: none).
fn vcloud_shell(d: vec3<f32>, h: f32) -> f32 {
    let oz = VCLOUD_EARTH;
    let b = d.z * oz;
    let c = oz * oz - (VCLOUD_EARTH + h) * (VCLOUD_EARTH + h);
    let disc = b * b - c;
    if (disc < 0.0) {
        return -1.0;
    }
    return -b + sqrt(disc);
}

fn vcloud_hg(c: f32, g: f32) -> f32 {
    let k = 1.0 + g * g - 2.0 * g * c;
    return (1.0 - g * g) / (12.566371 * k * sqrt(k));
}

// rgb (the sky's own terms) and cover of the classic layer towards d, or none (a 0).
fn vanilla_clouds_3d(d: vec3<f32>, fog: vec3<f32>, encoded: bool, uv: vec2<f32>, t: f32, gx: vec2<f32>, gy: vec2<f32>, behind: vec3<f32>) -> vec4<f32> {
    let h_abs = vsky.cloud.x;
    let size = max(vsky.cloud.y, 1.0);
    let h0 = camera.cam_pos.z + vsky.haze.w;
    if (vsky.cloud.y <= 0.0 || h_abs <= h0 || h_abs <= 0.0) {
        return vec4<f32>(0.0);
    }
    let ovc = vsky.haze.z > 0.5;
    if (t <= 0.0) {
        return vec4<f32>(0.0);
    }
    let rim = 9.363 * h_abs;
    let sun = normalize(camera.sun_dir.xyz);
    let sun_h = normalize(vec2<f32>(sun.x, sun.y) + vec2<f32>(1e-5, 0.0));
    let day = smoothstep(-0.08, 0.12, sun.z);
    let sc = camera.sun_color.rgb;
    let sun_tint = sc / max(max(sc.r, max(sc.g, sc.b)), 1e-4);
    let tex = textureSampleGrad(t_vclouds, s_repeat, uv, gx, gy);
    var a = tex.a;
    var thick = a;
    if (ovc) {
        // (an overcast deck's picture is all alpha: its brightness says where it is thicker)
        a = 1.0;
        thick = mix(1.0, 0.55, dot(tex.rgb, vec3<f32>(0.3, 0.5, 0.2)));
    } else if (a > 0.002) {
        // the picture is a few pixels a cloud: laid over itself much smaller, it frays the
        // edges and gives the heaps some relief
        let fine = textureSampleGrad(t_vclouds, s_repeat, uv * 5.3 + vec2<f32>(0.37, 0.11), gx * 5.3, gy * 5.3).a - 0.35;
        a = clamp(a + fine * 1.6 * a * (1.0 - a), 0.0, 1.0);
        thick = clamp(a * (0.82 + 0.4 * fine), 0.0, 1.0);
    }
    if (a <= 0.002) {
        return vec4<f32>(0.0);
    }
    let rgb0 = select(tex.rgb, srgb_encode(tex.rgb), encoded) * fog;
    // the sun through the cloud towards it: the picture a few hundred metres over towards it
    var rgb = rgb0 * mix(1.05, 0.85, smoothstep(0.25, 1.0, thick));
    if (!ovc) {
        let reach = clamp(h_abs * 0.25, 120.0, 700.0) / size;
        let toward = textureSampleGrad(t_vclouds, s_repeat, uv + sun_h * reach, gx, gy).a;
        // (white in the sun, its underside in the colour of the air)
        let lit = day * (0.92 - 0.42 * smoothstep(0.3, 1.0, thick) - 0.3 * toward * thick);
        rgb = mix(rgb, mix(fog, vec3<f32>(1.0), 0.75) * sun_tint, lit);
        rgb = rgb + sun_tint * (day * vcloud_hg(dot(d, sun), 0.6) * 4.0 * (1.0 - thick) * (1.0 - thick));
        // (at twilight the light comes from the sky round the sunken sun)
        let glow = camera.sky.z * (0.4 + 0.6 * max(dot(d.xy, sun_h), 0.0));
        rgb = mix(rgb, behind * 0.9 + vec3<f32>(0.42, 0.18, 0.10), glow * (0.9 - 0.55 * smoothstep(0.35, 1.0, thick)));
    }
    // the fog takes the far layer into its colour by its depth in the view over the
    // visibility (Omsi.exe's fixed-function fog), and it thins out towards the horizon
    let fwd = normalize(cross(camera.cam_up.xyz, camera.cam_right.xyz));
    let depth = t * max(dot(d, fwd), 0.0);
    let vis = max(vsky.haze.y, 1.0);
    let k = clamp(1.0 - depth / vis, 0.0, 1.0);
    // (heaps in a fair weather's air pale into the sky behind them instead, and only half way:
    // in the fog's colour they stood as dark dashes over the horizon)
    let fair = select(smoothstep(600.0, 1800.0, vis), 0.0, ovc);
    rgb = mix(mix(fog, behind, 0.6 * fair), rgb, max(k, 0.65 * fair));
    let horizon = 1.0 - smoothstep(rim * 0.8, rim * 1.3, t);
    return vec4<f32>(rgb, a * select(horizon, 1.0, ovc));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let d = normalize(in.dir);
    // the dome turned so that the texture's column 0.5036 faces the sun, u growing
    // anticlockwise (from above) away from it (0x5d92a0: the dome rotated by the sun's
    // azimuth)
    let az = atan2(d.x, d.y);
    let u = 0.503645 + (camera.sky.x - az) / 6.2831853;
    let v = dome_v(d.z, length(d.xy));
    let uv = vec2<f32>(u, v);
    // (Omsi.exe blends two of its pictures by the sun's height, see `Daylight::sky_weights`;
    // the sky textures have no mip levels, so the seam of u behind the sun is not seen)
    var sky = vec3<f32>(0.0);
    if (camera.sky.y > 0.0) {
        sky = textureSampleLevel(t_day, s_sky, uv, 0.0).rgb * camera.sky.y;
    }
    if (camera.sky.z > 0.0) {
        sky = sky + textureSampleLevel(t_twilight, s_sky, uv, 0.0).rgb * camera.sky.z;
    }
    if (camera.sky.w > 0.0) {
        sky = sky + textureSampleLevel(t_night, s_sky, uv, 0.0).rgb * camera.sky.w;
    }
    let size = max(vsky.cloud.y, 1.0);
    // Vanilla blends in the 8-bit sRGB terms of Omsi.exe's fixed-function stages,
    // Vanilla+ in linear light
    let encoded = camera.sky_color.w > 0.5;
    let fog = camera.fog.xyz;
    let pix = length(fwidth(d));
    let sunlit = min(srgb_encode(sky) + vanilla_sun(d) + vanilla_stars(d, pix), vec3<f32>(1.0));
    let lit = vanilla_moon(sunlit, d, pix);
    var col = select(srgb_decode(lit), lit, encoded);
    col = mix(col, fog, vanilla_haze(v));
    // (where the ray meets the layer's shell and the texture's footprint there, taken here in
    // uniform control flow; the footprint held to a sane size where the shell runs off
    // towards the horizon)
    let h0s = camera.cam_pos.z + vsky.haze.w;
    let t_shell = vcloud_shell(d, max(vsky.cloud.x - h0s, 1.0));
    let suv = (camera.cam_pos.xy + camera.world_origin.zw + d.xy * max(t_shell, 0.0) + vsky.cloud.zw) / size + vec2<f32>(0.5, -0.5) * (vsky.cloud.x / size);
    let gx = clamp(dpdx(suv), vec2<f32>(-0.25), vec2<f32>(0.25));
    let gy = clamp(dpdy(suv), vec2<f32>(-0.25), vec2<f32>(0.25));
    let c = vanilla_clouds_3d(d, fog, encoded, suv, t_shell, gx, gy, col);
    col = mix(col, c.rgb, c.a);
    if (encoded) {
        return vec4<f32>(srgb_decode(col), 1.0);
    }
    return vec4<f32>(col, 1.0);
}

// The sun's sight for its glow (Vanilla and Vanilla+, *Sun glow*; lighting/sun_glow.rs):
// a piece of the dome round the sun drawn once more after the scene, writing nothing, its
// pixels counted by an occlusion query. Omsi.exe draws the glow only while a line from the
// eye to the sun passes no object, no vehicle and no `ovc` deck (0x6f0e44), and it weakens
// it by the cloud picture's cover where the sun stands (its share of the daylight,
// 0x754e44): here `fs_sun_probe` counts the pixels within the sun's disc that no scenery
// covers, each kept as often as the classic layer lets the sun through there (a dither by
// its cover), and `fs_sun_probe_all` the disc's whole on the screen. Their ratio is how
// much of the sun is in sight.
// The probe's quad: a small square of the dome round the sun (some 3 degrees either way,
// beyond the disc it counts on any screen), pushed onto the far plane as the dome is.
@vertex
fn vs_sun_probe(@builtin(vertex_index) i: u32) -> VsOut {
    let s = normalize(camera.sun_dir.xyz);
    let right = normalize(select(vec3<f32>(s.y, -s.x, 0.0), vec3<f32>(1.0, 0.0, 0.0), length(s.xy) < 1e-4));
    let up = cross(right, s);
    var corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let c = corners[i % 6u];
    let pos = normalize(s + (right * c.x + up * c.y) * 0.05);
    var out: VsOut;
    var clip = camera.view_proj * vec4<f32>(camera.cam_pos.xyz + pos * 4000.0, 1.0);
    clip.z = 0.0;
    out.clip = clip;
    out.dir = pos;
    // The sun out of the picture ahead: what the picture's edge nearest to it shows answers for
    // it. Its glow reaches some ten degrees in, and kept as last seen it shone through the roof
    // of the bus (#5058).
    let sun = camera.view_proj * vec4<f32>(camera.cam_pos.xyz + s * 4000.0, 1.0);
    let ndc = sun.xy / max(sun.w, 1e-4);
    if (sun.w > 0.0 && max(abs(ndc.x), abs(ndc.y)) > 1.0) {
        out.clip = vec4<f32>(clamp(ndc, vec2<f32>(-0.98), vec2<f32>(0.98)) + c * 0.02, 0.0, 1.0);
        out.dir = s;
    }
    return out;
}

fn sun_probe_inside(d: vec3<f32>, pix: f32) -> bool {
    // (the sun's own half a degree, and at least a few pixels: some samples on any screen)
    let r = max(0.0047, pix * 2.5);
    return dot(d, normalize(camera.sun_dir.xyz)) >= cos(r);
}

@fragment
fn fs_sun_probe(in: VsOut) -> @location(0) vec4<f32> {
    let d = normalize(in.dir);
    let pix = length(fwidth(d));
    let size = max(vsky.cloud.y, 1.0);
    let h0s = camera.cam_pos.z + vsky.haze.w;
    let t_shell = vcloud_shell(d, max(vsky.cloud.x - h0s, 1.0));
    let suv = (camera.cam_pos.xy + camera.world_origin.zw + d.xy * max(t_shell, 0.0) + vsky.cloud.zw) / size + vec2<f32>(0.5, -0.5) * (vsky.cloud.x / size);
    let gx = clamp(dpdx(suv), vec2<f32>(-0.25), vec2<f32>(0.25));
    let gy = clamp(dpdy(suv), vec2<f32>(-0.25), vec2<f32>(0.25));
    let c = vanilla_clouds_3d(d, camera.fog.xyz, camera.sky_color.w > 0.5, suv, t_shell, gx, gy, vec3<f32>(0.0));
    // (an ordered dither of the pixel: as many kept as the layer lets through)
    let p = vec2<u32>(in.clip.xy) & vec2<u32>(3u);
    var bayer = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let t = (bayer[p.y * 4u + p.x] + 0.5) / 16.0;
    if (!sun_probe_inside(d, pix) || t < c.a) {
        discard;
    }
    return vec4<f32>(0.0);
}

@fragment
fn fs_sun_probe_all(in: VsOut) -> @location(0) vec4<f32> {
    let d = normalize(in.dir);
    if (!sun_probe_inside(d, length(fwidth(d)))) {
        discard;
    }
    return vec4<f32>(0.0);
}
