// The relief a rough surface has under its microfacets - asphalt's grit and chippings, a
// paving stone's dressing, a cobble's dome (slopes of a quarter and more, at millimetres to
// centimetres) - shadows and masks itself (Smith's function for that slope spread,
// height-correlated) towards a light and an eye low over it. GGX's own roughness is the
// grain under that; on its own it let a low sun's grazing glint off every rough road and
// wall shine white towards the camera, where a real road keeps it dull. The spread grows
// with the rougher surface, and with the patch the pixel covers: farther off, the road's
// waves and ruts are under the pixel too. A smooth surface is left as it is.
fn relief_masking(nl: f32, nv: f32, rough: f32, footprint: f32) -> f32 {
    // (far over such a relief's own spread, 0.06: with that a low sun still whitened dry roads)
    let s2 = 2.0 * smoothstep(0.45, 0.85, rough) + 0.02 * smoothstep(0.01, 0.12, footprint) * smoothstep(0.45, 0.7, rough);
    if (s2 <= 0.0) {
        return 1.0;
    }
    // (Smith's Lambda for a slope variance s2: (sqrt(1 + s2 tan^2) - 1) / 2)
    let ml = clamp(nl, 1e-3, 1.0);
    let mv = clamp(nv, 1e-3, 1.0);
    let ll = 0.5 * (sqrt(1.0 + s2 * (1.0 - ml * ml) / (ml * ml)) - 1.0);
    let lv = 0.5 * (sqrt(1.0 + s2 * (1.0 - mv * mv) / (mv * mv)) - 1.0);
    return 1.0 / (1.0 + ll + lv);
}

// The light inside a cab relative to the average light outside: a bus's big windows let in
// most of the sky, and the dashboard lies right under the windscreen.
const CAB_AMBIENT: f32 = 1.15;
// With the traced global illumination (`rt_gi`): the even cabin light's share inside the
// cab (0.6 without it); the rest what the rays bring in through the windows and off the
// seats, the floor and the walls - at 0.6 the even light hid it.
const GI_CAB_SHARE: f32 = 0.15;
// The even light left in a cab once its windows light it: what the lining and the seats send on.
const CAB_BOUNCE: f32 = 0.2;
// How much brighter the windows' own light falls for what the lining throws back of it.
const CAB_WINDOWS: f32 = 1.8;

// The middle and the half height (box frame, m) of the row of windows at the height `z`; a
// double decker (a box over 3.6 m high) has one row a deck.
fn window_band(z: f32, h: f32) -> vec2<f32> {
    if (h > 1.8) {
        return vec2<f32>(select(-0.28, 0.6, z > 0.1 * h), 0.19) * h;
    }
    return vec2<f32>(0.16, 0.4) * h;
}

// The daylight the player's vehicle's windows let in on a surface at `p` facing `n`, in the frame
// of the section's box (`box`: cos of its heading, half extents; `sh`: the sine): the
// exact light of four long bright strips (right, left, front, back), each as bright as the sky
// and the street out that way (the first two bands of `enh.sh`: the rest cost more than it shows).
fn window_light(p: vec3<f32>, n: vec3<f32>, sh: f32, box: vec4<f32>) -> vec3<f32> {
    let ch = box.x;
    let nx = n.x * ch - n.y * sh;
    let ny = n.x * sh + n.y * ch;
    // (a ceiling counts to the deck below it, a floor to the one above)
    let band = window_band(p.z + 0.25 * n.z, box.w);
    // (a windscreen reaches lower and higher than the side windows)
    let half = band.y * vec4<f32>(1.0, 1.0, 1.5, 1.5);
    let lo = vec4<f32>(band.x - p.z) - half;
    let hi = lo + 2.0 * half;
    let gap = max(box.yyzz - vec4<f32>(p.x, -p.x, p.y, -p.y), vec4<f32>(0.12));
    let rl = inverseSqrt(gap * gap + lo * lo);
    let rh = inverseSqrt(gap * gap + hi * hi);
    let side = 0.5 * (hi * rh - lo * rl);
    let up = 0.5 * gap * (rl - rh);
    let w = max(vec4<f32>(nx, -nx, ny, -ny) * side + n.z * up, vec4<f32>(0.0));
    let k = w * inverseSqrt(max(side * side + up * up, vec4<f32>(1e-8)));
    let ks = k * side;
    let dx = ks.x - ks.y;
    let dy = ks.z - ks.w;
    let c = enh.sh;
    let e = c[0].rgb * (0.282095 * dot(w, vec4<f32>(1.0)))
        + 0.488603 * (c[1].rgb * (dy * ch - dx * sh) + c[2].rgb * dot(k, up) + c[3].rgb * (dx * ch + dy * sh));
    return max(e, vec3<f32>(0.0)) * CAB_WINDOWS;
}

// How far the puddle threshold drops with the wetness: see the puddle mask in `shade_enhanced`.
const PUDDLE_SPREAD: f32 = 0.37;

// The water in the lanes' wheel tracks (`lane_ruts`: 0..1, how worn the road is there),
// on a road `wet` (0..1): x the cover of the water standing in the ruts, y how far the
// tyres have dried the wheel paths. A road soaked through holds a broken line of water in
// each rut (the traffic has worn them a few millimetres deep), which the tyres run through
// and throw up; as it dries, the wheels' paths dry first, lighter strips down each lane
// before the rest of the road. The same as `rut_water` in omsi-scene's puddles.rs (the
// spray), which keeps the numbers in step.
fn rut_water(world: vec3<f32>, ruts: f32, wet: f32) -> vec2<f32> {
    let breaks = vnoise_f(world_pattern_xy(world), 0.9, vec2<f32>(5.3, -2.2));
    let level = ruts * smoothstep(0.75, 0.95, wet) * (0.7 + 0.6 * breaks);
    return vec2<f32>(smoothstep(0.45, 0.55, level), ruts * (1.0 - smoothstep(0.6, 0.85, wet)));
}

/// The mip level a pixel's footprint asks for, in levels of the texture whose size is
/// `texels` (the usual `log2` of the larger derivative, held at 0 and up). An LED panel is
/// sampled with this, held at `enh.led.y` (`Lighting::led_mips`): 0 point-samples it, which
/// is the sharpest and shimmers worst - a regular dot grid is the worst case for a point
/// sample - and every level the chain is allowed to take is a 2x2 average that a point
/// sample of the level below does not have. (The derivatives have to be taken in uniform
/// control flow: the panels are per draw, so a call inside the material's branch is not.)
fn led_lod(uv: vec2<f32>, texels: vec2<f32>) -> f32 {
    let dx = dpdx(uv) * texels;
    let dy = dpdy(uv) * texels;
    return max(0.5 * log2(max(dot(dx, dx), dot(dy, dy))), 0.0);
}

// A tangent-space normal `tn` (a PBR normal map's) turned into the world about the
// surface normal `n`, with the tangent frame taken from how the position and the uv change
// across the pixel (no tangents in OMSI's meshes). `tn.y` down the texture, as Direct3D's
// normal maps have it.
fn perturb_normal(n: vec3<f32>, p: vec3<f32>, uv: vec2<f32>, tn: vec3<f32>) -> vec3<f32> {
    let dp1 = dpdx(p);
    let dp2 = dpdy(p);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    // (the frame's handedness from the screen's: these are the uv's gradients times the
    // determinant of the screen-to-surface map, whose sign is the screen's y axis - down in
    // Direct3D, Metal and Vulkan. Normalised without it, both tangents came out reversed and
    // every normal map lit its bumps from the wrong side)
    let det = dot(dp1, dp2perp);
    let sgn = select(-1.0, 1.0, det >= 0.0);
    let t = (dp2perp * duv1.x + dp1perp * duv2.x) * sgn;
    let b = (dp2perp * duv1.y + dp1perp * duv2.y) * sgn;
    let m = max(dot(t, t), dot(b, b));
    if (m < 1e-20) {
        return n;
    }
    let k = inverseSqrt(m);
    return safe_normal(t * k * tn.x + b * k * tn.y + n * max(tn.z, 0.05));
}

// The luminance of a surface sample, read as the height a generated bump works from:
// asphalt's dark chippings and grass's pale blades carry their fine relief in the colour
// picture when no normal map was supplied.
fn relief_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// A normal from the picture's own luminance. `h`, `hx` and `hy` are the luminance here and
// one texel along each of `uv`'s axes; the slope is held short so a hard-edged picture
// cannot turn the surface flat over. A uniform picture leaves the normal as it was.
fn image_normal(n: vec3<f32>, p: vec3<f32>, uv: vec2<f32>, h: f32, hx: f32, hy: f32, strength: f32) -> vec3<f32> {
    let slope = clamp(vec2<f32>(h - hx, h - hy) * strength, vec2<f32>(-0.75), vec2<f32>(0.75));
    if (all(slope == vec2<f32>(0.0))) {
        return n;
    }
    return perturb_normal(n, p, uv, vec3<f32>(slope, 1.0));
}

// The enhanced pass's two targets: the picture, and the screen mask (r: 1 on the bus's own
// screens, carried by the coverage of what is drawn over them; g: 1 on an LED panel's own
// dots, 0.25 on other screens, see MASK_FORMAT; b is wet puddles' reflected-light weight).
struct EnhancedOut {
    @location(0) color: vec4<f32>,
    @location(1) mask: vec4<f32>,
    //RT @location(2) gbuf: vec4<f32>,
    //RT @location(3) aux: vec4<f32>,
};

// Enhanced+ (the window's picture, camera.clouds.w 2): the surface the traced reflections
// start from - its normal and how much of the reflection lands on the screen (w), its
// distance from the eye and its roughness, all times that weight (see GBUF_FORMAT). The
// probe's reflection is left out of the colour there: the traced one is added in its place.
var<private> rt_gbuf: vec4<f32>;
var<private> rt_aux: vec4<f32>;

// A blended layer weighs in by its few per cent of reflection: one that hides what lies
// behind it (an AI car's body) has to take the pixel's surface over as a pane does.
fn cover_traced(world: vec3<f32>, coverage: f32) {
    let over = smoothstep(0.5, 1.0, coverage);
    if (material.params.x < 1.5 || over <= rt_gbuf.w) {
        return;
    }
    // (untraced: 0.2, a wet road's roughness, for what still shines through the layer)
    var surface = vec2<f32>(length(camera.cam_pos.xyz - world), 0.2);
    if (rt_gbuf.w > 0.0) {
        surface = rt_aux.xy / rt_gbuf.w;
    }
    rt_gbuf.w = over;
    rt_aux = vec4<f32>(surface * over, 0.0, over);
}

fn enhanced_surface(in: FsIn) -> EnhancedOut {
    rt_gbuf = vec4<f32>(0.0);
    rt_aux = vec4<f32>(0.0);
    if (PANE) {
        let c = shade_pane_enhanced(in, camera.cam_pos.xyz);
        var out: EnhancedOut;
        out.color = c;
        out.mask = vec4<f32>(0.0, 0.0, 0.0, c.a);
        //RT cover_traced(in.world, c.a);
        //RT out.gbuf = rt_gbuf;
        //RT out.aux = rt_aux;
        return out;
    }
    var puddle_weight = vec2<f32>(0.0);
    var night_glow = 0.0;
    let c = shade_enhanced(in, &puddle_weight, &night_glow, false, camera.cam_pos.xyz);
    let screen = material.flags.x > 0.5;
    // an LED panel's dots stay in the glow's source (`post.wgsl`), the other screens'
    // letters stay out of it
    let led = select(0.0, 1.0, material.emissive.w < -1.5);
    var out: EnhancedOut;
    out.color = c;
    // Non-LED screens carry g = r / 4. The ratio survives a clear pane's coverage
    // blending, so a faded screen marker cannot be mistaken for condensation.
    // Water keeps its occluded sky weight in g and reflection weight in b.
    // A vehicle's shadow is light blocked from the road, not a new dry surface. Its
    // colour still blends normally, but it must preserve the road's reflection mask.
    // A transparent screen layer must leave the masks underneath intact. Otherwise
    // unused LED colour layers make the whole panel's background bloom as lit dots.
    let coverage = select(c.a, 0.0, in.params2.w > 1.5);
    // (r under 0.5: how much light the player's bus's misted glass scatters there, for the
    // tone mapping's blur - post.wgsl `misted`. The mask is blended by the coverage, so the
    // share is divided by it to land as MIST_MASK x the share over what lies behind;
    // a misted pane's coverage is at least half its share, see `shade_enhanced`)
    let mist = select(0.0, glass_fog * MIST_MASK / max(coverage, 1e-3), glass_fog > 0.001);
    let screen_code = select(0.25, 1.0, led > 0.5);
    // A night map's glow rides in the mask's g: 0.50..0.89 survives an Rgba8Unorm target and
    // is free (other screens carry g 0.25 or 1, LEDs 1, puddles at most 0.49). The offset keeps
    // the brightness for post.wgsl to read back; zero leaves the other mask codes untouched.
    let night_mark = select(0.0, 0.5 + night_glow * 0.39, enh.led.w > 0.001 && night_glow > 0.001);
    out.mask = vec4<f32>(select(min(mist, 0.49), 1.0, screen), select(max(max(led, puddle_weight.y * 0.49), night_mark), screen_code, screen), puddle_weight.x, coverage);
    //RT cover_traced(in.world, coverage);
    //RT out.gbuf = rt_gbuf;
    //RT out.aux = rt_aux;
    return out;
}

@fragment
fn fs_enhanced(packed: EnhancedSceneInput) -> EnhancedOut {
    let in = unpack_enhanced_varyings(packed);
    return enhanced_surface(in);
}

// A headset uses mapped shadows, not screen-space ray reflections. Its colour
// pass needs only colour and the screen mask, even on an Enhanced+ renderer.
struct EnhancedColorOut {
    @location(0) color: vec4<f32>,
    @location(1) mask: vec4<f32>,
};

@fragment
fn fs_enhanced_color(packed: EnhancedSceneInput) -> EnhancedColorOut {
    let in = unpack_enhanced_varyings(packed);
    let surface = enhanced_surface(in);
    return EnhancedColorOut(surface.color, surface.mask);
}

// A self-lit picture (a display, a light-mapped surface lit fully) at its own colour after
// the tone curve (post.wgsl `natural_tone`): it bleaches what is brighter than its knee -
// a display's yellow-green text came out olive - and gives the middle tones the contrast
// of `enh.debug.w` about mid grey. So the colour is kept under the knee and the contrast
// undone in advance (with the small black offset the text has always been drawn with).
// A display's own brightness for the light round it: as a bus's screens dim at night, to
// 15 % of the day's, and never lifted over their own colour by the dark-adapted metering.
fn display_dim(lift: f32) -> f32 {
    let night = clamp(camera.sun_color.w, 0.0, 1.0);
    return mix(lift, min(lift, 1.0) * 0.15, night);
}

fn display_level(t: vec3<f32>) -> vec3<f32> {
    let peak = max(t.r, max(t.g, t.b));
    let tk = t * min(1.0, 0.64 / max(peak, 1e-3));
    let c = max(enh.debug.w, 1.0);
    let x = 0.18 * pow(tk / 0.18 + vec3<f32>(1e-7), vec3<f32>(1.0 / c));
    return x + 0.04 * smoothstep(vec3<f32>(0.0), vec3<f32>(0.08), x);
}

// A mirror's picture as the light it shows: it went through the tone curve and the metering when
// it was drawn, both are undone here (the inverse of post.wgsl `natural_tone`), so that the
// window's own pass leaves the street in the mirror as bright as the street beside it.
fn mirror_level(t: vec3<f32>) -> vec3<f32> {
    let peak = max(t.r, max(t.g, t.b));
    let under = 0.66 - 0.34 * log(max(1.0 - max(peak - 0.66, 0.0) / 0.34, 0.05));
    let y = t * (under / max(peak, 0.66));
    let c = max(enh.glass_ext.y, 0.5);
    let toe = 0.75 * max(c - 1.0, 0.0);
    let e = log2(y / 0.18 + vec3<f32>(1e-7));
    let eased = -2.0 * e / (vec3<f32>(c) + sqrt(max(vec3<f32>(c * c) + toe * e, vec3<f32>(0.0))));
    let deep = -(e + vec3<f32>(toe)) / (c - toe);
    let dark = select(eased, deep, e < vec3<f32>(toe - 2.0 * c));
    let u = select(-dark, e / c, e > vec3<f32>(0.0));
    return 0.18 * exp2(u) / max(enh.glass_ext.x, 1e-3);
}

// [matl_glow] (see MaterialExtra::glow): the material is its own light. `buv` is where its
// mask is read (the light map's own coordinate, the slot it rides in) and `col` the colour
// the light is drawn in - the material's own, so a destination panel keeps the colour its
// display draws. The mask is a greyscale picture of how much shines where (white full, black
// none). The strength is the mod's own (the .cfg value x0.25, on the scale of the LED
// panels' `Led glow`) and is held against the metering as an LED panel's dots are; the
// glare round it comes from how bright it is, as every light's does (post.wgsl).
fn matl_glow_light(buv: vec2<f32>, col: vec3<f32>) -> vec3<f32> {
    let gm = textureSampleBias(t_light, s_diffuse, buv, camera.lod.x);
    return col * dot(gm.rgb, vec3<f32>(0.299, 0.587, 0.114)) * material.glow.x * max(enh.exposure.z * 2.0, 0.8);
}

// The colour (linear rgb, luminance 1) of a black body at `kelvin`: its chromaticity on the
// Planckian locus (Kim et al.'s cubic fit, 1667..25000 K, held at the ends), as
// `omsi_model::blackbody_rgb` computes it.
fn blackbody(kelvin: f32) -> vec3<f32> {
    let t = clamp(kelvin, 1667.0, 25000.0);
    let t2 = t * t;
    let t3 = t2 * t;
    var x = -3.0258469e9 / t3 + 2.1070379e6 / t2 + 0.2226347e3 / t + 0.240390;
    if (t <= 4000.0) {
        x = -0.2661239e9 / t3 - 0.2343589e6 / t2 + 0.8776956e3 / t + 0.179910;
    }
    let x2 = x * x;
    let x3 = x2 * x;
    var y = 3.0817580 * x3 - 5.8733867 * x2 + 3.75112997 * x - 0.37001483;
    if (t <= 2222.0) {
        y = -1.1063814 * x3 - 1.3481102 * x2 + 2.18555832 * x - 0.20219683;
    } else if (t <= 4000.0) {
        y = -0.9549476 * x3 - 1.37418593 * x2 + 2.09137015 * x - 0.16748867;
    }
    let xyz = vec3<f32>(x / y, 1.0, (1.0 - x - y) / y);
    let rgb = max(vec3<f32>(
        dot(xyz, vec3<f32>(3.2406, -1.5372, -0.4986)),
        dot(xyz, vec3<f32>(-0.9689, 1.8758, 0.0415)),
        dot(xyz, vec3<f32>(0.0557, -0.2040, 1.0570)),
    ), vec3<f32>(0.0));
    return rgb / max(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-6);
}

// [matl_emissive] (openOMSI, `EmissionLight`): the material's own light, in HDR - it blooms
// by its brightness (post.wgsl) and keeps its colour however bright. `buv` is where its
// texture is read (the light map's coordinate, the slot it rides in), `base` the diffuse
// texture's colour it shines through without one, `slot` the instance's slot value (the
// level, or `-(K + level)` with a temperature: `omsi_model::slot_value`) and `pre` the
// frame's exposure. The artist's strength is on the scale of the screens and `[matl_glow]`
// (held against the metering as they are); a luminance in cd/m² is exposed as the scene is.
fn emission_light(buv: vec2<f32>, base: vec3<f32>, slot: f32, pre: f32) -> vec3<f32> {
    let bits = u32(material.emission.w + 0.5);
    var col = material.emission.rgb;
    var level = 1.0;
    if ((bits & 8u) != 0u) {
        if ((bits & 16u) != 0u && slot < 0.0) {
            col = blackbody(floor(-slot));
            level = min(fract(-slot) / 0.999, 1.0);
        } else {
            level = clamp(slot, 0.0, 1.0);
        }
    }
    var map = base;
    if ((bits & 2u) != 0u) {
        map = textureSampleBias(t_light, s_diffuse, buv, camera.lod.x).rgb;
    }
    let scale = select(max(enh.exposure.z * 2.0, 0.8), pre, (bits & 4u) != 0u) * material.glow.z;
    return col * map * level * scale;
}

// The road dirt on a vehicle's outside (openOMSI #1386, vehicle_dirt.rs): rgb its colour,
// a how much of the surface it covers (0..1), for a point `world` of a vehicle's part with
// the normal `n` (`pane`: a window, dirty on both faces). Every picture lays it (Vanilla and
// Vanilla+ in scene/09_vanilla.wgsl `shade_vanilla`, Enhanced in `shade`). The vehicle is the
// one of the frame's dirty ones whose box holds the point. Only its outside takes dirt:
// surfaces near the box's sides or ends that face out of it, and the roof's dust - the
// saloon's walls face in, its seats and floor lie far inside. Where it lands: the spray off
// each wheel behind and above it, thinning with height; the road film all round low down and
// higher up the back, which the wake behind the vehicle coats; dust all over, the roof too.
// Broken up in splashes, run down in streaks where it is wet.
// What it looks like follows what it is made of and the weather it is in now (`enh.dirt_n`
// yzw: the rain, the snowfall and the frost): ordinary grime grey-brown; dust pale and even,
// spotted where a shower has fallen on it; mud dark and glossy wet, a pale cracked crust
// dry; slush grey, thick in clumps behind the wheels, frozen white in a frost, and the salt
// it leaves as white tide marks round the splashes once it dries; while it rains, the water
// running down the sides washes channels through the film; while it snows in a frost, the
// flakes stick to the spray.
// (and how wet the dirt that `road_dirt` found is, 0..1, and how rough: `dirt_rough`)
var<private> dirt_wet: f32;
var<private> dirt_rough: f32;

// Whether the point `p` (a vehicle's model frame) lies on the triangle a b c: within a few
// centimetres of its plane (the glass under a blade's straight rubber curves a little) and
// inside its edges.
fn on_swept(p: vec3<f32>, a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) -> bool {
    let n = cross(b - a, c - a);
    let nn = dot(n, n);
    if (nn < 1e-8) {
        return false;
    }
    if (abs(dot(p - a, n)) > 0.06 * sqrt(nn)) {
        return false;
    }
    let u = dot(cross(c - b, p - b), n) / nn;
    let v = dot(cross(a - c, p - c), n) / nn;
    return min(u, min(v, 1.0 - u - v)) > -0.003;
}

// How much of the road dirt at `p` (a vehicle's model frame) its wipers have wiped off
// (0..1): `n` fields from the `first` (`enh.wipe`, vehicle_dirt.rs `WiperField`), each the
// blade at places along its travel, the glass between two of them swept.
fn wiped_off(first: i32, n: i32, p: vec3<f32>) -> f32 {
    var off = 0.0;
    for (var k = 0; k < min(n, 3); k = k + 1) {
        let b = (first + k) * 22;
        if (b < 0 || b + 22 > 176) {
            break;
        }
        let s = enh.wipe[b];
        if (distance(p, s.xyz) > s.w) {
            continue;
        }
        let h = enh.wipe[b + 1];
        let places = min(i32(h.x + 0.5), 10);
        for (var j = 0; j + 1 < places; j = j + 1) {
            let a0 = enh.wipe[b + 2 + 2 * j].xyz;
            let b0 = enh.wipe[b + 3 + 2 * j].xyz;
            let a1 = enh.wipe[b + 4 + 2 * j].xyz;
            let b1 = enh.wipe[b + 5 + 2 * j].xyz;
            if (on_swept(p, a0, b0, b1) || on_swept(p, a0, b1, a1)) {
                off = max(off, clamp(h.y, 0.0, 1.0));
                break;
            }
        }
    }
    return off;
}

// How far a vehicle's surface `depth` metres in from a side or an end of its box faces out of
// it (`out`: its normal's share along the way out there), 0..1. Soft at the skin: an inset
// door or a rounded edge facing a little away takes nearly as much, without a seam where one
// mesh meets the next. Deeper in only what faces out takes it: the saloon's floor, its seats
// and the pillars beside the wall stand across the side and took the dirt too (#4536).
fn facing_out(out: f32, depth: f32) -> f32 {
    return mix(smoothstep(-0.3, 0.2, out), smoothstep(0.25, 0.6, out), smoothstep(0.02, 0.1, depth));
}

// The index of the lowest bit set in `m` (not 0): its power of two is exact in an f32.
fn lowest_bit(m: u32) -> i32 {
    return i32(floor(log2(f32(m & (~m + 1u))) + 0.5));
}

const SNOW_COLOUR: vec3<f32> = vec3<f32>(0.92, 0.94, 0.97);

// The snow clinging to a vehicle's upright faces at `at` (metres along the body and up it), `h`
// above its floor: flakes, close together low down and few up on the glass,
// so that the windows stay clear between them. `amount` of it, seen from `far` metres.
fn snow_dust(at: vec2<f32>, h: f32, amount: f32, far: f32) -> f32 {
    // (well above 0, for the noise's wrap)
    let q = at + 50.0;
    let q2 = vec2<f32>(at.x * 0.8 - at.y * 0.6, at.x * 0.6 + at.y * 0.8) + 50.0;
    let drift = grain_noise(q, 1.7) * 0.6 + grain_noise(q2, 6.0) * 0.4;
    let cover = clamp(amount * mix(0.6, 0.2, smoothstep(0.1, 1.5, h)) * (0.3 + 1.4 * drift), 0.0, 1.0);
    // (what is smaller than a pixel: the share of the surface it covers)
    var snow = cover;
    if (far < 5.0) {
        let flakes = smoothstep(-0.08, 0.08, grain_noise(q2, 330.0) - 0.78 + 0.5 * cover);
        snow = mix(min(cover * 20.0, 1.0) * flakes, cover, smoothstep(2.0, 5.0, far));
    }
    return max(cover * 0.15, 0.92 * snow);
}

fn road_dirt(world: vec3<f32>, n: vec3<f32>, pane: bool) -> vec4<f32> {
    return road_dirt_of(world, n, pane, 64);
}

// The classic pictures look through the nearest `DIRT_CLASSIC` bodies alone (vehicle_dirt.rs
// `DIRT_VEHICLES_CLASSIC`, the first rows of the list, which is nearest first): their shader
// runs on every vehicle fragment, and 64 bodies tested for each was a cost seen in the frame.
const DIRT_CLASSIC: i32 = 8;

// `road_dirt` with the first `most` bodies of the frame's list looked through.
fn road_dirt_of(world: vec3<f32>, n: vec3<f32>, pane: bool, most: i32) -> vec4<f32> {
    let count = min(i32(enh.dirt_n.x + 0.5), most);
    let rain_now = clamp(enh.dirt_n.y, 0.0, 1.0);
    let snow_now = clamp(enh.dirt_n.z, 0.0, 1.0);
    let frost = clamp(enh.dirt_n.w, 0.0, 1.0);
    // (only the bodies whose box reaches the point's cell of the frame's grid, in the order
    // of the list: vehicle_dirt.rs `DirtGrid`)
    let g = enh.dirt_grid;
    let cells = i32(g.w + 0.5);
    let cell = vec2<i32>(floor((world.xy - g.xy) / max(g.z, 1e-3)));
    if (cells < 1 || any(cell < vec2<i32>(0)) || any(cell >= vec2<i32>(cells))) {
        return vec4<f32>(0.0);
    }
    let at = cell.y * cells + cell.x;
    let words = enh.dirt_cells[at / 2];
    var mask = select(words.xy, words.zw, (at & 1) == 1);
    loop {
        // (the lowest bit set, by the exponent of its power of two: countTrailingZeros is
        // GLSL's findLSB, which ANGLE's GLSL ES 3.0 lacks - the pipelines failed there)
        var i = 0;
        if (mask.x != 0u) {
            i = lowest_bit(mask.x);
            mask.x = mask.x & (mask.x - 1u);
        } else if (mask.y != 0u) {
            i = 32 + lowest_bit(mask.y);
            mask.y = mask.y & (mask.y - 1u);
        } else {
            break;
        }
        if (i >= count) {
            continue;
        }
        let b = i * 8;
        let o = enh.dirt[b];
        let r = enh.dirt[b + 1];
        let f = enh.dirt[b + 2];
        let lo = enh.dirt[b + 3].xyz;
        let hi = enh.dirt[b + 4].xyz;
        let u = normalize(cross(r.xyz, f.xyz));
        let d = world - o.xyz;
        let p = vec3<f32>(dot(d, r.xyz), dot(d, f.xyz), dot(d, u));
        if (any(p < lo - vec3<f32>(0.3)) || any(p > hi + vec3<f32>(0.3))) {
            continue;
        }
        // (turned to the eye: some models' door leaves have their normals inside out)
        let away = dot(n, camera.cam_pos.xyz - world) < -0.15 * distance(world, camera.cam_pos.xyz);
        let ln = vec3<f32>(dot(n, r.xyz), dot(n, f.xyz), dot(n, u)) * select(1.0, -1.0, away);
        let mid = 0.5 * (lo + hi);
        // facing out of the side or the end it is near (a pane: either face)
        var side_out = select(-ln.x, ln.x, p.x > mid.x);
        var end_out = select(-ln.y, ln.y, p.y > mid.y);
        if (pane) {
            side_out = abs(ln.x);
            end_out = abs(ln.y);
        }
        let to_side = min(p.x - lo.x, hi.x - p.x);
        let to_end = min(p.y - lo.y, hi.y - p.y);
        let on_side = smoothstep(0.65, 0.2, to_side) * facing_out(side_out, to_side);
        let on_end = smoothstep(0.7, 0.25, to_end) * facing_out(end_out, to_end);
        let on_roof = smoothstep(0.35, 0.1, hi.z - p.z) * smoothstep(0.6, 0.9, ln.z);
        let outside = max(on_side, on_end);
        // (not this one's outside: the next box may hold the point too - an articulated
        // bus's sections overlap at the joint, two vehicles parked nose to tail)
        if (outside + on_roof <= 0.0) {
            continue;
        }
        let am = enh.dirt[b + 6];
        let kind = enh.dirt[b + 7];
        if (am.x + am.y + am.z + am.w <= 0.0 && snow_now <= 0.0) {
            return vec4<f32>(0.0);
        }
        let h = max(p.z - lo.z, 0.0);
        let radius = r.w;
        // the back: what the last wheels throw and the wake lay on it, reaching high
        let back = on_end * select(0.0, 1.0, p.y < mid.y);
        // the snow (the windscreen's share: none where its film carries it)
        var snow = enh.dirt[b + 3].w;
        if (snow > 0.0 && (pane || camera.sky_color.w < 0.5)) {
            let ahead = smoothstep(-0.12, 0.12, abs(ln.y) - abs(ln.x)) * step(mid.y, p.y);
            // (on what is not glass the skin alone, and from aboard only what sticks out of the
            // box, the mirrors: the dashboard and the pillars stand as near its sides)
            let e = camera.cam_pos.xyz - o.xyz;
            let ep = vec3<f32>(dot(e, r.xyz), dot(e, f.xyz), dot(e, u));
            let deep = select(vec2<f32>(0.35, 0.2), vec2<f32>(0.05, -0.05), all(ep > lo) && all(ep < hi));
            let skin = max(smoothstep(deep.x, deep.y, to_side) * smoothstep(0.1, 0.4, side_out), smoothstep(deep.x, deep.y, to_end) * smoothstep(0.1, 0.4, end_out));
            snow = snow * outside * select(skin, 0.7 * mix(1.0, enh.dirt[b + 4].w, ahead), pane);
            // (along the side or across the end, whichever it faces)
            let along = select(p.x, p.y, abs(ln.x) > abs(ln.y));
            if (snow > 0.0) {
                snow = snow_dust(vec2<f32>(along, p.z), h, min(snow * (1.0 + 0.4 * back), 1.0), distance(world, camera.cam_pos.xyz));
            }
            // (no dirt under it: none of its patterns to work out)
            if (am.x + am.y + am.z < 1e-3) {
                if (kind.w > 0.5) {
                    snow = snow * (1.0 - wiped_off(i32(kind.z + 0.5), i32(kind.w + 0.5), p));
                }
                dirt_rough = 0.95;
                dirt_wet = clamp(am.w, 0.0, 1.0) * (1.0 - snow);
                return vec4<f32>(SNOW_COLOUR, snow);
            }
        } else {
            snow = 0.0;
        }
        // the spray off the wheels: round the arch and behind it, low down
        var spray = 0.0;
        var arch_k = 0.0;
        let axles = i32(o.w + 0.5);
        if (on_side > 0.0 && (am.x > 0.0 || snow_now > 0.0) && axles > 0) {
            let trail_h = exp(-h / (radius * 2.4));
            for (var k = 0; k < axles; k = k + 1) {
                let ay = enh.dirt[b + 5][k];
                let behind = ay - p.y;
                // (round the arch the tyre throws it up and back: little ahead of the wheel)
                let arch = smoothstep(radius * 2.0, radius * 1.05, length(vec2<f32>(behind, h - radius))) * smoothstep(-radius * 0.6, radius * 0.4, behind) * 0.7;
                let trail = smoothstep(-0.3, 0.5, behind) * exp(-max(behind, 0.0) / 2.2) * trail_h;
                spray = max(spray, max(arch, trail));
                arch_k = max(arch_k, arch);
            }
        }
        let film = exp(-h / 0.9) * outside + back * exp(-h / 1.8) * 0.75;
        spray = spray * on_side + back * exp(-h / 1.0) * 0.45;
        arch_k = arch_k * on_side;
        let dust = outside * (0.4 + 0.6 * exp(-h / 1.3)) + on_roof * 0.7;
        let w_spray = am.x * spray * 1.2;
        let w_film = am.y * film;
        let w_dust = am.z * dust * 0.6;
        var c = clamp(w_spray + w_film + w_dust, 0.0, 1.0);
        let wet = clamp(am.w, 0.0, 1.0);
        if (c <= 0.0 && wet <= 0.0 && snow_now <= 0.0) {
            return vec4<f32>(0.0);
        }
        // (how much of what lies here is dust, 0 all road grime .. 1 all dust)
        let dusty = w_dust / max(w_spray + w_film + w_dust, 1e-3);
        let slush = clamp(kind.x, 0.0, 1.0);
        let mud = clamp(kind.y, 0.0, 1.0);
        let dry = 1.0 - wet;
        // the rain on it now (a vehicle out in it is wet through within the minute)
        let raining = rain_now * smoothstep(0.15, 0.5, wet);
        // (the fine patterns fade out with the distance, before they shimmer)
        let near = smoothstep(30.0, 8.0, distance(world, camera.cam_pos.xyz));
        // splashes and, where it is wet, streaks running down
        // (on the sides and the ends along the body and up it; on the roof, which faces up, in plan)
        let q = select(vec2<f32>(p.y + p.x * 0.7, p.z), vec2<f32>(p.y, p.x + 31.0), ln.z > 0.7);
        let fine_splash = select(0.5, mix(0.5, vnoise_f(q, 57.0, vec2<f32>(2.2, 7.9)), near), near > 0.0);
        let splash = vnoise_f(q, 6.0, vec2<f32>(3.7, 1.3)) * 0.45 + vnoise_f(q, 19.0, vec2<f32>(9.1, 4.4)) * 0.3 + fine_splash * 0.25;
        var grain = splash;
        if (wet > 0.0) {
            let streak = vnoise_f(vec2<f32>(q.x * 9.0, q.y * 0.6), 1.0, vec2<f32>(5.3, 2.9));
            grain = mix(splash, streak, wet * 0.6);
        }
        // a thin film where any lies, and crisp-edged splashes over it where it is thick:
        // dust lies as a soft, even veil, mud in thick sharp-edged blobs
        let t = grain * 0.85;
        let edge = mix(0.03, 0.09, dusty) * mix(1.0, 0.5, mud);
        let spots = smoothstep(t - edge, t + edge, c) * (0.5 + 0.35 * c + 0.15 * mud);
        var cover = max(c * mix(0.5, 0.65, dusty), spots);
        // the slush the tyres pack into the arches and behind them: thick, lumpy
        var clump = 0.0;
        let clump_base = slush * arch_k * am.x;
        if (clump_base > 0.0) {
            let lumps = smoothstep(0.35, 0.65, vnoise_f(q, 4.5, vec2<f32>(6.1, 0.7)) * 0.6 + vnoise_f(q, 13.0, vec2<f32>(1.4, 8.2)) * 0.4);
            clump = clump_base * lumps;
            cover = max(cover, clamp(clump * 1.6, 0.0, 0.95));
        }
        // the rain running down the sides from the windows: channels washed through the
        // film, wavering as they go
        var channel = 0.0;
        let channel_k = raining * max(on_side, back) * smoothstep(0.15, 0.7, h);
        if (channel_k > 0.0) {
            let run = vnoise_f(vec2<f32>(q.x * 7.0 + 0.35 * sin(q.y * 3.1), q.y * 0.4), 1.0, vec2<f32>(7.7, 3.1));
            channel = smoothstep(0.6, 0.74, run) * channel_k;
            cover = cover * (1.0 - 0.8 * channel);
        }
        // a shower on dust: the drops leave round clean marks with the dust pushed into a
        // rim round each, which stay when it dries
        let drop_k = dusty * clamp(smoothstep(0.03, 0.2, wet) + rain_now, 0.0, 1.0) * (1.0 - mud) * near;
        if (drop_k > 0.0) {
            let drop_cell = vnoise_f(q, 24.0, vec2<f32>(4.6, 9.9));
            let drop_in = smoothstep(0.69, 0.73, drop_cell);
            let drop_rim = smoothstep(0.62, 0.68, drop_cell) - drop_in;
            cover = mix(cover, cover * (1.0 - 0.65 * drop_in) + 0.25 * drop_rim * c, drop_k);
        }
        // the colours: road grime grey-brown, dust a pale earth, a shade paler up high
        let tone = 0.9 + 0.2 * vnoise_f(q, 2.3, vec2<f32>(0.9, 5.5));
        let grime = vec3<f32>(0.20, 0.17, 0.13);
        let dust_c = mix(vec3<f32>(0.29, 0.25, 0.19), vec3<f32>(0.36, 0.32, 0.26), smoothstep(0.3, 1.8, h));
        var col = mix(grime, dust_c, dusty);
        // slush and salt pale grey; once dry, the salt leaves white tide marks where each
        // splash ended and a faint white bloom over the rest
        col = mix(col, vec3<f32>(0.32, 0.31, 0.29), slush);
        let salt = slush * smoothstep(0.65, 0.15, wet) * (1.0 - mud);
        if (salt > 0.0) {
            let tide = clamp(smoothstep(t - 3.0 * edge, t - edge, c) - smoothstep(t - edge, t + edge, c), 0.0, 1.0);
            col = mix(col, vec3<f32>(0.62, 0.62, 0.60), salt * clamp(0.08 + 0.9 * tide * near, 0.0, 1.0));
            cover = max(cover, salt * tide * 0.45 * near * step(0.05, c));
        }
        // mud: dark brown wet, drying to a pale crust that cracks
        let mud_c = mix(vec3<f32>(0.12, 0.085, 0.05), vec3<f32>(0.32, 0.26, 0.19), dry);
        col = mix(col, mud_c, mud);
        let crack_k = mud * near * smoothstep(0.4, 0.05, wet) * smoothstep(0.3, 0.6, cover);
        if (crack_k > 0.0) {
            let crack = 1.0 - smoothstep(0.0, 0.045, abs(vnoise_f(q, 11.0, vec2<f32>(3.3, 6.6)) - 0.5));
            col = col * (1.0 - 0.5 * crack * crack_k);
        }
        col = col * tone;
        // wet, the water fills its pores: darker (dust most of all - it goes to mud)
        col = col * mix(1.0, mix(0.6, 0.5, dusty), wet);
        // in a frost the slush in the arches freezes white-grey, and while it snows the
        // flakes stick to the wet spray low down, in clumps
        let frozen = frost * clump;
        var flakes = 0.0;
        let flake_k = snow_now * frost * clamp(spray * 1.5 - 0.2, 0.0, 1.0);
        if (flake_k > 0.0) {
            flakes = smoothstep(0.7, 0.8, vnoise_f(q, 9.0, vec2<f32>(8.8, 2.4)) * 0.7 + vnoise_f(q, 23.0, vec2<f32>(2.1, 6.3)) * 0.3) * flake_k;
        }
        let white = clamp(frozen * 0.6 + flakes * 0.8, 0.0, 1.0);
        col = mix(col, vec3<f32>(0.78, 0.80, 0.84), white);
        cover = max(cover, flakes * 0.8);
        // a pane takes it as a haze, thin and even (the wipers and the rain keep the
        // splashes off the glass, and through it they showed as a mottle over the seats)
        if (pane) {
            cover = min(c * 0.55 + clump * 0.4, 0.7) * (1.0 - 0.6 * channel);
            col = mix(col, vec3<f32>(0.30, 0.28, 0.25), 0.3 * (1.0 - wet));
        }
        // the snow over all of it
        let both = snow + cover * (1.0 - snow);
        col = mix(col, SNOW_COLOUR, snow / max(both, 1e-3));
        cover = both;
        // the glass the wipers have swept: wiped off there, as much as they cleared
        if (kind.w > 0.5) {
            cover = cover * (1.0 - wiped_off(i32(kind.z + 0.5), i32(kind.w + 0.5), p));
        }
        // wet dirt glossy, dry dust and salt chalk-matt, frozen slush a little icy
        dirt_rough = mix(mix(0.85, 0.97, max(dusty, salt)), 0.32, wet) - 0.2 * frozen;
        dirt_rough = mix(dirt_rough, 0.95, snow);
        dirt_wet = wet * (1.0 - snow);
        return vec4<f32>(col, clamp(cover, 0.0, 1.0));
    }
    return vec4<f32>(0.0);
}

// How much of the light crossing the player's bus's pane its condensation scatters (0..1,
// 07_glass.wgsl `glass_condensation`), for the screen mask.
var<private> glass_fog: f32;
// The screen mask's r for a pane scattering all the light (post.wgsl `MIST_MASK`).
const MIST_MASK: f32 = 0.24;
// Heading, pitch and roll: with the heading alone the film slid along the glass on a hill (#3958).
fn pane_local(world: vec3<f32>) -> vec3<f32> {
    let d = world - camera.inside_a.xyz;
    let sh = camera.inside_a.w;
    let ch = camera.inside_b.x;
    let v = vec3<f32>(d.x * ch - d.y * sh, d.x * sh + d.y * ch, d.z);
    let t = enh.pane_tilt;
    let p = vec3<f32>(v.x, v.y * t.y + v.z * t.x, v.z * t.y - v.y * t.x);
    let b = vec3<f32>(p.x * t.w - p.z * t.z, p.y, p.z * t.w + p.x * t.z);
    return b - camera.inside_c.xyz;
}


// Parallax occlusion mapping (a PBR set's height map, `foo_height`: in the ORM map's alpha,
// white high): the uv the view ray meets the relief at, marched down into it from the
// surface. The tangent frame and the texture's scale in the world come from the pixel's
// derivatives (OMSI's meshes have no tangents); the relief is `POM_DEPTH` metres deep, so a
// cobble or a brick joint is as deep on a coarse texture as on a fine one.
const POM_DEPTH: f32 = 0.025;
fn parallax_uv(uv: vec2<f32>, p: vec3<f32>, n: vec3<f32>, v: vec3<f32>) -> vec2<f32> {
    let dp1 = dpdx(p);
    let dp2 = dpdy(p);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    let det = dot(dp1, dp2perp);
    if (abs(det) < 1e-12) {
        return uv;
    }
    // the uv's gradient in the world (how far u and v move per metre along the surface)
    let gu = (dp2perp * duv1.x + dp1perp * duv2.x) / det;
    let gv = (dp2perp * duv1.y + dp1perp * duv2.y) / det;
    let vn = dot(v, n);
    if (vn <= 0.05) {
        return uv;
    }
    // (per metre down into the relief, the ray moves this far over the uv; grazing views
    // are held so that the march does not smear the texture along the surface)
    let slide = -(v - n * vn) / max(vn, 0.25);
    let per_m = vec2<f32>(dot(slide, gu), dot(slide, gv));
    let steps = mix(24.0, 8.0, vn);
    let dz = POM_DEPTH / steps;
    var depth = 0.0;
    var q = uv;
    var prev_gap = 0.0;
    var prev_q = uv;
    for (var i = 0; i < 24; i = i + 1) {
        if (f32(i) >= steps) {
            break;
        }
        let h = textureSampleGrad(t_pbr_orm, s_diffuse, q, duv1, duv2).a;
        let gap = (1.0 - h) * POM_DEPTH - depth;
        if (gap <= 0.0) {
            // between the last step above the relief and this one under it
            let t = prev_gap / max(prev_gap - gap, 1e-6);
            return mix(prev_q, q, t);
        }
        prev_gap = gap;
        prev_q = q;
        depth = depth + dz;
        q = uv + per_m * depth;
    }
    return q;
}

// The PBR set's normal map flag without the height map's mark (see omsi_texture::pbr).
fn pbr_normal_flag() -> f32 {
    return select(0.0, select(material.pbr.x, material.pbr.x - 4.0, material.pbr.x > 3.5), RICH);
}
